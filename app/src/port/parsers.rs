//! The shared parsing helpers and
//! `parsePage`. The per-entity parsers are in [`crate::port::parsers_entity`].

use std::collections::HashSet;

use crate::port::dom::{self, node_attr, node_text};
use crate::port::entity_types::{
    Confidence, LinkRecord, ParsedEntity, Relationship, empty_field, observed_field,
};
use crate::port::node::JsonNode;
use crate::port::normalize::{
    canonicalize_url, content_hash, normalized_key, page_type_from_url, to_lower_ascii_bytes,
};
use crate::port::parsers_album::parse_album;
use crate::port::parsers_entity::parse_artist;
use crate::port::parsers_label::{parse_browse, parse_label, parse_member};
use crate::port::xml_node::XmlNode;

/// `setField`
#[expect(
    clippy::too_many_arguments,
    reason = "setField takes the full set of command options"
)]
pub fn set_field(
    entity: &mut ParsedEntity,
    key: &[u8],
    value: JsonNode,
    raw: JsonNode,
    source_url: &[u8],
    selector: &[u8],
    confidence: Confidence,
    notes: &[u8],
) {
    entity.fields.insert(
        key.to_vec(),
        observed_field(value, raw, source_url, selector, confidence, notes),
    );
}

/// `definitionFields`
pub fn definition_fields(entity: &mut ParsedEntity, container: &XmlNode) {
    for (label, value) in dom::direct_text_pair(container) {
        let key = normalized_key(&label);
        if key.is_empty() {
            continue;
        }
        let mut selector = b"dt:".to_vec();
        selector.extend_from_slice(&label);
        let source_url = entity.source_url.clone();
        set_field(
            entity,
            &key,
            JsonNode::string(&value),
            JsonNode::string(&value),
            &source_url,
            &selector,
            Confidence::High,
            b"",
        );
    }
}

/// `anchorLinks`
pub fn anchor_links(root: &XmlNode, source_url: &[u8]) -> Vec<LinkRecord> {
    let mut seen: HashSet<Vec<u8>> = HashSet::new();
    let mut result: Vec<LinkRecord> = Vec::new();
    for anchor in dom::query_all(root, b"a[href]") {
        let raw = node_attr(anchor, b"href");
        let url = canonicalize_url(&raw, source_url);
        let text = node_text(anchor);
        let mut key = url.clone();
        key.push(0);
        key.extend_from_slice(&text);
        if url.is_empty() || seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        result.push(LinkRecord {
            text,
            raw_url: raw,
            url,
            title: node_attr(anchor, b"title"),
            rel: dom::split_whitespace(&node_attr(anchor, b"rel"))
                .into_iter()
                .map(<[u8]>::to_vec)
                .collect(),
        });
    }
    result
}

/// `entityTypeForUrl`
fn entity_type_for_url(url: &[u8]) -> &'static str {
    page_type_from_url(url)
}

/// `relationshipsFor`
pub fn relationships_for(links: &[LinkRecord], source_url: &[u8]) -> Vec<Relationship> {
    let source_type = page_type_from_url(source_url);
    let mut result: Vec<Relationship> = Vec::new();
    for link in links {
        let target = entity_type_for_url(&link.url);
        if target != "unknown" {
            result.push(Relationship {
                source_type: source_type.as_bytes().to_vec(),
                target_type: target.as_bytes().to_vec(),
                url: link.url.clone(),
                label: link.text.clone(),
            });
        }
    }
    result
}

/// `baseEntity`
pub fn base_entity(entity_type: &[u8], html: &[u8], source_url: &[u8]) -> (ParsedEntity, XmlNode) {
    let document = dom::parse_document(html);
    let links = anchor_links(&document, source_url);
    let relationships = relationships_for(&links, source_url);
    let entity = ParsedEntity {
        entity_type: entity_type.to_vec(),
        schema_version: ParsedEntity::schema_version(),
        source_url: source_url.to_vec(),
        canonical_url: canonicalize_url(source_url, b""),
        retrieved_at: crate::port::entity_types::now_utc(),
        content_hash: content_hash(html).into_bytes(),
        fields: crate::port::slot_table::SlotTable::new(),
        raw_fields: JsonNode::object(Vec::new()),
        links,
        relationships,
        warnings: Vec::new(),
    };
    (entity, document)
}

