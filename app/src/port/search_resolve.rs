//! `resolveJson`: score every search
//! candidate and accept one only when the evidence is unambiguous.

use std::collections::HashSet;

use super::fetch::Fetcher;
use super::node::JsonNode;
use super::normalize::to_lower_ascii_bytes;
use super::search::{get_str, has_key, match_key, node_len};
use super::search_result::search_json;

/// Substring search on byte strings.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// `scoreCandidate`: the name first, then the disambiguation evidence.
fn score_candidate(
    item: &JsonNode,
    kind: &[u8],
    query: &[u8],
    artist: &[u8],
    country: &[u8],
    genre: &[u8],
    album_artist_urls: &HashSet<Vec<u8>>,
) -> i64 {
    let mut score: i64 = 0;
    if matches!(kind, b"band" | b"artist" | b"label" | b"member" | b"person") {
        let candidate_name = if has_key(item, "primary_name") {
            get_str(item.get("primary_name"))
        } else {
            get_str(item.get("name"))
        };
        let wanted = match_key(query);
        let candidate = match_key(candidate_name);
        if candidate == wanted {
            score += 100;
        } else if !wanted.is_empty()
            && (contains(&candidate, &wanted) || contains(&wanted, &candidate))
        {
            score += 30;
        }
        if !country.is_empty()
            && has_key(item, "country")
            && match_key(get_str(item.get("country"))) == match_key(country)
        {
            score += 30;
        }
        if !genre.is_empty() && has_key(item, "genre") {
            let candidate_genre = match_key(get_str(item.get("genre")));
            let wanted_genre = match_key(genre);
            if candidate_genre == wanted_genre {
                score += 20;
            } else if contains(&candidate_genre, &wanted_genre)
                || contains(&wanted_genre, &candidate_genre)
            {
                score += 10;
            }
        }
        // Members often match several bands; the real name is the tie-breaker.
        if kind == b"member" && !query.is_empty() && has_key(item, "bands") {
            let wanted = match_key(query);
            let real_name = if has_key(item, "real_name") {
                match_key(get_str(item.get("real_name")))
            } else {
                Vec::new()
            };
            if real_name == wanted {
                score += 40;
            }
        }
        if has_key(item, "url") && album_artist_urls.contains(get_str(item.get("url"))) {
            score += 120;
        }
    } else {
        let wanted_album = match_key(query);
        let candidate_album = if has_key(item, "album") {
            match_key(get_str(item.get("album")))
        } else {
            Vec::new()
        };
        if candidate_album == wanted_album {
            score += 100;
        } else if !wanted_album.is_empty()
            && (contains(&candidate_album, &wanted_album)
                || contains(&wanted_album, &candidate_album))
        {
            score += 30;
        }
        if !artist.is_empty() && has_key(item, "artist") {
            let wanted_artist = match_key(artist);
            let candidate_artist = match_key(get_str(item.get("artist")));
            if candidate_artist == wanted_artist {
                score += 100;
            } else if contains(&candidate_artist, &wanted_artist)
                || contains(&wanted_artist, &candidate_artist)
            {
                score += 25;
            }
        }
    }
    score
}

