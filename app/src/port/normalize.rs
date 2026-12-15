//! URL, key and text normalization over byte strings.
//!
//! Includes the URI parse/serialize subset that `canonicalizeUrl` uses.

#![cfg_attr(
    not(test),
    expect(dead_code, reason = "some helpers are only used by tests")
)]

use sha1::{Digest, Sha1};

const ASCII_WHITESPACE: [u8; 6] = [b' ', b'\t', b'\n', b'\r', 0x0b, 0x0c];

fn strip_whitespace(value: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = value.len();
    while start < end && ASCII_WHITESPACE.contains(&value[start]) {
        start += 1;
    }
    while end > start && ASCII_WHITESPACE.contains(&value[end - 1]) {
        end -= 1;
    }
    &value[start..end]
}

fn replace_all(haystack: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return haystack.to_vec();
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut index = 0;
    while index < haystack.len() {
        if haystack[index..].starts_with(needle) {
            out.extend_from_slice(with);
            index += needle.len();
        } else {
            out.push(haystack[index]);
            index += 1;
        }
    }
    out
}

pub fn clean_text(value: &[u8]) -> Vec<u8> {
    let value = replace_all(value, "\u{a0}".as_bytes(), b" ");
    let value = replace_all(&value, b"&nbsp;", b" ");
    let value = replace_all(&value, b"&nbsp", b" ");
    let mut out = Vec::with_capacity(value.len());
    let mut pending_space = false;
    for &byte in &value {
        if ASCII_WHITESPACE.contains(&byte) {
            pending_space = true;
        } else {
            if pending_space && !out.is_empty() {
                out.push(b' ');
            }
            pending_space = false;
            out.push(byte);
        }
    }
    out
}

pub fn to_lower_ascii_bytes(value: &[u8]) -> Vec<u8> {
    value.iter().map(u8::to_ascii_lowercase).collect()
}

pub fn page_type_from_url(url: &[u8]) -> &'static str {
    let lower = to_lower_ascii_bytes(url);
    let contains = |needle: &[u8]| -> bool {
        if needle.is_empty() {
            return true;
        }
        lower.windows(needle.len()).any(|window| window == needle)
    };
    if contains(b"/bands/") || contains(b"/band/") {
        return "artist";
    }
    if contains(b"/albums/") || contains(b"/album/") {
        return "album";
    }
    if contains(b"/labels/") || contains(b"/label/") {
        return "label";
    }
    if contains(b"/members/") || contains(b"/member/") || contains(b"/artist/") {
        return "member";
    }
    if contains(b"/browse/") || contains(b"/lists/") {
        return "browse";
    }
    "unknown"
}

pub fn normalized_key(label: &[u8]) -> Vec<u8> {
    let clean = to_lower_ascii_bytes(&clean_text(label));
    let mut out = Vec::with_capacity(clean.len());
    let mut pending_underscore = false;
    for &byte in &clean {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() {
            if pending_underscore && !out.is_empty() {
                out.push(b'_');
            }
            pending_underscore = false;
            out.push(byte);
        } else {
            pending_underscore = true;
        }
    }
    out
}

pub fn explicit_year(value: &[u8]) -> Vec<u8> {
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut index = 0;
    while index + 4 <= value.len() {
        let candidate = &value[index..index + 4];
        let years = (candidate[0] == b'1' && (b'5'..=b'9').contains(&candidate[1]))
            || (candidate[0] == b'2' && (b'0'..=b'1').contains(&candidate[1]));
        if years
            && candidate[2].is_ascii_digit()
            && candidate[3].is_ascii_digit()
            && (index == 0 || !is_word(value[index - 1]))
            && (index + 4 == value.len() || !is_word(value[index + 4]))
        {
            return candidate.to_vec();
        }
        index += 1;
    }
    Vec::new()
}

pub fn content_hash(value: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(value);
    let digest = hasher.finalize();
    digest
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<String>()
}

