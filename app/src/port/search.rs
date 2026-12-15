//! URL construction and cell helpers:
//! the four AJAX search endpoints and the `cellText`/`anchorText`/`cellUrl`
//! trio the search and advanced-search rows are built from.

use super::dom::{attr_or_empty, node_text_opt, parse_document, query_one, strip_chars};
use super::node::JsonNode;
use super::normalize::{canonicalize_url, clean_text, to_lower_ascii_bytes};
use super::xml_node::XmlNode;

pub(super) const BASE: &[u8] = b"https://www.metal-archives.com";

/// URL encoding with `+` for spaces: the unreserved
/// set survives, a space becomes `+`, everything else `%XX` in upper case.
pub fn encode_url(value: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(value.len() + (value.len() >> 2));
    for &byte in value {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                result.push(byte);
            }
            b' ' => result.push(b'+'),
            _ => {
                result.push(b'%');
                result.extend_from_slice(format!("{byte:02X}").as_bytes());
            }
        }
    }
    result
}

/// `searchEndpoint`: the kind decides which AJAX endpoint answers. An unknown
/// kind is a `ValueError`.
pub fn search_endpoint(kind: &[u8], query: &[u8]) -> Result<Vec<u8>, String> {
    let encoded = encode_url(query);
    let prefix: &[u8] = match to_lower_ascii_bytes(kind).as_slice() {
        b"band" | b"artist" => {
            b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query="
        }
        b"album" => b"https://www.metal-archives.com/search/ajax-album-search/?field=album&query=",
        b"label" => b"https://www.metal-archives.com/search/ajax-label-search/?field=name&query=",
        b"member" | b"person" => {
            b"https://www.metal-archives.com/search/ajax-artist-search/?field=name&query="
        }
        _ => {
            return Err(format!(
                "unsupported search kind: {}",
                String::from_utf8_lossy(kind)
            ));
        }
    };
    let mut endpoint = prefix.to_vec();
    endpoint.extend_from_slice(&encoded);
    Ok(endpoint)
}

/// The `<html><body>cell</body></html>` wrapper every cell helper parses.
fn cell_root(cell: &JsonNode) -> Option<XmlNode> {
    let text = cell.as_str()?;
    let mut html = b"<html><body>".to_vec();
    html.extend_from_slice(text);
    html.extend_from_slice(b"</body></html>");
    Some(parse_document(&html))
}

/// `cellText`: the visible text of the whole cell.
pub fn cell_text(cell: &JsonNode) -> Vec<u8> {
    match cell_root(cell) {
        Some(root) => node_text_opt(query_one(&root, b"body")),
        None => Vec::new(),
    }
}

/// `anchorText`: the visible text of the first anchor.
pub fn anchor_text(cell: &JsonNode) -> Vec<u8> {
    match cell_root(cell) {
        Some(root) => node_text_opt(query_one(&root, b"a[href]")),
        None => Vec::new(),
    }
}

/// `cellUrl`: the first anchor's href, canonicalized against the site root.
pub fn cell_url(cell: &JsonNode) -> Vec<u8> {
    match cell_root(cell) {
        Some(root) => match query_one(&root, b"a[href]") {
            Some(anchor) => canonicalize_url(&attr_or_empty(Some(anchor), b"href"), BASE),
            None => Vec::new(),
        },
        None => Vec::new(),
    }
}

/// Where `find(re"/(\d+)/?$")` matches: the leftmost `/` whose tail is digits
/// and at most one trailing `/` at the end of the string.
fn entity_id_start(url: &[u8]) -> Option<usize> {
    for start in 0..url.len() {
        if url[start] != b'/' {
            continue;
        }
        let mut index = start + 1;
        let digits = index;
        while index < url.len() && url[index].is_ascii_digit() {
            index += 1;
        }
        if index == digits {
            continue;
        }
        if index == url.len() || (url[index] == b'/' && index + 1 == url.len()) {
            return Some(start);
        }
    }
    None
}

/// `entityId`: the numeric id at the end of a canonical URL.
pub fn entity_id(url: &[u8]) -> Vec<u8> {
    match entity_id_start(url) {
        Some(start) => strip_chars(&url[start + 1..], b"/").to_vec(),
        None => Vec::new(),
    }
}

