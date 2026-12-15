//! Field-level delta between entities.

use std::collections::HashMap;
use std::collections::HashSet;

use super::node::JsonNode;
use super::output::write_result;
use super::selector::is_field_envelope;
use super::source::parse_file;

fn field_value_node(node: &JsonNode) -> &JsonNode {
    if is_field_envelope(node)
        && let Some(value) = node.get("value")
    {
        return value;
    }
    node
}

fn union_keys(left: &JsonNode, right: &JsonNode) -> Vec<Vec<u8>> {
    let mut seen: HashSet<Vec<u8>> = HashSet::new();
    let mut result = Vec::new();
    for node in [left, right] {
        if let Some(fields) = node.as_object() {
            for key in fields.keys() {
                if seen.insert(key.clone()) {
                    result.push(key.clone());
                }
            }
        }
    }
    result.sort();
    result
}

fn change_node(
    name_key: &str,
    name: &[u8],
    left: &JsonNode,
    right: &JsonNode,
    status: &str,
) -> JsonNode {
    JsonNode::object(vec![
        (name_key, JsonNode::Str(name.to_vec())),
        ("left", left.clone()),
        ("right", right.clone()),
        ("status", JsonNode::string(status)),
    ])
}

fn diff_envelopes(left: &JsonNode, right: &JsonNode) -> (JsonNode, JsonNode, JsonNode) {
    let empty = JsonNode::object(Vec::new());
    let lf = if left.is_object() { left } else { &empty };
    let rf = if right.is_object() { right } else { &empty };
    let mut changes = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for key in union_keys(lf, rf) {
        let in_left = lf.get_bytes(&key);
        let in_right = rf.get_bytes(&key);
        let lv = match in_left {
            Some(node) => field_value_node(node).clone(),
            None => JsonNode::Null,
        };
        let rv = match in_right {
            Some(node) => field_value_node(node).clone(),
            None => JsonNode::Null,
        };
        match (in_left.is_some(), in_right.is_some()) {
            (true, true) => {
                if lv == rv {
                    continue;
                }
                changes.push(change_node("field", &key, &lv, &rv, "changed"));
            }
            (false, true) => {
                changes.push(change_node("field", &key, &JsonNode::Null, &rv, "added"));
                added.push(JsonNode::Str(key));
            }
            (true, false) => {
                changes.push(change_node("field", &key, &lv, &JsonNode::Null, "removed"));
                removed.push(JsonNode::Str(key));
            }
            (false, false) => {}
        }
    }
    (
        JsonNode::array(changes),
        JsonNode::array(added),
        JsonNode::array(removed),
    )
}

fn name_key(entry: &JsonNode) -> Vec<u8> {
    if !entry.is_object() {
        return Vec::new();
    }
    for key in ["name", "label", "text", "title", "url"] {
        if let Some(node) = entry.get(key) {
            return node.as_str().unwrap_or(b"").to_vec();
        }
    }
    Vec::new()
}

fn diff_named(left: &JsonNode, right: &JsonNode) -> (JsonNode, JsonNode, JsonNode) {
    let mut lm: HashMap<Vec<u8>, &JsonNode> = HashMap::new();
    let mut rm: HashMap<Vec<u8>, &JsonNode> = HashMap::new();
    if let Some(entries) = left.as_array() {
        for entry in entries {
            let key = name_key(entry);
            if !key.is_empty() {
                lm.insert(key, entry);
            }
        }
    }
    if let Some(entries) = right.as_array() {
        for entry in entries {
            let key = name_key(entry);
            if !key.is_empty() {
                rm.insert(key, entry);
            }
        }
    }
    let mut keys: Vec<Vec<u8>> = Vec::new();
    let mut seen: HashSet<Vec<u8>> = HashSet::new();
    for key in lm.keys() {
        if seen.insert(key.clone()) {
            keys.push(key.clone());
        }
    }
    for key in rm.keys() {
        if seen.insert(key.clone()) {
            keys.push(key.clone());
        }
    }
    keys.sort();

    let mut changes = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for key in keys {
        let in_left = lm.get(&key);
        let in_right = rm.get(&key);
        let lv = match in_left {
            Some(node) => (*node).clone(),
            None => JsonNode::Null,
        };
        let rv = match in_right {
            Some(node) => (*node).clone(),
            None => JsonNode::Null,
        };
        match (in_left.is_some(), in_right.is_some()) {
            (true, true) => {
                if lv == rv {
                    continue;
                }
                changes.push(change_node("name", &key, &lv, &rv, "changed"));
            }
            (false, true) => {
                changes.push(change_node("name", &key, &JsonNode::Null, &rv, "added"));
                added.push(JsonNode::Str(key));
            }
            (true, false) => {
                changes.push(change_node("name", &key, &lv, &JsonNode::Null, "removed"));
                removed.push(JsonNode::Str(key));
            }
            (false, false) => {}
        }
    }
    (
        JsonNode::array(changes),
        JsonNode::array(added),
        JsonNode::array(removed),
    )
}

pub fn diff_entities(left: &JsonNode, right: &JsonNode) -> JsonNode {
    let empty = JsonNode::object(Vec::new());
    let left_fields = left
        .get("fields")
        .filter(|node| node.is_object())
        .unwrap_or(&empty);
    let right_fields = right
        .get("fields")
        .filter(|node| node.is_object())
        .unwrap_or(&empty);

    let (changes, added, removed) = diff_envelopes(left_fields, right_fields);

    let mut output = indexmap::IndexMap::new();
    output.insert(b"ok".to_vec(), JsonNode::boolean(true));
    output.insert(b"operation".to_vec(), JsonNode::string("diff"));
    output.insert(b"changes".to_vec(), changes);
    output.insert(b"added".to_vec(), added);
    output.insert(b"removed".to_vec(), removed);

    for section in ["relationships", "links"] {
        let lsec = section_array(left, section);
        let rsec = section_array(right, section);
        let lsec_len = lsec.as_array().map(Vec::len).unwrap_or(0);
        let rsec_len = rsec.as_array().map(Vec::len).unwrap_or(0);
        if lsec_len > 0 || rsec_len > 0 {
            let (c, a, r) = diff_named(&lsec, &rsec);
            for (suffix, value) in [("changes", c), ("added", a), ("removed", r)] {
                output.insert(format!("{section}_{suffix}").into_bytes(), value);
            }
        }
    }

    JsonNode::Object(output)
}

fn section_array(entity: &JsonNode, section: &str) -> JsonNode {
    match entity.get(section) {
        Some(node) if node.is_array() => node.clone(),
        _ => JsonNode::array(Vec::new()),
    }
}

pub fn run_diff(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if args.len() != 2 {
        super::output::write_stderr(b"diff requires exactly two entity JSON file paths\n");
        return Ok(2);
    }
    let left = parse_file(&args[0]);
    let right = parse_file(&args[1]);
    let (left, right) = match (left, right) {
        (Ok(left), Ok(right)) => (left, right),
        _ => {
            super::output::write_stderr(b"diff failed to read or parse entity files\n");
            return Ok(1);
        }
    };

    let mut output = diff_entities(&left, &right);
    if let JsonNode::Object(fields) = &mut output {
        fields.insert(b"left_source".to_vec(), JsonNode::string(&args[0]));
        fields.insert(b"right_source".to_vec(), JsonNode::string(&args[1]));
    }
    write_result(&output, options)?;
    Ok(0)
}