/// The parts of a URI. `fetch` reads the parts directly (`parseUri`), so the
/// fields are crate-visible.
#[derive(Default, Clone)]
pub struct Uri {
    pub scheme: Vec<u8>,
    pub username: Vec<u8>,
    pub password: Vec<u8>,
    pub hostname: Vec<u8>,
    pub port: Vec<u8>,
    pub path: Vec<u8>,
    pub query: Vec<u8>,
    pub anchor: Vec<u8>,
    pub is_ipv6: bool,
    pub opaque: bool,
}

fn is_scheme_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')
}

fn parse_until(value: &[u8], index: &mut usize, stop: &[u8], out: &mut Vec<u8>) {
    while *index < value.len() && !stop.contains(&value[*index]) {
        out.push(value[*index]);
        *index += 1;
    }
}

fn parse_authority(authority: &[u8], result: &mut Uri) {
    let mut index = 0;
    let mut in_port = false;
    let mut in_ipv6 = false;
    while index < authority.len() {
        match authority[index] {
            b'@' => {
                std::mem::swap(&mut result.password, &mut result.port);
                result.port.clear();
                std::mem::swap(&mut result.username, &mut result.hostname);
                result.hostname.clear();
                in_port = false;
            }
            b':' => {
                if in_ipv6 {
                    result.hostname.push(authority[index]);
                } else {
                    in_port = true;
                }
            }
            b'[' => {
                in_ipv6 = true;
                result.is_ipv6 = true;
            }
            b']' => in_ipv6 = false,
            byte => {
                if in_port {
                    result.port.push(byte);
                } else {
                    result.hostname.push(byte);
                }
            }
        }
        index += 1;
    }
}

fn parse_path(uri: &[u8], index: &mut usize, result: &mut Uri) {
    parse_until(uri, index, b"?#", &mut result.path);

    if result.scheme.eq_ignore_ascii_case(b"mailto") {
        parse_authority(&result.path.clone(), result);
        result.path.clear();
    }

    if *index < uri.len() && uri[*index] == b'?' {
        *index += 1;
        parse_until(uri, index, b"#", &mut result.query);
    }
    if *index < uri.len() && uri[*index] == b'#' {
        *index += 1;
        parse_until(uri, index, b"", &mut result.anchor);
    }
}

pub fn parse_uri(uri: &[u8]) -> Uri {
    let mut result = Uri::default();
    let mut index = 0;
    let double_slash = uri.len() > 1 && uri[0] == b'/' && uri[1] == b'/';
    if index < uri.len() && uri[index] == b'/' && !double_slash {
        parse_path(uri, &mut index, &mut result);
        return result;
    }

    while index < uri.len() && is_scheme_char(uri[index]) {
        result.scheme.push(uri[index]);
        index += 1;
    }
    if (index >= uri.len() || uri[index] != b':') && !double_slash {
        index = 0;
        result.scheme.clear();
        parse_path(uri, &mut index, &mut result);
        return result;
    }
    if !double_slash {
        index += 1;
    }

    if index + 1 < uri.len() && uri[index] == b'/' && uri[index + 1] == b'/' {
        index += 2;
        let mut authority = Vec::new();
        parse_until(uri, &mut index, b"/?#", &mut authority);
        if !authority.is_empty() {
            parse_authority(&authority, &mut result);
        }
    } else {
        result.opaque = true;
    }

    parse_path(uri, &mut index, &mut result);
    result
}

fn is_absolute(uri: &Uri) -> bool {
    !uri.scheme.is_empty() && (!uri.hostname.is_empty() || !uri.path.is_empty())
}

