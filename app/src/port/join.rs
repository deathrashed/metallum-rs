//! Merge two row-sets on a key.

use std::collections::{HashMap, HashSet};

use super::json::strip_space;
use super::json_parse::{clone_json, parse_json};
use super::node::JsonNode;
use super::output::{write_plain, write_stderr, write_value};
use super::render::compact_projection;
use super::selector::select_path_expression;
use super::source::read_text;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    Left,
    Right,
    Outer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    Right,
    Left,
    Error,
    Namespace,
}

pub struct JoinResult {
    pub ok: bool,
    pub rows: Option<JsonNode>,
    pub error: String,
    pub conflicts: Vec<Vec<u8>>,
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

fn join_key(record: &JsonNode, on_field: &str) -> Result<Vec<u8>, String> {
    let selected = select_path_expression(record, on_field)?;
    let value = compact_projection(&selected)?;
    match &value {
        JsonNode::Null => Ok(Vec::new()),
        JsonNode::Str(text) | JsonNode::RawNumber(text) => Ok(text.clone()),
        other => Ok(super::json::compact(other)),
    }
}

fn shared_keys(left: &JsonNode, right: &JsonNode) -> Vec<Vec<u8>> {
    let (Some(left_fields), Some(right_fields)) = (left.as_object(), right.as_object()) else {
        return Vec::new();
    };
    left_fields
        .keys()
        .filter(|key| right_fields.contains_key(key.as_slice()))
        .cloned()
        .collect()
}

fn merge_records_with_policy(
    left: &JsonNode,
    right: &JsonNode,
    on_key: &str,
    policy: ConflictPolicy,
    left_prefix: &str,
    right_prefix: &str,
    conflicts: &mut Vec<Vec<u8>>,
) -> Result<JsonNode, String> {
    let on_bytes = on_key.as_bytes();
    if policy == ConflictPolicy::Namespace {
        let mut map = indexmap::IndexMap::new();
        if let Some(fields) = left.as_object() {
            for (key, value) in fields {
                let name = if key.as_slice() == on_bytes {
                    key.clone()
                } else {
                    prefixed(left_prefix, key)
                };
                map.insert(name, clone_json(value)?);
            }
        }
        if let Some(fields) = right.as_object() {
            for (key, value) in fields {
                let name = if key.as_slice() == on_bytes {
                    key.clone()
                } else {
                    prefixed(right_prefix, key)
                };
                map.insert(name, clone_json(value)?);
            }
        }
        return Ok(JsonNode::Object(map));
    }

    let mut result = clone_json(left)?;
    if !right.is_object() {
        return Ok(result);
    }
    let mut collisions = shared_keys(left, right);
    if policy != ConflictPolicy::Error {
        collisions.retain(|key| key.as_slice() != on_bytes);
    }
    for key in collisions {
        if key.as_slice() == on_bytes {
            continue;
        }
        match policy {
            ConflictPolicy::Error => {
                conflicts.push(key);
                continue;
            }
            ConflictPolicy::Left => continue,
            ConflictPolicy::Right => {
                if let (JsonNode::Object(fields), Some(value)) =
                    (&mut result, right.get_bytes(&key))
                {
                    fields.insert(key, clone_json(value)?);
                }
            }
            ConflictPolicy::Namespace => {}
        }
    }
    if policy != ConflictPolicy::Error
        && let (JsonNode::Object(fields), Some(right_fields)) = (&mut result, right.as_object())
    {
        for (key, value) in right_fields {
            if key.as_slice() == on_bytes {
                continue;
            }
            let left_has = left
                .as_object()
                .map(|left_fields| left_fields.contains_key(key.as_slice()))
                .unwrap_or(false);
            if !left_has {
                fields.insert(key.clone(), clone_json(value)?);
            }
        }
    }
    Ok(result)
}

fn prefixed(prefix: &str, key: &[u8]) -> Vec<u8> {
    let mut name = prefix.as_bytes().to_vec();
    name.extend_from_slice(key);
    name
}

fn apply_namespace(record: &JsonNode, on_key: &str, prefix: &str) -> Result<JsonNode, String> {
    let mut map = indexmap::IndexMap::new();
    let Some(fields) = record.as_object() else {
        return Ok(JsonNode::Object(map));
    };
    for (key, value) in fields {
        let name = if key.as_slice() == on_key.as_bytes() {
            key.clone()
        } else {
            prefixed(prefix, key)
        };
        map.insert(name, clone_json(value)?);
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

pub struct JoinSpec<'a> {
    pub left_prefix: &'a str,
    pub right_prefix: &'a str,
    pub columns: &'a [String],
}

pub fn join_rows(
    left_rows: &JsonNode,
    right_rows: &JsonNode,
    on_field: &str,
    kind: JoinKind,
    policy: ConflictPolicy,
    spec: &JoinSpec,
) -> Result<JoinResult, String> {
    let left_prefix = spec.left_prefix;
    let right_prefix = spec.right_prefix;
    let columns = spec.columns;
    let mut result = JoinResult {
        ok: false,
        rows: None,
        error: String::new(),
        conflicts: Vec::new(),
    };
    if on_field.is_empty() {
        result.error = "join_requires_on_field".to_string();
        return Ok(result);
    }
    let (JsonNode::Array(left_items), JsonNode::Array(right_items)) = (left_rows, right_rows)
    else {
        result.error = "join_requires_arrays".to_string();
        return Ok(result);
    };

    let mut right_index: HashMap<Vec<u8>, Vec<&JsonNode>> = HashMap::new();
    for record in right_items {
        right_index
            .entry(join_key(record, on_field)?)
            .or_default()
            .push(record);
    }
    let mut matched_right: HashSet<Vec<u8>> = HashSet::new();
    let mut out_rows: Vec<JsonNode> = Vec::new();

    for left in left_items {
        let left_key = join_key(left, on_field)?;
        if let Some(matches) = right_index.get(&left_key) {
            for right in matches {
                let mut conflicts: Vec<Vec<u8>> = Vec::new();
                let merged = merge_records_with_policy(
                    left,
                    right,
                    on_field,
                    policy,
                    left_prefix,
                    right_prefix,
                    &mut conflicts,
                )?;
                if policy == ConflictPolicy::Error && !conflicts.is_empty() {
                    out_rows.push(clone_json(left)?);
                    result.conflicts.extend(conflicts);
                } else {
                    out_rows.push(merged);
                }
            }
            matched_right.insert(left_key);
        } else if kind == JoinKind::Left || kind == JoinKind::Outer {
            out_rows.push(if policy == ConflictPolicy::Namespace {
                apply_namespace(left, on_field, left_prefix)?
            } else {
                clone_json(left)?
            });
        }
    }

    if kind == JoinKind::Right || kind == JoinKind::Outer {
        for right in right_items {
            let right_key = join_key(right, on_field)?;
            if !matched_right.contains(&right_key) {
                out_rows.push(if policy == ConflictPolicy::Namespace {
                    apply_namespace(right, on_field, right_prefix)?
                } else {
                    clone_json(right)?
                });
            }
        }
    }

    if policy == ConflictPolicy::Error && !result.conflicts.is_empty() {
        result.ok = false;
        result.error = "join_conflict".to_string();
        return Ok(result);
    }

    if !columns.is_empty() {
        let mut projected = Vec::new();
        for row in &out_rows {
            projected.push(project_row(row, columns)?);
        }
        out_rows = projected;
    }
    result.ok = true;
    result.rows = Some(JsonNode::array(out_rows));
    Ok(result)
}

pub fn run_join(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    let on_field = strip_space(&super::args::get_opt(options, "on", "")).to_string();
    if on_field.is_empty() {
        write_stderr(b"join requires --on FIELD\n");
        return Ok(2);
    }
    let left_path = if let Some(value) = options.get("left") {
        value.clone()
    } else if !args.is_empty() {
        args[0].clone()
    } else {
        String::new()
    };
    let right_path = if let Some(value) = options.get("right") {
        value.clone()
    } else if args.len() >= 2 {
        args[1].clone()
    } else {
        String::new()
    };
    if left_path.is_empty() || right_path.is_empty() {
        write_stderr(b"join requires two inputs (positional FILEs or --left/--right)\n");
        return Ok(2);
    }
    let left_text = read_text(&left_path)?;
    let right_text = read_text(&right_path)?;
    let left_rows = extract_array(&parse_json(left_text.as_bytes())?);
    let right_rows = extract_array(&parse_json(right_text.as_bytes())?);
    if !left_rows.is_array() || !right_rows.is_array() {
        write_stderr(b"join requires array inputs\n");
        return Ok(2);
    }
    let kind_text =
        super::json::to_lower_ascii(strip_space(&super::args::get_opt(options, "kind", "inner")));
    let kind = match kind_text.as_str() {
        "left" => JoinKind::Left,
        "right" => JoinKind::Right,
        "outer" => JoinKind::Outer,
        _ => JoinKind::Inner,
    };
    let policy_text = super::json::to_lower_ascii(strip_space(&super::args::get_opt(
        options, "conflict", "right",
    )));
    let policy = match policy_text.as_str() {
        "left" => ConflictPolicy::Left,
        "error" => ConflictPolicy::Error,
        "namespace" => ConflictPolicy::Namespace,
        _ => ConflictPolicy::Right,
    };
    let left_prefix = super::args::get_opt(options, "left-prefix", "left_");
    let right_prefix = super::args::get_opt(options, "right-prefix", "right_");
    let joined = join_rows(
        &left_rows,
        &right_rows,
        &on_field,
        kind,
        policy,
        &JoinSpec {
            left_prefix: &left_prefix,
            right_prefix: &right_prefix,
            columns: &select_columns(options),
        },
    )?;
    if !joined.ok {
        let mut message = b"join failed: ".to_vec();
        message.extend_from_slice(joined.error.as_bytes());
        write_stderr(&message);
        let value = JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string("join")),
            ("error", JsonNode::string(&joined.error)),
            ("error_kind", JsonNode::string("input")),
            (
                "conflicts",
                JsonNode::array(
                    joined
                        .conflicts
                        .iter()
                        .map(|key| JsonNode::Str(key.clone()))
                        .collect(),
                ),
            ),
        ]);
        write_plain(&value, options)?;
        return Ok(2);
    }
    if let Some(rows) = joined.rows {
        write_value(&rows, options)?;
    }
    Ok(0)
}
