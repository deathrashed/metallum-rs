//! `collectEntity`: the data-only collector (root entity,
//! discography + releases + lyrics, reviews/similar/links, the `--plan` output
//! and the bounded depth expansion).

use std::collections::{HashMap, HashSet};

use super::capabilities_discography::discography_json;
use super::capabilities_lyrics::lyrics_json;
use super::capabilities_section::band_section_json;
use super::collect_network::{
    CollectRequest, entity_field_value, entity_url_of, json_str, options_from_request,
};
use super::entity_service::entity_from_identifier;
use super::fetch::Fetcher;
use super::json_parse::clone_json;
use super::node::JsonNode;
use super::search::is_true;
use super::slot_set::SlotSet;

/// `node[key]`: the `KeyError` raised for a missing field.
fn field(node: &JsonNode, key: &str) -> Result<JsonNode, String> {
    node.get(key)
        .cloned()
        .ok_or_else(|| format!("key not found: {key}"))
}

/// `request.sections` as the JSON array `%*toSeq(sections.items)` builds.
fn sections_json(sections: &SlotSet) -> JsonNode {
    JsonNode::array(
        sections
            .iter_slots()
            .map(JsonNode::string)
            .collect::<Vec<JsonNode>>(),
    )
}

fn error_entry(phase: &str, target: &[u8], error: JsonNode, error_kind: &str) -> JsonNode {
    JsonNode::object(vec![
        ("phase", JsonNode::string(phase.as_bytes())),
        ("target", JsonNode::string(target)),
        ("error", error),
        ("error_kind", JsonNode::string(error_kind.as_bytes())),
    ])
}