fn serialize(uri: &Uri) -> Vec<u8> {
    let mut out = Vec::new();
    if !uri.scheme.is_empty() {
        out.extend_from_slice(&uri.scheme);
        out.push(b':');
        if !uri.opaque {
            out.extend_from_slice(b"//");
        }
    }
    if !uri.username.is_empty() {
        out.extend_from_slice(&uri.username);
        if !uri.password.is_empty() {
            out.push(b':');
            out.extend_from_slice(&uri.password);
        }
        out.push(b'@');
    }
    if uri.hostname.ends_with(b"/") {
        if uri.is_ipv6 {
            out.push(b'[');
            out.extend_from_slice(&uri.hostname[..uri.hostname.len() - 1]);
            out.push(b']');
        } else {
            out.extend_from_slice(&uri.hostname[..uri.hostname.len() - 1]);
        }
    } else if uri.is_ipv6 {
        out.push(b'[');
        out.extend_from_slice(&uri.hostname);
        out.push(b']');
    } else {
        out.extend_from_slice(&uri.hostname);
    }
    if !uri.port.is_empty() {
        out.push(b':');
        out.extend_from_slice(&uri.port);
    }
    if !uri.path.is_empty() {
        if !uri.hostname.is_empty() && uri.path[0] != b'/' {
            out.push(b'/');
        }
        out.extend_from_slice(&uri.path);
    }
    if !uri.query.is_empty() {
        out.push(b'?');
        out.extend_from_slice(&uri.query);
    }
    if !uri.anchor.is_empty() {
        out.push(b'#');
        out.extend_from_slice(&uri.anchor);
    }
    out
}

pub fn canonicalize_url(raw_url: &[u8], source_url: &[u8]) -> Vec<u8> {
    let raw = strip_whitespace(raw_url);
    if raw.is_empty() {
        return Vec::new();
    }
    let without_fragment = match raw.iter().position(|&byte| byte == b'#') {
        Some(fragment) => &raw[..fragment],
        None => raw,
    };
    let mut parsed = parse_uri(without_fragment);
    if !is_absolute(&parsed) && !source_url.is_empty() {
        let base = parse_uri(source_url);
        let mut authority = base.scheme.clone();
        authority.extend_from_slice(b"://");
        authority.extend_from_slice(&base.hostname);
        if without_fragment.starts_with(b"//") {
            let mut combined = base.scheme.clone();
            combined.push(b':');
            combined.extend_from_slice(without_fragment);
            parsed = parse_uri(&combined);
        } else if without_fragment.starts_with(b"/") {
            authority.extend_from_slice(without_fragment);
            parsed = parse_uri(&authority);
        } else {
            let base_path = if base.path.is_empty() {
                b"/".to_vec()
            } else {
                base.path.clone()
            };
            let directory = match base_path.iter().rposition(|&byte| byte == b'/') {
                Some(slash) => base_path[..=slash].to_vec(),
                None => b"/".to_vec(),
            };
            authority.extend_from_slice(&directory);
            authority.extend_from_slice(without_fragment);
            parsed = parse_uri(&authority);
        }
    }
    parsed.scheme = to_lower_ascii_bytes(&parsed.scheme);
    parsed.hostname = to_lower_ascii_bytes(&parsed.hostname);
    serialize(&parsed)
}

