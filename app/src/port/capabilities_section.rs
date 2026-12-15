//! Band sections (`reviews`, `similar`, `links`) and
//! `genreBrowseJson`: the three band DataTables endpoints, the review wrapper
//! that hides a second endpoint, and the genre search paging.

use super::capabilities_rows::{embedded_endpoint, normalized_rows, remote_json_error};
use super::fetch::Fetcher;
use super::json_parse::parse_json;
use super::label_section::{
    identifier_entity, normalized_links, remote_json_rows, response_envelope,
};
use super::node::JsonNode;
use super::normalize::to_lower_ascii_bytes;
use super::search::{anchor_text, cell_text, cell_url, encode_url, entity_id, is_true};

const SITE: &[u8] = b"https://www.metal-archives.com";

/// The XHR endpoint for one band section, or `None` for an unknown section.
fn band_section_prefix(section: &[u8]) -> Option<&'static [u8]> {
    match section {
        b"reviews" => Some(b"/band/ajax-reviews/id/"),
        b"similar" | b"similar-artists" => Some(b"/band/ajax-recommendations/id/"),
        b"links" | b"related-links" => Some(b"/link/ajax-list/type/band/id/"),
        _ => None,
    }
}

/// `bandSectionJson`: reviews, similar artists or related links for one band.
pub fn band_section_json(
    fetcher: &mut Fetcher,
    section: &[u8],
    identifier: &[u8],
    album_evidence: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    let resolved = identifier_entity(
        fetcher,
        b"band",
        identifier,
        b"",
        album_evidence,
        b"",
        b"",
        dry_run,
        refresh,
        no_cache,
    )?;
    if !is_true(&resolved, "ok") {
        return Ok(resolved);
    }
    let band = resolved.get("entity").cloned().unwrap_or(JsonNode::Null);
    let band_id = match band.get("id").and_then(JsonNode::as_str) {
        Some(id) if !id.is_empty() => id.to_vec(),
        _ => {
            return Ok(JsonNode::object(vec![
                ("ok", JsonNode::boolean(false)),
                ("operation", JsonNode::string(section)),
                ("error", JsonNode::string("missing_band_id")),
                ("error_kind", JsonNode::string("resolution")),
                ("retryable", JsonNode::boolean(false)),
            ]));
        }
    };
    let normalized = to_lower_ascii_bytes(section);
    let Some(prefix) = band_section_prefix(&normalized) else {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string(section)),
            ("error", JsonNode::string("unsupported_band_section")),
            ("error_kind", JsonNode::string("input")),
            ("retryable", JsonNode::boolean(false)),
        ]));
    };
    let mut endpoint = SITE.to_vec();
    endpoint.extend_from_slice(prefix);
    endpoint.extend_from_slice(&band_id);
    let response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
    if !response.error.is_empty() || response.skipped {
        return Ok(response_envelope(&response, section));
    }
    let mut data_response = response.clone();
    let mut data_endpoint = endpoint.clone();
    if normalized == b"reviews" {
        // The reviews endpoint answers with a wrapper page that points at the
        // real per-band review list.
        let embedded = embedded_endpoint(&response.body, b"review/ajax-list-band/");
        if !embedded.is_empty() {
            data_endpoint = embedded;
            data_response = fetcher.fetch_url(&data_endpoint, dry_run, refresh, no_cache);
            if !data_response.error.is_empty() || data_response.skipped {
                return Ok(response_envelope(&data_response, section));
            }
            let upstream = remote_json_error(&data_response.body);
            if !upstream.is_empty() {
                return Ok(JsonNode::object(vec![
                    ("ok", JsonNode::boolean(false)),
                    ("operation", JsonNode::string(section)),
                    ("band", band),
                    ("url", JsonNode::string(&data_endpoint)),
                    ("status", JsonNode::int(data_response.status)),
                    ("cache_hit", JsonNode::boolean(data_response.cache_hit)),
                    ("error", JsonNode::string(&upstream)),
                    ("error_kind", JsonNode::string("upstream")),
                    ("retryable", JsonNode::boolean(false)),
                ]));
            }
        }
    }
    let json_rows = remote_json_rows(&data_response.body, &data_endpoint);
    let has_rows = json_rows
        .as_array()
        .map(|rows| !rows.is_empty())
        .unwrap_or(false);
    let rows = if has_rows {
        json_rows
    } else {
        normalized_rows(&data_response.body, &data_endpoint)
    };
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string(section)),
        ("band", band),
        ("url", JsonNode::string(&data_endpoint)),
        (
            "wrapper_url",
            JsonNode::string(if data_endpoint == endpoint {
                b"".as_slice()
            } else {
                endpoint.as_slice()
            }),
        ),
        (
            "cache_hit",
            JsonNode::boolean(response.cache_hit && data_response.cache_hit),
        ),
        ("rows", rows),
        (
            "links",
            normalized_links(&data_response.body, &data_endpoint),
        ),
    ]))
}

