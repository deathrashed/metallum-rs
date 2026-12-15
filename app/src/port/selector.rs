//! Dotted-path projection.

use indexmap::IndexMap;

use super::json::strip_space;
use super::json_parse::clone_json;
use super::node::{JsonNode, Key};

const FIELD_ENVELOPE_KEYS: [&[u8]; 6] = [
    b"raw_value",
    b"source_url",
    b"selector",
    b"provenance",
    b"confidence",
    b"notes",
];

pub fn is_field_envelope(node: &JsonNode) -> bool {
    let JsonNode::Object(fields) = node else {
        return false;
    };
    if !fields.contains_key(b"value".as_slice()) {
        return false;
    }
    if fields.len() == 1 {
        return true;
    }
    FIELD_ENVELOPE_KEYS
        .iter()
        .any(|key| fields.contains_key(*key))
}

fn field_value(node: &JsonNode) -> &JsonNode {
    if is_field_envelope(node)
        && let Some(value) = node.get("value")
    {
        return value;
    }
    node
}

fn selection_root(input: &JsonNode) -> &JsonNode {
    if let Some(entity) = input.get("entity")
        && entity.is_object()
    {
        return entity;
    }
    input
}

fn remove_brackets(segment: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(segment.len());
    let mut index = 0;
    while index < segment.len() {
        if segment[index] == b'[' && index + 1 < segment.len() && segment[index + 1] == b']' {
            index += 2;
        } else {
            out.push(segment[index]);
            index += 1;
        }
    }
    out
}

fn path_segments(expression: &str) -> Vec<Key> {
    let mut segments = Vec::new();
    for raw in expression.split('.') {
        let segment = remove_brackets(strip_space(raw).as_bytes());
        if !segment.is_empty() {
            segments.push(segment);
        }
    }
    segments
}

fn select_path(node: &JsonNode, segments: &[Key], index: usize) -> Result<JsonNode, String> {
    let current = field_value(node);
    if index >= segments.len() {
        return clone_json(current);
    }
    if let JsonNode::Array(items) = current {
        let mut result = Vec::with_capacity(items.len());
        for item in items {
            result.push(select_path(item, segments, index)?);
        }
        return Ok(JsonNode::Array(result));
    }
    let JsonNode::Object(fields) = current else {
        return Ok(JsonNode::Null);
    };
    match fields.get(segments[index].as_slice()) {
        Some(child) => select_path(child, segments, index + 1),
        None => Ok(JsonNode::Null),
    }
}

pub fn select_path_expression(input: &JsonNode, expression: &str) -> Result<JsonNode, String> {
    let segments = path_segments(expression);
    if segments.is_empty() {
        return Ok(JsonNode::Null);
    }
    let root = selection_root(input);
    let chosen = match root {
        JsonNode::Object(fields) => {
            if let Some(field_map) = fields.get(b"fields".as_slice())
                && matches!(field_map, JsonNode::Object(_))
                && !fields.contains_key(segments[0].as_slice())
            {
                field_map
            } else {
                root
            }
        }
        _ => root,
    };
    select_path(chosen, &segments, 0)
}

pub fn select_json(input: &JsonNode, expressions: &[String]) -> Result<JsonNode, String> {
    let mut clean: Vec<String> = Vec::new();
    for expression in expressions {
        let value = strip_space(expression);
        if !value.is_empty() {
            clean.push(value.to_string());
        }
    }
    if clean.is_empty() {
        return clone_json(input);
    }
    if clean.len() == 1 {
        return select_path_expression(input, &clean[0]);
    }
    let mut map: IndexMap<Key, JsonNode> = IndexMap::new();
    for expression in &clean {
        map.insert(
            expression.as_bytes().to_vec(),
            select_path_expression(input, expression)?,
        );
    }
    Ok(JsonNode::Object(map))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(entries: Vec<(&str, JsonNode)>) -> JsonNode {
        JsonNode::object(entries)
    }

    #[test]
    fn envelope_detection() {
        assert!(is_field_envelope(&object(vec![(
            "value",
            JsonNode::int(1)
        )])));
        assert!(is_field_envelope(&object(vec![
            ("value", JsonNode::int(1)),
            ("provenance", JsonNode::string("observed")),
        ])));
        assert!(!is_field_envelope(&object(vec![
            ("value", JsonNode::int(1)),
            ("name", JsonNode::string("not an envelope")),
        ])));
        assert!(!is_field_envelope(&JsonNode::string("plain")));
    }

    #[test]
    fn selects_through_entity_and_fields() {
        let input = object(vec![(
            "entity",
            object(vec![
                ("name", JsonNode::string("Trivium")),
                (
                    "fields",
                    object(vec![(
                        "name",
                        object(vec![
                            ("value", JsonNode::string("Trivium")),
                            ("provenance", JsonNode::string("observed")),
                        ]),
                    )]),
                ),
            ]),
        )]);
        assert_eq!(
            select_path_expression(&input, "name").unwrap(),
            JsonNode::string("Trivium")
        );
        assert_eq!(
            select_path_expression(&input, "entity.name").unwrap(),
            JsonNode::Null
        );
        assert_eq!(
            select_path_expression(
                &object(vec![(
                    "fields",
                    object(vec![("name", JsonNode::string("x"))])
                )]),
                "name"
            )
            .unwrap(),
            JsonNode::string("x")
        );
    }

    #[test]
    fn projects_arrays_and_multiple_expressions() {
        let input = JsonNode::array(vec![
            object(vec![("name", JsonNode::string("a"))]),
            object(vec![("name", JsonNode::string("b"))]),
        ]);
        assert_eq!(
            select_path_expression(&input, "name").unwrap(),
            JsonNode::array(vec![JsonNode::string("a"), JsonNode::string("b")])
        );
        let multiple = select_json(&input, &["name".to_string(), "missing".to_string()]).unwrap();
        let expected = object(vec![
            (
                "name",
                JsonNode::array(vec![JsonNode::string("a"), JsonNode::string("b")]),
            ),
            (
                "missing",
                JsonNode::array(vec![JsonNode::Null, JsonNode::Null]),
            ),
        ]);
        assert_eq!(multiple, expected);
    }
}
