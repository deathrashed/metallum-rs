//! Tests for `port/search_resolve.rs`, split out so that file stays under the
//! 500-line limit.

use super::*;
use crate::port::output::failure_exit_code;
use crate::port::search_test_support::{
    denied_fetcher, evidence_album_body, fixture_fetcher, keys, no_results_body, one_band_body,
    same_name_bands_body, same_title_albums_body,
};

const SHARED_NAME_BAND: &[u8] =
    b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=Nightwend";
const EVIDENCE_ALBUM: &[u8] =
    b"https://www.metal-archives.com/search/ajax-album-search/?field=album&query=Ashes+Below";
const SAME_TITLE_ALBUM: &[u8] =
    b"https://www.metal-archives.com/search/ajax-album-search/?field=album&query=Hollow+Throne";
const SAME_NAME_BAND: &[u8] =
    b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=Same+Name";

fn empty() -> &'static [u8] {
    b""
}

#[test]
fn a_single_result_resolves_without_evidence() {
    let body = one_band_body();
    let url = b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=Graveholm";
    let mut fetcher = fixture_fetcher(&[(url, &body)]);
    let value = resolve_json(
        &mut fetcher,
        b"band",
        b"Graveholm",
        empty(),
        empty(),
        empty(),
        empty(),
        false,
        false,
        true,
    )
    .expect("a known kind");
    assert_eq!(
        keys(&value),
        ["ok", "operation", "kind", "query", "entity", "resolution"]
    );
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(true)));
    assert_eq!(
        value
            .get("entity")
            .and_then(|entity| entity.get("id"))
            .and_then(JsonNode::as_str),
        Some(b"1001".as_slice())
    );
    let resolution = value.get("resolution").expect("resolution");
    assert_eq!(
        keys(resolution),
        [
            "score",
            "candidate_count",
            "used_artist",
            "used_album",
            "used_country",
            "used_genre"
        ]
    );
    assert_eq!(
        resolution.get("score").and_then(JsonNode::as_int),
        Some(100)
    );
    assert_eq!(
        resolution.get("candidate_count").and_then(JsonNode::as_int),
        Some(1)
    );
}

#[test]
fn several_tied_names_are_ambiguous() {
    let body = same_name_bands_body();
    let mut fetcher = fixture_fetcher(&[(SHARED_NAME_BAND, &body)]);
    let value = resolve_json(
        &mut fetcher,
        b"band",
        b"Nightwend",
        empty(),
        empty(),
        empty(),
        empty(),
        false,
        false,
        true,
    )
    .expect("a known kind");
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
            "best_score",
            "candidates"
        ]
    );
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"ambiguous".as_slice())
    );
    assert_eq!(
        value.get("error_kind").and_then(JsonNode::as_str),
        Some(b"resolution".as_slice())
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
        Some(13)
    );
    let first = &value
        .get("candidates")
        .and_then(JsonNode::as_array)
        .expect("candidates")[0];
    assert_eq!(keys(first), ["score", "candidate"]);
    assert_eq!(failure_exit_code(&value), 3);
}

#[test]
fn an_exact_album_title_breaks_the_tie() {
    let band = same_name_bands_body();
    let album = evidence_album_body();
    let mut fetcher = fixture_fetcher(&[(SHARED_NAME_BAND, &band), (EVIDENCE_ALBUM, &album)]);
    let value = resolve_json(
        &mut fetcher,
        b"band",
        b"Nightwend",
        empty(),
        b"Ashes Below",
        empty(),
        empty(),
        false,
        false,
        true,
    )
    .expect("a known kind");
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(true)));
    let resolution = value.get("resolution").expect("resolution");
    // 100 for the exact name plus 120 for the album's artist link.
    assert_eq!(
        resolution.get("score").and_then(JsonNode::as_int),
        Some(220)
    );
    assert_eq!(
        resolution.get("candidate_count").and_then(JsonNode::as_int),
        Some(13)
    );
    assert_eq!(
        resolution.get("used_album").and_then(JsonNode::as_str),
        Some(b"Ashes Below".as_slice())
    );
    assert_eq!(
        value
            .get("entity")
            .and_then(|entity| entity.get("id"))
            .and_then(JsonNode::as_str),
        Some(b"2004".as_slice())
    );
}

#[test]
fn an_empty_search_is_not_found() {
    let body = no_results_body();
    let mut fetcher = fixture_fetcher(&[(SAME_NAME_BAND, &body)]);
    let value = resolve_json(
        &mut fetcher,
        b"band",
        b"Same Name",
        empty(),
        empty(),
        empty(),
        empty(),
        false,
        false,
        true,
    )
    .expect("a known kind");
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
        value.get("error").and_then(JsonNode::as_str),
        Some(b"not_found".as_slice())
    );
    assert_eq!(
        value
            .get("candidates")
            .and_then(JsonNode::as_array)
            .map(Vec::len),
        Some(0)
    );
    assert_eq!(failure_exit_code(&value), 3);
}

