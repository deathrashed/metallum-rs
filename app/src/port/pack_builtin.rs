//! Built-in `obsidian` render pack and pack dispatch.

use std::path::Path;

use super::json::{strip_space, to_lower_ascii};
use super::node::JsonNode;
use super::pack_export::{render_archive, render_blogger};
use super::pack_util::{
    arr_items, cat, entity_field_value, j_str, join_bytes, join_lines, scalar_of, songs_of,
};
use super::paths::safe_filename;
use super::render_text::entity_markdown;

pub(super) fn album_markdown(title: &[u8], year: &[u8], rel_entity: &JsonNode) -> Vec<u8> {
    let mut lines: Vec<Vec<u8>> = Vec::new();
    lines.push(cat(&[b"# ", title]));
    if !year.is_empty() {
        lines.push(Vec::new());
        lines.push(cat(&[b"**Year:** ", year]));
    }
    lines.push(Vec::new());
    if rel_entity.is_object() {
        lines.push(entity_markdown(rel_entity));
    }

    let songs = songs_of(rel_entity);
    if !songs.is_empty() {
        lines.push(Vec::new());
        lines.push(b"## Tracklist".to_vec());
        lines.push(Vec::new());
        for song in &songs {
            let position = j_str(song, "position", b"");
            let title_text = j_str(song, "title", b"");
            let duration = j_str(song, "duration", b"");
            let mut line = cat(&[b"- ", &position, b" ", &title_text]);
            if !duration.is_empty() {
                line.extend_from_slice(b" (");
                line.extend_from_slice(&duration);
                line.push(b')');
            }
            lines.push(line);
        }
    }

    let lineup = match rel_entity.get("fields").and_then(JsonNode::as_object) {
        Some(fields) => match fields.get(b"lineup".as_slice()) {
            Some(field) => field.get("value").cloned().unwrap_or(JsonNode::Null),
            None => JsonNode::Null,
        },
        None => JsonNode::Null,
    };
    if let Some(categories) = lineup.as_object()
        && !categories.is_empty()
    {
        lines.push(Vec::new());
        lines.push(b"## Lineup".to_vec());
        lines.push(Vec::new());
        for (category, rows_node) in categories {
            lines.push(cat(&[b"### ", category]));
            lines.push(Vec::new());
            let rows = match rows_node.get("rows") {
                Some(rows) => rows.clone(),
                None => JsonNode::Null,
            };
            for row in arr_items(&rows) {
                let text = if row.is_object() {
                    j_str(&row, "raw_text", b"")
                } else {
                    scalar_of(&row)
                };
                if !text.is_empty() {
                    lines.push(cat(&[b"- ", &text]));
                }
            }
            lines.push(Vec::new());
        }
    }

    let mut text = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            text.push(b'\n');
        }
        text.extend_from_slice(line);
    }
    text.push(b'\n');
    text
}

