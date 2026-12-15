//! Markdown rendering and entity documents.

use super::json::pretty;
use super::node::JsonNode;
use super::render::{entity_node, join_lines, scalar_text, value_lines};
use super::render_table::table_rows;
use super::selector::is_field_envelope;

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

fn get_str(node: &JsonNode, default: &[u8]) -> Vec<u8> {
    match node.as_str() {
        Some(value) => value.to_vec(),
        None => default.to_vec(),
    }
}

fn field_of(field: &JsonNode) -> &JsonNode {
    if is_field_envelope(field)
        && let Some(value) = field.get("value")
    {
        return value;
    }
    field
}

fn markdown_value(value: &JsonNode) -> Vec<u8> {
    match value {
        JsonNode::Null => b"Unavailable".to_vec(),
        JsonNode::Str(_)
        | JsonNode::RawNumber(_)
        | JsonNode::Bool(_)
        | JsonNode::Int(_)
        | JsonNode::Float(_) => scalar_text(value),
        _ => Vec::new(),
    }
}

fn escape_pipes(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    for &byte in value {
        if byte == b'|' {
            out.extend_from_slice(b"\\|");
        } else {
            out.push(byte);
        }
    }
    out
}

pub fn entity_markdown(entity: &JsonNode) -> Vec<u8> {
    let entity_type = match entity.get("entity_type") {
        Some(node) => get_str(node, b"entity"),
        None => b"entity".to_vec(),
    };
    let mut title = entity_type.clone();
    if let Some(fields) = entity.get("fields").and_then(JsonNode::as_object) {
        for key in ["name", "title"] {
            if let Some(field) = fields.get(key.as_bytes()) {
                let value = field_of(field);
                if let Some(text) = value.as_str()
                    && !text.is_empty()
                {
                    title = text.to_vec();
                    break;
                }
            }
        }
    }
    let source_url = entity
        .get("source_url")
        .map(|node| get_str(node, b""))
        .unwrap_or_default();
    let canonical_url = entity
        .get("canonical_url")
        .map(|node| get_str(node, b""))
        .unwrap_or_default();
    let schema_version = entity
        .get("schema_version")
        .map(|node| get_str(node, b""))
        .unwrap_or_default();

    let mut lines: Vec<Vec<u8>> = vec![
        cat(&[b"# ", &title]),
        Vec::new(),
        cat(&[b"- **Entity type:** ", &entity_type]),
    ];
    if !source_url.is_empty() {
        lines.push(cat(&[b"- **Source:** ", &source_url]));
    }
    if !canonical_url.is_empty() {
        lines.push(cat(&[b"- **Canonical URL:** ", &canonical_url]));
    }
    if !schema_version.is_empty() {
        lines.push(cat(&[b"- **Schema:** ", &schema_version]));
    }
    lines.push(Vec::new());
    lines.push(b"## Fields".to_vec());
    lines.push(Vec::new());
    lines.push(b"| Field | Value | Provenance | Confidence |".to_vec());
    lines.push(b"| --- | --- | --- | --- |".to_vec());
    if let Some(fields) = entity.get("fields").and_then(JsonNode::as_object) {
        for (key, field) in fields {
            let value = field_of(field);
            let scalar = markdown_value(value);
            if scalar.is_empty() {
                continue;
            }
            let envelope = is_field_envelope(field);
            let prov = match field.get("provenance") {
                Some(node) if envelope => get_str(node, b""),
                _ => b"-".to_vec(),
            };
            let conf = match field.get("confidence") {
                Some(node) if envelope => get_str(node, b""),
                _ => b"-".to_vec(),
            };
            lines.push(cat(&[
                b"| `",
                key,
                b"` | ",
                &escape_pipes(&scalar),
                b" | ",
                &prov,
                b" | ",
                &conf,
                b" |",
            ]));
        }
    }
    lines.push(Vec::new());
    if let Some(fields) = entity.get("fields").and_then(JsonNode::as_object) {
        let mut complex_found = false;
        for (key, field) in fields {
            let value = field_of(field);
            if !markdown_value(value).is_empty() {
                continue;
            }
            if !complex_found {
                lines.push(b"## Structured fields".to_vec());
                lines.push(Vec::new());
                complex_found = true;
            }
            lines.push(cat(&[b"### ", key]));
            lines.push(Vec::new());
            lines.push(b"```json".to_vec());
            lines.push(pretty(value));
            lines.push(b"```".to_vec());
            lines.push(Vec::new());
        }
    }
    if let Some(links) = entity.get("links").and_then(JsonNode::as_array)
        && !links.is_empty()
    {
        lines.push(b"## Referenced links".to_vec());
        lines.push(Vec::new());
        for link in links {
            if let Some(url) = link.get("url") {
                let url_text = get_str(url, b"");
                let text = match link.get("text") {
                    Some(node) => {
                        let text = get_str(node, b"");
                        if text.is_empty() {
                            url_text.clone()
                        } else {
                            text
                        }
                    }
                    None => url_text.clone(),
                };
                lines.push(cat(&[b"- [", &text, b"](", &url_text, b")"]));
            }
        }
        lines.push(Vec::new());
    }
    if let Some(warnings) = entity.get("parse_warnings").and_then(JsonNode::as_array)
        && !warnings.is_empty()
    {
        lines.push(b"## Parse warnings".to_vec());
        lines.push(Vec::new());
        for warning in warnings {
            lines.push(cat(&[b"- ", &get_str(warning, b"")]));
        }
        lines.push(Vec::new());
    }
    join_lines(&lines)
}

pub fn markdown_text(node: &JsonNode) -> Vec<u8> {
    let current = entity_node(node);
    if let Some(fields) = current.as_object()
        && fields.contains_key(b"entity_type".as_slice())
    {
        return entity_markdown(current);
    }
    if current.is_array() {
        let (headers, rows) = table_rows(current);
        let header_text: Vec<Vec<u8>> = headers.clone();
        let mut lines = vec![
            cat(&[b"| ", &header_text.join(&b" | "[..]), b" |"]),
            cat(&[
                b"| ",
                &headers
                    .iter()
                    .map(|_| b"---".to_vec())
                    .collect::<Vec<_>>()
                    .join(&b" | "[..]),
                b" |",
            ]),
        ];
        for row in rows {
            lines.push(cat(&[b"| ", &row.join(&b" | "[..]), b" |"]));
        }
        return join_lines(&lines);
    }
    join_lines(&value_lines(current))
}
