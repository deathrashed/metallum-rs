//! Unit tests for `entity_service.rs` and the `label_section.rs` helpers it
//! drives: identifier/URL detection, page-type selection, the envelope and
//! exit-code mapping, and the option forwarding.

use super::*;
use crate::port::output::failure_exit_code;
use crate::port::search_test_support::{fixture_fetcher, keys, options};

const TRIVIUM_URL: &[u8] = b"https://www.metal-archives.com/bands/Trivium/6795";
const TRIVIUM_PAGE: &[u8] = b"<html><head><title>Trivium - Encyclopaedia Metallum</title></head>\
<body><h1 class=\"band_name\">Trivium</h1><div id=\"band_stats\"><dl class=\"float_left\">\
<dt>Country of origin:</dt><dd><a href=\"#\">United States</a></dd>\
<dt>Genre:</dt><dd><a href=\"#\">Melodic Metalcore</a></dd>\
<dt>Status:</dt><dd>Active</dd></dl></div></body></html>";

fn band_search_body() -> Vec<u8> {
    br#"{"aaData":[["<a href=\"https://www.metal-archives.com/bands/Trivium/6795\">Trivium</a>","Melodic Metalcore","United States"]]}"#.to_vec()
}

#[test]
fn url_detection_is_exact() {
    assert!(is_url("http://www.metal-archives.com/bands/X/1"));
    assert!(is_url("https://www.metal-archives.com/bands/X/1"));
    assert!(!is_url("HTTP://www.metal-archives.com/bands/X/1"));
    assert!(!is_url("www.metal-archives.com/bands/X/1"));
    assert!(!is_url("Trivium"));
    assert!(!is_url(""));
}

#[test]
fn page_type_selection_follows_the_kind() {
    assert_eq!(page_type_for_kind("band"), "artist");
    assert_eq!(page_type_for_kind("BAND"), "artist");
    assert_eq!(page_type_for_kind("artist"), "artist");
    assert_eq!(page_type_for_kind("label"), "label");
    assert_eq!(page_type_for_kind("LABEL"), "label");
    assert_eq!(page_type_for_kind("member"), "member");
    assert_eq!(page_type_for_kind("person"), "member");
    assert_eq!(page_type_for_kind("album"), "album");
    assert_eq!(page_type_for_kind(""), "album");
    assert_eq!(page_type_for_kind("discography"), "album");
}

#[test]
fn a_url_is_fetched_and_parsed_into_the_entity_envelope() {
    let mut fetcher = fixture_fetcher(&[(TRIVIUM_URL, TRIVIUM_PAGE)]);
    let value = entity_from_identifier(
        &mut fetcher,
        "band",
        "https://www.metal-archives.com/bands/Trivium/6795",
        &options(&[]),
    )
    .expect("a parsed band");
    assert_eq!(keys(&value), ["ok", "operation", "fetch", "entity"]);
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(true)));
    assert_eq!(
        value.get("operation").and_then(JsonNode::as_str),
        Some(b"band".as_slice())
    );
    // The embedded fetch envelope is the same one `get` prints, body omitted.
    assert_eq!(
        keys(value.get("fetch").expect("a fetch envelope")),
        [
            "ok",
            "operation",
            "url",
            "effective_url",
            "status",
            "content_type",
            "content_hash",
            "cache_hit",
            "skipped",
            "skip_reason",
            "error",
            "error_kind",
            "retryable",
            "body_length",
            "body",
        ]
    );
    assert_eq!(
        value
            .get("fetch")
            .and_then(|fetch| fetch.get("operation"))
            .and_then(JsonNode::as_str),
        Some(b"get".as_slice())
    );
    assert_eq!(
        value
            .get("fetch")
            .and_then(|fetch| fetch.get("body"))
            .and_then(JsonNode::as_str),
        Some(b"".as_slice())
    );
    let entity = value.get("entity").expect("an entity");
    assert_eq!(
        entity.get("entity_type").and_then(JsonNode::as_str),
        Some(b"artist".as_slice())
    );
    assert_eq!(
        entity.get("source_url").and_then(JsonNode::as_str),
        Some(TRIVIUM_URL)
    );
    assert_eq!(failure_exit_code(&value), 0);
}