/// `imageField`
pub fn image_field(entity: &mut ParsedEntity, document: &XmlNode, id: &[u8], field_name: &[u8]) {
    let mut selector = b"#".to_vec();
    selector.extend_from_slice(id);
    let node = dom::query_one(document, &selector);
    let Some(node) = node else {
        let source_url = entity.source_url.clone();
        entity
            .fields
            .insert(field_name.to_vec(), empty_field(&source_url, &selector));
        return;
    };
    let mut raw = node_attr(node, b"href");
    if raw.is_empty()
        && let Some(image) = dom::query_one(node, b"img[src]")
    {
        raw = node_attr(image, b"src");
    }
    let source_url = entity.source_url.clone();
    if !raw.is_empty() {
        let value = canonicalize_url(&raw, &source_url);
        set_field(
            entity,
            field_name,
            JsonNode::string(&value),
            JsonNode::string(&raw),
            &source_url,
            &selector,
            Confidence::High,
            b"",
        );
    } else {
        entity
            .fields
            .insert(field_name.to_vec(), empty_field(&source_url, &selector));
    }
}

/// `dynamicEndpoints`
pub fn dynamic_endpoints(document: &XmlNode, source_url: &[u8]) -> JsonNode {
    let mut result = JsonNode::array(Vec::new());
    let mut seen: HashSet<Vec<u8>> = HashSet::new();
    for element in dom::all_elements(document) {
        let candidates = [
            node_attr(element, b"data-url"),
            node_attr(element, b"data-ajax"),
            node_attr(element, b"data-source"),
            node_attr(element, b"href"),
        ];
        for raw in candidates {
            if !raw.is_empty() && contains_ajax(&raw) {
                let url = canonicalize_url(&raw, source_url);
                if !seen.contains(&url) {
                    seen.insert(url.clone());
                    result.push(JsonNode::string(&url));
                }
            }
        }
    }
    for script in dom::query_all(document, b"script") {
        for raw in dom::split_whitespace(&node_text(script)) {
            if !contains_ajax(raw) {
                continue;
            }
            let url = canonicalize_url(dom::strip_chars(raw, b"'\",)("), source_url);
            if !url.is_empty() && !seen.contains(&url) {
                seen.insert(url.clone());
                result.push(JsonNode::string(&url));
            }
        }
    }
    result
}

/// `parsePage`
pub fn parse_page(
    html: &[u8],
    source_url: &[u8],
    requested_type: &[u8],
) -> Result<ParsedEntity, String> {
    let kind: Vec<u8> = if requested_type == b"auto" {
        page_type_from_url(source_url).as_bytes().to_vec()
    } else {
        requested_type.to_vec()
    };
    match kind.as_slice() {
        b"artist" => Ok(parse_artist(html, source_url)),
        b"album" => Ok(parse_album(html, source_url)),
        b"label" => Ok(parse_label(html, source_url)),
        b"browse" => Ok(parse_browse(html, source_url)),
        b"member" => Ok(parse_member(html, source_url)),
        _ => {
            let mut message = String::from("unsupported page type: ");
            message.push_str(&String::from_utf8_lossy(&kind));
            Err(message)
        }
    }
}

/// `nodeText(queryOne(document, "title")).replace(re"\s+-\s+Encyclopaedia.*$", "")`.
///
/// The pattern runs on `cleanText` output, which has no newlines and single
/// spaces, so PCRE's `\s+-\s+Encyclopaedia.*$` is a search for `" - Encyclopaedia"`.
pub fn strip_encyclopaedia_suffix(value: &[u8]) -> Vec<u8> {
    match dom::find(value, b" - Encyclopaedia") {
        Some(index) => value[..index].to_vec(),
        None => value.to_vec(),
    }
}

/// `nodeText(node).find(re"^[0-9]+\.?$") >= 0`
pub fn is_track_number(value: &[u8]) -> bool {
    let digits = value
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits == 0 {
        return false;
    }
    let rest = &value[digits..];
    rest.is_empty() || rest == b"."
}

