//! `searchJson`: fetch the AJAX endpoint and
//! shape one object per `aaData` row. Split out of `search.rs` to keep every
//! file under the 500-line limit.

use super::fetch::Fetcher;
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::normalize::{explicit_year, to_lower_ascii_bytes};
use super::search::{
    anchor_text, cell_text, cell_url, entity_id, get_str, has_key, match_key, search_endpoint,
};

/// The `parse` failure envelope both `searchJson` branches share.
fn parse_error(kind: &[u8], query: &[u8], endpoint: &[u8], status: i64, message: &str) -> JsonNode {
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(false)),
        ("operation", JsonNode::string("search")),
        ("kind", JsonNode::string(kind)),
        ("query", JsonNode::string(query)),
        ("url", JsonNode::string(endpoint)),
        ("status", JsonNode::int(status)),
        ("error", JsonNode::string(message)),
        ("error_kind", JsonNode::string("parse")),
        ("retryable", JsonNode::boolean(false)),
    ])
}

/// `searchJson`: the transport envelope when the fetch failed, then one row
/// object per `aaData` entry. `Err` is the `ValueError` from
/// `searchEndpoint`, raised before anything is fetched.
pub fn search_json(
    fetcher: &mut Fetcher,
    kind: &[u8],
    query: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    let endpoint = search_endpoint(kind, query)?;
    let response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
    if response.skipped || !response.error.is_empty() {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string("search")),
            ("kind", JsonNode::string(kind)),
            ("query", JsonNode::string(query)),
            ("url", JsonNode::string(&endpoint)),
            ("status", JsonNode::int(response.status)),
            ("skipped", JsonNode::boolean(response.skipped)),
            ("skip_reason", JsonNode::string(&response.skip_reason)),
            ("error", JsonNode::string(&response.error)),
            ("error_kind", JsonNode::string(&response.error_kind)),
            ("retryable", JsonNode::boolean(response.retryable)),
        ]));
    }
    let document = match parse_json(&response.body) {
        Ok(document) => document,
        Err(message) => {
            return Ok(parse_error(
                kind,
                query,
                &endpoint,
                response.status,
                &message,
            ));
        }
    };
    // `document.hasKey("aaData")` would assert on a non-object; this code
    // treats that as the missing-array branch.
    let Some(rows) = document.get("aaData").and_then(JsonNode::as_array) else {
        return Ok(parse_error(
            kind,
            query,
            &endpoint,
            response.status,
            "missing_aaData",
        ));
    };
    let lower = to_lower_ascii_bytes(kind);
    let mut results: Vec<JsonNode> = Vec::new();
    for row in rows {
        let JsonNode::Array(cells) = row else {
            continue;
        };
        let raw = JsonNode::array(cells.clone());
        if lower == b"band" || lower == b"artist" {
            if cells.len() < 3 {
                continue;
            }
            let url = cell_url(&cells[0]);
            results.push(JsonNode::object(vec![
                ("name", JsonNode::string(cell_text(&cells[0]))),
                ("primary_name", JsonNode::string(anchor_text(&cells[0]))),
                ("genre", JsonNode::string(cell_text(&cells[1]))),
                ("country", JsonNode::string(cell_text(&cells[2]))),
                ("url", JsonNode::string(&url)),
                ("id", JsonNode::string(entity_id(&url))),
                ("raw_row", raw),
            ]));
        } else if lower == b"label" {
            if cells.len() < 3 {
                continue;
            }
            let url = cell_url(&cells[0]);
            results.push(JsonNode::object(vec![
                ("name", JsonNode::string(cell_text(&cells[0]))),
                ("primary_name", JsonNode::string(anchor_text(&cells[0]))),
                ("country", JsonNode::string(cell_text(&cells[1]))),
                ("genre", JsonNode::string(cell_text(&cells[2]))),
                ("url", JsonNode::string(&url)),
                ("id", JsonNode::string(entity_id(&url))),
                ("raw_row", raw),
            ]));
        } else if lower == b"member" || lower == b"person" {
            if cells.len() < 4 {
                continue;
            }
            let url = cell_url(&cells[0]);
            results.push(JsonNode::object(vec![
                ("name", JsonNode::string(cell_text(&cells[0]))),
                ("primary_name", JsonNode::string(anchor_text(&cells[0]))),
                ("real_name", JsonNode::string(cell_text(&cells[1]))),
                ("country", JsonNode::string(cell_text(&cells[2]))),
                ("bands", JsonNode::string(cell_text(&cells[3]))),
                ("url", JsonNode::string(&url)),
                ("id", JsonNode::string(entity_id(&url))),
                ("raw_row", raw),
            ]));
        } else {
            if cells.len() < 4 {
                continue;
            }
            let artist_url = cell_url(&cells[0]);
            let album_url = cell_url(&cells[1]);
            let release_date = cell_text(&cells[3]);
            results.push(JsonNode::object(vec![
                ("artist", JsonNode::string(cell_text(&cells[0]))),
                ("artist_url", JsonNode::string(&artist_url)),
                ("artist_id", JsonNode::string(entity_id(&artist_url))),
                ("album", JsonNode::string(cell_text(&cells[1]))),
                ("url", JsonNode::string(&album_url)),
                ("id", JsonNode::string(entity_id(&album_url))),
                ("type", JsonNode::string(cell_text(&cells[2]))),
                ("release_date", JsonNode::string(&release_date)),
                ("year", JsonNode::string(explicit_year(&release_date))),
                ("raw_row", raw),
            ]));
        }
    }
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("search")),
        ("kind", JsonNode::string(kind)),
        ("query", JsonNode::string(query)),
        ("url", JsonNode::string(&endpoint)),
        ("status", JsonNode::int(response.status)),
        ("cache_hit", JsonNode::boolean(response.cache_hit)),
        ("results", JsonNode::array(results)),
    ]))
}

/// `exactSearchResult`: the one row whose name matches the query exactly.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "only entity_service calls this")
)]
pub fn exact_search_result(search_result: &JsonNode, query: &[u8]) -> JsonNode {
    if !has_key(search_result, "results") {
        return JsonNode::Null;
    }
    let normalized_query = match_key(query);
    let Some(items) = search_result.get("results").and_then(JsonNode::as_array) else {
        return JsonNode::Null;
    };
    let mut exact: Vec<JsonNode> = Vec::new();
    for item in items {
        let candidate = if has_key(item, "primary_name") {
            get_str(item.get("primary_name"))
        } else if has_key(item, "name") {
            get_str(item.get("name"))
        } else if has_key(item, "album") {
            get_str(item.get("album"))
        } else {
            b""
        };
        if match_key(candidate) == normalized_query {
            exact.push(item.clone());
        }
    }
    if exact.len() == 1 {
        exact.remove(0)
    } else {
        JsonNode::Null
    }
}

#[cfg(test)]
#[path = "search_result_tests.rs"]
mod tests;