#[test]
fn the_page_type_follows_the_command_for_each_kind() {
    for (kind, page_type) in [
        ("band", "artist"),
        ("artist", "artist"),
        ("album", "album"),
        ("member", "member"),
        ("person", "member"),
        ("label", "label"),
    ] {
        let mut fetcher = fixture_fetcher(&[(TRIVIUM_URL, TRIVIUM_PAGE)]);
        let value = entity_from_identifier(
            &mut fetcher,
            kind,
            "https://www.metal-archives.com/bands/Trivium/6795",
            &options(&[]),
        )
        .expect("a parsed page");
        assert_eq!(
            value
                .get("entity")
                .and_then(|entity| entity.get("entity_type"))
                .and_then(JsonNode::as_str),
            Some(page_type.as_bytes()),
            "{kind} parses as {page_type}"
        );
        assert_eq!(
            value.get("operation").and_then(JsonNode::as_str),
            Some(kind.as_bytes())
        );
    }
}

#[test]
fn a_name_resolves_first_and_carries_the_resolution_evidence() {
    let search =
        b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=Trivium";
    let mut fetcher = fixture_fetcher(&[
        (search.as_slice(), band_search_body().as_slice()),
        (TRIVIUM_URL, TRIVIUM_PAGE),
    ]);
    let value = entity_from_identifier(&mut fetcher, "band", "Trivium", &options(&[]))
        .expect("a resolved band");
    assert_eq!(
        keys(&value),
        ["ok", "operation", "fetch", "entity", "resolution"]
    );
    let resolution = value.get("resolution").expect("the resolution");
    assert_eq!(
        resolution.get("score").and_then(JsonNode::as_int),
        Some(100)
    );
    assert_eq!(
        resolution.get("candidate_count").and_then(JsonNode::as_int),
        Some(1)
    );
    assert_eq!(
        resolution.get("used_artist").and_then(JsonNode::as_str),
        Some(b"".as_slice())
    );
}

#[test]
fn a_not_found_identifier_returns_the_resolve_envelope_unchanged() {
    let search = b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=Nobody";
    let mut fetcher = fixture_fetcher(&[(search.as_slice(), br#"{"aaData":[]}"#.as_slice())]);
    let value = entity_from_identifier(&mut fetcher, "band", "Nobody", &options(&[]))
        .expect("the resolve envelope");
    assert_eq!(
        keys(&value),
        [
            "ok",
            "operation",
            "kind",
            "query",
            "error",
            "error_kind",
            "retryable",
            "candidates"
        ]
    );
    assert_eq!(
        value.get("operation").and_then(JsonNode::as_str),
        Some(b"resolve".as_slice())
    );
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"not_found".as_slice())
    );
    assert_eq!(failure_exit_code(&value), 3);
}

#[test]
fn an_ambiguous_identifier_returns_the_ambiguous_envelope() {
    let search =
        b"https://www.metal-archives.com/search/ajax-album-search/?field=album&query=Cosmic+Crypt";
    let body = br#"{"aaData":[
      ["<a href=\"https://www.metal-archives.com/bands/Lizzord/3540562271\">Lizzord</a>","<a href=\"https://www.metal-archives.com/albums/Lizzord/Cosmic_Crypt/1479164\">Cosmic Crypt</a>","Full-length","November 1st, 2024"],
      ["<a href=\"https://www.metal-archives.com/bands/Other/2\">Other</a>","<a href=\"https://www.metal-archives.com/albums/Other/Cosmic_Crypt/3\">Cosmic Crypt</a>","Full-length","2020"]
    ]}"#;
    let mut fetcher = fixture_fetcher(&[(search.as_slice(), body.as_slice())]);
    let value = entity_from_identifier(&mut fetcher, "album", "Cosmic Crypt", &options(&[]))
        .expect("the ambiguous envelope");
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"ambiguous".as_slice())
    );
    assert_eq!(
        value.get("best_score").and_then(JsonNode::as_int),
        Some(100)
    );
    assert_eq!(
        value
            .get("candidates")
            .and_then(JsonNode::as_array)
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(failure_exit_code(&value), 3);
}

