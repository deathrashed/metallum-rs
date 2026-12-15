//! `parseLabel`, `parseBrowse` and `parseMember` of
//! `parsers`.

use crate::port::dom::{self, node_attr, node_text, node_text_opt};
use crate::port::entity_types::{Confidence, ParsedEntity};
use crate::port::node::JsonNode;
use crate::port::normalize::{canonicalize_url, to_lower_ascii_bytes};
use crate::port::parsers::{
    base_entity, definition_fields, dynamic_endpoints, image_field, set_field,
};
use crate::port::xml_node::XmlNode;

/// `parseLabel`
pub fn parse_label(html: &[u8], source_url: &[u8]) -> ParsedEntity {
    let (mut result, document) = base_entity(b"label", html, source_url);
    let heading = dom::query_one(&document, b"h1.label_name");
    if let Some(heading) = heading {
        let text = node_text(heading);
        set_field(
            &mut result,
            b"name",
            JsonNode::string(&text),
            JsonNode::string(&text),
            source_url,
            b"h1.label_name",
            Confidence::High,
            b"",
        );
    }
    let info = dom::query_one(&document, b"#label_info");
    let container: &XmlNode = match info {
        Some(node) => node,
        None => &document,
    };
    definition_fields(&mut result, container);
    if result.has_field(b"styles_specialties") {
        let value = result.field(b"styles_specialties").cloned();
        if let Some(value) = value {
            result.fields.insert(b"styles".to_vec(), value);
        }
    }
    image_field(&mut result, &document, b"label_logo", b"logo_url");

    // Current roster (signed bands) — the table lives inside #label_tabs_bands.
    let current_tab = dom::query_one(&document, b"#label_tabs_bands");
    let current_table = match current_tab {
        Some(tab) => dom::query_one(tab, b"table"),
        None => dom::query_one(&document, b"#label_signed_bands table"),
    };
    let mut current_roster = JsonNode::array(Vec::new());
    if let Some(current_table) = current_table {
        for row in dom::direct_rows(current_table, source_url) {
            current_roster.push(row);
        }
    }
    set_field(
        &mut result,
        b"current_roster",
        current_roster.clone(),
        current_roster,
        source_url,
        b"#label_tabs_bands table",
        Confidence::Medium,
        b"",
    );

    // Past roster — #label_tabs_past contains #bandListPast.
    let past_tab = dom::query_one(&document, b"#label_tabs_past");
    let past_table = match past_tab {
        Some(tab) => dom::query_one(tab, b"table"),
        None => dom::query_one(&document, b"#label_past_roster table"),
    };
    let mut past_roster = JsonNode::array(Vec::new());
    if let Some(past_table) = past_table {
        for row in dom::direct_rows(past_table, source_url) {
            past_roster.push(row);
        }
    }
    set_field(
        &mut result,
        b"past_roster",
        past_roster.clone(),
        past_roster,
        source_url,
        b"#label_tabs_past table",
        Confidence::Medium,
        b"",
    );

    // Releases tab — #label_tabs_albums / #label_tab_releases tables.
    let mut releases = JsonNode::array(Vec::new());
    for table in dom::query_all(
        &document,
        b"#label_tabs_albums table, #label_tab_releases table",
    ) {
        for row in dom::direct_rows(table, source_url) {
            releases.push(row);
        }
    }
    set_field(
        &mut result,
        b"releases",
        releases.clone(),
        releases,
        source_url,
        b"#label_tabs_albums table",
        Confidence::Medium,
        b"",
    );

    // Additional notes tab — #label_tabs_notes / #label_notes.
    let notes = dom::query_one(&document, b"#label_tabs_notes");
    let note_node = if notes.is_none() {
        dom::query_one(&document, b"#label_notes")
    } else {
        notes
    };
    let notes_text = node_text_opt(note_node);
    set_field(
        &mut result,
        b"additional_notes",
        JsonNode::string(&notes_text),
        JsonNode::string(&notes_text),
        source_url,
        b"#label_tabs_notes",
        Confidence::Medium,
        b"",
    );

    // Website / contact links from the label contact block.
    let mut urls = JsonNode::array(Vec::new());
    for anchor in dom::query_all(&document, b"#label_contact a, #label_contact_websites a") {
        let raw = node_attr(anchor, b"href");
        if !raw.is_empty() {
            urls.push(JsonNode::object(vec![
                ("text", JsonNode::string(node_text(anchor))),
                ("raw_url", JsonNode::string(&raw)),
                ("url", JsonNode::string(canonicalize_url(&raw, source_url))),
            ]));
        }
    }
    set_field(
        &mut result,
        b"urls",
        urls.clone(),
        urls,
        source_url,
        b"#label_contact a",
        Confidence::Medium,
        b"",
    );
    set_field(
        &mut result,
        b"related_links",
        JsonNode::array(Vec::new()),
        JsonNode::Null,
        source_url,
        b"#label_tabs a",
        Confidence::Medium,
        b"",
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

/// `parseBrowse`
pub fn parse_browse(html: &[u8], source_url: &[u8]) -> ParsedEntity {
    let (mut result, document) = base_entity(b"browse", html, source_url);
    let title = dom::query_one(&document, b"h1.page_title");
    if let Some(title) = title {
        let text = node_text(title);
        set_field(
            &mut result,
            b"title",
            JsonNode::string(&text),
            JsonNode::string(&text),
            source_url,
            b"h1.page_title",
            Confidence::High,
            b"",
        );
    }
    let breadcrumb = dom::query_one(&document, b"#content_wrapper p");
    let breadcrumb_text = node_text_opt(breadcrumb);
    set_field(
        &mut result,
        b"breadcrumbs",
        JsonNode::string(&breadcrumb_text),
        JsonNode::string(&breadcrumb_text),
        source_url,
        b"#content_wrapper p",
        Confidence::Medium,
        b"",
    );
    let table = dom::query_one(&document, b"table[id^='bandList'], table.display");
    let mut headers = JsonNode::array(Vec::new());
    if let Some(table) = table {
        for header in dom::query_all(table, b"thead th") {
            headers.push(JsonNode::string(node_text(header)));
        }
    }
    set_field(
        &mut result,
        b"table_headers",
        headers.clone(),
        headers,
        source_url,
        b"table thead th",
        Confidence::High,
        b"",
    );
    let mut rows = JsonNode::array(Vec::new());
    if let Some(table) = table {
        for row in dom::direct_rows(table, source_url) {
            rows.push(row);
        }
    }
    set_field(
        &mut result,
        b"rows",
        rows.clone(),
        rows,
        source_url,
        b"table tbody tr",
        Confidence::High,
        b"",
    );
    let summary = dom::query_one(&document, b".dataTables_info");
    let summary_text = node_text_opt(summary);
    set_field(
        &mut result,
        b"pagination",
        JsonNode::object(vec![
            ("summary", JsonNode::string(&summary_text)),
            ("links", JsonNode::array(Vec::new())),
        ]),
        JsonNode::string(&summary_text),
        source_url,
        b".dataTables_wrapper",
        Confidence::Medium,
        b"",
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

/// `parseMember`
pub fn parse_member(html: &[u8], source_url: &[u8]) -> ParsedEntity {
    let (mut result, document) = base_entity(b"member", html, source_url);
    let heading = dom::query_one(&document, b"h1.band_member_name");
    if let Some(heading) = heading {
        let text = node_text(heading);
        set_field(
            &mut result,
            b"name",
            JsonNode::string(&text),
            JsonNode::string(&text),
            source_url,
            b"h1.band_member_name",
            Confidence::High,
            b"",
        );
    }
    set_field(
        &mut result,
        b"person_url",
        JsonNode::string(source_url),
        JsonNode::string(source_url),
        source_url,
        b"page URL",
        Confidence::High,
        b"",
    );
    let info = dom::query_one(&document, b"#member_info");
    let container: &XmlNode = match info {
        Some(node) => node,
        None => &document,
    };
    definition_fields(&mut result, container);
    image_field(&mut result, &document, b"artist", b"image_url");
    let mut bio: Vec<u8> = Vec::new();
    let mut trivia: Vec<u8> = Vec::new();
    for section_node in dom::query_all(&document, b".band_comment") {
        let value = node_text(section_node);
        let title = to_lower_ascii_bytes(&node_text_opt(dom::query_one(
            section_node,
            b".title_comment",
        )));
        if dom::contains(&title, b"trivia") {
            trivia = value;
        } else {
            bio = value;
        }
    }
    set_field(
        &mut result,
        b"biography",
        JsonNode::string(&bio),
        JsonNode::string(&bio),
        source_url,
        b".band_comment:Biography",
        Confidence::Medium,
        b"",
    );
    set_field(
        &mut result,
        b"trivia",
        JsonNode::string(&trivia),
        JsonNode::string(&trivia),
        source_url,
        b".band_comment:Trivia",
        Confidence::Medium,
        b"",
    );
    let sections: [(&[u8], &[u8]); 4] = [
        (b"active_bands", b"#artist_tab_active .member_in_band"),
        (b"past_bands", b"#artist_tab_past .member_in_band"),
        (b"guest_session", b"#artist_tab_guest .member_in_band"),
        (b"misc_staff", b"#artist_tab_misc .member_in_band"),
    ];
    for (key, selector) in sections {
        let mut bands = JsonNode::array(Vec::new());
        for band in dom::query_all(&document, selector) {
            let name_node = dom::query_one(band, b".member_in_band_name");
            let role_node = dom::query_one(band, b".member_in_band_role");
            let raw = match name_node {
                Some(name_node) => {
                    dom::attr_or_empty(dom::query_one(name_node, b"a[href]"), b"href")
                }
                None => Vec::new(),
            };
            bands.push(JsonNode::object(vec![
                ("name", JsonNode::string(node_text_opt(name_node))),
                ("role", JsonNode::string(node_text_opt(role_node))),
                ("raw_url", JsonNode::string(&raw)),
                ("url", JsonNode::string(canonicalize_url(&raw, source_url))),
                ("raw_text", JsonNode::string(node_text(band))),
            ]));
        }
        set_field(
            &mut result,
            key,
            bands.clone(),
            bands,
            source_url,
            selector,
            Confidence::Medium,
            b"",
        );
    }
    set_field(
        &mut result,
        b"links",
        JsonNode::array(Vec::new()),
        JsonNode::Null,
        source_url,
        b"#member_tabs a",
        Confidence::Medium,
        b"",
    );
    // Website / social links from the member contact sidebar, when present.
    let mut contact_links = JsonNode::array(Vec::new());
    for anchor in dom::query_all(
        &document,
        b"#member_contact a, #member_sidebar a[href], .member_info a[href]",
    ) {
        let raw = node_attr(anchor, b"href");
        if !raw.is_empty() && !raw.starts_with(b"javascript") {
            contact_links.push(JsonNode::object(vec![
                ("text", JsonNode::string(node_text(anchor))),
                ("raw_url", JsonNode::string(&raw)),
                ("url", JsonNode::string(canonicalize_url(&raw, source_url))),
            ]));
        }
    }
    set_field(
        &mut result,
        b"contact_links",
        contact_links.clone(),
        contact_links,
        source_url,
        b"#member_contact a",
        Confidence::Medium,
        b"",
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_sections_and_browse_tables() {
        let html = b"<html><h1 class=\"band_member_name\">Matt</h1><div class=\"band_comment\"><div class=\"title_comment\">Trivia</div>t</div><div class=\"band_comment\">bio</div><div id=\"artist_tab_active\"><div class=\"member_in_band\"><div class=\"member_in_band_name\"><a href=\"/bands/X/1\">X</a></div><div class=\"member_in_band_role\">Vocals</div></div></div></html>";
        let entity = parse_member(html, b"https://www.metal-archives.com/artists/Matt/2");
        assert_eq!(
            entity
                .field(b"trivia")
                .and_then(|field| field.value.as_str().map(<[u8]>::to_vec)),
            Some(b"Triviat".to_vec())
        );
        assert_eq!(
            entity
                .field(b"biography")
                .and_then(|field| field.value.as_str().map(<[u8]>::to_vec)),
            Some(b"bio".to_vec())
        );
        let bands = entity
            .field(b"active_bands")
            .and_then(|field| field.value.as_array())
            .expect("bands");
        assert_eq!(bands.len(), 1);
        assert_eq!(
            bands[0].get("url").and_then(|node| node.as_str()),
            Some(b"https://www.metal-archives.com/bands/X/1".as_slice())
        );

        let browse_html = b"<html><h1 class=\"page_title\">Browse</h1><table id=\"bandListAlpha\"><thead><tr><th>Band</th></tr></thead><tbody><tr><td>A</td></tr></tbody></table></html>";
        let browse = parse_browse(browse_html, b"https://www.metal-archives.com/browse/letter");
        assert_eq!(
            browse
                .field(b"table_headers")
                .and_then(|field| field.value.as_array())
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(
            browse
                .field(b"rows")
                .and_then(|field| field.value.as_array())
                .map(Vec::len),
            Some(1)
        );
        assert!(browse.has_field(b"pagination"));
    }

    #[test]
    fn label_roster_tables_are_scoped_to_their_tabs() {
        let html = b"<html><h1 class=\"label_name\">L</h1><div id=\"label_tabs_bands\"><table><tbody><tr><td>Band</td></tr></tbody></table></div><div id=\"label_contact\"><a href=\"https://x.test\">site</a></div></html>";
        let entity = parse_label(html, b"https://www.metal-archives.com/labels/L/1");
        assert_eq!(
            entity
                .field(b"current_roster")
                .and_then(|field| field.value.as_array())
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(
            entity
                .field(b"past_roster")
                .and_then(|field| field.value.as_array())
                .map(Vec::len),
            Some(0)
        );
        assert_eq!(
            entity
                .field(b"urls")
                .and_then(|field| field.value.as_array())
                .map(Vec::len),
            Some(1)
        );
    }
}