/// `genreBrowseJson`: `ajax-band-search?field=genre` rows for one genre.
pub fn genre_browse_json(
    fetcher: &mut Fetcher,
    genre: &[u8],
    page: i64,
    limit: i64,
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    if genre.is_empty() {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string("genre_browse")),
            ("error", JsonNode::string("missing_genre")),
            ("error_kind", JsonNode::string("input")),
            ("retryable", JsonNode::boolean(false)),
        ]));
    }
    let endpoint = genre_browse_endpoint(genre, page, limit);
    let response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
    if !response.error.is_empty() || response.skipped {
        return Ok(response_envelope(&response, b"genre_browse"));
    }
    let payload = match parse_json(&response.body) {
        Ok(payload) => payload,
        Err(message) => {
            return Ok(genre_parse_error(genre, &endpoint, &response, &message));
        }
    };
    let total = payload
        .get("iTotalRecords")
        .and_then(JsonNode::as_int)
        .unwrap_or(0);
    // `payload["aaData"]` raises `KeyError`, which turns it into
    // this parse envelope. A non-object payload trips an assertion
    // instead.
    let Some(raw_rows) = payload.get("aaData").and_then(JsonNode::as_array) else {
        return Ok(genre_parse_error(
            genre,
            &endpoint,
            &response,
            "key not found: aaData",
        ));
    };
    let mut rows: Vec<JsonNode> = Vec::new();
    for raw_row in raw_rows {
        let Some(cells) = raw_row.as_array() else {
            continue;
        };
        if cells.len() < 3 {
            continue;
        }
        let url = cell_url(&cells[0]);
        rows.push(JsonNode::object(vec![
            ("band", JsonNode::string(cell_text(&cells[0]))),
            ("primary_name", JsonNode::string(anchor_text(&cells[0]))),
            ("genre", JsonNode::string(cell_text(&cells[1]))),
            ("country", JsonNode::string(cell_text(&cells[2]))),
            ("url", JsonNode::string(&url)),
            ("id", JsonNode::string(entity_id(&url))),
            ("raw_row", JsonNode::array(cells.clone())),
        ]));
    }
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("genre_browse")),
        ("genre", JsonNode::string(genre)),
        ("url", JsonNode::string(&endpoint)),
        ("cache_hit", JsonNode::boolean(response.cache_hit)),
        (
            "pagination",
            JsonNode::object(vec![
                ("offset", JsonNode::int(page * limit)),
                ("limit", JsonNode::int(limit)),
                ("page", JsonNode::int(page + 1)),
                ("total", JsonNode::int(total)),
            ]),
        ),
        ("rows", JsonNode::array(rows)),
    ]))
}

/// `"…/search/ajax-band-search/?field=genre" & …`.
pub fn genre_browse_endpoint(genre: &[u8], page: i64, limit: i64) -> Vec<u8> {
    let mut endpoint =
        b"https://www.metal-archives.com/search/ajax-band-search/?field=genre".to_vec();
    endpoint.extend_from_slice(b"&query=");
    endpoint.extend_from_slice(&encode_url(genre));
    endpoint.extend_from_slice(
        format!(
            "&sEcho=1&iDisplayStart={}&iDisplayLength={limit}",
            page * limit
        )
        .as_bytes(),
    );
    endpoint
}

