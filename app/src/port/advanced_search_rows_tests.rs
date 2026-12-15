//! Tests for `port/advanced_search_rows.rs`, split out so that file stays under the
//! 500-line limit.

use super::*;
use crate::port::advanced_search::{ReleaseFormat, ReleaseType};
use crate::port::output::failure_exit_code;
use crate::port::search_test_support::{
    advanced_albums_body, advanced_songs_body, denied_fetcher, fixture_fetcher, keys,
};

fn album_query() -> AdvancedAlbumQuery {
    AdvancedAlbumQuery {
        band_name: b"Coldspire".to_vec(),
        release_year_from: b"1990".to_vec(),
        release_year_to: b"2000".to_vec(),
        release_types: vec![ReleaseType::FullLength, ReleaseType::Ep],
        release_formats: vec![ReleaseFormat::Cd, ReleaseFormat::Vinyl],
        ..AdvancedAlbumQuery::default()
    }
}

#[test]
fn album_rows_follow_the_conditional_column_layout() {
    let body = advanced_albums_body();
    let url = advanced_album_endpoint(&album_query(), 0, 200);
    let mut fetcher = fixture_fetcher(&[(&url, &body)]);
    let value =
        advanced_album_search_json(&mut fetcher, &album_query(), 0, 200, false, false, true);
    assert_eq!(
        keys(&value),
        [
            "ok",
            "operation",
            "kind",
            "url",
            "status",
            "cache_hit",
            "query",
            "pagination",
            "columns",
            "results"
        ]
    );
    assert_eq!(
        value.get("kind").and_then(JsonNode::as_str),
        Some(b"album".as_slice())
    );
    assert_eq!(
        value
            .get("columns")
            .and_then(JsonNode::as_array)
            .map(|columns| columns.len()),
        Some(5)
    );
    let columns: Vec<&[u8]> = value
        .get("columns")
        .and_then(JsonNode::as_array)
        .expect("columns")
        .iter()
        .filter_map(JsonNode::as_str)
        .collect();
    assert_eq!(
        columns,
        [b"band".as_slice(), b"album", b"year", b"catalog", b"format"]
    );
    let pagination = value.get("pagination").expect("pagination");
    assert_eq!(pagination.get("offset").and_then(JsonNode::as_int), Some(0));
    assert_eq!(
        pagination.get("limit").and_then(JsonNode::as_int),
        Some(200)
    );
    assert_eq!(pagination.get("page").and_then(JsonNode::as_int), Some(1));
    assert_eq!(
        pagination.get("total").and_then(JsonNode::as_int),
        Some(276)
    );
    let first = &value
        .get("results")
        .and_then(JsonNode::as_array)
        .expect("results")[0];
    // With a type filter the layout drops `type`, so `year` takes the type
    // cell: that is the column contract.
    assert_eq!(
        first.get("year").and_then(JsonNode::as_str),
        Some(b"Full-length".as_slice())
    );
    assert_eq!(
        first.get("catalog").and_then(JsonNode::as_str),
        Some(b"1990".as_slice())
    );
    assert_eq!(
        first.get("format").and_then(JsonNode::as_str),
        Some(b"TEST 001".as_slice())
    );
    assert_eq!(
        first.get("band_id").and_then(JsonNode::as_str),
        Some(b"3001".as_slice())
    );
    assert_eq!(
        first.get("album_id").and_then(JsonNode::as_str),
        Some(b"3002".as_slice())
    );
    assert_eq!(
        keys(first),
        [
            "band",
            "band_url",
            "band_id",
            "album",
            "album_url",
            "album_id",
            "raw_row",
            "year",
            "catalog",
            "format"
        ]
    );
}

