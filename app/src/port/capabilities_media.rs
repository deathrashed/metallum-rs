//! Media path: `mediaContentValid`, `downloadRecord` and
//! `mediaJson`. Downloads go through `fetch_download::download_url`, i.e. the
//! same `curl` invocation as the rest of the transport, so a dead proxy fails
//! them the same way.

use super::entity_types::ParsedEntity;
use super::fetch::Fetcher;
use super::fetch_download::{download_url, path_from_bytes};
use super::label_section::{identifier_entity, response_envelope};
use super::node::JsonNode;
use super::normalize::to_lower_ascii_bytes;
use super::parsers::parse_page;
use super::search::is_true;

/// `fieldString`: a `JString` field's value, else `""`.
pub fn field_string(entity: &ParsedEntity, key: &[u8]) -> Vec<u8> {
    match entity.field(key) {
        Some(field) => field.value.as_str().unwrap_or(b"").to_vec(),
        None => Vec::new(),
    }
}

/// `mediaContentValid`: the payload's magic bytes must agree with an
/// `image/*` content type.
pub fn media_content_valid(path: &[u8], content_type: &[u8]) -> bool {
    let target = path_from_bytes(path);
    if !target.is_file() {
        return false;
    }
    let Ok(payload) = std::fs::read(&target) else {
        return false;
    };
    let normalized_type = to_lower_ascii_bytes(content_type);
    let jpeg = payload.len() >= 3 && payload[0] == 0xff && payload[1] == 0xd8 && payload[2] == 0xff;
    let png = payload.len() >= 8
        && payload[0] == 0x89
        && &payload[1..4] == b"PNG"
        && payload[4] == 0x0d
        && payload[5] == 0x0a
        && payload[6] == 0x1a
        && payload[7] == 0x0a;
    let gif = payload.len() >= 6 && (&payload[0..6] == b"GIF87a" || &payload[0..6] == b"GIF89a");
    let webp = payload.len() >= 12 && &payload[0..4] == b"RIFF" && &payload[8..12] == b"WEBP";
    let lowered = to_lower_ascii_bytes(&payload);
    let svg = normalized_type.starts_with(b"image/svg+xml")
        && super::dom::contains(&lowered, b"<svg")
        && !super::dom::contains(&lowered, b"<html");
    normalized_type.starts_with(b"image/") && (jpeg || png || gif || webp || svg)
}

/// `downloadRecord`: one media file, plus the `kind`/`destination` labels and
/// the payload check that can still turn it into a failure.
pub fn download_record(
    fetcher: &mut Fetcher,
    url: &[u8],
    destination: &[u8],
    label: &[u8],
    dry_run: bool,
) -> JsonNode {
    if url.is_empty() {
        return JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("kind", JsonNode::string(label)),
            ("error", JsonNode::string("not_available")),
            ("error_kind", JsonNode::string("media")),
            ("retryable", JsonNode::boolean(false)),
        ]);
    }
    let response = download_url(fetcher, url, destination, dry_run, true);
    let mut result = response_envelope(&response, b"media_download");
    result.set(b"kind", JsonNode::string(label));
    result.set(b"destination", JsonNode::string(destination));
    if is_true(&result, "ok") && !media_content_valid(destination, &response.content_type) {
        let target = path_from_bytes(destination);
        if target.is_file() {
            let _ = std::fs::remove_file(&target);
        }
        result.set(b"ok", JsonNode::boolean(false));
        let lowered = to_lower_ascii_bytes(&response.content_type);
        result.set(
            b"error",
            JsonNode::string(if lowered.starts_with(b"image/") {
                "invalid_image_payload"
            } else {
                "unexpected_content_type"
            }),
        );
        result.set(b"error_kind", JsonNode::string("media"));
        result.set(b"retryable", JsonNode::boolean(false));
    }
    result
}

