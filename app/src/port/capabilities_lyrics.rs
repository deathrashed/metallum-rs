//! Lyrics path: `stripHtmlPreservingBreaks`,
//! `lyricsUnavailable` and `lyricsJson` (one track per song, one
//! `ajax-view-lyrics` fetch per lyric id).

use super::fetch::Fetcher;
use super::label_section::{identifier_entity, response_envelope};
use super::node::JsonNode;
use super::parsers_album::parse_album;
use super::search::is_true;

const SITE: &[u8] = b"https://www.metal-archives.com";

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c)
}

/// `re"(?i)<br\s*/?>"` → `"\n"`.
fn replace_breaks(text: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        if text[index] == b'<'
            && index + 3 <= text.len()
            && text[index + 1..index + 3].eq_ignore_ascii_case(b"br")
        {
            let mut end = index + 3;
            while end < text.len() && is_space(text[end]) {
                end += 1;
            }
            if end < text.len() && text[end] == b'/' {
                end += 1;
            }
            if end < text.len() && text[end] == b'>' {
                result.push(b'\n');
                index = end + 1;
                continue;
            }
        }
        result.push(text[index]);
        index += 1;
    }
    result
}

/// `re"(?i)</p\s*>"` → `"\n\n"`.
fn replace_paragraph_ends(text: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        if text[index] == b'<'
            && index + 3 <= text.len()
            && text[index + 1] == b'/'
            && text[index + 2].eq_ignore_ascii_case(&b'p')
        {
            let mut end = index + 3;
            while end < text.len() && is_space(text[end]) {
                end += 1;
            }
            if end < text.len() && text[end] == b'>' {
                result.extend_from_slice(b"\n\n");
                index = end + 1;
                continue;
            }
        }
        result.push(text[index]);
        index += 1;
    }
    result
}

/// Where the byte substring starts in `haystack`, if anywhere.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .find(|&start| &haystack[start..start + needle.len()] == needle)
}

/// `re"(?s)<script.*?</script>"` → `""` (case sensitive, like PCRE).
fn remove_blocks(text: &[u8], open: &[u8], close: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        if text[index..].starts_with(open)
            && let Some(offset) = find(&text[index + open.len()..], close)
        {
            index += open.len() + offset + close.len();
            continue;
        }
        result.push(text[index]);
        index += 1;
    }
    result
}

/// `re"<[^>]+>"` → `""`.
fn remove_tags(text: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        if text[index] == b'<'
            && let Some(offset) = find(&text[index + 1..], b">")
        {
            let close = index + 1 + offset;
            if close > index + 1 {
                index = close + 1;
                continue;
            }
        }
        result.push(text[index]);
        index += 1;
    }
    result
}

fn replace_literal(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        if text[index..].starts_with(from) {
            result.extend_from_slice(to);
            index += from.len();
            continue;
        }
        result.push(text[index]);
        index += 1;
    }
    result
}

/// `stripHtmlPreservingBreaks`: the legacy `clean_lyrics` presentation.
pub fn strip_html_preserving_breaks(value: &[u8]) -> Vec<u8> {
    let mut text = replace_breaks(value);
    text = replace_paragraph_ends(&text);
    text = remove_blocks(&text, b"<script", b"</script>");
    text = remove_blocks(&text, b"<style", b"</style>");
    text = remove_tags(&text);
    for (from, to) in [
        (b"&nbsp;".as_slice(), b" ".as_slice()),
        (b"&amp;", b"&"),
        (b"&quot;", b"\""),
        (b"&#039;", b"'"),
        (b"&apos;", b"'"),
        (b"&lt;", b"<"),
        (b"&gt;", b">"),
    ] {
        text = replace_literal(&text, from, to);
    }
    // Each line ends with `<br />` + CRLF (two newlines); stanza breaks carry
    // three or more. Normalize the newlines first, then collapse.
    let mut normalized = replace_literal(&text, b"\r\n", b"\n");
    normalized = replace_literal(&normalized, b"\r", b"\n");
    let mut collapsed = Vec::with_capacity(normalized.len());
    let mut index = 0;
    while index < normalized.len() {
        if normalized[index] == b'\n' {
            let start = index;
            while index < normalized.len() && normalized[index] == b'\n' {
                index += 1;
            }
            if index - start >= 3 {
                collapsed.push(0u8);
            } else {
                collapsed.extend_from_slice(&normalized[start..index]);
            }
            continue;
        }
        collapsed.push(normalized[index]);
        index += 1;
    }
    let mut collapsed = replace_literal(&collapsed, b"\n\n", b"\n");
    collapsed = replace_literal(&collapsed, b"\x00", b"\n\n");
    let mut lines: Vec<Vec<u8>> = Vec::new();
    let mut previous_blank = false;
    for raw in collapsed.split(|&byte| byte == b'\n') {
        let line = super::dom::strip(raw);
        if line.is_empty() {
            if !lines.is_empty() && !previous_blank {
                lines.push(Vec::new());
            }
            previous_blank = true;
        } else {
            lines.push(line.to_vec());
            previous_blank = false;
        }
    }
    while lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }
    lines.join(&b'\n')
}

