//! Built-in `blogger` and `archive` render packs.

use std::path::Path;

use super::json::pretty;
use super::node::JsonNode;
use super::pack_util::{
    arr_items, cat, csv_cell, entity_field_value, escape_html, j_str, join_bytes, join_lines,
    scalar_of, songs_of,
};
use super::paths::safe_filename;
use super::render::write_rendered;

pub(super) fn blogger_html(band: &[u8], entity: &JsonNode, dataset: &JsonNode) -> Vec<u8> {
    let mut parts: Vec<Vec<u8>> = vec![
        b"<!DOCTYPE html>".to_vec(),
        cat(&[
            b"<html lang=\"en\"><head><meta charset=\"utf-8\"><title>",
            &escape_html(band),
            b"</title></head><body>",
        ]),
        b"<article>".to_vec(),
    ];
    parts.push(cat(&[b"<h1>", &escape_html(band), b"</h1>"]));

    let country = entity_field_value(entity, "country");
    let genre = entity_field_value(entity, "genre");
    let formed = entity_field_value(entity, "formed_in");
    let mut meta: Vec<Vec<u8>> = Vec::new();
    if !country.is_empty() {
        meta.push(cat(&[b"Country: ", &escape_html(&country)]));
    }
    if !genre.is_empty() {
        meta.push(cat(&[b"Genre: ", &escape_html(&genre)]));
    }
    if !formed.is_empty() {
        meta.push(cat(&[b"Formed: ", &escape_html(&formed)]));
    }
    if !meta.is_empty() {
        let mut joined = Vec::new();
        for (index, item) in meta.iter().enumerate() {
            if index > 0 {
                joined.extend_from_slice(b" | ");
            }
            joined.extend_from_slice(item);
        }
        parts.push(cat(&[b"<p>", &joined, b"</p>"]));
    }

    let releases = arr_items(dataset.get("releases").unwrap_or(&JsonNode::Null));
    parts.push(b"<h2>Discography</h2>".to_vec());
    parts.push(
        b"<table><thead><tr><th>Title</th><th>Year</th><th>Type</th></tr></thead><tbody>".to_vec(),
    );
    for release in &releases {
        let rel = release.get("release").unwrap_or(&JsonNode::Null);
        let title = j_str(rel, "title", b"");
        let year = j_str(rel, "year", b"");
        let typ = j_str(rel, "type", b"");
        parts.push(cat(&[
            b"<tr><td>",
            &escape_html(&title),
            b"</td><td>",
            &escape_html(&year),
            b"</td><td>",
            &escape_html(&typ),
            b"</td></tr>",
        ]));
    }
    parts.push(b"</tbody></table>".to_vec());

    parts.push(b"<h2>Albums</h2>".to_vec());
    for release in &releases {
        let rel = release.get("release").unwrap_or(&JsonNode::Null);
        let title = j_str(rel, "title", b"");
        let year = j_str(rel, "year", b"");
        let url = j_str(rel, "url", b"");
        let rel_entity = release.get("entity").unwrap_or(&JsonNode::Null);
        let mut heading = cat(&[b"<h3>", &escape_html(&title)]);
        if !year.is_empty() {
            heading.extend_from_slice(b" (");
            heading.extend_from_slice(&escape_html(&year));
            heading.push(b')');
        }
        heading.extend_from_slice(b"</h3>");
        parts.push(heading);
        let songs = songs_of(rel_entity);
        if !songs.is_empty() {
            parts.push(b"<ol>".to_vec());
            for song in &songs {
                parts.push(cat(&[
                    b"<li>",
                    &escape_html(&j_str(song, "title", b"")),
                    b"</li>",
                ]));
            }
            parts.push(b"</ol>".to_vec());
        }
        if !url.is_empty() {
            parts.push(cat(&[
                b"<p><a href=\"",
                &escape_html(&url),
                b"\">Lyrics &amp; details</a></p>",
            ]));
        }
    }

    parts.push(b"</article></body></html>".to_vec());
    let mut text = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            text.push(b'\n');
        }
        text.extend_from_slice(part);
    }
    text
}

pub(super) fn render_blogger(
    entity: &JsonNode,
    dataset: &JsonNode,
    output_dir: &str,
    band: &[u8],
    band_safe: &str,
) -> Result<Vec<Vec<u8>>, String> {
    let mut files: Vec<Vec<u8>> = Vec::new();
    let html_path = Path::new(output_dir).join(format!("{band_safe}.html"));
    std::fs::write(&html_path, blogger_html(band, entity, dataset))
        .map_err(|error| error.to_string())?;
    files.push(format!("{band_safe}.html").into_bytes());
    Ok(files)
}

