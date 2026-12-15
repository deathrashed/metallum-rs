//! `parseArtist`.

use std::collections::HashSet;

use crate::port::dom::{self, node_attr, node_text, node_text_opt};
use crate::port::entity_types::{Confidence, ParsedEntity};
use crate::port::node::JsonNode;
use crate::port::normalize::{canonicalize_url, to_lower_ascii_bytes};
use crate::port::parsers::{
    base_entity, definition_fields, dynamic_endpoints, image_field, set_field,
    strip_encyclopaedia_suffix,
};
use crate::port::xml_node::XmlNode;

pub fn parse_artist(html: &[u8], source_url: &[u8]) -> ParsedEntity {
    let (mut result, document) = base_entity(b"artist", html, source_url);
    let heading = dom::query_one(&document, b"h1.band_name");
    let title_node = if heading.is_none() {
        dom::query_one(&document, b"h1.page_title")
    } else {
        heading
    };
    if let Some(title_node) = title_node {
        let text = node_text(title_node);
        set_field(
            &mut result,
            b"name",
            JsonNode::string(&text),
            JsonNode::string(&text),
            source_url,
            b"h1.band_name",
            Confidence::High,
            b"",
        );
    } else {
        let title = strip_encyclopaedia_suffix(&node_text_opt(dom::query_one(&document, b"title")));
        if !title.is_empty() {
            set_field(
                &mut result,
                b"name",
                JsonNode::string(&title),
                JsonNode::string(&title),
                source_url,
                b"title",
                Confidence::Medium,
                b"",
            );
        }
    }
    let stats = dom::query_one(&document, b"#band_stats");
    let container: &XmlNode = match stats {
        Some(node) => node,
        None => &document,
    };
    definition_fields(&mut result, container);
    if result.has_field(b"formed_in") {
        let value = result.field(b"formed_in").cloned();
        if let Some(value) = value {
            result.fields.insert(b"formed_year".to_vec(), value);
        }
    }
    image_field(&mut result, &document, b"logo", b"logo_url");
    image_field(&mut result, &document, b"photo", b"photo_url");
    let comments = dom::query_all(&document, b".band_comment");
    if !comments.is_empty() {
        let texts: Vec<JsonNode> = comments
            .iter()
            .map(|comment| JsonNode::string(node_text(comment)))
            .collect();
        set_field(
            &mut result,
            b"additional_notes",
            JsonNode::array(texts.clone()),
            JsonNode::array(texts),
            source_url,
            b".band_comment",
            Confidence::Medium,
            b"",
        );
    }
    let mut disco = JsonNode::object(Vec::new());
    let mut disco_rows = JsonNode::array(Vec::new());
    for anchor in dom::query_all(
        &document,
        b"#band_disco a[href], a[href*='/band/discography/']",
    ) {
        let href = node_attr(anchor, b"href");
        let label = node_text(anchor);
        if href.is_empty() || label.is_empty() {
            continue;
        }
        let mut category = to_lower_ascii_bytes(&label);
        if let Some(marker) = dom::find(&href, b"/tab/") {
            category = href[marker + 5..].to_vec();
        }
        if disco.get_bytes(&category).is_none() {
            disco.set(&category, JsonNode::array(Vec::new()));
        }
        let entry = JsonNode::object(vec![
            ("name", JsonNode::string(&label)),
            ("raw_url", JsonNode::string(&href)),
            ("url", JsonNode::string(canonicalize_url(&href, source_url))),
        ]);
        if let Some(JsonNode::Array(items)) = disco.get_mut(&category) {
            items.push(entry);
        }
    }
    // The main band page normally contains only discography tab links; the
    // actual release rows come from the `/band/discography/` endpoints. Keep
    // this selector strictly scoped so lineup tables are never misclassified.
    for table in dom::query_all(
        &document,
        b"#band_tab_discography table, #band_tab_discography table#discography",
    ) {
        for row in dom::direct_rows(table, source_url) {
            disco_rows.push(row);
        }
    }
    let discography = JsonNode::object(vec![("categories", disco), ("rows", disco_rows)]);
    set_field(
        &mut result,
        b"discography",
        discography.clone(),
        discography,
        source_url,
        b"#band_tab_discography",
        Confidence::Medium,
        b"",
    );
    let mut members = JsonNode::array(Vec::new());
    let mut member_rows = dom::query_all(&document, b"#band_tab_members_all tr.lineupRow");
    if member_rows.is_empty() {
        member_rows = dom::query_all(&document, b"#band_tab_members tr.lineupRow");
    }
    let mut seen_members: HashSet<Vec<u8>> = HashSet::new();
    for row in member_rows {
        let cells = dom::element_children(row);
        if cells.len() >= 2 {
            let name = node_text(cells[0]);
            let role = node_text(cells[1]);
            let mut key = name.clone();
            key.extend_from_slice(b"::");
            key.extend_from_slice(&role);
            if seen_members.insert(key) {
                members.push(JsonNode::object(vec![
                    ("name", JsonNode::string(&name)),
                    ("role", JsonNode::string(&role)),
                    ("raw_text", JsonNode::string(node_text(row))),
                ]));
            }
        }
    }
    set_field(
        &mut result,
        b"members",
        members.clone(),
        members,
        source_url,
        b"#band_tab_members .lineupRow",
        Confidence::Medium,
        b"",
    );
    let reviews_link = dom::query_one(&document, b"#band_tabs a[href*='/band/ajax-reviews/']");
    let similar_link = dom::query_one(
        &document,
        b"#band_tabs a[href*='/band/ajax-recommendations/']",
    );
    let related_link = dom::query_one(&document, b"#band_tabs a[href*='/link/ajax-list/']");
    let reviews_endpoint = canonicalize_url(&dom::attr_or_empty(reviews_link, b"href"), source_url);
    let similar_endpoint = canonicalize_url(&dom::attr_or_empty(similar_link, b"href"), source_url);
    let related_endpoint = canonicalize_url(&dom::attr_or_empty(related_link, b"href"), source_url);
    let note = b"Rows are loaded by a dynamic endpoint".as_slice();
    let endpoint = |value: &[u8]| JsonNode::object(vec![("endpoint", JsonNode::string(value))]);
    set_field(
        &mut result,
        b"reviews",
        endpoint(&reviews_endpoint),
        JsonNode::Null,
        source_url,
        b"#band_tabs a[href*='/band/ajax-reviews/']",
        Confidence::Medium,
        note,
    );
    set_field(
        &mut result,
        b"similar_artists",
        endpoint(&similar_endpoint),
        JsonNode::Null,
        source_url,
        b"#band_tabs a[href*='/band/ajax-recommendations/']",
        Confidence::Medium,
        note,
    );
    set_field(
        &mut result,
        b"related_links",
        endpoint(&related_endpoint),
        JsonNode::Null,
        source_url,
        b"#band_tabs a[href*='/link/ajax-list/']",
        Confidence::Medium,
        note,
    );
    set_field(
        &mut result,
        b"dynamic_endpoints",
        dynamic_endpoints(&document, source_url),
        JsonNode::Null,
        source_url,
        b"script/data-*",
        Confidence::Medium,
        b"",
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_fields_come_from_the_stats_block() {
        let html = b"<html><h1 class=\"band_name\">Trivium</h1><div id=\"band_stats\"><dl><dt>Country of origin:</dt><dd>United States</dd><dt>Formed in:</dt><dd>1999</dd></dl></div><div class=\"band_comment\">note</div></html>";
        let entity = parse_artist(html, b"https://www.metal-archives.com/bands/Trivium/6795");
        assert_eq!(entity.entity_type, b"artist");
        assert!(entity.has_field(b"country_of_origin"));
        assert!(entity.has_field(b"formed_year"));
        assert_eq!(
            entity
                .field(b"formed_year")
                .and_then(|field| field.value.as_str().map(<[u8]>::to_vec)),
            Some(b"1999".to_vec())
        );
        assert_eq!(
            entity
                .field(b"name")
                .and_then(|field| field.value.as_str().map(<[u8]>::to_vec)),
            Some(b"Trivium".to_vec())
        );
        assert!(entity.has_field(b"additional_notes"));
        assert!(entity.has_field(b"discography"));
        assert!(entity.has_field(b"dynamic_endpoints"));
    }
}