pub(super) fn render_obsidian(
    dataset: &JsonNode,
    entity: &JsonNode,
    output_dir: &str,
    band: &[u8],
    band_safe: &str,
) -> Result<Vec<Vec<u8>>, String> {
    let mut files: Vec<Vec<u8>> = Vec::new();
    let band_dir = Path::new(output_dir).join(band_safe);
    let _ = std::fs::create_dir_all(&band_dir);

    if entity.is_object() {
        let band_file = format!("{}.md", String::from_utf8_lossy(&safe_filename(band)));
        let band_path = band_dir.join(&band_file);
        std::fs::write(&band_path, entity_markdown(entity)).map_err(|error| error.to_string())?;
        files.push(cat(&[band_safe.as_bytes(), b"/", band_file.as_bytes()]));
    }

    let releases = arr_items(dataset.get("releases").unwrap_or(&JsonNode::Null));
    let mut dlines: Vec<Vec<u8>> = vec![
        b"# Discography".to_vec(),
        Vec::new(),
        b"| Title | Year | Type | URL |".to_vec(),
        b"| --- | --- | --- | --- |".to_vec(),
    ];
    if releases.is_empty() {
        dlines.push(b"| _None_ | | | |".to_vec());
    } else {
        for release in &releases {
            let rel = release.get("release").unwrap_or(&JsonNode::Null);
            let title = j_str(rel, "title", b"");
            let year = j_str(rel, "year", b"");
            let typ = j_str(rel, "type", b"");
            let url = j_str(rel, "url", b"");
            let url_cell = if url.is_empty() {
                Vec::new()
            } else {
                cat(&[b"[", &url, b"](", &url, b")"])
            };
            dlines.push(cat(&[
                b"| ", &title, b" | ", &year, b" | ", &typ, b" | ", &url_cell, b" |",
            ]));
        }
    }
    let mut text = Vec::new();
    for (index, line) in dlines.iter().enumerate() {
        if index > 0 {
            text.push(b'\n');
        }
        text.extend_from_slice(line);
    }
    text.push(b'\n');
    std::fs::write(band_dir.join("Discography.md"), text).map_err(|error| error.to_string())?;
    files.push(cat(&[band_safe.as_bytes(), b"/Discography.md"]));

    let members = arr_items(dataset.get("members").unwrap_or(&JsonNode::Null));
    let mut mlines: Vec<Vec<u8>> = vec![b"# Members".to_vec(), Vec::new()];
    if members.is_empty() {
        mlines.push(b"_No members recorded._".to_vec());
    } else {
        for member in &members {
            let name = j_str(member, "name", b"?");
            let role = j_str(member, "role", b"");
            let mut line = cat(&[b"- **", &name, b"**"]);
            if !role.is_empty() {
                line.extend_from_slice(b" \xe2\x80\x94 ");
                line.extend_from_slice(&role);
            }
            mlines.push(line);
        }
    }
    std::fs::write(band_dir.join("Members.md"), join_lines(&mlines))
        .map_err(|error| error.to_string())?;
    files.push(cat(&[band_safe.as_bytes(), b"/Members.md"]));

    let similar = dataset.get("similar").cloned().unwrap_or(JsonNode::Null);
    let sim_rows = match similar.get("rows") {
        Some(rows) => rows.clone(),
        None => JsonNode::Null,
    };
    let mut slines: Vec<Vec<u8>> = vec![b"# Similar Artists".to_vec(), Vec::new()];
    if !sim_rows.is_array() || sim_rows.as_array().map(Vec::len).unwrap_or(0) == 0 {
        slines.push(b"_No similar artists._".to_vec());
    } else {
        for row in arr_items(&sim_rows) {
            let mut text = Vec::new();
            if let Some(JsonNode::Array(cells)) = row.get("cells") {
                let mut parts: Vec<Vec<u8>> = Vec::new();
                for cell in cells {
                    parts.push(scalar_of(cell));
                }
                text = join_bytes(&parts, b" \xe2\x80\x94 ");
            }
            if text.is_empty() && row.is_object() {
                text = j_str(&row, "raw_text", b"");
            }
            let mut url = Vec::new();
            if let Some(JsonNode::Array(links)) = row.get("links")
                && let Some(first) = links.first()
            {
                url = j_str(first, "url", b"");
            }
            if !url.is_empty() && !text.is_empty() {
                slines.push(cat(&[b"- [", &text, b"](", &url, b")"]));
            } else if !text.is_empty() {
                slines.push(cat(&[b"- ", &text]));
            }
        }
    }
    std::fs::write(band_dir.join("Similar Artists.md"), join_lines(&slines))
        .map_err(|error| error.to_string())?;
    files.push(cat(&[band_safe.as_bytes(), b"/Similar Artists.md"]));

    let albums_dir = band_dir.join("Albums");
    let _ = std::fs::create_dir_all(&albums_dir);
    for release in &releases {
        let rel = release.get("release").unwrap_or(&JsonNode::Null);
        let title = j_str(rel, "title", b"Untitled");
        let year = j_str(rel, "year", b"");
        let rel_entity = release.get("entity").unwrap_or(&JsonNode::Null);
        let file_name = format!(
            "{}.md",
            String::from_utf8_lossy(&safe_filename(&cat(&[&year, b" - ", &title])))
        );
        std::fs::write(
            albums_dir.join(&file_name),
            album_markdown(&title, &year, rel_entity),
        )
        .map_err(|error| error.to_string())?;
        files.push(cat(&[
            band_safe.as_bytes(),
            b"/Albums/",
            file_name.as_bytes(),
        ]));
    }
    Ok(files)
}

pub(super) fn render_pack(
    kind: &str,
    dataset: &JsonNode,
    output_dir: &str,
) -> Result<JsonNode, String> {
    let _ = std::fs::create_dir_all(output_dir);
    let null = JsonNode::Null;
    let entity = dataset.get("entity").unwrap_or(&null);
    let band = entity_field_value(entity, "name");
    let band_safe = if !band.is_empty() {
        String::from_utf8_lossy(&safe_filename(&band)).into_owned()
    } else {
        "Entity".to_string()
    };

    let files: Vec<Vec<u8>> = match to_lower_ascii(strip_space(kind)).as_str() {
        "obsidian" => render_obsidian(dataset, entity, output_dir, &band, &band_safe)?,
        "blogger" => render_blogger(entity, dataset, output_dir, &band, &band_safe)?,
        "archive" => render_archive(dataset, entity, output_dir)?,
        _ => {
            return Ok(JsonNode::object(vec![
                ("ok", JsonNode::boolean(false)),
                ("error", JsonNode::string("unknown_pack")),
                ("error_kind", JsonNode::string("input")),
                ("pack", JsonNode::string(kind)),
            ]));
        }
    };

    let file_count = files.len() as i64;
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("pack", JsonNode::string(kind)),
        ("output_dir", JsonNode::string(output_dir)),
        ("file_count", JsonNode::int(file_count)),
        (
            "files",
            JsonNode::array(files.into_iter().map(JsonNode::Str).collect()),
        ),
    ]))
}