pub(super) fn render_archive(
    dataset: &JsonNode,
    entity: &JsonNode,
    output_dir: &str,
) -> Result<Vec<Vec<u8>>, String> {
    let mut files: Vec<Vec<u8>> = Vec::new();
    let _ = std::fs::create_dir_all(output_dir);

    let band_json = Path::new(output_dir).join("band.json");
    write_rendered(
        dataset,
        &band_json.to_string_lossy(),
        "json-pretty",
        "canonical",
        &[],
        false,
    )?;
    files.push(b"band.json".to_vec());

    if entity.is_object() {
        let band_md = Path::new(output_dir).join("band.md");
        write_rendered(
            entity,
            &band_md.to_string_lossy(),
            "markdown",
            "canonical",
            &[],
            false,
        )?;
        files.push(b"band.md".to_vec());
    }

    let members = arr_items(dataset.get("members").unwrap_or(&JsonNode::Null));
    let mut mcsv: Vec<Vec<u8>> = vec![b"name,role".to_vec()];
    for member in &members {
        mcsv.push(cat(&[
            &csv_cell(&j_str(member, "name", b"")),
            b",",
            &csv_cell(&j_str(member, "role", b"")),
        ]));
    }
    std::fs::write(Path::new(output_dir).join("members.csv"), join_lines(&mcsv))
        .map_err(|error| error.to_string())?;
    files.push(b"members.csv".to_vec());

    let releases = arr_items(dataset.get("releases").unwrap_or(&JsonNode::Null));
    let mut dcsv: Vec<Vec<u8>> = vec![b"title,year,type,url".to_vec()];
    for release in &releases {
        let rel = release.get("release").unwrap_or(&JsonNode::Null);
        dcsv.push(cat(&[
            &csv_cell(&j_str(rel, "title", b"")),
            b",",
            &csv_cell(&j_str(rel, "year", b"")),
            b",",
            &csv_cell(&j_str(rel, "type", b"")),
            b",",
            &csv_cell(&j_str(rel, "url", b"")),
        ]));
    }
    std::fs::write(
        Path::new(output_dir).join("discography.csv"),
        join_lines(&dcsv),
    )
    .map_err(|error| error.to_string())?;
    files.push(b"discography.csv".to_vec());

    let reviews_dir = Path::new(output_dir).join("reviews");
    let _ = std::fs::create_dir_all(&reviews_dir);
    let review_rows = match dataset
        .get("reviews")
        .and_then(|reviews| reviews.get("rows"))
    {
        Some(rows) => rows.clone(),
        None => JsonNode::Null,
    };
    let mut review_index = 0;
    for row in arr_items(&review_rows) {
        review_index += 1;
        let mut text = Vec::new();
        if let Some(JsonNode::Array(cells)) = row.get("cells") {
            let mut parts: Vec<Vec<u8>> = Vec::new();
            for cell in cells {
                parts.push(scalar_of(cell));
            }
            text = join_bytes(&parts, b" | ");
        }
        if text.is_empty() && row.is_object() {
            text = j_str(&row, "raw_text", b"");
        }
        if !text.is_empty() {
            let name = format!("review_{review_index}.md");
            let body = cat(&[
                b"# Review ",
                review_index.to_string().as_bytes(),
                b"\n\n",
                &text,
                b"\n",
            ]);
            std::fs::write(reviews_dir.join(&name), body).map_err(|error| error.to_string())?;
            files.push(format!("reviews/{name}").into_bytes());
        }
    }

    let lyrics_dir = Path::new(output_dir).join("lyrics");
    let _ = std::fs::create_dir_all(&lyrics_dir);
    for release in &releases {
        let rel = release.get("release").unwrap_or(&JsonNode::Null);
        let album_title = j_str(rel, "title", b"");
        let tracks = release
            .get("lyrics")
            .and_then(|lyrics| lyrics.get("tracks"))
            .cloned()
            .unwrap_or(JsonNode::Null);
        for track in arr_items(&tracks) {
            let available = matches!(track.get("lyrics_available"), Some(JsonNode::Bool(true)));
            let lyric_text = match track.get("lyrics") {
                Some(value) => value.as_str().map(Vec::from).unwrap_or_default(),
                None => Vec::new(),
            };
            if available && !lyric_text.is_empty() {
                let track_name = j_str(&track, "title", b"track");
                let file_name = format!(
                    "{}.txt",
                    String::from_utf8_lossy(&safe_filename(&cat(&[
                        &album_title,
                        b"_",
                        &track_name
                    ])))
                );
                let body = cat(&[&lyric_text, b"\n"]);
                std::fs::write(lyrics_dir.join(&file_name), body)
                    .map_err(|error| error.to_string())?;
                files.push(format!("lyrics/{file_name}").into_bytes());
            }
        }
    }

    let images_dir = Path::new(output_dir).join("images");
    let _ = std::fs::create_dir_all(&images_dir);
    let mut manifest: Vec<JsonNode> = Vec::new();
    let logo = entity_field_value(entity, "logo_url");
    if !logo.is_empty() {
        manifest.push(JsonNode::object(vec![
            ("name", JsonNode::string("logo")),
            ("url", JsonNode::Str(logo)),
        ]));
    }
    let photo = entity_field_value(entity, "photo_url");
    if !photo.is_empty() {
        manifest.push(JsonNode::object(vec![
            ("name", JsonNode::string("photo")),
            ("url", JsonNode::Str(photo)),
        ]));
    }
    for release in &releases {
        let rel = release.get("release").unwrap_or(&JsonNode::Null);
        let rel_entity = release.get("entity").unwrap_or(&JsonNode::Null);
        let cover = entity_field_value(rel_entity, "cover_url");
        if !cover.is_empty() {
            let title = j_str(rel, "title", b"");
            manifest.push(JsonNode::object(vec![
                ("name", JsonNode::Str(cat(&[b"cover:", &title]))),
                ("url", JsonNode::Str(cover)),
            ]));
        }
    }
    std::fs::write(
        images_dir.join("manifest.json"),
        pretty(&JsonNode::array(manifest)),
    )
    .map_err(|error| error.to_string())?;
    files.push(b"images/manifest.json".to_vec());
    Ok(files)
}
