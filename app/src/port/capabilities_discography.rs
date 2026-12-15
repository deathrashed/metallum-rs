//! `discographyJson`: resolve the band, fetch
//! `/band/discography/id/<id>/tab/<category>` and report its releases and rows.

use super::capabilities_rows::{normalized_rows, releases_from_discography};
use super::fetch::Fetcher;
use super::label_section::{identifier_entity, response_envelope};
use super::node::JsonNode;
use super::normalize::to_lower_ascii_bytes;
use super::search::is_true;

const SITE: &[u8] = b"https://www.metal-archives.com";

/// `discographyJson`.
#[expect(
    clippy::too_many_arguments,
    reason = "discographyJson takes the full set of command options"
)]
pub fn discography_json(
    fetcher: &mut Fetcher,
    identifier: &[u8],
    category: &[u8],
    album_evidence: &[u8],
    country: &[u8],
    genre: &[u8],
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
        country,
        genre,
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
                ("operation", JsonNode::string("discography")),
                ("error", JsonNode::string("missing_band_id")),
                ("error_kind", JsonNode::string("resolution")),
                ("retryable", JsonNode::boolean(false)),
            ]));
        }
    };
    let normalized_category = to_lower_ascii_bytes(category);
    if !matches!(
        normalized_category.as_slice(),
        b"all" | b"main" | b"lives" | b"demos" | b"misc"
    ) {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string("discography")),
            (
                "error",
                JsonNode::string("unsupported_discography_category"),
            ),
            ("error_kind", JsonNode::string("input")),
            ("retryable", JsonNode::boolean(false)),
            ("category", JsonNode::string(category)),
        ]));
    }
    let endpoint = discography_endpoint(&band_id, &normalized_category);
    let response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
    if !response.error.is_empty() || response.skipped {
        return Ok(response_envelope(&response, b"discography"));
    }
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("discography")),
        ("band", band),
        ("category", JsonNode::string(&normalized_category)),
        ("url", JsonNode::string(&endpoint)),
        ("cache_hit", JsonNode::boolean(response.cache_hit)),
        (
            "releases",
            releases_from_discography(&response.body, &endpoint),
        ),
        ("rows", normalized_rows(&response.body, &endpoint)),
    ]))
}

/// `"…/band/discography/id/" & id & "/tab/" & category`.
pub fn discography_endpoint(band_id: &[u8], category: &[u8]) -> Vec<u8> {
    let mut endpoint = SITE.to_vec();
    endpoint.extend_from_slice(b"/band/discography/id/");
    endpoint.extend_from_slice(band_id);
    endpoint.extend_from_slice(b"/tab/");
    endpoint.extend_from_slice(category);
    endpoint
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::search_test_support::{denied_fetcher, fixture_fetcher, keys};

    #[test]
    fn the_endpoint_is_built_from_the_id_and_category() {
        assert_eq!(
            discography_endpoint(b"3540574850", b"all"),
            b"https://www.metal-archives.com/band/discography/id/3540574850/tab/all"
        );
        assert_eq!(
            discography_endpoint(b"6795", b"lives"),
            b"https://www.metal-archives.com/band/discography/id/6795/tab/lives"
        );
    }

    #[test]
    fn an_unsupported_category_is_an_input_error() {
        let mut fetcher = fixture_fetcher(&[]);
        let value = discography_json(
            &mut fetcher,
            b"https://www.metal-archives.com/bands/X/1",
            b"Albums",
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
                "error",
                "error_kind",
                "retryable",
                "category"
            ]
        );
        assert_eq!(
            value.get("error").and_then(JsonNode::as_str),
            Some(b"unsupported_discography_category".as_slice())
        );
        assert_eq!(
            value.get("category").and_then(JsonNode::as_str),
            Some(b"Albums".as_slice())
        );
    }

    #[test]
    fn the_category_is_reported_lower_cased() {
        let mut fetcher = denied_fetcher();
        let value = discography_json(
            &mut fetcher,
            b"https://www.metal-archives.com/bands/X/1",
            b"MAIN",
            b"",
            b"",
            b"",
            false,
            false,
            false,
        )
        .expect("an envelope");
        assert_eq!(
            value.get("operation").and_then(JsonNode::as_str),
            Some(b"discography".as_slice())
        );
        assert_eq!(value.get("skipped"), Some(&JsonNode::boolean(true)));
        assert_eq!(
            value.get("skip_reason").and_then(JsonNode::as_str),
            Some(b"domain_not_allowed".as_slice())
        );
    }

    #[test]
    fn a_missing_band_id_is_a_resolution_error() {
        let mut fetcher = fixture_fetcher(&[]);
        let value = discography_json(
            &mut fetcher,
            b"https://www.metal-archives.com/bands/X/",
            b"all",
            b"",
            b"",
            b"",
            false,
            false,
            false,
        )
        .expect("an envelope");
        assert_eq!(
            value.get("error").and_then(JsonNode::as_str),
            Some(b"missing_band_id".as_slice())
        );
        assert_eq!(
            value.get("error_kind").and_then(JsonNode::as_str),
            Some(b"resolution".as_slice())
        );
    }
}
