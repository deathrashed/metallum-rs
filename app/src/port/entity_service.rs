//! Resolve, fetch and parse one
//! entity by URL or searchable identifier, and the envelope the `band`,
//! `album`, `label` and `member` commands emit.

use std::collections::HashMap;

use super::args::get_opt;
use super::entity_types::entity_json;
use super::fetch::{Fetcher, fetch_result_json};
use super::label_section::label_section_json;
use super::node::JsonNode;
use super::normalize::to_lower_ascii_bytes;
use super::parsers::parse_page;
use super::search::is_true;
use super::search_resolve::resolve_json;

/// The `pageType` `entityFromIdentifier` picks for a command name.
pub fn page_type_for_kind(kind: &str) -> &'static str {
    match to_lower_ascii_bytes(kind.as_bytes()).as_slice() {
        b"band" | b"artist" => "artist",
        b"label" => "label",
        b"member" | b"person" => "member",
        _ => "album",
    }
}

/// `identifier.startsWith("http://") or identifier.startsWith("https://")`.
pub fn is_url(identifier: &str) -> bool {
    identifier.starts_with("http://") || identifier.starts_with("https://")
}

/// The `key not found: "<key>"` a missing `JsonNode` field raises.
fn missing_key(key: &str) -> String {
    format!("key not found: \"{key}\"")
}

/// `node[key]`: the value, or the `KeyError` raised for a missing key.
fn field(node: &JsonNode, key: &str) -> Result<JsonNode, String> {
    node.get(key).cloned().ok_or_else(|| missing_key(key))
}

/// `entityFromIdentifier`: all network access goes through the shared
/// `Fetcher`; resolution and fetch failures come back as envelopes, never as
/// errors. Only a missing field (which raises) becomes `Err`.
pub fn entity_from_identifier(
    fetcher: &mut Fetcher,
    kind: &str,
    identifier: &str,
    options: &HashMap<String, String>,
) -> Result<JsonNode, String> {
    let dry_run = options.contains_key("dry-run");
    let refresh = options.contains_key("refresh");
    let no_cache = options.contains_key("no-cache");
    let mut resolution = JsonNode::Null;
    let url: Vec<u8> = if is_url(identifier) {
        identifier.as_bytes().to_vec()
    } else {
        resolution = resolve_json(
            fetcher,
            kind.as_bytes(),
            identifier.as_bytes(),
            get_opt(options, "artist", "").as_bytes(),
            get_opt(options, "album", "").as_bytes(),
            get_opt(options, "country", "").as_bytes(),
            get_opt(options, "genre", "").as_bytes(),
            dry_run,
            refresh,
            no_cache,
        )?;
        if !is_true(&resolution, "ok") {
            return Ok(resolution);
        }
        match resolution
            .get("entity")
            .and_then(|entity| entity.get("url"))
            .and_then(JsonNode::as_str)
        {
            Some(url) => url.to_vec(),
            None => return Err(missing_key("url")),
        }
    };
    let response = fetcher.fetch_url(&url, dry_run, refresh, no_cache);
    if !response.error.is_empty() || response.skipped {
        let mut result = fetch_result_json(&response, false);
        result.set(b"operation", JsonNode::string(kind));
        return Ok(result);
    }
    let page_type = page_type_for_kind(kind);
    let entity = parse_page(
        &response.body,
        &response.effective_url,
        page_type.as_bytes(),
    )?;
    let mut result = JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string(kind)),
        ("fetch", fetch_result_json(&response, false)),
        ("entity", entity_json(&entity)),
    ]);
    if !resolution.is_null() {
        match resolution.get("resolution") {
            Some(used) => result.set(b"resolution", used.clone()),
            None => return Err(missing_key("resolution")),
        }
    }
    if to_lower_ascii_bytes(kind.as_bytes()) == b"label" && !dry_run {
        // The label page ships empty table shells; the roster and release lists
        // live in DataTables XHR endpoints keyed by label id.
        let past = label_section_json(fetcher, b"past", &url, dry_run, refresh, no_cache)?;
        let releases = label_section_json(fetcher, b"releases", &url, dry_run, refresh, no_cache)?;
        let mut entity = result.get("entity").cloned().unwrap_or(JsonNode::Null);
        if is_true(&past, "ok") && past.get("rows").is_some() {
            entity.set(b"past_roster_full", field(&past, "rows")?);
            entity.set(b"past_roster_total", field(&past, "total")?);
        }
        if is_true(&releases, "ok") && releases.get("rows").is_some() {
            entity.set(b"releases_full", field(&releases, "rows")?);
            entity.set(b"releases_total", field(&releases, "total")?);
        }
        result.set(b"entity", entity);
    }
    Ok(result)
}

#[cfg(test)]
#[path = "entity_service_tests.rs"]
mod tests;
