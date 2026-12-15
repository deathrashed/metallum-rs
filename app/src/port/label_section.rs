//! The capability helpers `entity_service` needs: the response
//! envelope, `identifierEntity`, `remoteJsonRows`, `normalizedLinks` and
//! `labelSectionJson` (the dynamically-loaded label roster/release tables that
//! `label NAME` merges into the entity).

use super::dom::{attr_or_empty, node_text_opt, parse_document, query_all, query_one};
use super::fetch::{FetchResult, Fetcher};
use super::json::compact;
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::normalize::{canonicalize_url, to_lower_ascii_bytes};
use super::search::{entity_id, is_true};
use super::search_resolve::resolve_json;

const SITE: &[u8] = b"https://www.metal-archives.com";

/// `responseEnvelope`.
pub fn response_envelope(response: &FetchResult, operation: &[u8]) -> JsonNode {
    let ok =
        response.error.is_empty() && !response.skipped && (200..300).contains(&response.status);
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(ok)),
        ("operation", JsonNode::string(operation)),
        ("url", JsonNode::string(&response.url)),
        ("effective_url", JsonNode::string(&response.effective_url)),
        ("status", JsonNode::int(response.status)),
        ("content_type", JsonNode::string(&response.content_type)),
        ("cache_hit", JsonNode::boolean(response.cache_hit)),
        ("skipped", JsonNode::boolean(response.skipped)),
        ("skip_reason", JsonNode::string(&response.skip_reason)),
        ("error", JsonNode::string(&response.error)),
        ("error_kind", JsonNode::string(&response.error_kind)),
        ("retryable", JsonNode::boolean(response.retryable)),
    ])
}

/// `identifierEntity`: a URL resolves to its canonical form and id, anything
/// else goes through `resolveJson`.
#[expect(
    clippy::too_many_arguments,
    reason = "identifierEntity takes the full set of command options"
)]
pub fn identifier_entity(
    fetcher: &mut Fetcher,
    kind: &[u8],
    identifier: &[u8],
    artist: &[u8],
    album: &[u8],
    country: &[u8],
    genre: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    if identifier.starts_with(b"http://") || identifier.starts_with(b"https://") {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(true)),
            ("operation", JsonNode::string("resolve")),
            ("kind", JsonNode::string(kind)),
            (
                "entity",
                JsonNode::object(vec![
                    ("url", JsonNode::string(canonicalize_url(identifier, b""))),
                    ("id", JsonNode::string(entity_id(identifier))),
                ]),
            ),
        ]));
    }
    resolve_json(
        fetcher, kind, identifier, artist, album, country, genre, dry_run, refresh, no_cache,
    )
}

/// `$cell`: the raw string when it is a JSON string, the compact text otherwise.
fn cell_value(cell: &JsonNode) -> Vec<u8> {
    match cell.as_str() {
        Some(text) => text.to_vec(),
        None => compact(cell),
    }
}

/// `remoteJsonRows`: DataTables `aaData` rows flattened into cells, links and
/// a space-joined raw text. A body that is not that shape yields no rows.
pub fn remote_json_rows(body: &[u8], source_url: &[u8]) -> JsonNode {
    let mut result = Vec::new();
    let Ok(payload) = parse_json(body) else {
        return JsonNode::array(result);
    };
    let Some(rows) = payload.get("aaData").and_then(JsonNode::as_array) else {
        return JsonNode::array(result);
    };
    for raw_row in rows {
        let Some(raw_cells) = raw_row.as_array() else {
            continue;
        };
        let mut cells: Vec<JsonNode> = Vec::new();
        let mut links: Vec<JsonNode> = Vec::new();
        let mut raw_text: Vec<u8> = Vec::new();
        for cell in raw_cells {
            let value = cell_value(cell);
            let mut document = b"<body>".to_vec();
            document.extend_from_slice(&value);
            document.extend_from_slice(b"</body>");
            let root = parse_document(&document);
            let text = node_text_opt(query_one(&root, b"body"));
            cells.push(JsonNode::string(&text));
            if !raw_text.is_empty() {
                raw_text.push(b' ');
            }
            raw_text.extend_from_slice(&text);
            for anchor in query_all(&root, b"a[href]") {
                let raw_url = attr_or_empty(Some(anchor), b"href");
                links.push(JsonNode::object(vec![
                    ("text", JsonNode::string(node_text_opt(Some(anchor)))),
                    ("raw_url", JsonNode::string(&raw_url)),
                    (
                        "url",
                        JsonNode::string(canonicalize_url(&raw_url, source_url)),
                    ),
                ]));
            }
        }
        result.push(JsonNode::object(vec![
            ("cells", JsonNode::array(cells)),
            ("headers", JsonNode::array(Vec::new())),
            ("links", JsonNode::array(links)),
            ("raw_text", JsonNode::string(&raw_text)),
        ]));
    }
    JsonNode::array(result)
}