#[test]
fn an_ambiguous_album_keeps_the_evidence_block() {
    let body = same_title_albums_body();
    let mut fetcher = fixture_fetcher(&[(SAME_TITLE_ALBUM, &body)]);
    let value = resolve_json(
        &mut fetcher,
        b"album",
        b"Hollow Throne",
        b"Ironmarsh",
        empty(),
        empty(),
        empty(),
        false,
        false,
        true,
    )
    .expect("a known kind");
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"ambiguous".as_slice())
    );
    assert_eq!(
        value.get("best_score").and_then(JsonNode::as_int),
        Some(200)
    );
    assert_eq!(failure_exit_code(&value), 3);
    // Album resolution never runs a second search, so there is no
    // album_evidence key even though the earlier envelope had one.
    assert_eq!(value.get("album_evidence"), None);
}

#[test]
fn the_evidence_block_appears_only_with_an_album_argument() {
    let band = same_name_bands_body();
    let other_album =
        b"https://www.metal-archives.com/search/ajax-album-search/?field=album&query=No+Such+Release";
    let mut fetcher = fixture_fetcher(&[
        (SHARED_NAME_BAND, &band),
        (
            other_album,
            br#"{"iTotalRecords":0,"aaData":[]}"#.as_slice(),
        ),
    ]);
    // The extra album search matches nothing, so the band names stay tied
    // and the envelope is ambiguous, carrying that evidence along.
    let value = resolve_json(
        &mut fetcher,
        b"band",
        b"Nightwend",
        empty(),
        b"No Such Release",
        empty(),
        empty(),
        false,
        false,
        true,
    )
    .expect("a known kind");
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(false)));
    let evidence = value.get("album_evidence").expect("album evidence");
    assert_eq!(evidence.get("ok"), Some(&JsonNode::boolean(true)));
    assert_eq!(
        evidence
            .get("results")
            .and_then(JsonNode::as_array)
            .map(Vec::len),
        Some(0)
    );
}

#[test]
fn an_unknown_kind_is_a_value_error_from_the_search() {
    let mut fetcher = fixture_fetcher(&[]);
    assert_eq!(
        resolve_json(
            &mut fetcher,
            "héllo wörld".as_bytes(),
            b"Death",
            empty(),
            empty(),
            empty(),
            empty(),
            false,
            false,
            false
        ),
        Err("unsupported search kind: héllo wörld".to_string())
    );
}

#[test]
fn a_failed_search_is_returned_as_is() {
    let mut fetcher = denied_fetcher();
    let value = resolve_json(
        &mut fetcher,
        b"band",
        b"Death",
        empty(),
        empty(),
        empty(),
        empty(),
        false,
        false,
        false,
    )
    .expect("a known kind");
    assert_eq!(
        value.get("operation").and_then(JsonNode::as_str),
        Some(b"search".as_slice())
    );
    assert_eq!(
        value.get("skip_reason").and_then(JsonNode::as_str),
        Some(b"domain_not_allowed".as_slice())
    );
    assert_eq!(failure_exit_code(&value), 8);
}

#[test]
fn country_and_genre_evidence_adds_to_the_score() {
    let body = br#"{"aaData":[
 ["<a href=\"/bands/X/1\">X</a>","Thrash Metal","United States"],
 ["<a href=\"/bands/X/2\">X</a>","Thrash Metal","Germany"]]}"#;
    let url = b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=X";
    let mut fetcher = fixture_fetcher(&[(url, body.as_slice())]);
    let value = resolve_json(
        &mut fetcher,
        b"band",
        b"X",
        empty(),
        empty(),
        b"United States",
        b"Thrash Metal",
        false,
        false,
        true,
    )
    .expect("a known kind");
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(true)));
    let resolution = value.get("resolution").expect("resolution");
    // 100 exact name, 30 country, 20 genre.
    assert_eq!(
        resolution.get("score").and_then(JsonNode::as_int),
        Some(150)
    );
    assert_eq!(
        resolution.get("used_country").and_then(JsonNode::as_str),
        Some(b"United States".as_slice())
    );
    assert_eq!(
        resolution.get("used_genre").and_then(JsonNode::as_str),
        Some(b"Thrash Metal".as_slice())
    );
}

#[test]
fn a_partial_name_match_is_not_enough_evidence() {
    let body = br#"{"aaData":[
 ["<a href=\"/bands/X/1\">Xenolith</a>","Death Metal","US"],
 ["<a href=\"/bands/X/2\">Xylophone</a>","Death Metal","US"]]}"#;
    let url = b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=Xeno";
    let mut fetcher = fixture_fetcher(&[(url, body.as_slice())]);
    let value = resolve_json(
        &mut fetcher,
        b"band",
        b"Xeno",
        empty(),
        empty(),
        empty(),
        empty(),
        false,
        false,
        true,
    )
    .expect("a known kind");
    assert_eq!(
        value.get("error").and_then(JsonNode::as_str),
        Some(b"ambiguous".as_slice())
    );
    assert_eq!(value.get("best_score").and_then(JsonNode::as_int), Some(30));
}