#[test]
fn the_album_query_summary_lists_enums_by_name() {
    let body = advanced_albums_body();
    let url = advanced_album_endpoint(&album_query(), 0, 200);
    let mut fetcher = fixture_fetcher(&[(&url, &body)]);
    let value =
        advanced_album_search_json(&mut fetcher, &album_query(), 0, 200, false, false, true);
    let summary = value.get("query").expect("query");
    assert_eq!(
        keys(summary),
        [
            "band_name",
            "release_title",
            "genre",
            "year_from",
            "year_to",
            "country",
            "type",
            "format"
        ]
    );
    let types: Vec<&[u8]> = summary
        .get("type")
        .and_then(JsonNode::as_array)
        .expect("type")
        .iter()
        .filter_map(JsonNode::as_str)
        .collect();
    assert_eq!(types, [b"rtFullLength".as_slice(), b"rtEP"]);
    let formats: Vec<&[u8]> = summary
        .get("format")
        .and_then(JsonNode::as_array)
        .expect("format")
        .iter()
        .filter_map(JsonNode::as_str)
        .collect();
    assert_eq!(formats, [b"CD".as_slice(), b"Vinyl*"]);
    assert_eq!(
        summary.get("year_from").and_then(JsonNode::as_str),
        Some(b"1990".as_slice())
    );
}

#[test]
fn song_rows_keep_the_lyrics_link_id() {
    let body = advanced_songs_body();
    let query = AdvancedSongQuery {
        lyrics: b"true".to_vec(),
        ..AdvancedSongQuery::default()
    };
    let url = advanced_song_endpoint(&query, 0, 200);
    let mut fetcher = fixture_fetcher(&[(&url, &body)]);
    let value = advanced_song_search_json(&mut fetcher, &query, 0, 200, false, false, true);
    let first = &value
        .get("results")
        .and_then(JsonNode::as_array)
        .expect("results")[0];
    assert_eq!(
        first.get("type").and_then(JsonNode::as_str),
        Some(b"Full-length".as_slice())
    );
    assert_eq!(
        first.get("band").and_then(JsonNode::as_str),
        Some(b"Thornvale".as_slice())
    );
    assert_eq!(
        first.get("song").and_then(JsonNode::as_str),
        Some(b"Seedfall".as_slice())
    );
    assert_eq!(
        first.get("lyrics_id").and_then(JsonNode::as_str),
        Some(b"4003".as_slice())
    );
    assert_eq!(
        first.get("release_id").and_then(JsonNode::as_str),
        Some(b"4002".as_slice())
    );
    assert_eq!(
        value
            .get("pagination")
            .and_then(|pagination| pagination.get("total"))
            .and_then(JsonNode::as_int),
        Some(53929)
    );
}

#[test]
fn a_type_filter_changes_the_song_columns_and_cell_offsets() {
    let body = br#"{"error":"","iTotalRecords":1,"aaData":[[
 "<a href=\"https://www.metal-archives.com/bands/X/1\">X</a>",
 "<a href=\"https://www.metal-archives.com/albums/X/Y/2\">Y</a>",
 "Song Name",
 "<a href=\"javascript:;\" id=\"lyricsLink_42\">lyrics</a>",
 "extra"]]}"#;
    let query = AdvancedSongQuery {
        band_name: b"X".to_vec(),
        release_types: vec![ReleaseType::Demo],
        ..AdvancedSongQuery::default()
    };
    let url = advanced_song_endpoint(&query, 0, 200);
    let mut fetcher = fixture_fetcher(&[(&url, body.as_slice())]);
    let value = advanced_song_search_json(&mut fetcher, &query, 0, 200, false, false, true);
    let columns: Vec<&[u8]> = value
        .get("columns")
        .and_then(JsonNode::as_array)
        .expect("columns")
        .iter()
        .filter_map(JsonNode::as_str)
        .collect();
    assert_eq!(
        columns,
        [b"band".as_slice(), b"release", b"song", b"lyrics"]
    );
    let first = &value
        .get("results")
        .and_then(JsonNode::as_array)
        .expect("results")[0];
    assert_eq!(
        first.get("song").and_then(JsonNode::as_str),
        Some(b"Song Name".as_slice())
    );
    assert_eq!(
        first.get("lyrics_id").and_then(JsonNode::as_str),
        Some(b"42".as_slice())
    );
    assert_eq!(first.get("type"), None);
}