/// `nodeText(cell).find(re"^[0-9]{1,3}:[0-9]{2}(:[0-9]{2})?$") >= 0`
pub fn is_duration(value: &[u8]) -> bool {
    let head = value
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if head == 0 || head > 3 || head >= value.len() || value[head] != b':' {
        return false;
    }
    let minutes = &value[head + 1..];
    if minutes.len() < 2 || !minutes[..2].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let rest = &minutes[2..];
    if rest.is_empty() {
        return true;
    }
    rest.len() == 3 && rest[0] == b':' && rest[1].is_ascii_digit() && rest[2].is_ascii_digit()
}

/// `...contains("ajax")` on `toLowerAscii`.
fn contains_ajax(value: &[u8]) -> bool {
    dom::contains(&to_lower_ascii_bytes(value), b"ajax")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::dom::node_text_opt;
    use crate::port::entity_types::jstr;

    #[test]
    fn regex_helpers_are_exact() {
        assert_eq!(
            strip_encyclopaedia_suffix(b"Trivium - Encyclopaedia Metallum: The Metal Archives"),
            b"Trivium"
        );
        assert_eq!(strip_encyclopaedia_suffix(b"Trivium"), b"Trivium");
        assert_eq!(
            strip_encyclopaedia_suffix(b"- Encyclopaedia"),
            b"- Encyclopaedia"
        );
        assert!(is_track_number(b"1"));
        assert!(is_track_number(b"12."));
        assert!(!is_track_number(b"1.2"));
        assert!(!is_track_number(b""));
        assert!(!is_track_number(b"x1"));
        assert!(is_duration(b"3:45"));
        assert!(is_duration(b"103:45"));
        assert!(is_duration(b"3:45:01"));
        assert!(!is_duration(b"3:4"));
        assert!(!is_duration(b"1234:45"));
        assert!(!is_duration(b"3:45:1"));
    }

    #[test]
    fn page_type_dispatch_and_error() {
        let entity = parse_page(
            b"<html><h1 class=\"band_name\">X</h1></html>",
            b"https://www.metal-archives.com/bands/X/1",
            b"auto",
        )
        .expect("artist page");
        assert_eq!(entity.entity_type, b"artist");
        let error = match parse_page(b"", b"u", b"nope") {
            Ok(_) => panic!("expected an error"),
            Err(message) => message,
        };
        assert_eq!(error, "unsupported page type: nope");
    }

    #[test]
    fn fields_are_observed_and_anchors_deduped() {
        let (mut entity, document) = base_entity(
            b"artist",
            b"<h1 class=\"band_name\">Trivium</h1>",
            b"https://www.metal-archives.com/bands/Trivium/6795",
        );
        let source_url = entity.source_url.clone();
        set_field(
            &mut entity,
            b"name",
            jstr(b"Trivium"),
            jstr(b"Trivium"),
            &source_url,
            b"h1.band_name",
            Confidence::High,
            b"",
        );
        assert!(entity.has_field(b"name"));
        assert!(node_text_opt(dom::query_one(&document, b"h1")) == b"Trivium");

        let links = anchor_links(
            &dom::parse_document(b"<a href=\"/bands/A/1\" rel=\"nofollow\">A</a><a href=\"/bands/A/1\" rel=\"nofollow\">A</a>"),
            b"https://www.metal-archives.com/bands/Trivium/6795",
        );
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].rel, vec![b"nofollow".to_vec()]);
        let relationships =
            relationships_for(&links, b"https://www.metal-archives.com/bands/Trivium/6795");
        assert_eq!(relationships.len(), 1);
        assert_eq!(relationships[0].target_type, b"artist");
        assert_eq!(relationships[0].label, b"A");
    }

    #[test]
    fn dynamic_endpoints_walk_attributes_then_scripts() {
        let document = dom::parse_document(
            b"<div data-ajax=\"/band/ajax-reviews/id/1/ajax\"></div><script>x = '/x/ajax-list/'</script>",
        );
        let endpoints = dynamic_endpoints(
            &document,
            b"https://www.metal-archives.com/bands/Trivium/6795",
        );
        let urls: Vec<String> = endpoints
            .as_array()
            .expect("array")
            .iter()
            .map(|node| String::from_utf8_lossy(node.as_str().unwrap_or(b"")).into_owned())
            .collect();
        assert_eq!(
            urls,
            vec![
                "https://www.metal-archives.com/band/ajax-reviews/id/1/ajax",
                "https://www.metal-archives.com/x/ajax-list/"
            ]
        );
    }
}
