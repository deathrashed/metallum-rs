//! `parseAlbum`.

use crate::port::dom::{self, node_attr, node_text, node_text_opt};
use crate::port::entity_types::{Confidence, ParsedEntity};
use crate::port::node::JsonNode;
use crate::port::parsers::{
    base_entity, definition_fields, dynamic_endpoints, image_field, is_duration, is_track_number,
    set_field,
};
use crate::port::xml_node::XmlNode;

/// `tableRowsAsJson`
fn table_rows_as_json(document: &XmlNode, selectors: &[u8], source_url: &[u8]) -> JsonNode {
    let mut result = JsonNode::array(Vec::new());
    for table in dom::query_all(document, selectors) {
        for row in dom::direct_rows(table, source_url) {
            // `for link in queryAll(table, "a[href]"): discard link`
            result.push(row);
        }
    }
    result
}

/// `parseAlbum`
pub fn parse_album(html: &[u8], source_url: &[u8]) -> ParsedEntity {
    let (mut result, document) = base_entity(b"album", html, source_url);
    let title = dom::query_one(&document, b"h1.album_name");
    if let Some(title) = title {
        let text = node_text(title);
        set_field(
            &mut result,
            b"title",
            JsonNode::string(&text),
            JsonNode::string(&text),
            source_url,
            b"h1.album_name",
            Confidence::High,
            b"",
        );
    }
    let artist = dom::query_one(&document, b"h2.band_name");
    if let Some(artist) = artist {
        let text = node_text(artist);
        set_field(
            &mut result,
            b"artist",
            JsonNode::string(&text),
            JsonNode::string(&text),
            source_url,
            b"h2.band_name",
            Confidence::High,
            b"",
        );
    }
    let info = dom::query_one(&document, b"#album_info");
    let container: &XmlNode = match info {
        Some(node) => node,
        None => &document,
    };
    definition_fields(&mut result, container);
    for (from, to) in [
        (b"type".as_slice(), b"release_type".as_slice()),
        (b"reviews".as_slice(), b"review_count".as_slice()),
    ] {
        if result.has_field(from) {
            let value = result.field(from).cloned();
            if let Some(value) = value {
                result.fields.insert(to.to_vec(), value);
            }
        }
    }
    image_field(&mut result, &document, b"cover", b"cover_url");
    let mut songs = JsonNode::array(Vec::new());
    for row in dom::query_all(
        &document,
        b"#album_songs tr, #album_tracks tr, #album_tabs_tracklist table.table_lyrics tr",
    ) {
        let id = node_attr(row, b"id");
        if id.starts_with(b"song") || dom::contains(&node_attr(row, b"class"), b"displayNone") {
            continue;
        }
        let cells = dom::element_children(row);
        if cells.len() >= 2 && !is_track_number(&node_text(cells[0])) {
            continue;
        }
        if cells.len() < 2 {
            continue;
        }
        let lyric_anchor = dom::query_one(cells[0], b"a[name]");
        let lyric_id = dom::attr_or_empty(lyric_anchor, b"name");
        let mut duration: Vec<u8> = Vec::new();
        if cells.len() > 2 {
            for cell in &cells[2..] {
                let candidate = node_text(cell);
                if is_duration(&candidate) {
                    duration = candidate;
                    break;
                }
            }
        }
        let mut lyrics_endpoint = Vec::new();
        if !lyric_id.is_empty() {
            lyrics_endpoint
                .extend_from_slice(b"https://www.metal-archives.com/release/ajax-view-lyrics/id/");
            lyrics_endpoint.extend_from_slice(&lyric_id);
        }
        songs.push(JsonNode::object(vec![
            ("position", JsonNode::string(node_text(cells[0]))),
            ("title", JsonNode::string(node_text(cells[1]))),
            ("duration", JsonNode::string(&duration)),
            ("lyric_id", JsonNode::string(&lyric_id)),
            ("lyrics_endpoint", JsonNode::string(&lyrics_endpoint)),
            ("raw_text", JsonNode::string(node_text(row))),
        ]));
    }
    set_field(
        &mut result,
        b"songs",
        songs.clone(),
        songs,
        source_url,
        b"#album_songs tr",
        Confidence::Medium,
        b"",
    );
    let mut lineup = JsonNode::object(Vec::new());
    // Metal Archives puts the category id on a surrounding div, not on the
    // table itself. Reading the table id made every category collapse into the
    // generic "lineup" key, with the last table (usually Other staff)
    // overwriting the band-member rows.
    for container in dom::query_all(
        &document,
        b"#album_all_members_lineup, #album_members_lineup, #album_members_misc",
    ) {
        let mut category = node_attr(container, b"id");
        if category.is_empty() {
            continue;
        }
        category = replace_all(&category, b"album_", b"");
        category = replace_all(&category, b"_", b" ");
        let mut rows = JsonNode::array(Vec::new());
        for table in dom::query_all(container, b"table") {
            for row in dom::direct_rows(table, source_url) {
                rows.push(row);
            }
        }
        lineup.set(&category, JsonNode::object(vec![("rows", rows)]));
    }
    set_field(
        &mut result,
        b"lineup",
        lineup.clone(),
        lineup,
        source_url,
        b"#album_tabs_lineup",
        Confidence::Medium,
        b"",
    );
    set_field(
        &mut result,
        b"other_versions",
        table_rows_as_json(
            &document,
            b"#album_tabs_other_versions table, #album_tab_versions table",
            source_url,
        ),
        JsonNode::Null,
        source_url,
        b"#album_tabs_other_versions",
        Confidence::Medium,
        b"",
    );
    let reviews = dom::query_one(&document, b"#album_reviews");
    let review_node = if reviews.is_none() {
        dom::query_one(&document, b"#album_tabs_reviews")
    } else {
        reviews
    };
    let reviews_text = node_text_opt(review_node);
    set_field(
        &mut result,
        b"reviews",
        JsonNode::string(&reviews_text),
        JsonNode::string(&reviews_text),
        source_url,
        b"#album_tabs_reviews",
        Confidence::Medium,
        b"",
    );
    let notes = dom::query_one(&document, b"#album_notes");
    let note_node = if notes.is_none() {
        dom::query_one(&document, b"#album_tabs_notes")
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
        b"#album_tabs_notes",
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

/// `strutils.replace` (all occurrences).
fn replace_all(value: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    if from.is_empty() {
        return value.to_vec();
    }
    let mut out = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value[index..].starts_with(from) {
            out.extend_from_slice(to);
            index += from.len();
        } else {
            out.push(value[index]);
            index += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_songs_need_a_track_number_and_keep_durations() {
        let html = b"<html><h1 class=\"album_name\">Crown</h1><h2 class=\"band_name\">Trivium</h2><table id=\"album_songs\"><tr><td>1.</td><td>Song</td><td>3:45</td></tr><tr><td>x</td><td>nope</td></tr><tr id=\"song2\"><td>2.</td><td>Other</td></tr></table></html>";
        let entity = parse_album(
            html,
            b"https://www.metal-archives.com/albums/Trivium/Crown/1",
        );
        let songs = entity
            .field(b"songs")
            .and_then(|field| field.value.as_array())
            .expect("songs");
        assert_eq!(songs.len(), 1);
        assert_eq!(
            songs[0].get("duration").and_then(|node| node.as_str()),
            Some(b"3:45".as_slice())
        );
        assert_eq!(
            songs[0].get("title").and_then(|node| node.as_str()),
            Some(b"Song".as_slice())
        );
        assert!(entity.has_field(b"title"));
        assert!(entity.has_field(b"artist"));
    }

    #[test]
    fn replace_all_is_exact() {
        assert_eq!(replace_all(b"a_b_c", b"_", b" "), b"a b c");
        assert_eq!(replace_all(b"album_album_x", b"album_", b""), b"x");
    }
}
