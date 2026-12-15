//! The capability commands, split so every file stays
//! under the 500-line budget:
//!
//! - `capabilities_rows.rs`: `normalizedRows`, `releasesFromDiscography`,
//!   `embeddedEndpoint`, `remoteJsonError`;
//! - `capabilities_discography.rs`: `discographyJson`;
//! - `capabilities_lyrics.rs`: `stripHtmlPreservingBreaks`, `lyricsUnavailable`,
//!   `lyricsJson`;
//! - `capabilities_media.rs`: `mediaContentValid`, `downloadRecord`,
//!   `mediaJson`;
//! - `capabilities_section.rs`: `bandSectionJson`, `genreBrowseJson`;
//! - this file: `everythingJson`.
//!
//! `responseEnvelope`, `identifierEntity`, `remoteJsonRows` and
//! `normalizedLinks` already live in `label_section.rs`, and
//! `canonicalGenres` in `commands.rs` (`genres`).
//!
//! Every fetch goes through the shared `Fetcher`; `media` downloads go through
//! `fetch_download::download_url`, i.e. the same `curl` invocation as
//! `runCurlToFile`, so a dead proxy records the same transport failure.

use super::capabilities_discography::discography_json;
use super::capabilities_lyrics::lyrics_json;
use super::capabilities_media::media_json;
use super::capabilities_section::band_section_json;
use super::entity_types::entity_json;
use super::fetch::Fetcher;
use super::label_section::{identifier_entity, response_envelope};
use super::node::JsonNode;
use super::normalize::to_lower_ascii_bytes;
use super::parsers::parse_page;
use super::search::is_true;

/// The `KeyError` `node[key]` raises for a missing field.
fn missing_key(key: &str) -> String {
    format!("key not found: {key}")
}

