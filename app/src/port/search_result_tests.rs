//! Tests for `port/search_result.rs`, split out so that file stays under the
//! 500-line limit.

use super::*;
use crate::port::output::failure_exit_code;
use crate::port::search_test_support::{denied_fetcher, fixture_fetcher, keys, one_band_body};

const BAND_URL: &[u8] =
    b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=Graveholm";

#[test]
fn band_rows_are_shaped_from_the_response_body() {
    let body = one_band_body();
    let mut fetcher = fixture_fetcher(&[(BAND_URL, &body)]);
    let value =
        search_json(&mut fetcher, b"band", b"Graveholm", false, false, true).expect("a known kind");
    assert_eq!(
        keys(&value),
        [
            "ok",
            "operation",
            "kind",
            "query",
            "url",
            "status",
            "cache_hit",
            "results"
        ]
    );
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(true)));
    assert_eq!(value.get("status").and_then(JsonNode::as_int), Some(200));
    assert_eq!(value.get("url").and_then(JsonNode::as_str), Some(BAND_URL));
    let results = value
        .get("results")
        .and_then(JsonNode::as_array)
        .expect("results");
    assert_eq!(results.len(), 1);
    let row = &results[0];
    assert_eq!(
        keys(row),
        [
            "name",
            "primary_name",
            "genre",
            "country",
            "url",
            "id",
            "raw_row"
        ]
    );
    assert_eq!(
        row.get("name").and_then(JsonNode::as_str),
        Some(b"Graveholm (a.k.a. Grave Holm, Gravholm)".as_slice())
    );
    assert_eq!(
        row.get("primary_name").and_then(JsonNode::as_str),
        Some(b"Graveholm".as_slice())
    );
    assert_eq!(
        row.get("genre").and_then(JsonNode::as_str),
        Some(b"Thrash/Death Metal".as_slice())
    );
    assert_eq!(
        row.get("country").and_then(JsonNode::as_str),
        Some(b"Georgia".as_slice())
    );
    assert_eq!(
        row.get("url").and_then(JsonNode::as_str),
        Some(b"https://www.metal-archives.com/bands/Graveholm/1001".as_slice())
    );
    assert_eq!(
        row.get("id").and_then(JsonNode::as_str),
        Some(b"1001".as_slice())
    );
    assert_eq!(
        row.get("raw_row")
            .and_then(JsonNode::as_array)
            .map(Vec::len),
        Some(3)
    );
}

#[test]
fn album_rows_carry_the_explicit_year() {
    let body = br#"{"error":"","iTotalRecords":2,"iTotalDisplayRecords":2,"sEcho":0,"aaData":[
 ["<a href=\"https://www.metal-archives.com/bands/Pale_Meridian/7001\" title=\"Pale Meridian (BR)\">Pale Meridian</a>",
  "<a href=\"https://www.metal-archives.com/albums/Pale_Meridian/Vox%3A_II/7002\">Vox: II</a>",
  "EP",
  "November 20th, 2026"],
 ["<a href=\"x\">short</a>", "only two"],
 "not an array"]}"#;
    let url =
        b"https://www.metal-archives.com/search/ajax-album-search/?field=album&query=Vox%3A+II";
    let mut fetcher = fixture_fetcher(&[(url, body.as_slice())]);
    let value =
        search_json(&mut fetcher, b"album", b"Vox: II", false, false, true).expect("a known kind");
    let results = value
        .get("results")
        .and_then(JsonNode::as_array)
        .expect("results");
    assert_eq!(results.len(), 1);
    let row = &results[0];
    assert_eq!(
        keys(row),
        [
            "artist",
            "artist_url",
            "artist_id",
            "album",
            "url",
            "id",
            "type",
            "release_date",
            "year",
            "raw_row"
        ]
    );
    assert_eq!(
        row.get("artist_id").and_then(JsonNode::as_str),
        Some(b"7001".as_slice())
    );
    assert_eq!(
        row.get("id").and_then(JsonNode::as_str),
        Some(b"7002".as_slice())
    );
    assert_eq!(
        row.get("type").and_then(JsonNode::as_str),
        Some(b"EP".as_slice())
    );
    assert_eq!(
        row.get("release_date").and_then(JsonNode::as_str),
        Some(b"November 20th, 2026".as_slice())
    );
    assert_eq!(
        row.get("year").and_then(JsonNode::as_str),
        Some(b"2026".as_slice())
    );
}