#[test]
fn the_artist_option_breaks_an_album_tie() {
    let search =
        b"https://www.metal-archives.com/search/ajax-album-search/?field=album&query=Symbolic";
    let body = br#"{"aaData":[
      ["<a href=\"https://www.metal-archives.com/bands/Death/138\">Death</a>","<a href=\"https://www.metal-archives.com/albums/Death/Symbolic/983075\">Symbolic</a>","Full-length","1995"],
      ["<a href=\"https://www.metal-archives.com/bands/Other/2\">Other</a>","<a href=\"https://www.metal-archives.com/albums/Other/Symbolic/3\">Symbolic</a>","Full-length","2001"]
    ]}"#;
    let album_url = b"https://www.metal-archives.com/albums/Death/Symbolic/983075";
    let album_page =
        b"<html><head><title>Symbolic - Encyclopaedia Metallum</title></head><body></body></html>";

    let mut ambiguous = fixture_fetcher(&[(search.as_slice(), body.as_slice())]);
    let without = entity_from_identifier(&mut ambiguous, "album", "Symbolic", &options(&[]))
        .expect("the ambiguous envelope");
    assert_eq!(
        without.get("error").and_then(JsonNode::as_str),
        Some(b"ambiguous".as_slice())
    );

    let mut resolved = fixture_fetcher(&[
        (search.as_slice(), body.as_slice()),
        (album_url.as_slice(), album_page.as_slice()),
    ]);
    let with = entity_from_identifier(
        &mut resolved,
        "album",
        "Symbolic",
        &options(&[("artist", "Death")]),
    )
    .expect("a resolved album");
    assert_eq!(with.get("ok"), Some(&JsonNode::boolean(true)));
    assert_eq!(
        with.get("resolution")
            .and_then(|used| used.get("used_artist"))
            .and_then(JsonNode::as_str),
        Some(b"Death".as_slice())
    );
    assert_eq!(
        with.get("entity")
            .and_then(|entity| entity.get("source_url"))
            .and_then(JsonNode::as_str),
        Some(album_url.as_slice())
    );
}

#[test]
fn a_fetch_failure_becomes_the_fetch_envelope_with_the_command_name() {
    // A URL no other test fetches, so the shared test cache can never satisfy it.
    let mut fetcher = fixture_fetcher(&[]);
    let value = entity_from_identifier(
        &mut fetcher,
        "band",
        "https://www.metal-archives.com/bands/Never_Fetched_Here/999999",
        &options(&[]),
    )
    .expect("the fetch envelope");
    assert_eq!(keys(&value)[..2], ["ok", "operation"]);
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(false)));
    assert_eq!(
        value.get("operation").and_then(JsonNode::as_str),
        Some(b"band".as_slice())
    );
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"fixture_missing".as_slice())
    );
    assert_eq!(
        value.get("error_kind").and_then(JsonNode::as_str),
        Some(b"input".as_slice())
    );
    assert_eq!(failure_exit_code(&value), 2);
}

#[test]
fn a_dry_run_skips_the_fetch_and_exits_zero() {
    let mut fetcher = fixture_fetcher(&[(TRIVIUM_URL, TRIVIUM_PAGE)]);
    let value = entity_from_identifier(
        &mut fetcher,
        "band",
        "https://www.metal-archives.com/bands/Trivium/6795",
        &options(&[("dry-run", "true")]),
    )
    .expect("the dry-run envelope");
    assert_eq!(
        value.get("skipped"),
        Some(&JsonNode::boolean(true)),
        "{:?}",
        value
    );
    assert_eq!(
        value.get("skip_reason").and_then(JsonNode::as_str),
        Some(b"dry_run".as_slice())
    );
    assert_eq!(failure_exit_code(&value), 0);
}

#[test]
fn an_unparsable_page_type_is_an_error_not_an_envelope() {
    let mut fetcher = fixture_fetcher(&[(TRIVIUM_URL, TRIVIUM_PAGE)]);
    // `page_type_for_kind` never yields an unsupported type, so drive the
    // parser directly through the same path `entityFromIdentifier` uses.
    assert!(crate::port::parsers::parse_page(TRIVIUM_PAGE, TRIVIUM_URL, b"planet").is_err());
    assert_eq!(page_type_for_kind("planet"), "album");
    let value = entity_from_identifier(
        &mut fetcher,
        "planet",
        "https://www.metal-archives.com/bands/Trivium/6795",
        &options(&[]),
    )
    .expect("parsed as an album");
    assert_eq!(
        value
            .get("entity")
            .and_then(|entity| entity.get("entity_type"))
            .and_then(JsonNode::as_str),
        Some(b"album".as_slice())
    );
}