/// `collectEntity`.
pub fn collect_entity(fetcher: &mut Fetcher, request: &CollectRequest) -> Result<JsonNode, String> {
    let opts = options_from_request(request);
    let kind = request.kind.as_str();
    let sections = &request.sections;
    let max_depth = request.max_depth;
    let dry_run = request.dry_run;
    let refresh = request.refresh;
    let no_cache = request.no_cache;
    let band_like = kind == "band" || kind == "artist";
    let albums_enabled = sections.contains(b"albums") && max_depth >= 1 && band_like;
    let lyrics_enabled = sections.contains(b"lyrics");
    let root_result = entity_from_identifier(fetcher, kind, &request.identifier, &opts)?;
    if !is_true(&root_result, "ok") {
        let mut renamed = clone_json(&root_result)?;
        renamed.set(b"operation", JsonNode::string(format!("collect_{kind}")));
        return Ok(renamed);
    }
    let root_entity = field(&root_result, "entity")?;
    let root_url = entity_url_of(&root_result);
    let band_name = entity_field_value(&root_entity, "name");
    let mut discography = JsonNode::Null;
    if albums_enabled {
        discography = discography_json(
            fetcher, &root_url, b"all", b"", b"", b"", dry_run, refresh, no_cache,
        )?;
    }
    if request.plan_only {
        return Ok(collect_plan(
            kind,
            &request.identifier,
            sections,
            max_depth,
            albums_enabled,
            lyrics_enabled,
            band_like,
            &root_url,
            &discography,
        ));
    }
    let mut output = JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("collect")),
        ("kind", JsonNode::string(kind.as_bytes())),
        ("requested", JsonNode::string(request.identifier.as_bytes())),
        (
            "profile",
            JsonNode::string(if request.profile == "complete" {
                "complete"
            } else {
                "custom"
            }),
        ),
        ("sections", sections_json(sections)),
        ("max_depth", JsonNode::int(max_depth)),
        ("entity", root_entity.clone()),
    ]);
    let mut errors: Vec<JsonNode> = Vec::new();
    if sections.contains(b"members")
        && let Some(members) = output
            .get("entity")
            .and_then(|entity| entity.get("fields"))
            .and_then(|fields| fields.get("members"))
            .and_then(|members| members.get("value"))
    {
        let members = members.clone();
        output.set(b"members", members);
    }
    if albums_enabled && is_true(&discography, "ok") {
        let releases_node = field(&discography, "releases")?;
        output.set(b"discography", discography.clone());
        let releases = releases_node.as_array().cloned().unwrap_or_default();
        let mut collected: Vec<JsonNode> = Vec::new();
        for release in &releases {
            let album_url = release
                .get("url")
                .and_then(JsonNode::as_str)
                .unwrap_or(b"")
                .to_vec();
            if album_url.is_empty() {
                errors.push(error_entry(
                    "album",
                    b"",
                    JsonNode::string("missing_album_url"),
                    "resolution",
                ));
                continue;
            }
            let mut release_node = JsonNode::object(vec![("release", release.clone())]);
            let album_result = entity_from_identifier(
                fetcher,
                "album",
                &String::from_utf8_lossy(&album_url),
                &opts,
            )?;
            if is_true(&album_result, "ok") {
                release_node.set(b"entity", field(&album_result, "entity")?);
                if lyrics_enabled {
                    let lyrics =
                        lyrics_json(fetcher, &album_url, &band_name, dry_run, refresh, no_cache)?;
                    if is_true(&lyrics, "ok") {
                        release_node.set(b"lyrics", lyrics);
                    } else if lyrics.get("error").is_some() {
                        let error = field(&lyrics, "error")?;
                        errors.push(error_entry(
                            "lyrics",
                            &album_url,
                            error,
                            &json_str(&lyrics, "error_kind", "lyrics"),
                        ));
                    }
                }
            } else {
                let error_kind = json_str(&album_result, "error_kind", "fetch");
                release_node.set(
                    b"error",
                    JsonNode::string(json_str(&album_result, "error", "album_fetch_failed")),
                );
                release_node.set(b"error_kind", JsonNode::string(&error_kind));
                if album_result.get("error").is_some() {
                    let error = field(&album_result, "error")?;
                    errors.push(error_entry("album", &album_url, error, &error_kind));
                }
            }
            collected.push(release_node);
        }
        output.set(b"releases", JsonNode::array(collected.clone()));
        output.set(b"release_count", JsonNode::int(collected.len() as i64));
    }
    for section in [b"reviews".as_slice(), b"similar", b"links"] {
        if sections.contains(section) && band_like {
            let section_json =
                band_section_json(fetcher, section, &root_url, b"", dry_run, refresh, no_cache)?;
            if is_true(&section_json, "ok") {
                output.set(section, section_json);
            } else if section_json.get("error").is_some() {
                let error = field(&section_json, "error")?;
                let fallback = String::from_utf8_lossy(section).into_owned();
                errors.push(error_entry(
                    &fallback,
                    &root_url,
                    error,
                    &json_str(&section_json, "error_kind", &fallback),
                ));
            }
        }
    }
    if kind == "album" && lyrics_enabled {
        let album_artist = entity_field_value(&root_entity, "artist");
        let root_lyrics = lyrics_json(
            fetcher,
            &root_url,
            &album_artist,
            dry_run,
            refresh,
            no_cache,
        )?;
        if is_true(&root_lyrics, "ok") {
            output.set(b"lyrics", root_lyrics);
        } else if root_lyrics.get("error").is_some() {
            let error = field(&root_lyrics, "error")?;
            errors.push(error_entry(
                "lyrics",
                &root_url,
                error,
                &json_str(&root_lyrics, "error_kind", "lyrics"),
            ));
        }
    }
    if max_depth > 1 && band_like && (sections.contains(b"similar") || sections.contains(b"albums"))
    {
        expand_depth(
            fetcher,
            &opts,
            sections,
            max_depth,
            &root_url,
            dry_run,
            refresh,
            no_cache,
            &mut output,
        )?;
    }
    let mut stats = JsonNode::object(vec![
        ("sections", JsonNode::int(sections.len() as i64)),
        ("errors", JsonNode::int(errors.len() as i64)),
    ]);
    if let Some(releases) = output.get("release_count") {
        let releases = releases.clone();
        stats.set(b"releases", releases);
    }
    stats.set(
        b"truncated_by_budget",
        JsonNode::boolean(fetcher.budget_exceeded()),
    );
    stats.set(b"budget", fetcher.budget_json());
    output.set(b"errors", JsonNode::array(errors));
    output.set(b"stats", stats);
    Ok(output)
}

