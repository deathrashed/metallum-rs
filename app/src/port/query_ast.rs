//! Evaluation of query stages.

pub use super::query_parse::{AggKind, QueryNode, QueryOp, parse_query};

use std::cmp::Ordering;

use super::json::float_text;
use super::node::JsonNode;
use super::selector::select_json;
fn scalar_text(node: &JsonNode) -> Vec<u8> {
    match node {
        JsonNode::Null => Vec::new(),
        JsonNode::Str(text) | JsonNode::RawNumber(text) => text.clone(),
        JsonNode::Int(value) => value.to_string().into_bytes(),
        JsonNode::Float(value) => float_text(*value).into_bytes(),
        JsonNode::Bool(value) => (if *value { "true" } else { "false" }).as_bytes().to_vec(),
        _ => Vec::new(),
    }
}

fn is_numeric(text: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(text).ok()?;
    let value: f64 = text.parse().ok()?;
    if value.is_nan() { None } else { Some(value) }
}

fn compare_values(lhs: &JsonNode, op: QueryOp, rhs: &str) -> bool {
    let lv = scalar_text(lhs);
    let rhs_bytes = rhs.as_bytes();
    let numeric = match (is_numeric(&lv), is_numeric(rhs_bytes)) {
        (Some(left), Some(right)) => Some((left, right)),
        _ => None,
    };
    match op {
        QueryOp::Eq => match numeric {
            Some((left, right)) => left == right,
            None => lv == rhs_bytes,
        },
        QueryOp::Ne => match numeric {
            Some((left, right)) => left != right,
            None => lv != rhs_bytes,
        },
        QueryOp::Gt => match numeric {
            Some((left, right)) => left > right,
            None => lv > rhs_bytes.to_vec(),
        },
        QueryOp::Ge => match numeric {
            Some((left, right)) => left >= right,
            None => lv >= rhs_bytes.to_vec(),
        },
        QueryOp::Lt => match numeric {
            Some((left, right)) => left < right,
            None => lv < rhs_bytes.to_vec(),
        },
        QueryOp::Le => match numeric {
            Some((left, right)) => left <= right,
            None => lv <= rhs_bytes.to_vec(),
        },
        QueryOp::Contains => contains(&lv, rhs_bytes),
        QueryOp::StartsWith => lv.starts_with(rhs_bytes),
        QueryOp::EndsWith => lv.ends_with(rhs_bytes),
        QueryOp::Matches => matches(&lv, rhs),
        QueryOp::In => in_list(&lv, rhs),
        QueryOp::NotIn => !in_list(&lv, rhs),
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn matches(value: &[u8], pattern: &str) -> bool {
    let Ok(text) = std::str::from_utf8(value) else {
        return false;
    };
    let Ok(regex) = regex::Regex::new(pattern) else {
        return false;
    };
    regex.is_match(text)
}

fn in_list(value: &[u8], rhs: &str) -> bool {
    for chunk in rhs.split(',') {
        for token in chunk.split([' ', '\t', '\x0b', '\r', '\n', '\x0c']) {
            let member = super::json::strip_space(token).as_bytes();
            if member.is_empty() {
                continue;
            }
            let numeric_match = match (is_numeric(value), is_numeric(member)) {
                (Some(left), Some(right)) => left == right,
                _ => false,
            };
            if numeric_match || value == member {
                return true;
            }
        }
    }
    false
}

fn eval_predicate(node: &QueryNode, entity: &JsonNode) -> Result<bool, String> {
    match node {
        QueryNode::Where { field, op, value } => {
            let selected = select_json(entity, std::slice::from_ref(field))?;
            Ok(compare_values(&selected, *op, value))
        }
        QueryNode::And(children) => {
            for child in children {
                if !eval_predicate(child, entity)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        QueryNode::Or(children) => {
            for child in children {
                if eval_predicate(child, entity)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        _ => Ok(false),
    }
}

fn project(entity: &JsonNode, fields: &[String]) -> Result<JsonNode, String> {
    let mut map = indexmap::IndexMap::new();
    for field in fields {
        let name = super::json::strip_space(field);
        if name.is_empty() {
            continue;
        }
        let value = select_json(entity, &[name.to_string()])?;
        map.insert(name.as_bytes().to_vec(), value);
    }
    Ok(JsonNode::Object(map))
}

fn sort_array(items: &[JsonNode], field: &str, desc: bool) -> Result<JsonNode, String> {
    let mut keyed: Vec<(Vec<u8>, JsonNode)> = Vec::with_capacity(items.len());
    for item in items {
        let key = scalar_text(&select_json(item, &[field.to_string()])?);
        keyed.push((key, item.clone()));
    }
    keyed.sort_by(|(left, _), (right, _)| {
        let mut ordering = match (is_numeric(left), is_numeric(right)) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
            _ => left.cmp(right),
        };
        if desc {
            ordering = ordering.reverse();
        }
        ordering
    });
    Ok(JsonNode::array(
        keyed.into_iter().map(|(_, node)| node).collect(),
    ))
}

fn dedupe(items: &[JsonNode], field: &str) -> Result<JsonNode, String> {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut result = Vec::new();
    for item in items {
        let key = scalar_text(&select_json(item, &[field.to_string()])?);
        if !seen.iter().any(|existing| existing == &key) {
            seen.push(key);
            result.push(item.clone());
        }
    }
    Ok(JsonNode::array(result))
}

fn group_by(items: &[JsonNode], field: &str) -> Result<JsonNode, String> {
    let mut map: indexmap::IndexMap<Vec<u8>, Vec<JsonNode>> = indexmap::IndexMap::new();
    for item in items {
        let key = scalar_text(&select_json(item, &[field.to_string()])?);
        map.entry(key).or_default().push(item.clone());
    }
    let mut output = indexmap::IndexMap::new();
    for (key, values) in map {
        output.insert(key, JsonNode::array(values));
    }
    Ok(JsonNode::Object(output))
}

fn aggregate_array(items: &[JsonNode], agg: AggKind, field: &str) -> Result<JsonNode, String> {
    if agg == AggKind::Count {
        return Ok(JsonNode::int(items.len() as i64));
    }
    let mut values: Vec<Vec<u8>> = Vec::with_capacity(items.len());
    for item in items {
        values.push(scalar_text(&select_json(item, &[field.to_string()])?));
    }
    if values.is_empty() {
        return Ok(JsonNode::Null);
    }
    if agg == AggKind::Avg {
        let mut sum = 0.0;
        let mut count = 0usize;
        for value in &values {
            if let Some(number) = is_numeric(value) {
                sum += number;
                count += 1;
            }
        }
        if count == 0 {
            return Ok(JsonNode::Null);
        }
        return Ok(JsonNode::float(sum / count as f64));
    }
    let numeric: Vec<Option<f64>> = values.iter().map(|value| is_numeric(value)).collect();
    if numeric.iter().all(Option::is_some) {
        let mut best = numeric[0].unwrap_or(0.0);
        for value in numeric.iter().flatten() {
            if (agg == AggKind::Min && *value < best) || (agg == AggKind::Max && *value > best) {
                best = *value;
            }
        }
        return Ok(JsonNode::float(best));
    }
    let mut best = values[0].clone();
    for value in &values {
        if (agg == AggKind::Min && value < &best) || (agg == AggKind::Max && value > &best) {
            best = value.clone();
        }
    }
    Ok(JsonNode::Str(best))
}

pub fn eval_query(nodes: &[QueryNode], data: &JsonNode) -> Result<JsonNode, String> {
    let mut current = match data {
        JsonNode::Array(items) => JsonNode::Array(items.clone()),
        JsonNode::Object(_) => JsonNode::Array(vec![data.clone()]),
        _ => JsonNode::Array(Vec::new()),
    };

    for node in nodes {
        match node {
            QueryNode::Where { .. } | QueryNode::And(_) | QueryNode::Or(_) => {
                if let JsonNode::Array(items) = &current {
                    let mut kept = Vec::new();
                    for item in items {
                        if eval_predicate(node, item)? {
                            kept.push(item.clone());
                        }
                    }
                    current = JsonNode::Array(kept);
                }
            }
            QueryNode::Select(fields) => {
                if let JsonNode::Array(items) = &current {
                    let mut projected = Vec::new();
                    for item in items {
                        projected.push(project(item, fields)?);
                    }
                    current = JsonNode::Array(projected);
                }
            }
            QueryNode::Sort { field, desc } => {
                if let JsonNode::Array(items) = &current {
                    current = sort_array(items, field, *desc)?;
                }
            }
            QueryNode::Limit(count) => {
                if let JsonNode::Array(items) = &mut current
                    && items.len() as i64 > *count
                {
                    items.truncate(*count as usize);
                }
            }
            QueryNode::Unique(field) => {
                if let JsonNode::Array(items) = &current {
                    current = dedupe(items, field)?;
                }
            }
            QueryNode::Group(field) => {
                if let JsonNode::Array(items) = &current {
                    current = group_by(items, field)?;
                }
            }
            QueryNode::Aggregate { agg, field } => match &current {
                JsonNode::Array(items) => {
                    current = aggregate_array(items, *agg, field)?;
                }
                JsonNode::Object(entries) => {
                    let mut output = indexmap::IndexMap::new();
                    for (key, value) in entries {
                        let aggregated = match value {
                            JsonNode::Array(items) => aggregate_array(items, *agg, field)?,
                            _ => JsonNode::Null,
                        };
                        output.insert(key.clone(), aggregated);
                    }
                    current = JsonNode::Object(output);
                }
                _ => {}
            },
        }
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::json::compact;
    use crate::port::json_parse::parse_json;

    fn run(expression: &str) -> JsonNode {
        let data = parse_json(
            br#"[{"name":"B","country":"US","year":2001},{"name":"A","country":"SE","year":1999},{"name":"C","country":"US","year":2005}]"#,
        )
        .expect("parses");
        eval_query(&parse_query(expression), &data).expect("evaluates")
    }

    #[test]
    fn stages_are_exact() {
        // The quoted literal is kept, so no row matches and count is 0.
        assert_eq!(compact(&run("where country == 'US' | count")), b"0");
        assert_eq!(
            compact(&run("sort year | select name")),
            br#"[{"name":"A"},{"name":"B"},{"name":"C"}]"#
        );
        assert_eq!(
            compact(&run("group country | count")),
            br#"{"US":2,"SE":1}"#
        );
        assert_eq!(compact(&run("avg year")), b"2001.6666666666667");
        assert_eq!(
            compact(&run("sort year desc | limit 1 | select name")),
            br#"[{"name":"C"}]"#
        );
        assert_eq!(
            compact(&run("unique country")),
            br#"[{"name":"B","country":"US","year":2001},{"name":"A","country":"SE","year":1999}]"#
        );
    }
}