/// `matchKey`: `cleanText(value).toLowerAscii().replace(re"[^a-z0-9]+", "")`.
pub fn match_key(value: &[u8]) -> Vec<u8> {
    to_lower_ascii_bytes(&clean_text(value))
        .into_iter()
        .filter(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        .collect()
}

/// `node.hasKey(key)`, answering `false` for a
/// non-object node.
pub(super) fn has_key(node: &JsonNode, key: &str) -> bool {
    node.get(key).is_some()
}

/// `node[key].getStr`, the lenient default being `""`.
pub(super) fn get_str(node: Option<&JsonNode>) -> &[u8] {
    node.and_then(JsonNode::as_str).unwrap_or(b"")
}

/// `node.len`: array items or object fields, else zero.
pub(super) fn node_len(node: Option<&JsonNode>) -> usize {
    match node {
        Some(JsonNode::Array(items)) => items.len(),
        Some(JsonNode::Object(fields)) => fields.len(),
        _ => 0,
    }
}

/// `node[key].getBool`, the lenient default being `false`.
pub(super) fn is_true(node: &JsonNode, key: &str) -> bool {
    matches!(node.get(key), Some(JsonNode::Bool(true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_url_is_exact() {
        assert_eq!(encode_url(b"The Reckoning"), b"The+Reckoning");
        assert_eq!(encode_url(b"Vox: II"), b"Vox%3A+II");
        assert_eq!(encode_url(b"Vinyl*"), b"Vinyl%2A");
        assert_eq!(encode_url(b"a-b.c_d~e"), b"a-b.c_d~e");
        assert_eq!(
            encode_url("Mötörhead İstanbul 🤘".as_bytes()),
            b"M%C3%B6t%C3%B6rhead+%C4%B0stanbul+%F0%9F%A4%98"
        );
        assert_eq!(encode_url(b""), b"");
    }

    #[test]
    fn search_endpoint_picks_the_ajax_endpoint() {
        let band = search_endpoint(b"band", b"Dethrashed").expect("a known kind");
        assert_eq!(
            band,
            b"https://www.metal-archives.com/search/ajax-band-search/?field=name&query=Dethrashed"
        );
        assert_eq!(
            search_endpoint(b"artist", b"x").expect("a known kind"),
            band_href(b"ajax-band-search/?field=name&query=x")
        );
        assert_eq!(
            search_endpoint(b"album", b"The Reckoning").expect("a known kind"),
            band_href(b"ajax-album-search/?field=album&query=The+Reckoning")
        );
        assert_eq!(
            search_endpoint(b"label", b"x").expect("a known kind"),
            band_href(b"ajax-label-search/?field=name&query=x")
        );
        assert_eq!(
            search_endpoint(b"member", b"x").expect("a known kind"),
            band_href(b"ajax-artist-search/?field=name&query=x")
        );
        assert_eq!(
            search_endpoint(b"PERSON", b"x").expect("a known kind"),
            band_href(b"ajax-artist-search/?field=name&query=x")
        );
    }

    fn band_href(tail: &[u8]) -> Vec<u8> {
        let mut url = b"https://www.metal-archives.com/search/".to_vec();
        url.extend_from_slice(tail);
        url
    }

    #[test]
    fn an_unknown_search_kind_is_a_value_error() {
        assert_eq!(
            search_endpoint(b"planet", b"x"),
            Err("unsupported search kind: planet".to_string())
        );
        assert_eq!(
            search_endpoint("héllo wörld".as_bytes(), b"x"),
            Err("unsupported search kind: héllo wörld".to_string())
        );
    }

    #[test]
    fn entity_id_takes_the_trailing_digits() {
        assert_eq!(
            entity_id(b"https://www.metal-archives.com/bands/Dethrashed/3540574850"),
            b"3540574850"
        );
        assert_eq!(
            entity_id(b"https://www.metal-archives.com/albums/Death/Spiritual_Healing/451992"),
            b"451992"
        );
        assert_eq!(
            entity_id(b"https://www.metal-archives.com/bands/X/1/"),
            b"1"
        );
        assert_eq!(entity_id(b"https://www.metal-archives.com/bands/X/"), b"");
        assert_eq!(
            entity_id(b"https://www.metal-archives.com/bands/X/1/2"),
            b"2"
        );
        assert_eq!(entity_id(b""), b"");
        assert_eq!(entity_id(b"no digits here"), b"");
    }

    #[test]
    fn match_key_keeps_only_lower_case_alphanumerics() {
        assert_eq!(match_key(b"Crown In The Grave"), b"crowninthegrave");
        assert_eq!(match_key(b"Crown in the Grave"), b"crowninthegrave");
        assert_eq!(match_key("Héllo Wörld!".as_bytes()), b"hllowrld");
        assert_eq!(match_key(b"  --  "), b"");
        assert_eq!(match_key(b"Slayer 1981"), b"slayer1981");
    }

    #[test]
    fn cells_are_parsed_as_tiny_documents() {
        // A band row with aliases after the link.
        let cell = JsonNode::string(
            "<a href=\"https://www.metal-archives.com/bands/Dethrashed/3540574850\">Dethrashed</a> (<strong>a.k.a.</strong> Deathrashed, DeathThrashed, DethThrashed) <!-- 12.674849 -->",
        );
        assert_eq!(
            cell_text(&cell),
            b"Dethrashed (a.k.a. Deathrashed, DeathThrashed, DethThrashed)"
        );
        assert_eq!(anchor_text(&cell), b"Dethrashed");
        assert_eq!(
            cell_url(&cell),
            b"https://www.metal-archives.com/bands/Dethrashed/3540574850"
        );
        let plain = JsonNode::string("Thrash/Death Metal");
        assert_eq!(cell_text(&plain), b"Thrash/Death Metal");
        assert_eq!(anchor_text(&plain), b"");
        assert_eq!(cell_url(&plain), b"");
        let number = JsonNode::int(7);
        assert_eq!(cell_text(&number), b"");
        assert_eq!(anchor_text(&number), b"");
        assert_eq!(cell_url(&number), b"");
    }

    #[test]
    fn cell_url_canonicalizes_a_relative_href() {
        let cell = JsonNode::string("<a href=\"/bands/X/1\" title=\"X\">X</a>");
        assert_eq!(cell_url(&cell), b"https://www.metal-archives.com/bands/X/1");
    }
}