/// `everythingJson`: every parseable tab/field for one page type in a single
/// payload (a band adds discography, reviews, similar, links and media; an
/// album adds lyrics and media).
#[expect(
    clippy::too_many_arguments,
    reason = "everythingJson takes the full set of command options"
)]
pub fn everything_json(
    fetcher: &mut Fetcher,
    page_kind: &[u8],
    identifier: &[u8],
    artist: &[u8],
    album: &[u8],
    country: &[u8],
    genre: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    let kind = to_lower_ascii_bytes(page_kind);
    let search_kind: Vec<u8> = match kind.as_slice() {
        b"band" | b"artist" => b"band".to_vec(),
        b"album" => b"album".to_vec(),
        b"label" => b"label".to_vec(),
        b"member" | b"person" => b"member".to_vec(),
        _ => kind.clone(),
    };
    let resolved = identifier_entity(
        fetcher,
        &search_kind,
        identifier,
        artist,
        album,
        country,
        genre,
        dry_run,
        refresh,
        no_cache,
    )?;
    if !is_true(&resolved, "ok") {
        return Ok(resolved);
    }
    let entity_url = match resolved
        .get("entity")
        .and_then(|entity| entity.get("url"))
        .and_then(JsonNode::as_str)
    {
        Some(url) => url.to_vec(),
        None => return Err(missing_key("url")),
    };
    let response = fetcher.fetch_url(&entity_url, dry_run, refresh, no_cache);
    let mut operation = b"everything_".to_vec();
    operation.extend_from_slice(&kind);
    if !response.error.is_empty() || response.skipped {
        let mut result = response_envelope(&response, b"everything");
        result.set(b"operation", JsonNode::string(&operation));
        return Ok(result);
    }
    let page_type: &[u8] = match kind.as_slice() {
        b"band" | b"artist" => b"artist",
        b"member" | b"person" => b"member",
        _ => kind.as_slice(),
    };
    let entity = parse_page(&response.body, &response.effective_url, page_type)?;
    let mut result = JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string(&operation)),
        ("entity", entity_json(&entity)),
        ("fetch", response_envelope(&response, b"fetch")),
    ]);
    if kind == b"band" || kind == b"artist" {
        let discography = discography_json(
            fetcher,
            &entity_url,
            b"all",
            b"",
            b"",
            b"",
            dry_run,
            refresh,
            no_cache,
        )?;
        if is_true(&discography, "ok") {
            result.set(b"discography", discography);
        }
        for section in [b"reviews".as_slice(), b"similar", b"links"] {
            let section_json = band_section_json(
                fetcher,
                section,
                &entity_url,
                b"",
                dry_run,
                refresh,
                no_cache,
            )?;
            if is_true(&section_json, "ok") {
                result.set(section, section_json);
            }
        }
        let media = media_json(
            fetcher,
            b"band",
            &entity_url,
            b"",
            b"",
            b"",
            b"",
            b"",
            dry_run,
            refresh,
            no_cache,
        )?;
        if is_true(&media, "ok") {
            result.set(b"media", media);
        }
    } else if kind == b"album" {
        let lyrics = lyrics_json(fetcher, &entity_url, artist, dry_run, refresh, no_cache)?;
        if is_true(&lyrics, "ok") {
            result.set(b"lyrics", lyrics);
        }
        let media = media_json(
            fetcher,
            b"album",
            &entity_url,
            artist,
            b"",
            b"",
            b"",
            b"",
            dry_run,
            refresh,
            no_cache,
        )?;
        if is_true(&media, "ok") {
            result.set(b"media", media);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::search_test_support::{denied_fetcher, keys};

    #[test]
    fn an_unsupported_kind_goes_through_resolve_and_fails_as_cli() {
        // `resolveJson` -> `searchJson` rejects the kind with a ValueError,
        // which the CLI turns into the `cli` error envelope (exit 2).
        let mut fetcher = denied_fetcher();
        assert_eq!(
            everything_json(
                &mut fetcher,
                b"planet",
                b"x",
                b"",
                b"",
                b"",
                b"",
                false,
                false,
                false
            ),
            Err("unsupported search kind: planet".to_string())
        );
    }

    #[test]
    fn a_denied_search_is_answered_with_the_resolve_envelope() {
        let mut fetcher = denied_fetcher();
        let value = everything_json(
            &mut fetcher,
            b"member",
            b"someone",
            b"",
            b"",
            b"",
            b"",
            false,
            false,
            false,
        )
        .expect("an envelope");
        assert_eq!(value.get("ok"), Some(&JsonNode::boolean(false)));
        // A search that never ran comes back as the search envelope untouched.
        assert_eq!(
            value.get("operation").and_then(JsonNode::as_str),
            Some(b"search".as_slice())
        );
        assert_eq!(
            value.get("skip_reason").and_then(JsonNode::as_str),
            Some(b"domain_not_allowed".as_slice())
        );
    }

    #[test]
    fn a_denied_identifier_url_reports_the_fetch_envelope_renamed() {
        let mut fetcher = denied_fetcher();
        let value = everything_json(
            &mut fetcher,
            b"BAND",
            b"https://www.metal-archives.com/bands/X/1",
            b"",
            b"",
            b"",
            b"",
            false,
            false,
            false,
        )
        .expect("an envelope");
        assert_eq!(
            keys(&value),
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
                "retryable"
            ]
        );
        assert_eq!(
            value.get("operation").and_then(JsonNode::as_str),
            Some(b"everything_band".as_slice())
        );
        assert_eq!(
            value.get("skip_reason").and_then(JsonNode::as_str),
            Some(b"domain_not_allowed".as_slice())
        );
    }

    #[test]
    fn a_dry_run_band_answers_the_skip_envelope() {
        let mut fetcher = crate::port::search_test_support::fixture_fetcher(&[]);
        let value = everything_json(
            &mut fetcher,
            b"band",
            b"https://www.metal-archives.com/bands/X/1",
            b"",
            b"",
            b"",
            b"",
            true,
            false,
            false,
        )
        .expect("an envelope");
        assert_eq!(
            value.get("operation").and_then(JsonNode::as_str),
            Some(b"everything_band".as_slice())
        );
        assert_eq!(
            value.get("skip_reason").and_then(JsonNode::as_str),
            Some(b"dry_run".as_slice())
        );
    }
}