/// `normalizedLinks`: every anchor on the page, canonicalized.
pub fn normalized_links(html: &[u8], source_url: &[u8]) -> JsonNode {
    let document = parse_document(html);
    let mut result = Vec::new();
    for anchor in query_all(&document, b"a[href]") {
        let raw = attr_or_empty(Some(anchor), b"href");
        let url = canonicalize_url(&raw, source_url);
        if !url.is_empty() {
            result.push(JsonNode::object(vec![
                ("text", JsonNode::string(node_text_opt(Some(anchor)))),
                ("raw_url", JsonNode::string(&raw)),
                ("url", JsonNode::string(&url)),
            ]));
        }
    }
    JsonNode::array(result)
}

/// The XHR endpoint for one label section, or the unsupported-section guard.
fn label_section_endpoint(section: &[u8], id: &[u8]) -> Option<Vec<u8>> {
    let normalized = to_lower_ascii_bytes(section);
    let prefix: &[u8] = match normalized.as_slice() {
        b"bands" | b"roster" | b"current-roster" | b"current_roster" => b"/label/ajax-bands/id/",
        b"past" | b"past-roster" | b"past_roster" => b"/label/ajax-bands-past/nbrPerPage/200/id/",
        b"releases" | b"albums" => b"/label/ajax-albums/nbrPerPage/200/id/",
        _ => return None,
    };
    let mut endpoint = SITE.to_vec();
    endpoint.extend_from_slice(prefix);
    endpoint.extend_from_slice(id);
    Some(endpoint)
}

/// `labelSectionJson`: fetch a label's dynamically-loaded table.
pub fn label_section_json(
    fetcher: &mut Fetcher,
    section: &[u8],
    identifier: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    let resolved = identifier_entity(
        fetcher, b"label", identifier, b"", b"", b"", b"", dry_run, refresh, no_cache,
    )?;
    if !is_true(&resolved, "ok") {
        return Ok(resolved);
    }
    let mut operation = b"label_".to_vec();
    operation.extend_from_slice(section);
    let label = resolved.get("entity").cloned().unwrap_or(JsonNode::Null);
    let id = match label.get("id").and_then(JsonNode::as_str) {
        Some(id) if !id.is_empty() => id.to_vec(),
        _ => {
            return Ok(JsonNode::object(vec![
                ("ok", JsonNode::boolean(false)),
                ("operation", JsonNode::string(&operation)),
                ("error", JsonNode::string("missing_label_id")),
                ("error_kind", JsonNode::string("resolution")),
                ("retryable", JsonNode::boolean(false)),
            ]));
        }
    };
    let Some(endpoint) = label_section_endpoint(section, &id) else {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string(&operation)),
            ("error", JsonNode::string("unsupported_label_section")),
            ("error_kind", JsonNode::string("input")),
            ("retryable", JsonNode::boolean(false)),
        ]));
    };
    let response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
    if !response.error.is_empty() || response.skipped {
        return Ok(response_envelope(&response, &operation));
    }
    let json_rows = remote_json_rows(&response.body, &endpoint);
    let total = match parse_json(&response.body) {
        Ok(payload) => match payload.get("iTotalRecords").and_then(JsonNode::as_int) {
            Some(value) => value,
            None => row_count(&json_rows),
        },
        Err(_) => row_count(&json_rows),
    };
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string(&operation)),
        ("label", label),
        ("url", JsonNode::string(&endpoint)),
        ("cache_hit", JsonNode::boolean(response.cache_hit)),
        ("total", JsonNode::int(total)),
        ("rows", json_rows),
        ("links", normalized_links(&response.body, &endpoint)),
    ]))
}

fn row_count(rows: &JsonNode) -> i64 {
    rows.as_array().map(|items| items.len() as i64).unwrap_or(0)
}

#[cfg(test)]
#[path = "label_section_tests.rs"]
mod tests;
