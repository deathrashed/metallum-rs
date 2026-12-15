//! The row/table helpers: `normalizedRows`,
//! `releasesFromDiscography`, `embeddedEndpoint` and `remoteJsonError`.

use super::dom::{
    attr_or_empty, direct_rows, element_children, find, node_text, parse_document, query_all,
    query_one,
};
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::normalize::{canonicalize_url, explicit_year, to_lower_ascii_bytes};
use super::search::entity_id;

/// `normalizedRows`: every row of every table on the page, with each link's
/// canonical `url` added next to its `raw_url`.
pub fn normalized_rows(html: &[u8], source_url: &[u8]) -> JsonNode {
    let document = parse_document(html);
    let mut result: Vec<JsonNode> = Vec::new();
    for table in query_all(&document, b"table") {
        for row in direct_rows(table, source_url) {
            let mut row = row;
            if let Some(JsonNode::Array(links)) = row.get_mut(b"links") {
                for link in links.iter_mut() {
                    let raw = link
                        .get("raw_url")
                        .and_then(JsonNode::as_str)
                        .map(<[u8]>::to_vec);
                    let Some(raw) = raw else { continue };
                    let url = canonicalize_url(&raw, source_url);
                    link.set(b"url", JsonNode::string(&url));
                }
            }
            result.push(row);
        }
    }
    JsonNode::array(result)
}

/// `releasesFromDiscography`: one row per release anchor in any table body.
pub fn releases_from_discography(html: &[u8], source_url: &[u8]) -> JsonNode {
    let document = parse_document(html);
    let mut result: Vec<JsonNode> = Vec::new();
    for table in query_all(&document, b"table") {
        for row in query_all(table, b"tbody tr") {
            let Some(anchor) = query_one(row, b"a[href*='/albums/']") else {
                continue;
            };
            let cells = element_children(row);
            let release_url = canonicalize_url(&attr_or_empty(Some(anchor), b"href"), source_url);
            let mut release_type: Vec<u8> = Vec::new();
            let mut year: Vec<u8> = Vec::new();
            if cells.len() > 1 {
                release_type = node_text(cells[1]);
            }
            if cells.len() > 2 {
                year = explicit_year(&node_text(cells[2]));
            }
            if year.is_empty() {
                year = explicit_year(&node_text(row));
            }
            result.push(JsonNode::object(vec![
                ("id", JsonNode::string(entity_id(&release_url))),
                ("title", JsonNode::string(node_text(anchor))),
                ("url", JsonNode::string(&release_url)),
                ("type", JsonNode::string(&release_type)),
                ("year", JsonNode::string(&year)),
                ("raw_text", JsonNode::string(node_text(row))),
            ]));
        }
    }
    JsonNode::array(result)
}

/// The characters `embeddedEndpoint` stops at.
const ENDPOINT_STOP: [u8; 7] = *b"'\" \t\r\n)";

/// `embeddedEndpoint`: the site-absolute URL whose text starts at `marker`.
pub fn embedded_endpoint(html: &[u8], marker: &[u8]) -> Vec<u8> {
    let lowered = to_lower_ascii_bytes(html);
    let Some(start) = find(&lowered, &to_lower_ascii_bytes(marker)) else {
        return Vec::new();
    };
    let mut finish = start;
    while finish < html.len() && !ENDPOINT_STOP.contains(&html[finish]) {
        finish += 1;
    }
    let mut endpoint = b"https://www.metal-archives.com/".to_vec();
    endpoint.extend_from_slice(&html[start..finish]);
    endpoint
}

