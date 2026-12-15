//! Shared helpers for the built-in render packs.

use super::node::JsonNode;

pub(super) fn cat(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

pub(super) fn j_str(node: &JsonNode, key: &str, fallback: &[u8]) -> Vec<u8> {
    match node.get(key) {
        Some(value) => value
            .as_str()
            .map(Vec::from)
            .unwrap_or_else(|| fallback.to_vec()),
        None => fallback.to_vec(),
    }
}

pub(super) fn arr_items(node: &JsonNode) -> Vec<JsonNode> {
    match node {
        JsonNode::Array(items) => items.clone(),
        _ => Vec::new(),
    }
}

pub(super) fn entity_field_value(entity: &JsonNode, name: &str) -> Vec<u8> {
    let Some(fields) = entity.get("fields").and_then(JsonNode::as_object) else {
        return Vec::new();
    };
    let Some(field) = fields.get(name.as_bytes()) else {
        return Vec::new();
    };
    match field.get("value") {
        Some(value) => value.as_str().map(Vec::from).unwrap_or_default(),
        None => Vec::new(),
    }
}

pub(super) fn scalar_of(node: &JsonNode) -> Vec<u8> {
    match node {
        JsonNode::Str(text) | JsonNode::RawNumber(text) => text.clone(),
        JsonNode::Int(_) | JsonNode::Float(_) | JsonNode::Bool(_) => super::json::compact(node),
        _ => Vec::new(),
    }
}

pub(super) fn csv_cell(value: &[u8]) -> Vec<u8> {
    let needs_quoting = value
        .iter()
        .any(|byte| matches!(byte, b',' | b'"' | b'\n' | b'\r'));
    if !needs_quoting {
        return value.to_vec();
    }
    let mut out = vec![b'"'];
    for &byte in value {
        if byte == b'"' {
            out.push(b'"');
        }
        out.push(byte);
    }
    out.push(b'"');
    out
}

pub(super) fn escape_html(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    for &byte in value {
        match byte {
            b'&' => out.extend_from_slice(b"&amp;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            _ => out.push(byte),
        }
    }
    out
}

pub(super) fn songs_of(entity: &JsonNode) -> Vec<JsonNode> {
    let Some(fields) = entity.get("fields").and_then(JsonNode::as_object) else {
        return Vec::new();
    };
    let Some(field) = fields.get(b"songs".as_slice()) else {
        return Vec::new();
    };
    match field.get("value") {
        Some(JsonNode::Array(items)) => items.clone(),
        _ => Vec::new(),
    }
}

pub(super) fn join_bytes(parts: &[Vec<u8>], separator: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(separator);
        }
        out.extend_from_slice(part);
    }
    out
}

pub(super) fn join_lines(lines: &[Vec<u8>]) -> Vec<u8> {
    let mut text = join_bytes(lines, b"\n");
    text.push(b'\n');
    text
}