/// `lyricsUnavailable`.
pub fn lyrics_unavailable(value: &[u8]) -> bool {
    let normalized = super::normalize::to_lower_ascii_bytes(super::dom::strip(value));
    normalized.is_empty()
        || super::dom::contains(&normalized, b"lyrics are not available")
        || normalized.as_slice() == b"(lyrics not available)"
        || normalized.as_slice() == b"lyrics not available"
}

/// `lyricsJson`.
pub fn lyrics_json(
    fetcher: &mut Fetcher,
    identifier: &[u8],
    artist: &[u8],
    dry_run: bool,
    refresh: bool,
    no_cache: bool,
) -> Result<JsonNode, String> {
    let resolved = identifier_entity(
        fetcher, b"album", identifier, artist, b"", b"", b"", dry_run, refresh, no_cache,
    )?;
    if !is_true(&resolved, "ok") {
        return Ok(resolved);
    }
    let album = resolved.get("entity").cloned().unwrap_or(JsonNode::Null);
    let album_url = match album.get("url").and_then(JsonNode::as_str) {
        Some(url) if !url.is_empty() => url.to_vec(),
        _ => {
            return Ok(JsonNode::object(vec![
                ("ok", JsonNode::boolean(false)),
                ("operation", JsonNode::string("lyrics")),
                ("error", JsonNode::string("missing_album_url")),
                ("error_kind", JsonNode::string("resolution")),
                ("retryable", JsonNode::boolean(false)),
            ]));
        }
    };
    let album_response = fetcher.fetch_url(&album_url, dry_run, refresh, no_cache);
    if !album_response.error.is_empty() || album_response.skipped {
        return Ok(response_envelope(&album_response, b"lyrics"));
    }
    let parsed = parse_album(&album_response.body, &album_response.effective_url);
    let mut tracks: Vec<JsonNode> = Vec::new();
    let songs = parsed
        .field(b"songs")
        .map(|field| field.value.clone())
        .filter(JsonNode::is_array);
    if let Some(JsonNode::Array(songs)) = songs {
        for song in &songs {
            let mut track = JsonNode::object(Vec::new());
            if let Some(fields) = song.as_object() {
                for (key, value) in fields {
                    track.set(key, value.clone());
                }
            }
            let lyric_id = song
                .get("lyric_id")
                .and_then(JsonNode::as_str)
                .unwrap_or(b"")
                .to_vec();
            if lyric_id.is_empty() {
                track.set(b"lyrics", JsonNode::Null);
                track.set(b"lyrics_available", JsonNode::boolean(false));
            } else {
                let mut endpoint = SITE.to_vec();
                endpoint.extend_from_slice(b"/release/ajax-view-lyrics/id/");
                endpoint.extend_from_slice(&lyric_id);
                let lyric_response = fetcher.fetch_url(&endpoint, dry_run, refresh, no_cache);
                if !lyric_response.error.is_empty() || lyric_response.skipped {
                    track.set(b"lyrics", JsonNode::Null);
                    track.set(b"lyrics_available", JsonNode::boolean(false));
                    track.set(
                        b"lyrics_error",
                        response_envelope(&lyric_response, b"lyrics_track"),
                    );
                } else {
                    let cleaned = strip_html_preserving_breaks(&lyric_response.body);
                    let unavailable = lyrics_unavailable(&cleaned);
                    track.set(
                        b"lyrics",
                        if unavailable {
                            JsonNode::Null
                        } else {
                            JsonNode::string(&cleaned)
                        },
                    );
                    track.set(b"lyrics_available", JsonNode::boolean(!unavailable));
                    track.set(
                        b"lyrics_cache_hit",
                        JsonNode::boolean(lyric_response.cache_hit),
                    );
                }
            }
            tracks.push(track);
        }
    }
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("lyrics")),
        ("album", album),
        (
            "album_cache_hit",
            JsonNode::boolean(album_response.cache_hit),
        ),
        ("tracks", JsonNode::array(tracks)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::search_test_support::denied_fetcher;

    #[test]
    fn breaks_become_newlines_and_tags_disappear() {
        assert_eq!(strip_html_preserving_breaks(b"a<br />b"), b"a\nb");
        assert_eq!(strip_html_preserving_breaks(b"a<BR>b"), b"a\nb");
        assert_eq!(strip_html_preserving_breaks(b"a<br/>b"), b"a\nb");
        // The `\n\n` a paragraph end adds is then collapsed by the `\n\n` -> `\n` rule.
        assert_eq!(strip_html_preserving_breaks(b"a</p>b"), b"a\nb".to_vec());
        assert_eq!(strip_html_preserving_breaks(b"a<p>b"), b"ab".to_vec());
        assert_eq!(strip_html_preserving_breaks(b"a</P >b"), b"a\nb".to_vec());
        assert_eq!(strip_html_preserving_breaks(b"<b>x</b>"), b"x".to_vec());
        assert_eq!(strip_html_preserving_breaks(b"a<b"), b"a<b".to_vec());
        assert_eq!(strip_html_preserving_breaks(b"a<>b"), b"a<>b".to_vec());
    }

    #[test]
    fn script_and_style_blocks_are_dropped() {
        assert_eq!(
            strip_html_preserving_breaks(b"x<script>var a = 1;</script>y"),
            b"xy".to_vec()
        );
        assert_eq!(
            strip_html_preserving_breaks(b"x<SCRIPT>a</SCRIPT>y"),
            b"xay".to_vec()
        );
        assert_eq!(
            strip_html_preserving_breaks(b"x<style>p{}</style>y"),
            b"xy".to_vec()
        );
    }

    #[test]
    fn entities_are_decoded_after_tag_removal() {
        assert_eq!(
            strip_html_preserving_breaks(b"a&nbsp;b&amp;c&quot;d&#039;e&apos;f&lt;g&gt;h"),
            b"a b&c\"d'e'f<g>h".to_vec()
        );
    }

    #[test]
    fn stanza_breaks_collapse_to_one_blank_line() {
        // Each source line ends with `<br />` + CRLF: two newlines become one.
        let source = b"one<br />\r\ntwo<br />\r\n\r\nthree<br />\r\n";
        assert_eq!(
            strip_html_preserving_breaks(source),
            b"one\ntwo\n\nthree".to_vec()
        );
        let stanza = b"one<br />\r\n<br />\r\n<br />\r\ntwo";
        assert_eq!(strip_html_preserving_breaks(stanza), b"one\n\ntwo".to_vec());
    }

    #[test]
    fn leading_and_trailing_blank_lines_are_trimmed() {
        assert_eq!(
            strip_html_preserving_breaks(b"\n\n  a  \n\n b \n\n\n"),
            b"a\nb".to_vec()
        );
        assert_eq!(strip_html_preserving_breaks(b""), Vec::<u8>::new());
        assert_eq!(strip_html_preserving_breaks(b"   "), Vec::<u8>::new());
    }

    #[test]
    fn unavailable_markers_are_recognized() {
        assert!(lyrics_unavailable(b""));
        assert!(lyrics_unavailable(b"   "));
        assert!(lyrics_unavailable(
            b"Lyrics are not available for this song"
        ));
        assert!(lyrics_unavailable(b"(Lyrics not available)"));
        assert!(lyrics_unavailable(b"  LYRICS NOT AVAILABLE "));
        assert!(!lyrics_unavailable(b"some lyrics"));
    }

    #[test]
    fn a_denied_album_url_comes_back_as_the_response_envelope() {
        let mut fetcher = denied_fetcher();
        let value = lyrics_json(
            &mut fetcher,
            b"https://www.metal-archives.com/albums/X/Y/1",
            b"",
            false,
            false,
            false,
        )
        .expect("an envelope");
        assert_eq!(
            value.get("operation").and_then(JsonNode::as_str),
            Some(b"lyrics".as_slice())
        );
        assert_eq!(
            value.get("skip_reason").and_then(JsonNode::as_str),
            Some(b"domain_not_allowed".as_slice())
        );
    }
}