/// `resolveJson`: search, score every candidate, and accept one only when it
/// is the only result or leads by a clear margin.
#[expect(
    clippy::too_many_arguments,
    reason = "resolveJson takes the full set of command options"
)]
pub fn resolve_json(
    fetcher: &mut Fetcher,
    kind: &[u8],
    query: &[u8],
    artist: &[u8],
    album: &[u8],
    country: &[u8],
    genre: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    let normalized_kind = to_lower_ascii_bytes(kind);
    let searched = search_json(fetcher, &normalized_kind, query, dry_run, refresh, no_cache)?;
    if !super::search::is_true(&searched, "ok") {
        return Ok(searched);
    }
    if node_len(searched.get("results")) == 0 {
        return Ok(not_found(&normalized_kind, query));
    }
    let results = searched
        .get("results")
        .and_then(JsonNode::as_array)
        .cloned()
        .unwrap_or_default();

    // Band/artist resolution uses an album search as extra evidence: the
    // artist links an exact album title, so their pages outrank everything
    // else in the band search.
    let mut album_artist_urls: HashSet<Vec<u8>> = HashSet::new();
    let mut album_evidence = JsonNode::Null;
    if (normalized_kind == b"band" || normalized_kind == b"artist") && !album.is_empty() {
        album_evidence = search_json(fetcher, b"album", album, dry_run, refresh, no_cache)?;
        if super::search::is_true(&album_evidence, "ok") {
            let items: &[JsonNode] = match album_evidence.get("results") {
                Some(JsonNode::Array(items)) => items.as_slice(),
                _ => &[],
            };
            for item in items {
                if has_key(item, "album")
                    && match_key(get_str(item.get("album"))) == match_key(album)
                    && has_key(item, "artist_url")
                {
                    album_artist_urls.insert(get_str(item.get("artist_url")).to_vec());
                }
            }
        }
    }

    let mut best_index: Option<usize> = None;
    let mut best_score: i64 = -1;
    let mut tied: i64 = 0;
    let mut scored: Vec<JsonNode> = Vec::new();
    for (index, item) in results.iter().enumerate() {
        let score = score_candidate(
            item,
            &normalized_kind,
            query,
            artist,
            country,
            genre,
            &album_artist_urls,
        );
        scored.push(JsonNode::object(vec![
            ("score", JsonNode::int(score)),
            ("candidate", item.clone()),
        ]));
        if score > best_score {
            best_score = score;
            best_index = Some(index);
            tied = 1;
        } else if score == best_score {
            tied += 1;
        }
    }

    let unique_only = results.len() == 1;
    let enough_evidence = best_score >= 100;
    if let Some(index) = best_index
        && (unique_only || (enough_evidence && tied == 1))
    {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(true)),
            ("operation", JsonNode::string("resolve")),
            ("kind", JsonNode::string(&normalized_kind)),
            ("query", JsonNode::string(query)),
            ("entity", results[index].clone()),
            (
                "resolution",
                JsonNode::object(vec![
                    ("score", JsonNode::int(best_score)),
                    ("candidate_count", JsonNode::int(results.len() as i64)),
                    ("used_artist", JsonNode::string(artist)),
                    ("used_album", JsonNode::string(album)),
                    ("used_country", JsonNode::string(country)),
                    ("used_genre", JsonNode::string(genre)),
                ]),
            ),
        ]));
    }

    let mut result = JsonNode::object(vec![
        ("ok", JsonNode::boolean(false)),
        ("operation", JsonNode::string("resolve")),
        ("kind", JsonNode::string(&normalized_kind)),
        ("query", JsonNode::string(query)),
        ("error", JsonNode::string("ambiguous")),
        ("error_kind", JsonNode::string("resolution")),
        ("retryable", JsonNode::boolean(false)),
        ("best_score", JsonNode::int(best_score)),
        ("candidates", JsonNode::array(scored)),
    ]);
    if !album.is_empty() {
        result.set(b"album_evidence", album_evidence);
    }
    Ok(result)
}

/// The `not_found` envelope `resolveJson` returns for an empty search.
fn not_found(kind: &[u8], query: &[u8]) -> JsonNode {
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(false)),
        ("operation", JsonNode::string("resolve")),
        ("kind", JsonNode::string(kind)),
        ("query", JsonNode::string(query)),
        ("error", JsonNode::string("not_found")),
        ("error_kind", JsonNode::string("resolution")),
        ("retryable", JsonNode::boolean(false)),
        ("candidates", JsonNode::array(Vec::new())),
    ])
}

#[cfg(test)]
#[path = "search_resolve_tests.rs"]
mod tests;