/// `remoteJsonError`: the `DataTables` upstream message, when it reports a
/// failure (`isSuccess: false`).
pub fn remote_json_error(body: &[u8]) -> Vec<u8> {
    let Ok(payload) = parse_json(body) else {
        return Vec::new();
    };
    if !payload.is_object() {
        return Vec::new();
    }
    let success = payload.get("isSuccess");
    if !matches!(success, Some(JsonNode::Bool(false))) {
        return Vec::new();
    }
    match payload.get("error").and_then(JsonNode::as_str) {
        Some(error) => error.to_vec(),
        None => b"remote_endpoint_failed".to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_come_from_album_anchors() {
        // `nodeText` concatenates without separators, so a year only survives
        // where a text node separates it (as the real cells do).
        let html = b"<table><tbody>\
<tr> <td>2005</td> <td>Full-length</td> <td> <a href=\"/albums/X/Ember/1\">Ember</a> </td> </tr>\
<tr> <td>no anchor</td> <td>Demo</td> <td>nothing</td> </tr>\
</tbody></table>";
        let releases = releases_from_discography(html, b"https://www.metal-archives.com/bands/X/2");
        let items = releases.as_array().expect("an array");
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].get("title").and_then(JsonNode::as_str),
            Some(b"Ember".as_slice())
        );
        assert_eq!(
            items[0].get("id").and_then(JsonNode::as_str),
            Some(b"1".as_slice())
        );
        assert_eq!(
            items[0].get("url").and_then(JsonNode::as_str),
            Some(b"https://www.metal-archives.com/albums/X/Ember/1".as_slice())
        );
        assert_eq!(
            items[0].get("type").and_then(JsonNode::as_str),
            Some(b"Full-length".as_slice())
        );
        assert_eq!(
            items[0].get("year").and_then(JsonNode::as_str),
            Some(b"2005".as_slice())
        );
    }

    #[test]
    fn the_third_cell_year_wins_over_the_row_year() {
        let html = b"<table><tbody>\
<tr> <td>2005</td> <td>Full-length</td> <td>1999</td> <td> <a href=\"/albums/X/Y/9\">Y</a> </td> </tr>\
</tbody></table>";
        let releases = releases_from_discography(html, b"https://www.metal-archives.com/");
        let items = releases.as_array().expect("an array");
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].get("year").and_then(JsonNode::as_str),
            Some(b"1999".as_slice())
        );
    }

    #[test]
    fn a_row_without_a_year_anywhere_reports_an_empty_year() {
        let html = b"<table><tbody>\
<tr><td><a href=\"/albums/X/Y/9\">Y</a></td><td>Single</td></tr>\
</tbody></table>";
        let releases = releases_from_discography(html, b"https://www.metal-archives.com/");
        let items = releases.as_array().expect("an array");
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].get("year").and_then(JsonNode::as_str),
            Some(b"".as_slice())
        );
    }

    #[test]
    fn normalized_rows_add_the_canonical_link_url() {
        let html = b"<table><tbody><tr><td><a href=\"/bands/X/1\">X</a></td><td>y</td></tr></tbody></table>";
        let rows = normalized_rows(html, b"https://www.metal-archives.com/");
        let items = rows.as_array().expect("an array");
        assert_eq!(items.len(), 1);
        let links = items[0]
            .get("links")
            .and_then(JsonNode::as_array)
            .expect("links");
        assert_eq!(links.len(), 1);
        assert_eq!(
            links[0].get("url").and_then(JsonNode::as_str),
            Some(b"https://www.metal-archives.com/bands/X/1".as_slice())
        );
        let keys: Vec<String> = links[0]
            .as_object()
            .expect("an object")
            .keys()
            .map(|key| String::from_utf8_lossy(key).into_owned())
            .collect();
        assert_eq!(keys, ["text", "raw_url", "url"]);
    }

    #[test]
    fn embedded_endpoints_stop_at_a_quote() {
        let html = b"<script>var url = \"review/ajax-list-band/id/123?x=1\";</script>";
        assert_eq!(
            embedded_endpoint(html, b"review/ajax-list-band/"),
            b"https://www.metal-archives.com/review/ajax-list-band/id/123?x=1"
        );
        assert_eq!(embedded_endpoint(html, b"missing/"), b"");
        let html = b"'review/ajax-list-band/id/9')";
        assert_eq!(
            embedded_endpoint(html, b"REVIEW/ajax-list-band/"),
            b"https://www.metal-archives.com/review/ajax-list-band/id/9"
        );
    }

    #[test]
    fn upstream_errors_are_reported() {
        assert_eq!(
            remote_json_error(b"{\"isSuccess\":false,\"error\":\"boom\"}"),
            b"boom"
        );
        assert_eq!(
            remote_json_error(b"{\"isSuccess\":false}"),
            b"remote_endpoint_failed"
        );
        assert_eq!(
            remote_json_error(b"{\"isSuccess\":false,\"error\":7}"),
            b"remote_endpoint_failed"
        );
        assert_eq!(remote_json_error(b"{\"isSuccess\":true}"), b"");
        assert_eq!(remote_json_error(b"[]"), b"");
        assert_eq!(remote_json_error(b"not json"), b"");
    }
}