#[test]
fn empty_results_and_the_display_total() {
    let body = br#"{"error":"","iTotalRecords":0,"aaData":[]}"#;
    let query = AdvancedBandQuery {
        genre: b"nothing".to_vec(),
        ..AdvancedBandQuery::default()
    };
    let url = advanced_band_endpoint(&query, 0, 200);
    let mut fetcher = fixture_fetcher(&[(&url, body.as_slice())]);
    let value = advanced_band_search_json(&mut fetcher, &query, 0, 200, false, false, true);
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(true)));
    assert_eq!(
        value
            .get("results")
            .and_then(JsonNode::as_array)
            .map(Vec::len),
        Some(0)
    );
    assert_eq!(
        value
            .get("pagination")
            .and_then(|pagination| pagination.get("total"))
            .and_then(JsonNode::as_int),
        Some(0)
    );
}

#[test]
fn a_denied_url_is_the_transport_envelope() {
    let mut fetcher = denied_fetcher();
    let query = AdvancedBandQuery::default();
    let value = advanced_band_search_json(&mut fetcher, &query, 0, 200, false, false, false);
    assert_eq!(
        keys(&value),
        [
            "ok",
            "operation",
            "kind",
            "url",
            "status",
            "skipped",
            "skip_reason",
            "error",
            "error_kind",
            "retryable"
        ]
    );
    assert_eq!(value.get("skipped"), Some(&JsonNode::boolean(true)));
    assert_eq!(
        value.get("skip_reason").and_then(JsonNode::as_str),
        Some(b"domain_not_allowed".as_slice())
    );
    assert_eq!(failure_exit_code(&value), 8);
}

#[test]
fn a_missing_aa_data_array_is_a_parse_error() {
    let body = b"{}";
    let query = AdvancedBandQuery::default();
    let url = advanced_band_endpoint(&query, 0, 200);
    let mut fetcher = fixture_fetcher(&[(&url, body.as_slice())]);
    let value = advanced_band_search_json(&mut fetcher, &query, 0, 200, false, false, true);
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"missing_aaData".as_slice())
    );
    assert_eq!(
        value.get("error_kind").and_then(JsonNode::as_str),
        Some(b"parse".as_slice())
    );
    assert_eq!(failure_exit_code(&value), 7);
}

#[test]
fn the_server_error_field_becomes_the_message() {
    let body = br#"{"error":"invalid status","aaData":[]}"#;
    let query = AdvancedBandQuery::default();
    let url = advanced_band_endpoint(&query, 0, 200);
    let mut fetcher = fixture_fetcher(&[(&url, body.as_slice())]);
    let value = advanced_band_search_json(&mut fetcher, &query, 0, 200, false, false, true);
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"invalid status".as_slice())
    );
    assert_eq!(failure_exit_code(&value), 7);
}

#[test]
fn pagination_offsets_follow_page_times_limit() {
    let body = br#"{"iTotalRecords":3,"aaData":[]}"#;
    let query = AdvancedBandQuery::default();
    let url = advanced_band_endpoint(&query, 3, 50);
    let mut fetcher = fixture_fetcher(&[(&url, body.as_slice())]);
    let value = advanced_band_search_json(&mut fetcher, &query, 3, 50, false, false, true);
    let pagination = value.get("pagination").expect("pagination");
    assert_eq!(
        pagination.get("offset").and_then(JsonNode::as_int),
        Some(150)
    );
    assert_eq!(pagination.get("page").and_then(JsonNode::as_int), Some(4));
    assert_eq!(pagination.get("limit").and_then(JsonNode::as_int), Some(50));
}