pub fn canonicalize_url_str(raw: &str, source: &str) -> String {
    String::from_utf8_lossy(&canonicalize_url(raw.as_bytes(), source.as_bytes())).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalize_is_exact() {
        let base = "https://www.metal-archives.com/bands/Trivium/6795";
        let cases: &[(&str, &str)] = &[
            ("https://www.metal-archives.com/bands/Trivium/6795", base),
            (
                "HTTPS://WWW.Metal-Archives.COM/Bands/Trivium/6795#frag",
                base,
            ),
            ("  /bands/x/1  ", base),
            ("//www.metal-archives.com/a?b=1#c", base),
            ("relative/path.html", base),
            ("../up/one", base),
            ("/abs/path", base),
            ("?q=1", base),
            ("#anch", base),
            ("mailto:someone@example.com", base),
            ("javascript:popupReportDialog(1, 6795);", base),
            ("https://x.test/a b", base),
            ("http://x.test:8080/p?q=a%20b#z", base),
            ("hTTp://Example.COM", base),
            ("%C3%A9/path", base),
        ];
        let expected: &[&str] = &[
            "https://www.metal-archives.com/bands/Trivium/6795",
            "https://www.metal-archives.com/Bands/Trivium/6795",
            "https://www.metal-archives.com/bands/x/1",
            "https://www.metal-archives.com/a?b=1",
            "https://www.metal-archives.com/bands/Trivium/relative/path.html",
            "https://www.metal-archives.com/bands/Trivium/../up/one",
            "https://www.metal-archives.com/abs/path",
            "https://www.metal-archives.com/bands/Trivium/?q=1",
            "https://www.metal-archives.com/bands/Trivium/",
            "mailto:someone@example.com",
            "javascript:popupReportDialog(1, 6795);",
            "https://x.test/a b",
            "http://x.test:8080/p?q=a%20b",
            "http://example.com",
            "https://www.metal-archives.com/bands/Trivium/%C3%A9/path",
        ];
        for ((raw, source), want) in cases.iter().zip(expected) {
            assert_eq!(canonicalize_url_str(raw, source), *want, "raw={raw}");
        }
        assert_eq!(
            canonicalize_url_str("//www.metal-archives.com/a?b=1#c", ""),
            "www.metal-archives.com/a?b=1"
        );
        assert_eq!(canonicalize_url_str("#anch", ""), "");
    }

    #[test]
    fn clean_and_keys_are_exact() {
        assert_eq!(
            clean_text(b"  Ren\xc2\xa0\xc3\xa9  &nbsp;x&nbspy   a\tb\nc "),
            b"Ren \xc3\xa9 x y a b c"
        );
        assert_eq!(clean_text(b"a  b"), b"a b");
        assert_eq!(normalized_key(b"Country of origin"), b"country_of_origin");
        assert_eq!(normalized_key(b"  Genre "), b"genre");
        assert_eq!(normalized_key(b"a--b__c!!"), b"a_b_c");
        assert_eq!(normalized_key("Ångström".as_bytes()), b"ngstr_m");
    }

    #[test]
    fn years_and_types_are_exact() {
        assert_eq!(explicit_year(b"1999-present"), b"1999");
        assert_eq!(explicit_year(b"Formed in 2004"), b"2004");
        assert_eq!(explicit_year(b"x1999y"), b"");
        assert_eq!(explicit_year(b"1499"), b"");
        assert_eq!(explicit_year(b"2200"), b"");
        assert_eq!(explicit_year(b"abc 2010 def"), b"2010");
        assert_eq!(
            page_type_from_url(b"https://www.metal-archives.com/bands/X/1"),
            "artist"
        );
        assert_eq!(
            page_type_from_url(b"https://www.metal-archives.com/albums/X/1"),
            "album"
        );
        assert_eq!(
            page_type_from_url(b"https://www.metal-archives.com/labels/X/1"),
            "label"
        );
        assert_eq!(
            page_type_from_url(b"https://www.metal-archives.com/members/X/1"),
            "member"
        );
        assert_eq!(
            page_type_from_url(b"https://www.metal-archives.com/artists/X/1"),
            "unknown"
        );
        assert_eq!(
            page_type_from_url(b"https://www.metal-archives.com/browse/letter"),
            "browse"
        );
        assert_eq!(
            page_type_from_url(b"https://www.metal-archives.com/lists/US"),
            "browse"
        );
        assert_eq!(
            page_type_from_url(b"https://www.metal-archives.com/foo"),
            "unknown"
        );
    }

    #[test]
    fn content_hash_is_exact() {
        assert_eq!(
            content_hash(b"a"),
            "86F7E437FAA5A7FCE15D1DDCB9EAEAEA377667B8"
        );
        assert_eq!(
            content_hash(b"abc"),
            "A9993E364706816ABA3E25717850C26C9CD0D89D"
        );
        assert_eq!(
            content_hash("é".as_bytes()),
            "BF15BE717AC1B080B4F1C456692825891FF5073D"
        );
    }
}
