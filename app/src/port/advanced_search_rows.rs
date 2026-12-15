//! Row shaping and response parsing,
//! plus the three `advanced*SearchJson` drivers.

use super::advanced_search::{
    AdvancedAlbumQuery, AdvancedBandQuery, AdvancedRowContext, AdvancedSongQuery, advanced_columns,
};
use super::advanced_search_endpoint::{
    advanced_album_endpoint, advanced_band_endpoint, advanced_song_endpoint,
};
use super::dom::{attr_or_empty, strip};
use super::fetch::{FetchResult, Fetcher};
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::normalize::to_lower_ascii_bytes;
use super::search::{cell_text, cell_url, entity_id, get_str};

const LYRICS_LINK: &[u8] = b"lyricsLink_";

/// `strutils.split(value, sep, maxsplit = 1)`.
fn split_once(value: &[u8], separator: u8) -> Vec<&[u8]> {
    match value.iter().position(|&byte| byte == separator) {
        Some(index) => vec![&value[..index], &value[index + 1..]],
        None => vec![value],
    }
}

/// `albumColumnLayout`: which columns a row carries depends on the filters.
pub fn album_column_layout(ctx: &AdvancedRowContext) -> Vec<&'static str> {
    let mut result = vec!["band", "album"];
    if !ctx.has_type_filter {
        result.push("type");
    }
    if ctx.has_year_filter {
        result.push("year");
    }
    if ctx.has_format_filter {
        result.push("catalog");
    }
    if ctx.has_format_filter {
        result.push("format");
    }
    if ctx.has_genre_filter {
        result.push("genre");
    }
    result
}

/// `normalizeBandRow`.
fn normalize_band_row(row: &[JsonNode], raw_row: JsonNode) -> JsonNode {
    if row.len() < 4 {
        return JsonNode::Null;
    }
    let url = cell_url(&row[0]);
    let genre = cell_text(&row[1]);
    let location = cell_text(&row[2]);
    let year = cell_text(&row[3]);
    let mut result = JsonNode::object(vec![
        ("band", JsonNode::string(cell_text(&row[0]))),
        (
            "primary_name",
            JsonNode::string(super::search::anchor_text(&row[0])),
        ),
        ("genre", JsonNode::string(&genre)),
        ("location", JsonNode::string(&location)),
        ("year", JsonNode::string(&year)),
        ("url", JsonNode::string(&url)),
        ("id", JsonNode::string(entity_id(&url))),
        ("raw_row", raw_row),
    ]);
    if !location.is_empty() {
        let parts = split_once(&location, b',');
        if parts.len() == 2 {
            result.set(b"city", JsonNode::string(strip(parts[0])));
            result.set(b"country", JsonNode::string(strip(parts[1])));
        }
    }
    result
}

/// `normalizeAlbumRow`.
fn normalize_album_row(row: &[JsonNode], raw_row: JsonNode, ctx: &AdvancedRowContext) -> JsonNode {
    let layout = album_column_layout(ctx);
    if row.len() < layout.len() {
        return JsonNode::Null;
    }
    let band_url = cell_url(&row[0]);
    let album_url = cell_url(&row[1]);
    let mut entries: Vec<(&str, JsonNode)> = vec![
        ("band", JsonNode::string(cell_text(&row[0]))),
        ("band_url", JsonNode::string(&band_url)),
        ("band_id", JsonNode::string(entity_id(&band_url))),
        ("album", JsonNode::string(cell_text(&row[1]))),
        ("album_url", JsonNode::string(&album_url)),
        ("album_id", JsonNode::string(entity_id(&album_url))),
        ("raw_row", raw_row),
    ];
    for (offset, column) in (2..).zip(layout[2..].iter()) {
        entries.push((column, JsonNode::string(cell_text(&row[offset]))));
    }
    JsonNode::object(entries)
}

/// Where `find(re"lyricsLink_(\d+)")` matches.
fn lyrics_link_start(value: &[u8]) -> Option<usize> {
    for start in 0..value.len() {
        let tail = &value[start..];
        if tail.starts_with(LYRICS_LINK)
            && tail
                .get(LYRICS_LINK.len())
                .is_some_and(|byte| byte.is_ascii_digit())
        {
            return Some(start);
        }
    }
    None
}

