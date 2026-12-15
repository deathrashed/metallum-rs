//! Plain-text table rendering.

use super::node::JsonNode;
use super::render::scalar_text;
use super::selector::is_field_envelope;

pub(super) fn table_rows(node: &JsonNode) -> (Vec<Vec<u8>>, Vec<Vec<Vec<u8>>>) {
    let current = match node.get("entity") {
        Some(entity) => entity,
        None => node,
    };
    if let JsonNode::Array(items) = current {
        let mut headers: Vec<Vec<u8>> = Vec::new();
        for item in items {
            if let JsonNode::Object(fields) = item {
                for key in fields.keys() {
                    if !headers.iter().any(|header| header == key) {
                        headers.push(key.clone());
                    }
                }
            }
        }
        let mut rows = Vec::new();
        for item in items {
            let mut row = Vec::new();
            for key in &headers {
                let value = match item.get_bytes(key) {
                    Some(child) => scalar_text(child),
                    None => Vec::new(),
                };
                row.push(value);
            }
            rows.push(row);
        }
        return (headers, rows);
    }
    if let JsonNode::Object(fields) = current {
        if let Some(field_map) = fields
            .get(b"fields".as_slice())
            .and_then(JsonNode::as_object)
        {
            let mut rows = Vec::new();
            for (key, field) in field_map {
                let value = if is_field_envelope(field) {
                    field.get("value").unwrap_or(field)
                } else {
                    field
                };
                rows.push(vec![key.clone(), scalar_text(value)]);
            }
            return (vec![b"Field".to_vec(), b"Value".to_vec()], rows);
        }
        let mut rows = Vec::new();
        for (key, value) in fields {
            rows.push(vec![key.clone(), scalar_text(value)]);
        }
        return (vec![b"Field".to_vec(), b"Value".to_vec()], rows);
    }
    (vec![b"Value".to_vec()], vec![vec![scalar_text(current)]])
}

fn align_left(value: &[u8], width: usize) -> Vec<u8> {
    if width > value.len() {
        let mut out = Vec::with_capacity(width);
        out.extend_from_slice(value);
        out.resize(width, b' ');
        out
    } else {
        value.to_vec()
    }
}

fn format_row(row: &[Vec<u8>], widths: &[usize]) -> Vec<u8> {
    let mut out = b"| ".to_vec();
    for (index, width) in widths.iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(b" | ");
        }
        let value = match row.get(index) {
            Some(value) => &value[..],
            None => b"",
        };
        out.extend_from_slice(&align_left(value, *width));
    }
    out.extend_from_slice(b" |");
    out
}

pub fn table_text(node: &JsonNode) -> Vec<u8> {
    let (headers, rows) = table_rows(node);
    let mut widths: Vec<usize> = headers.iter().map(|header| header.len()).collect();
    for row in &rows {
        for (index, value) in row.iter().enumerate() {
            if index < widths.len() && value.len() > widths[index] {
                widths[index] = value.len();
            }
        }
    }
    let mut lines = vec![format_row(&headers, &widths)];
    let dashes: Vec<Vec<u8>> = widths.iter().map(|width| vec![b'-'; *width]).collect();
    lines.push(format_row(&dashes, &widths));
    for row in &rows {
        lines.push(format_row(row, &widths));
    }
    super::render::join_lines(&lines)
}