/// The `--plan` branch of `collectEntity`.
#[expect(
    clippy::too_many_arguments,
    reason = "the plan block reads kind, identifier, sections, maxDepth, albumsEnabled, lyricsEnabled, bandLike, rootUrl and discography"
)]
fn collect_plan(
    kind: &str,
    identifier: &str,
    sections: &SlotSet,
    max_depth: i64,
    albums_enabled: bool,
    lyrics_enabled: bool,
    band_like: bool,
    root_url: &[u8],
    discography: &JsonNode,
) -> JsonNode {
    let mut steps: Vec<JsonNode> = Vec::new();
    steps.push(JsonNode::object(vec![
        ("phase", JsonNode::string("resolve")),
        ("target", JsonNode::string(identifier.as_bytes())),
    ]));
    let mut album_count: i64 = 0;
    if albums_enabled && discography.is_object() && discography.get("releases").is_some() {
        let releases = discography
            .get("releases")
            .and_then(JsonNode::as_array)
            .cloned()
            .unwrap_or_default();
        album_count = releases.len() as i64;
        steps.push(JsonNode::object(vec![
            ("phase", JsonNode::string("discography")),
            ("target", JsonNode::string(root_url)),
        ]));
        for release in &releases {
            let url = release
                .get("url")
                .and_then(JsonNode::as_str)
                .unwrap_or(b"")
                .to_vec();
            steps.push(JsonNode::object(vec![
                ("phase", JsonNode::string("album")),
                ("target", JsonNode::string(&url)),
            ]));
            if lyrics_enabled {
                steps.push(JsonNode::object(vec![
                    ("phase", JsonNode::string("lyrics")),
                    ("target", JsonNode::string(&url)),
                ]));
            }
        }
    }
    for section in [b"reviews".as_slice(), b"similar", b"links"] {
        if sections.contains(section) && band_like {
            steps.push(JsonNode::object(vec![
                ("phase", JsonNode::string(section)),
                ("target", JsonNode::string(root_url)),
            ]));
        }
    }
    if kind == "album" && lyrics_enabled {
        steps.push(JsonNode::object(vec![
            ("phase", JsonNode::string("lyrics")),
            ("target", JsonNode::string(root_url)),
        ]));
    }
    let estimated_requests = steps.len() as i64;
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("collect_plan")),
        ("kind", JsonNode::string(kind.as_bytes())),
        ("requested", JsonNode::string(identifier.as_bytes())),
        ("sections", sections_json(sections)),
        ("max_depth", JsonNode::int(max_depth)),
        ("steps", JsonNode::array(steps)),
        ("estimated_albums", JsonNode::int(album_count)),
        ("estimated_requests", JsonNode::int(estimated_requests)),
    ])
}

/// The `maxDepth > 1` recursion: one level per frontier, at most 500 visited
/// URLs, stopping early when the request budget is exhausted.
#[expect(
    clippy::too_many_arguments,
    reason = "the recursion block reads the fetcher, its options, the sections, the depth, the root URL and the three fetch flags"
)]
fn expand_depth(
    fetcher: &mut Fetcher,
    opts: &HashMap<String, String>,
    sections: &SlotSet,
    max_depth: i64,
    root_url: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
    output: &mut JsonNode,
) -> Result<(), String> {
    let mut visited: HashSet<Vec<u8>> = HashSet::new();
    visited.insert(root_url.to_vec());
    let mut frontier: Vec<Vec<u8>> = Vec::new();
    if let Some(rows) = output
        .get("similar")
        .and_then(|similar| similar.get("rows"))
        .and_then(JsonNode::as_array)
    {
        for row in rows {
            if let Some(url) = row.get("url").and_then(JsonNode::as_str)
                && !url.is_empty()
                && !visited.contains(url)
            {
                frontier.push(url.to_vec());
            }
        }
    }
    let mut depth: i64 = 1;
    let mut depth_output: Vec<JsonNode> = Vec::new();
    while depth < max_depth
        && !frontier.is_empty()
        && !fetcher.budget_exceeded()
        && visited.len() < 500
    {
        let mut next_frontier: Vec<Vec<u8>> = Vec::new();
        for url in &frontier {
            if visited.len() >= 500 {
                break;
            }
            if visited.contains(url) || fetcher.budget_exceeded() {
                continue;
            }
            visited.insert(url.clone());
            let band_res =
                entity_from_identifier(fetcher, "band", &String::from_utf8_lossy(url), opts)?;
            if !is_true(&band_res, "ok") {
                continue;
            }
            let mut node = JsonNode::object(vec![
                ("url", JsonNode::string(url)),
                ("entity", field(&band_res, "entity")?),
            ]);
            if sections.contains(b"albums") && max_depth > depth {
                let disc = discography_json(
                    fetcher, url, b"all", b"", b"", b"", dry_run, refresh, no_cache,
                )?;
                if is_true(&disc, "ok") {
                    node.set(b"discography", disc);
                }
            }
            depth_output.push(node);
            if depth + 1 < max_depth && sections.contains(b"similar") {
                let sim =
                    band_section_json(fetcher, b"similar", url, b"", dry_run, refresh, no_cache)?;
                if is_true(&sim, "ok")
                    && let Some(rows) = sim.get("rows").and_then(JsonNode::as_array)
                {
                    for row in rows {
                        if let Some(candidate) = row.get("url").and_then(JsonNode::as_str)
                            && !candidate.is_empty()
                            && !visited.contains(candidate)
                            && !next_frontier.iter().any(|seen| seen == candidate)
                        {
                            next_frontier.push(candidate.to_vec());
                        }
                    }
                }
            }
        }
        frontier = next_frontier;
        depth += 1;
    }
    if !depth_output.is_empty() {
        output.set(b"depth_expansion", JsonNode::array(depth_output));
        output.set(b"depth_reached", JsonNode::int(depth));
    }
    Ok(())
}

#[cfg(test)]
#[path = "collect_entity_tests.rs"]
mod tests;