#[test]
fn label_and_member_rows_use_their_own_columns() {
    let label_body = br#"{"aaData":[["<a href=\"/labels/X/7\">X</a>","Germany","Heavy Metal"]]}"#;
    let url = b"https://www.metal-archives.com/search/ajax-label-search/?field=name&query=X";
    let mut fetcher = fixture_fetcher(&[(url, label_body.as_slice())]);
    let value =
        search_json(&mut fetcher, b"label", b"X", false, false, true).expect("a known kind");
    let row = &value
        .get("results")
        .and_then(JsonNode::as_array)
        .expect("results")[0];
    assert_eq!(
        keys(row),
        [
            "name",
            "primary_name",
            "country",
            "genre",
            "url",
            "id",
            "raw_row"
        ]
    );
    assert_eq!(
        row.get("country").and_then(JsonNode::as_str),
        Some(b"Germany".as_slice())
    );
    assert_eq!(
        row.get("genre").and_then(JsonNode::as_str),
        Some(b"Heavy Metal".as_slice())
    );

    let member_body =
        br#"{"aaData":[["<a href=\"/members/X/9\">X</a>","Real Name","US","Band A, Band B"]]}"#;
    let url = b"https://www.metal-archives.com/search/ajax-artist-search/?field=name&query=X";
    let mut fetcher = fixture_fetcher(&[(url, member_body.as_slice())]);
    let value =
        search_json(&mut fetcher, b"member", b"X", false, false, true).expect("a known kind");
    let row = &value
        .get("results")
        .and_then(JsonNode::as_array)
        .expect("results")[0];
    assert_eq!(
        keys(row),
        [
            "name",
            "primary_name",
            "real_name",
            "country",
            "bands",
            "url",
            "id",
            "raw_row"
        ]
    );
    assert_eq!(
        row.get("real_name").and_then(JsonNode::as_str),
        Some(b"Real Name".as_slice())
    );
    assert_eq!(
        row.get("bands").and_then(JsonNode::as_str),
        Some(b"Band A, Band B".as_slice())
    );
}

#[test]
fn the_kind_is_reported_as_given() {
    let body = one_band_body();
    let mut fetcher = fixture_fetcher(&[(BAND_URL, &body)]);
    let value =
        search_json(&mut fetcher, b"BAND", b"Graveholm", false, false, true).expect("a known kind");
    assert_eq!(
        value.get("kind").and_then(JsonNode::as_str),
        Some(b"BAND".as_slice())
    );
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(true)));
}

#[test]
fn a_denied_url_is_the_transport_envelope() {
    let mut fetcher = denied_fetcher();
    let value =
        search_json(&mut fetcher, b"band", b"x", false, false, false).expect("a known kind");
    assert_eq!(
        keys(&value),
        [
            "ok",
            "operation",
            "kind",
            "query",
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
    assert_eq!(
        value.get("error_kind").and_then(JsonNode::as_str),
        Some(b"".as_slice())
    );
    assert_eq!(failure_exit_code(&value), 8);
    // `--dry-run` is a skip too, but exits zero.
    let mut fetcher = fixture_fetcher(&[]);
    let dry = search_json(&mut fetcher, b"band", b"x", true, false, false).expect("a known kind");
    assert_eq!(
        dry.get("skip_reason").and_then(JsonNode::as_str),
        Some(b"dry_run".as_slice())
    );
    assert_eq!(failure_exit_code(&dry), 0);
}

#[test]
fn a_missing_aa_data_array_is_a_parse_error() {
    let url = b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=x";
    let mut fetcher = fixture_fetcher(&[(url, b"{}".as_slice())]);
    let value = search_json(&mut fetcher, b"band", b"x", false, false, true).expect("a known kind");
    assert_eq!(
        keys(&value),
        [
            "ok",
            "operation",
            "kind",
            "query",
            "url",
            "status",
            "error",
            "error_kind",
            "retryable"
        ]
    );
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"missing_aaData".as_slice())
    );
    assert_eq!(value.get("status").and_then(JsonNode::as_int), Some(200));
    assert_eq!(failure_exit_code(&value), 7);
}

#[test]
fn invalid_json_reports_the_parser_message() {
    let url = b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=x";
    let mut fetcher = fixture_fetcher(&[(url, b"nope".as_slice())]);
    let value = search_json(&mut fetcher, b"band", b"x", false, false, true).expect("a known kind");
    let message = value
        .get("error")
        .and_then(JsonNode::as_str)
        .expect("an error message");
    assert_eq!(message, b"input(1, 4) Error: { expected");
    assert_eq!(failure_exit_code(&value), 7);
}

#[test]
fn an_unknown_kind_raises_before_fetching() {
    let mut fetcher = fixture_fetcher(&[]);
    assert_eq!(
        search_json(&mut fetcher, b"planet", b"x", false, false, false),
        Err("unsupported search kind: planet".to_string())
    );
    assert_eq!(fetcher.budget.logical_attempts, 0);
}

#[test]
fn exact_search_result_needs_exactly_one_match() {
    let url = b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=X";
    let body = br#"{"aaData":[
 ["<a href=\"/bands/X/1\">X</a>","Death Metal","US"],
 ["<a href=\"/bands/X/2\">X (US)</a>","Doom","US"]]}"#;
    let mut fetcher = fixture_fetcher(&[(url, body.as_slice())]);
    let value = search_json(&mut fetcher, b"band", b"X", false, false, true).expect("a known kind");
    // Both rows normalize to "x" only when the parenthesis is punctuation;
    // "X (US)" becomes "xus", so one row matches exactly.
    let exact = exact_search_result(&value, b"X");
    assert_eq!(
        exact.get("id").and_then(JsonNode::as_str),
        Some(b"1".as_slice())
    );
    assert!(exact_search_result(&value, b"nothing").is_null());
    let ambiguous = br#"{"aaData":[
 ["<a href=\"/bands/X/1\">X</a>","Death Metal","US"],
 ["<a href=\"/bands/X/2\">x!</a>","Doom","US"]]}"#;
    let url = b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=X";
    let mut fetcher = fixture_fetcher(&[(url, ambiguous.as_slice())]);
    let value = search_json(&mut fetcher, b"band", b"X", false, false, true).expect("a known kind");
    assert!(exact_search_result(&value, b"X").is_null());
    assert!(exact_search_result(&JsonNode::object(vec![]), b"X").is_null());
}
