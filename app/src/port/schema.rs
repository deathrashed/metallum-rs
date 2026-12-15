//! Observed field catalog.

use std::collections::HashMap;

use super::node::JsonNode;
use super::output::write_result;
use super::source::parse_file;

const ENVELOPE_KEYS: [&[u8]; 7] = [
    b"value",
    b"raw_value",
    b"source_url",
    b"selector",
    b"provenance",
    b"confidence",
    b"notes",
];

#[derive(Clone, Default)]
struct FieldStat {
    name: Vec<u8>,
    entity_types: Vec<Vec<u8>>,
    occurrences: i64,
    provenance_values: Vec<Vec<u8>>,
    confidence_values: Vec<Vec<u8>>,
}

fn add_unique(list: &mut Vec<Vec<u8>>, value: Vec<u8>) {
    if !value.is_empty() && !list.iter().any(|item| item == &value) {
        list.push(value);
    }
}

fn sorted(mut values: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    values.sort();
    values
}

fn field_stat_json(stat: &FieldStat) -> JsonNode {
    JsonNode::object(vec![
        ("name", JsonNode::Str(stat.name.clone())),
        (
            "entity_types",
            JsonNode::array(
                sorted(stat.entity_types.clone())
                    .into_iter()
                    .map(JsonNode::Str)
                    .collect(),
            ),
        ),
        ("occurrences", JsonNode::int(stat.occurrences)),
        (
            "provenance_values",
            JsonNode::array(
                sorted(stat.provenance_values.clone())
                    .into_iter()
                    .map(JsonNode::Str)
                    .collect(),
            ),
        ),
        (
            "confidence_values",
            JsonNode::array(
                sorted(stat.confidence_values.clone())
                    .into_iter()
                    .map(JsonNode::Str)
                    .collect(),
            ),
        ),
    ])
}

pub fn build_schema(entities: &[JsonNode]) -> JsonNode {
    let mut stats: HashMap<Vec<u8>, FieldStat> = HashMap::new();
    let mut entity_types: Vec<Vec<u8>> = Vec::new();
    for entity in entities {
        if !entity.is_object() {
            continue;
        }
        let entity_type = match entity.get("entity_type") {
            Some(node) => node.as_str().unwrap_or(b"").to_vec(),
            None => Vec::new(),
        };
        if !entity_type.is_empty() {
            add_unique(&mut entity_types, entity_type.clone());
        }
        let Some(fields) = entity.get("fields").and_then(JsonNode::as_object) else {
            continue;
        };
        for (name, field) in fields {
            let mut stat = stats.get(name).cloned().unwrap_or_default();
            if stat.name.is_empty() {
                stat.name = name.clone();
            }
            stat.occurrences += 1;
            if !entity_type.is_empty() {
                add_unique(&mut stat.entity_types, entity_type.clone());
            }
            if field.is_object() {
                let provenance = field
                    .get("provenance")
                    .map(|node| node.as_str().unwrap_or(b"").to_vec())
                    .unwrap_or_default();
                let confidence = field
                    .get("confidence")
                    .map(|node| node.as_str().unwrap_or(b"").to_vec())
                    .unwrap_or_default();
                add_unique(&mut stat.provenance_values, provenance);
                add_unique(&mut stat.confidence_values, confidence);
            }
            stats.insert(name.clone(), stat);
        }
    }

    let mut names: Vec<Vec<u8>> = stats.keys().cloned().collect();
    names.sort();
    let fields: Vec<JsonNode> = names
        .iter()
        .map(|name| field_stat_json(&stats[name]))
        .collect();

    JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("schema")),
        (
            "entity_types",
            JsonNode::array(
                sorted(entity_types)
                    .into_iter()
                    .map(JsonNode::Str)
                    .collect(),
            ),
        ),
        ("fields", JsonNode::array(fields)),
        (
            "envelope",
            JsonNode::array(ENVELOPE_KEYS.iter().map(JsonNode::string).collect()),
        ),
        ("schema_version", JsonNode::string("metallum.v1")),
    ])
}

pub fn run_schema(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    let mut entities = Vec::new();
    for path in args {
        entities.push(parse_file(path)?);
    }
    let catalog = build_schema(&entities);
    write_result(&catalog, options)?;
    Ok(0)
}
