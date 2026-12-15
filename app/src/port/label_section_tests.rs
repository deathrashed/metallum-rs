//! Unit tests for `label_section.rs`: the label roster/release merge and the
//! capability helpers it shares with the rest of `capabilities`.

use super::*;
use crate::port::entity_service::entity_from_identifier;
use crate::port::output::failure_exit_code;
use crate::port::search_test_support::{fixture_fetcher, keys, options};

#[test]
fn a_label_merges_the_past_roster_and_release_tables() {
    let label_url = b"https://www.metal-archives.com/labels/Century_Media/1";
    let label_page =
        b"<html><head><title>Century Media - Encyclopaedia Metallum</title></head><body></body></html>";
    let past = b"https://www.metal-archives.com/label/ajax-bands-past/nbrPerPage/200/id/1";
    let releases = b"https://www.metal-archives.com/label/ajax-albums/nbrPerPage/200/id/1";
    let past_body = br#"{"iTotalRecords":2,"aaData":[["<a href=\"/bands/A/1\">A</a>"],["<a href=\"/bands/B/2\">B</a>"]]}"#;
    let releases_body =
        br#"{"iTotalRecords":1,"aaData":[["<a href=\"/albums/A/One/9\">One</a>"]]}"#;
    let mut fetcher = fixture_fetcher(&[
        (label_url, label_page),
        (past.as_slice(), past_body.as_slice()),
        (releases.as_slice(), releases_body.as_slice()),
    ]);
    let value = entity_from_identifier(
        &mut fetcher,
        "label",
        "https://www.metal-archives.com/labels/Century_Media/1",
        &options(&[]),
    )
    .expect("a label");
    let entity = value.get("entity").expect("an entity");
    assert_eq!(
        entity.get("entity_type").and_then(JsonNode::as_str),
        Some(b"label".as_slice())
    );
    let entity_keys = keys(entity);
    let tail = &entity_keys[entity_keys.len() - 4..];
    assert_eq!(
        tail,
        [
            "past_roster_full",
            "past_roster_total",
            "releases_full",
            "releases_total",
        ]
    );
    assert_eq!(
        entity.get("past_roster_total").and_then(JsonNode::as_int),
        Some(2)
    );
    assert_eq!(
        entity
            .get("past_roster_full")
            .and_then(JsonNode::as_array)
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        entity.get("releases_total").and_then(JsonNode::as_int),
        Some(1)
    );
}

#[test]
fn a_label_dry_run_never_fetches_the_sections() {
    let label_url = b"https://www.metal-archives.com/labels/Century_Media/1";
    let label_page =
        b"<html><head><title>Century Media - Encyclopaedia Metallum</title></head><body></body></html>";
    let mut fetcher = fixture_fetcher(&[(label_url, label_page)]);
    let value = entity_from_identifier(
        &mut fetcher,
        "label",
        "https://www.metal-archives.com/labels/Century_Media/1",
        &options(&[("dry-run", "true")]),
    )
    .expect("the dry-run envelope");
    assert_eq!(
        value.get("skipped"),
        Some(&JsonNode::boolean(true)),
        "the page fetch is skipped before any section fetch"
    );
}

#[test]
fn label_section_endpoints_and_guards() {
    let envelope = super::response_envelope(
        &FetchResult {
            url: b"https://x/".to_vec(),
            effective_url: b"https://x/".to_vec(),
            status: 200,
            content_type: b"application/json".to_vec(),
            ..FetchResult::default()
        },
        b"label_past",
    );
    assert_eq!(
        keys(&envelope),
        [
            "ok",
            "operation",
            "url",
            "effective_url",
            "status",
            "content_type",
            "cache_hit",
            "skipped",
            "skip_reason",
            "error",
            "error_kind",
            "retryable",
        ]
    );
    assert_eq!(failure_exit_code(&envelope), 0);
    let mut fetcher = fixture_fetcher(&[]);
    let unsupported = super::label_section_json(
        &mut fetcher,
        b"planet",
        b"https://www.metal-archives.com/labels/X/1",
        false,
        false,
        false,
    )
    .expect("the guard envelope");
    assert_eq!(
        unsupported.get("operation").and_then(JsonNode::as_str),
        Some(b"label_planet".as_slice())
    );
    assert_eq!(
        unsupported.get("error").and_then(JsonNode::as_str),
        Some(b"unsupported_label_section".as_slice())
    );
    assert_eq!(failure_exit_code(&unsupported), 2);

    let no_id = super::label_section_json(
        &mut fetcher,
        b"past",
        b"https://www.metal-archives.com/labels/X/",
        false,
        false,
        false,
    )
    .expect("the missing-id envelope");
    assert_eq!(
        no_id.get("error").and_then(JsonNode::as_str),
        Some(b"missing_label_id".as_slice())
    );
    assert_eq!(failure_exit_code(&no_id), 3);
    assert_eq!(
        super::remote_json_rows(b"not json", b"https://x/"),
        JsonNode::array(Vec::new())
    );
    assert_eq!(
        super::remote_json_rows(br#"{"aaData":"no"}"#, b"https://x/"),
        JsonNode::array(Vec::new())
    );
}
