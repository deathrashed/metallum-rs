//! Dispatch, projection, plain text.

use super::json::{compact, pretty, strip_space, to_lower_ascii};
use super::json_parse::clone_json;
use super::node::JsonNode;
use super::selector::{is_field_envelope, select_json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RenderFormat {
    Json,
    JsonPretty,
    Jsonl,
    Compact,
    Text,
    Table,
    Markdown,
}

pub fn parse_render_format(value: &str) -> Result<RenderFormat, String> {
    match to_lower_ascii(strip_space(value)).as_str() {
        "json" => Ok(RenderFormat::Json),
        "json-pretty" | "pretty" => Ok(RenderFormat::JsonPretty),
        "jsonl" | "ndjson" => Ok(RenderFormat::Jsonl),
        "compact" => Ok(RenderFormat::Compact),
        "txt" | "text" => Ok(RenderFormat::Text),
        "table" => Ok(RenderFormat::Table),
        "md" | "markdown" => Ok(RenderFormat::Markdown),
        _ => Err(format!("unsupported output format: {value}")),
    }
}

pub fn compact_projection(node: &JsonNode) -> Result<JsonNode, String> {
    if is_field_envelope(node) {
        let value = match node.get("value") {
            Some(value) => value,
            None => node,
        };
        return compact_projection(value);
    }
    match node {
        JsonNode::Object(fields) => {
            let mut map = indexmap::IndexMap::new();
            for (key, value) in fields {
                map.insert(key.clone(), compact_projection(value)?);
            }
            Ok(JsonNode::Object(map))
        }
        JsonNode::Array(items) => {
            let mut result = Vec::with_capacity(items.len());
            for item in items {
                result.push(compact_projection(item)?);
            }
            Ok(JsonNode::Array(result))
        }
        other => clone_json(other),
    }
}

pub(crate) fn scalar_text(node: &JsonNode) -> Vec<u8> {
    match node {
        JsonNode::Null => Vec::new(),
        JsonNode::Str(text) | JsonNode::RawNumber(text) => text.clone(),
        other => compact(other),
    }
}

pub(crate) fn value_lines(node: &JsonNode) -> Vec<Vec<u8>> {
    let value = if is_field_envelope(node) {
        match node.get("value") {
            Some(value) => value,
            None => node,
        }
    } else {
        node
    };
    match value {
        JsonNode::Array(items) => {
            let mut lines = Vec::new();
            for item in items {
                lines.extend(value_lines(item));
            }
            lines
        }
        JsonNode::Object(_) => vec![pretty(value)],
        other => vec![scalar_text(other)],
    }
}

pub(crate) fn entity_node(node: &JsonNode) -> &JsonNode {
    if let Some(entity) = node.get("entity")
        && entity.is_object()
    {
        return entity;
    }
    node
}

pub(crate) fn join_lines(lines: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.push(b'\n');
        }
        out.extend_from_slice(line);
    }
    out.push(b'\n');
    out
}

fn jsonl_text(node: &JsonNode) -> Vec<u8> {
    let mut values: Vec<&JsonNode> = Vec::new();
    match node {
        JsonNode::Array(items) => {
            for item in items {
                values.push(item);
            }
        }
        JsonNode::Object(fields) => {
            for key in ["results", "releases", "rows", "tracks"] {
                if let Some(JsonNode::Array(items)) = fields.get(key.as_bytes()) {
                    for item in items {
                        values.push(item);
                    }
                    break;
                }
            }
            if values.is_empty() {
                values.push(node);
            }
        }
        _ => values.push(node),
    }
    let lines: Vec<Vec<u8>> = values.iter().map(|value| compact(value)).collect();
    join_lines(&lines)
}

pub fn render_value(
    value: &JsonNode,
    format: &str,
    view: &str,
    selections: &[String],
    value_only: bool,
) -> Result<Vec<u8>, String> {
    let selected = if selections.is_empty() {
        value.clone()
    } else {
        select_json(value, selections)?
    };
    let compact_view = to_lower_ascii(view) == "compact" || to_lower_ascii(format) == "compact";
    let prepared = if compact_view {
        compact_projection(&selected)?
    } else {
        selected
    };
    if value_only {
        return Ok(join_lines(&value_lines(&prepared)));
    }
    match parse_render_format(format)? {
        RenderFormat::Json | RenderFormat::JsonPretty | RenderFormat::Compact => {
            Ok(join_lines(&[pretty(&prepared)]))
        }
        RenderFormat::Jsonl => Ok(jsonl_text(&prepared)),
        RenderFormat::Text => Ok(join_lines(&value_lines(&prepared))),
        RenderFormat::Table => Ok(super::render_table::table_text(&prepared)),
        RenderFormat::Markdown => Ok(super::render_text::markdown_text(&prepared)),
    }
}

pub fn write_rendered(
    value: &JsonNode,
    output: &str,
    format: &str,
    view: &str,
    selections: &[String],
    value_only: bool,
) -> Result<(), String> {
    let text = render_value(value, format, view, selections, value_only)?;
    if !output.is_empty() {
        std::fs::write(output, text).map_err(|_| format!("cannot open: {output}"))?;
    } else {
        use std::io::Write;
        let _ = std::io::stdout().write_all(&text);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::json_parse::parse_json;

    fn render(text: &str, format: &str) -> Result<String, String> {
        let node = parse_json(text.as_bytes())?;
        render_value(&node, format, "canonical", &[], false)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    #[test]
    fn compact_view_reparses() {
        // The compact projection clones by reparsing its own JSON, so an infinite
        // float becomes the token `inf`, which the parser rejects.
        assert_eq!(
            render("{\"f\":1e400}", "compact").unwrap_err(),
            "input(1, 3) Error: { expected"
        );
        assert_eq!(
            render("{\"f\":1e400}", "json").unwrap(),
            "{\n  \"f\": inf\n}\n"
        );
        assert_eq!(
            render("{\"n\":123456789012345678901234567890}", "compact").unwrap(),
            "{\n  \"n\": 123456789012345678901234567890\n}\n"
        );
        assert_eq!(
            render("{\"s\":\"a\u{1}b\"}", "compact").unwrap(),
            "{\n  \"s\": \"a\\u0001b\"\n}\n"
        );
    }
}