/// `lyricsIdFromCell`: the numeric part of `id="lyricsLink_<id>"`.
fn lyrics_id_from_cell(cell: &JsonNode) -> Vec<u8> {
    let Some(text) = cell.as_str() else {
        return Vec::new();
    };
    let mut html = b"<html><body>".to_vec();
    html.extend_from_slice(text);
    html.extend_from_slice(b"</body></html>");
    let root = super::dom::parse_document(&html);
    let Some(anchor) = super::dom::query_one(&root, b"a[id^=lyricsLink]") else {
        return Vec::new();
    };
    let id_attr = attr_or_empty(Some(anchor), b"id");
    match lyrics_link_start(&id_attr) {
        Some(start) => id_attr[start + LYRICS_LINK.len()..].to_vec(),
        None => Vec::new(),
    }
}

/// `normalizeSongRow`.
fn normalize_song_row(row: &[JsonNode], raw_row: JsonNode, ctx: &AdvancedRowContext) -> JsonNode {
    let has_type = !ctx.has_type_filter;
    let required = if has_type { 5 } else { 4 };
    if row.len() < required {
        return JsonNode::Null;
    }
    let band_url = cell_url(&row[0]);
    let release_url = cell_url(&row[1]);
    let mut song_index = 2;
    let mut entries: Vec<(&str, JsonNode)> = vec![
        ("band", JsonNode::string(cell_text(&row[0]))),
        ("band_url", JsonNode::string(&band_url)),
        ("band_id", JsonNode::string(entity_id(&band_url))),
        ("release", JsonNode::string(cell_text(&row[1]))),
        ("release_url", JsonNode::string(&release_url)),
        ("release_id", JsonNode::string(entity_id(&release_url))),
    ];
    if has_type {
        entries.push(("type", JsonNode::string(cell_text(&row[2]))));
        song_index += 1;
    }
    entries.push(("song", JsonNode::string(cell_text(&row[song_index]))));
    entries.push((
        "lyrics_id",
        JsonNode::string(lyrics_id_from_cell(&row[song_index + 1])),
    ));
    entries.push(("raw_row", raw_row));
    JsonNode::object(entries)
}

fn advanced_error(kind: &[u8], response: &FetchResult, message: &[u8]) -> JsonNode {
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(false)),
        ("operation", JsonNode::string("advanced_search")),
        ("kind", JsonNode::string(kind)),
        ("url", JsonNode::string(&response.url)),
        ("status", JsonNode::int(response.status)),
        ("error", JsonNode::string(message)),
        ("error_kind", JsonNode::string("parse")),
        ("retryable", JsonNode::boolean(false)),
    ])
}

/// `parseAdvancedResponse`.
fn parse_advanced_response(
    kind: &[u8],
    query_summary: JsonNode,
    ctx: &AdvancedRowContext,
    response: &FetchResult,
    page: i64,
    limit: i64,
) -> JsonNode {
    if response.skipped || !response.error.is_empty() {
        return JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string("advanced_search")),
            ("kind", JsonNode::string(kind)),
            ("url", JsonNode::string(&response.url)),
            ("status", JsonNode::int(response.status)),
            ("skipped", JsonNode::boolean(response.skipped)),
            ("skip_reason", JsonNode::string(&response.skip_reason)),
            ("error", JsonNode::string(&response.error)),
            ("error_kind", JsonNode::string(&response.error_kind)),
            ("retryable", JsonNode::boolean(response.retryable)),
        ]);
    }
    let document = match parse_json(&response.body) {
        Ok(document) => document,
        Err(message) => return advanced_error(kind, response, message.as_bytes()),
    };
    // `document.hasKey("aaData")` would assert on a non-object; this code
    // treats that as the missing-array branch.
    let Some(rows) = document.get("aaData").and_then(JsonNode::as_array) else {
        return advanced_error(kind, response, b"missing_aaData");
    };
    let document_error = get_str(document.get("error"));
    if !document_error.is_empty() {
        return advanced_error(kind, response, document_error);
    }
    let total = document
        .get("iTotalRecords")
        .and_then(JsonNode::as_int)
        .unwrap_or(0);
    let normalized_kind = to_lower_ascii_bytes(kind);
    let mut results: Vec<JsonNode> = Vec::new();
    for row in rows {
        let JsonNode::Array(cells) = row else {
            continue;
        };
        let raw = JsonNode::array(cells.clone());
        let item = match normalized_kind.as_slice() {
            b"band" | b"artist" => normalize_band_row(cells, raw),
            b"album" => normalize_album_row(cells, raw, ctx),
            b"song" | b"member" | b"person" => normalize_song_row(cells, raw, ctx),
            _ => JsonNode::Null,
        };
        if item.is_object() {
            results.push(item);
        }
    }
    let mut columns = advanced_columns(&normalized_kind);
    if normalized_kind == b"album" {
        columns = album_column_layout(ctx);
    } else if matches!(normalized_kind.as_slice(), b"song" | b"member" | b"person")
        && ctx.has_type_filter
    {
        columns = vec!["band", "release", "song", "lyrics"];
    }
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("advanced_search")),
        ("kind", JsonNode::string(&normalized_kind)),
        ("url", JsonNode::string(&response.url)),
        ("status", JsonNode::int(response.status)),
        ("cache_hit", JsonNode::boolean(response.cache_hit)),
        ("query", query_summary),
        (
            "pagination",
            JsonNode::object(vec![
                ("offset", JsonNode::int(page * limit)),
                ("limit", JsonNode::int(limit)),
                ("page", JsonNode::int(page + 1)),
                ("total", JsonNode::int(total)),
            ]),
        ),
        (
            "columns",
            JsonNode::array(columns.iter().map(JsonNode::string).collect()),
        ),
        ("results", JsonNode::array(results)),
    ])
}