fn genre_parse_error(
    genre: &[u8],
    endpoint: &[u8],
    response: &super::fetch::FetchResult,
    message: &str,
) -> JsonNode {
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(false)),
        ("operation", JsonNode::string("genre_browse")),
        ("genre", JsonNode::string(genre)),
        ("url", JsonNode::string(endpoint)),
        ("status", JsonNode::int(response.status)),
        ("error", JsonNode::string(message)),
        ("error_kind", JsonNode::string("parse")),
        ("retryable", JsonNode::boolean(false)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::search_test_support::{fixture_fetcher, keys};

    #[test]
    fn the_genre_endpoint_pages_with_the_offset() {
        assert_eq!(
            genre_browse_endpoint(b"thrash", 0, 200),
            b"https://www.metal-archives.com/search/ajax-band-search/?field=genre&query=thrash&sEcho=1&iDisplayStart=0&iDisplayLength=200"
        );
        assert_eq!(
            genre_browse_endpoint(b"death metal", 2, 50),
            b"https://www.metal-archives.com/search/ajax-band-search/?field=genre&query=death+metal&sEcho=1&iDisplayStart=100&iDisplayLength=50"
        );
        assert_eq!(
            genre_browse_endpoint(b"V%C3%B6", 0, 5),
            b"https://www.metal-archives.com/search/ajax-band-search/?field=genre&query=V%25C3%25B6&sEcho=1&iDisplayStart=0&iDisplayLength=5"
        );
    }

    #[test]
    fn an_empty_genre_is_an_input_error() {
        let mut fetcher = fixture_fetcher(&[]);
        let value =
            genre_browse_json(&mut fetcher, b"", 0, 200, false, false, false).expect("envelope");
        assert_eq!(
            value.get("error").and_then(JsonNode::as_str),
            Some(b"missing_genre".as_slice())
        );
    }

    #[test]
    fn rows_are_built_from_three_cell_arrays() {
        let body = b"{\"iTotalRecords\":2,\"aaData\":[\
[\"<a href=\\\"https://www.metal-archives.com/bands/X/12\\\">X</a>\",\"Thrash Metal\",\"United States\"],\
[\"short\",\"Thrash Metal\"]]}";
        let mut fetcher = fixture_fetcher(&[(
            b"https://www.metal-archives.com/search/ajax-band-search/?field=genre&query=thrash&sEcho=1&iDisplayStart=0&iDisplayLength=200",
            body,
        )]);
        let value = genre_browse_json(&mut fetcher, b"thrash", 0, 200, false, false, false)
            .expect("envelope");
        assert_eq!(
            keys(&value),
            [
                "ok",
                "operation",
                "genre",
                "url",
                "cache_hit",
                "pagination",
                "rows"
            ]
        );
        let rows = value
            .get("rows")
            .and_then(JsonNode::as_array)
            .expect("rows");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(
            row.get("band").and_then(JsonNode::as_str),
            Some(b"X".as_slice())
        );
        assert_eq!(
            row.get("url").and_then(JsonNode::as_str),
            Some(b"https://www.metal-archives.com/bands/X/12".as_slice())
        );
        assert_eq!(
            row.get("id").and_then(JsonNode::as_str),
            Some(b"12".as_slice())
        );
        assert_eq!(
            row.get("genre").and_then(JsonNode::as_str),
            Some(b"Thrash Metal".as_slice())
        );
        let pagination = value.get("pagination").expect("pagination");
        assert_eq!(pagination.get("total").and_then(JsonNode::as_int), Some(2));
        assert_eq!(pagination.get("page").and_then(JsonNode::as_int), Some(1));
        assert_eq!(pagination.get("offset").and_then(JsonNode::as_int), Some(0));
    }

    #[test]
    fn a_body_without_aadata_is_a_parse_error() {
        let mut fetcher = fixture_fetcher(&[(
            b"https://www.metal-archives.com/search/ajax-band-search/?field=genre&query=x&sEcho=1&iDisplayStart=0&iDisplayLength=200",
            b"{\"iTotalRecords\":0}",
        )]);
        let value =
            genre_browse_json(&mut fetcher, b"x", 0, 200, false, false, false).expect("envelope");
        assert_eq!(
            value.get("error").and_then(JsonNode::as_str),
            Some(b"key not found: aaData".as_slice())
        );
        assert_eq!(
            value.get("error_kind").and_then(JsonNode::as_str),
            Some(b"parse".as_slice())
        );
    }

    #[test]
    fn an_unknown_band_section_is_an_input_error() {
        let mut fetcher = fixture_fetcher(&[]);
        let value = band_section_json(
            &mut fetcher,
            b"gigs",
            b"https://www.metal-archives.com/bands/X/1",
            b"",
            false,
            false,
            false,
        )
        .expect("envelope");
        assert_eq!(
            value.get("error").and_then(JsonNode::as_str),
            Some(b"unsupported_band_section".as_slice())
        );
        assert_eq!(
            value.get("operation").and_then(JsonNode::as_str),
            Some(b"gigs".as_slice())
        );
    }

    #[test]
    fn the_section_endpoints_follow_the_table() {
        assert_eq!(
            band_section_prefix(b"reviews"),
            Some(b"/band/ajax-reviews/id/".as_slice())
        );
        assert_eq!(
            band_section_prefix(b"similar"),
            Some(b"/band/ajax-recommendations/id/".as_slice())
        );
        assert_eq!(
            band_section_prefix(b"similar-artists"),
            Some(b"/band/ajax-recommendations/id/".as_slice())
        );
        assert_eq!(
            band_section_prefix(b"links"),
            Some(b"/link/ajax-list/type/band/id/".as_slice())
        );
        assert_eq!(
            band_section_prefix(b"related-links"),
            Some(b"/link/ajax-list/type/band/id/".as_slice())
        );
        assert_eq!(band_section_prefix(b"Similar"), None);
    }
}