/// `mediaJson`.
#[expect(
    clippy::too_many_arguments,
    reason = "mediaJson takes the full set of command options"
)]
pub fn media_json(
    fetcher: &mut Fetcher,
    kind: &[u8],
    identifier: &[u8],
    artist: &[u8],
    album_evidence: &[u8],
    logo_destination: &[u8],
    photo_destination: &[u8],
    cover_destination: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    let normalized_kind = to_lower_ascii_bytes(kind);
    if !matches!(normalized_kind.as_slice(), b"band" | b"album") {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string("media")),
            ("error", JsonNode::string("unsupported_media_kind")),
            ("error_kind", JsonNode::string("input")),
            ("retryable", JsonNode::boolean(false)),
        ]));
    }
    let resolved = identifier_entity(
        fetcher,
        &normalized_kind,
        identifier,
        artist,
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
    let target = resolved.get("entity").cloned().unwrap_or(JsonNode::Null);
    let entity_url = match target.get("url").and_then(JsonNode::as_str) {
        Some(url) if !url.is_empty() => url.to_vec(),
        _ => {
            return Ok(JsonNode::object(vec![
                ("ok", JsonNode::boolean(false)),
                ("operation", JsonNode::string("media")),
                ("error", JsonNode::string("missing_entity_url")),
                ("error_kind", JsonNode::string("resolution")),
                ("retryable", JsonNode::boolean(false)),
            ]));
        }
    };
    let page_response = fetcher.fetch_url(&entity_url, dry_run, refresh, no_cache);
    if !page_response.error.is_empty() || page_response.skipped {
        return Ok(response_envelope(&page_response, b"media"));
    }
    let page_type: &[u8] = if normalized_kind == b"band" {
        b"artist"
    } else {
        b"album"
    };
    let parsed = parse_page(&page_response.body, &page_response.effective_url, page_type)?;
    let is_band = normalized_kind == b"band";
    let logo_url = if is_band {
        field_string(&parsed, b"logo_url")
    } else {
        Vec::new()
    };
    let photo_url = if is_band {
        field_string(&parsed, b"photo_url")
    } else {
        Vec::new()
    };
    let cover_url = if is_band {
        Vec::new()
    } else {
        field_string(&parsed, b"cover_url")
    };
    let mut downloads: Vec<JsonNode> = Vec::new();
    if !logo_destination.is_empty() {
        downloads.push(download_record(
            fetcher,
            &logo_url,
            logo_destination,
            b"logo",
            dry_run,
        ));
    }
    if !photo_destination.is_empty() {
        downloads.push(download_record(
            fetcher,
            &photo_url,
            photo_destination,
            b"photo",
            dry_run,
        ));
    }
    if !cover_destination.is_empty() {
        downloads.push(download_record(
            fetcher,
            &cover_url,
            cover_destination,
            b"cover",
            dry_run,
        ));
    }
    let mut ok = true;
    for item in &downloads {
        let dry_run_skip = matches!(item.get("skipped"), Some(JsonNode::Bool(true)))
            && item.get("skip_reason").and_then(JsonNode::as_str) == Some(b"dry_run".as_slice());
        if item.get("ok") == Some(&JsonNode::boolean(false)) && !dry_run_skip {
            ok = false;
        }
    }
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(ok)),
        ("operation", JsonNode::string("media")),
        ("kind", JsonNode::string(&normalized_kind)),
        ("entity", target),
        ("page_cache_hit", JsonNode::boolean(page_response.cache_hit)),
        ("logo_url", JsonNode::string(&logo_url)),
        ("photo_url", JsonNode::string(&photo_url)),
        ("cover_url", JsonNode::string(&cover_url)),
        ("downloads", JsonNode::array(downloads)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(name: &str, bytes: &[u8]) -> Vec<u8> {
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, bytes).expect("a scratch file");
        path.to_string_lossy().into_owned().into_bytes()
    }

    #[test]
    fn image_payloads_are_checked_against_the_content_type() {
        let jpeg = write("metallum-media-test.jpg", &[0xff, 0xd8, 0xff, 0x00]);
        assert!(media_content_valid(&jpeg, b"image/jpeg"));
        assert!(!media_content_valid(&jpeg, b"text/html"));
        let png = write(
            "metallum-media-test.png",
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a],
        );
        assert!(media_content_valid(&png, b"IMAGE/PNG"));
        let gif = write("metallum-media-test.gif", b"GIF89a....");
        assert!(media_content_valid(&gif, b"image/gif"));
        let webp = write("metallum-media-test.webp", b"RIFF0000WEBP");
        assert!(media_content_valid(&webp, b"image/webp"));
        let svg = write("metallum-media-test.svg", b"<svg xmlns=\"x\"></svg>");
        assert!(media_content_valid(&svg, b"image/svg+xml; charset=utf-8"));
        assert!(!media_content_valid(&svg, b"image/png"));
        let html = write("metallum-media-test.html", b"<html><svg></svg></html>");
        assert!(!media_content_valid(&html, b"image/svg+xml"));
        assert!(!media_content_valid(
            b"/nonexistent/metallum-media",
            b"image/png"
        ));
        for name in [
            "metallum-media-test.jpg",
            "metallum-media-test.png",
            "metallum-media-test.gif",
            "metallum-media-test.webp",
            "metallum-media-test.svg",
            "metallum-media-test.html",
        ] {
            let _ = std::fs::remove_file(std::env::temp_dir().join(name));
        }
    }

    #[test]
    fn a_missing_url_is_not_available() {
        let mut fetcher = crate::port::search_test_support::fixture_fetcher(&[]);
        let record = download_record(&mut fetcher, b"", b"/tmp/logo.png", b"logo", false);
        let keys = crate::port::search_test_support::keys(&record);
        assert_eq!(keys, ["ok", "kind", "error", "error_kind", "retryable"]);
        assert_eq!(
            record.get("error").and_then(JsonNode::as_str),
            Some(b"not_available".as_slice())
        );
        assert_eq!(
            record.get("kind").and_then(JsonNode::as_str),
            Some(b"logo".as_slice())
        );
    }

    #[test]
    fn a_dry_run_download_is_skipped_and_still_ok() {
        let mut fetcher = crate::port::search_test_support::fixture_fetcher(&[]);
        let record = download_record(
            &mut fetcher,
            b"https://www.metal-archives.com/images/1.jpg",
            b"/tmp/logo.png",
            b"logo",
            true,
        );
        assert_eq!(record.get("ok"), Some(&JsonNode::boolean(false)));
        assert_eq!(
            record.get("skip_reason").and_then(JsonNode::as_str),
            Some(b"dry_run".as_slice())
        );
        assert_eq!(
            record.get("destination").and_then(JsonNode::as_str),
            Some(b"/tmp/logo.png".as_slice())
        );
        assert_eq!(
            record.get("kind").and_then(JsonNode::as_str),
            Some(b"logo".as_slice())
        );
    }

    #[test]
    fn a_payload_that_is_not_an_image_turns_a_download_into_a_media_error() {
        let mut fetcher = crate::port::search_test_support::fixture_fetcher(&[(
            b"https://www.metal-archives.com/images/not-an-image.jpg",
            b"<html>not an image</html>",
        )]);
        let destination = std::env::temp_dir().join("metallum-media-test-download.jpg");
        let bytes = destination.to_string_lossy().into_owned().into_bytes();
        let record = download_record(
            &mut fetcher,
            b"https://www.metal-archives.com/images/not-an-image.jpg",
            &bytes,
            b"logo",
            false,
        );
        assert_eq!(record.get("ok"), Some(&JsonNode::boolean(false)));
        // The fixture transport answers `text/html`, so the content type is the
        // first thing that fails.
        assert_eq!(
            record.get("error").and_then(JsonNode::as_str),
            Some(b"unexpected_content_type".as_slice())
        );
        assert_eq!(
            record.get("error_kind").and_then(JsonNode::as_str),
            Some(b"media".as_slice())
        );
        assert_eq!(record.get("retryable"), Some(&JsonNode::boolean(false)));
        assert!(!destination.is_file());

        // An `image/*` content type with a bad payload reports the payload.
        let image = std::env::temp_dir().join("metallum-media-test-payload.png");
        std::fs::write(&image, b"not a png").expect("a scratch file");
        assert!(!media_content_valid(
            image.to_string_lossy().as_bytes(),
            b"image/png"
        ));
        let _ = std::fs::remove_file(&image);
    }

    #[test]
    fn a_download_record_keeps_the_envelope_key_order() {
        let mut fetcher = crate::port::search_test_support::fixture_fetcher(&[]);
        let record = download_record(
            &mut fetcher,
            b"https://www.metal-archives.com/images/x.jpg",
            b"/tmp/x.jpg",
            b"cover",
            true,
        );
        assert_eq!(
            crate::port::search_test_support::keys(&record),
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
                "kind",
                "destination"
            ]
        );
        assert_eq!(
            record.get("operation").and_then(JsonNode::as_str),
            Some(b"media_download".as_slice())
        );
    }

    #[test]
    fn an_unsupported_kind_is_an_input_error() {
        let mut fetcher = crate::port::search_test_support::fixture_fetcher(&[]);
        let value = media_json(
            &mut fetcher,
            b"Label",
            b"x",
            b"",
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
            value.get("error").and_then(JsonNode::as_str),
            Some(b"unsupported_media_kind".as_slice())
        );
        assert_eq!(
            value.get("error_kind").and_then(JsonNode::as_str),
            Some(b"input".as_slice())
        );
    }
}