fn strings(values: &[Vec<u8>]) -> JsonNode {
    JsonNode::array(values.iter().map(JsonNode::string).collect())
}

/// `advancedBandSearchJson`.
pub fn advanced_band_search_json(
    fetcher: &mut Fetcher,
    query: &AdvancedBandQuery,
    page: i64,
    limit: i64,
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> JsonNode {
    let endpoint = advanced_band_endpoint(query, page, limit);
    let response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
    let summary = JsonNode::object(vec![
        ("band_name", JsonNode::string(&query.band_name)),
        ("genre", JsonNode::string(&query.genre)),
        ("country", strings(&query.countries)),
        (
            "status",
            JsonNode::array(
                query
                    .statuses
                    .iter()
                    .map(|status| JsonNode::string(status.name()))
                    .collect(),
            ),
        ),
    ]);
    let ctx = AdvancedRowContext {
        has_genre_filter: !query.genre.is_empty(),
        ..AdvancedRowContext::default()
    };
    parse_advanced_response(b"band", summary, &ctx, &response, page, limit)
}

/// `advancedAlbumSearchJson`.
pub fn advanced_album_search_json(
    fetcher: &mut Fetcher,
    query: &AdvancedAlbumQuery,
    page: i64,
    limit: i64,
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> JsonNode {
    let endpoint = advanced_album_endpoint(query, page, limit);
    let response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
    let summary = JsonNode::object(vec![
        ("band_name", JsonNode::string(&query.band_name)),
        ("release_title", JsonNode::string(&query.release_title)),
        ("genre", JsonNode::string(&query.genre)),
        ("year_from", JsonNode::string(&query.release_year_from)),
        ("year_to", JsonNode::string(&query.release_year_to)),
        ("country", strings(&query.countries)),
        (
            "type",
            JsonNode::array(
                query
                    .release_types
                    .iter()
                    .map(|value| JsonNode::string(value.name()))
                    .collect(),
            ),
        ),
        (
            "format",
            JsonNode::array(
                query
                    .release_formats
                    .iter()
                    .map(|value| JsonNode::string(value.wire()))
                    .collect(),
            ),
        ),
    ]);
    let ctx = AdvancedRowContext {
        has_type_filter: !query.release_types.is_empty(),
        has_format_filter: !query.release_formats.is_empty(),
        has_year_filter: !query.release_year_from.is_empty()
            || !query.release_year_to.is_empty()
            || !query.release_month_from.is_empty()
            || !query.release_month_to.is_empty(),
        has_genre_filter: !query.genre.is_empty(),
        ..AdvancedRowContext::default()
    };
    parse_advanced_response(b"album", summary, &ctx, &response, page, limit)
}

/// `advancedSongSearchJson`.
pub fn advanced_song_search_json(
    fetcher: &mut Fetcher,
    query: &AdvancedSongQuery,
    page: i64,
    limit: i64,
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> JsonNode {
    let endpoint = advanced_song_endpoint(query, page, limit);
    let response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
    let summary = JsonNode::object(vec![
        ("song_title", JsonNode::string(&query.song_title)),
        ("band_name", JsonNode::string(&query.band_name)),
        ("release_title", JsonNode::string(&query.release_title)),
        ("lyrics", JsonNode::string(&query.lyrics)),
        ("genre", JsonNode::string(&query.genre)),
        (
            "type",
            JsonNode::array(
                query
                    .release_types
                    .iter()
                    .map(|value| JsonNode::string(value.name()))
                    .collect(),
            ),
        ),
    ]);
    let ctx = AdvancedRowContext {
        has_type_filter: !query.release_types.is_empty(),
        ..AdvancedRowContext::default()
    };
    parse_advanced_response(b"song", summary, &ctx, &response, page, limit)
}

#[cfg(test)]
#[path = "advanced_search_rows_tests.rs"]
mod tests;
