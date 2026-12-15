//! Flatten a dataset into rows.

use std::collections::HashMap;

use super::json::strip_space;
use super::node::JsonNode;
use super::output::{write_stderr, write_value};
use super::render::compact_projection;
use super::selector::{is_field_envelope, select_path_expression};
use super::source::read_text;

fn flat_field_values(entity: &JsonNode) -> Result<JsonNode, String> {
    let mut map = indexmap::IndexMap::new();
    let Some(fields) = entity.get("fields").and_then(JsonNode::as_object) else {
        return Ok(JsonNode::Object(map));
    };
    if !entity.is_object() {
        return Ok(JsonNode::Object(map));
    }
    for (key, field) in fields {
        let value = if is_field_envelope(field) {
            match field.get("value") {
                Some(value) => compact_projection(value)?,
                None => compact_projection(field)?,
            }
        } else {
            compact_projection(field)?
        };
        map.insert(key.clone(), value);
    }
    Ok(JsonNode::Object(map))
}

fn band_fields_from(input: &JsonNode) -> Result<JsonNode, String> {
    match input.get("entity") {
        Some(entity) if entity.is_object() => flat_field_values(entity),
        _ => Ok(JsonNode::object(Vec::new())),
    }
}

fn extract_array(input: &JsonNode) -> JsonNode {
    match input {
        JsonNode::Array(_) => input.clone(),
        JsonNode::Object(fields) => {
            for key in ["releases", "records", "rows", "results"] {
                if let Some(JsonNode::Array(_)) = fields.get(key.as_bytes()) {
                    return fields[key.as_bytes()].clone();
                }
            }
            JsonNode::array(vec![input.clone()])
        }
        _ => JsonNode::array(Vec::new()),
    }
}

fn release_row(node: &JsonNode, band_fields: &JsonNode) -> Result<JsonNode, String> {
    let mut map = indexmap::IndexMap::new();
    if let Some(fields) = band_fields.as_object() {
        for (key, value) in fields {
            map.insert(key.clone(), value.clone());
        }
    }
    if !node.is_object() {
        return Ok(JsonNode::Object(map));
    }
    let is_entity = node.get("fields").is_some();
    let release_meta = if is_entity {
        JsonNode::Null
    } else {
        match node.get("release") {
            Some(value) if value.is_object() => value.clone(),
            _ => node.clone(),
        }
    };
    let album_entity = match node.get("entity") {
        Some(value) if value.is_object() => value.clone(),
        _ if is_entity => node.clone(),
        _ => JsonNode::Null,
    };
    if let Some(fields) = release_meta.as_object() {
        for (key, value) in fields {
            map.insert(key.clone(), value.clone());
        }
    }
    if album_entity.is_object()
        && let Some(flat) = flat_field_values(&album_entity)?.as_object()
    {
        for (key, value) in flat {
            if map.contains_key(key.as_slice()) {
                let mut prefixed = b"album_".to_vec();
                prefixed.extend_from_slice(key);
                map.insert(prefixed, value.clone());
            } else {
                map.insert(key.clone(), value.clone());
            }
        }
    }
    Ok(JsonNode::Object(map))
}

fn select_columns(options: &HashMap<String, String>) -> Vec<String> {
    let Some(raw) = options.get("select") else {
        return Vec::new();
    };
    let mut columns = Vec::new();
    for item in raw.split(',') {
        let value = strip_space(item);
        if !value.is_empty() {
            columns.push(value.to_string());
        }
    }
    columns
}

fn project_row(row: &JsonNode, columns: &[String]) -> Result<JsonNode, String> {
    let mut map = indexmap::IndexMap::new();
    for column in columns {
        map.insert(
            column.as_bytes().to_vec(),
            select_path_expression(row, column)?,
        );
    }
    Ok(JsonNode::Object(map))
}

fn is_blank(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|byte| matches!(byte, b' ' | b'\t' | 0x0b | b'\r' | b'\n' | 0x0c))
}

pub fn run_expand(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if args.is_empty() {
        write_stderr(b"expand requires FILE... or stdin '-'\n");
        return Ok(2);
    }
    let mut rows: Vec<JsonNode> = Vec::new();
    for path in args {
        let text = read_text(path)?;
        if is_blank(text.as_bytes()) {
            continue;
        }
        let parsed = super::json_parse::parse_json(text.as_bytes())?;
        let band_fields = band_fields_from(&parsed)?;
        let items = extract_array(&parsed);
        for node in items.as_array().map(Vec::as_slice).unwrap_or(&[]) {
            rows.push(release_row(node, &band_fields)?);
        }
    }
    let columns = select_columns(options);
    if !columns.is_empty() {
        let mut projected = Vec::new();
        for row in &rows {
            projected.push(project_row(row, &columns)?);
        }
        rows = projected;
    }
    write_value(&JsonNode::array(rows), options)?;
    Ok(0)
}
