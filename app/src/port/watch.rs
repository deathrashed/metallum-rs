//! File snapshots and URL polling.

use std::collections::HashMap;

use super::args::get_opt;
use super::commands::configured;
use super::commands_search::parse_int_option;
use super::fetch::Fetcher;
use super::json::compact;
use super::node::JsonNode;
use super::output::{write_result, write_stderr};
use super::source::parse_file;
use super::types::SCHEMA_VERSION;

fn field_value_node(node: &JsonNode) -> &JsonNode {
    if node.is_object()
        && let Some(value) = node.get("value")
    {
        return value;
    }
    node
}

pub fn snapshot_fields(entity: &JsonNode) -> JsonNode {
    match entity.get("fields") {
        Some(fields) if fields.is_object() => fields.clone(),
        _ => JsonNode::object(Vec::new()),
    }
}

pub fn watch_timeline(snapshots: &[JsonNode]) -> JsonNode {
    let mut timeline = Vec::new();
    if snapshots.len() >= 2 {
        for index in 0..snapshots.len() - 1 {
            let before = snapshot_fields(&snapshots[index]);
            let after = snapshot_fields(&snapshots[index + 1]);
            let mut names: Vec<Vec<u8>> = Vec::new();
            if let Some(fields) = before.as_object() {
                for name in fields.keys() {
                    if !names.iter().any(|item| item == name) {
                        names.push(name.clone());
                    }
                }
            }
            if let Some(fields) = after.as_object() {
                for name in fields.keys() {
                    if !names.iter().any(|item| item == name) {
                        names.push(name.clone());
                    }
                }
            }

            let mut changes = Vec::new();
            for name in names {
                let from_val = match before.get_bytes(&name) {
                    Some(node) => field_value_node(node).clone(),
                    None => JsonNode::Null,
                };
                let to_val = match after.get_bytes(&name) {
                    Some(node) => field_value_node(node).clone(),
                    None => JsonNode::Null,
                };
                if compact(&from_val) != compact(&to_val) {
                    changes.push(JsonNode::object(vec![
                        ("field", JsonNode::Str(name)),
                        ("from", from_val),
                        ("to", to_val),
                    ]));
                }
            }
            timeline.push(JsonNode::object(vec![
                ("from", JsonNode::int(index as i64)),
                ("to", JsonNode::int(index as i64 + 1)),
                ("changes", JsonNode::array(changes)),
            ]));
        }
    }

    JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("watch")),
        ("timeline", JsonNode::array(timeline)),
    ])
}

/// `collectFromUrl`: polls `url` `--count` times (force-refreshing past the
/// cache), sleeping `--interval` seconds between polls, one snapshot per poll.
fn collect_from_url(
    fetcher: &mut Fetcher,
    url: &str,
    options: &HashMap<String, String>,
) -> Result<Vec<JsonNode>, String> {
    let count = parse_int_option(&get_opt(options, "count", "2"))?;
    let interval = parse_int_option(&get_opt(options, "interval", "0"))?;
    let mut snapshots = Vec::new();
    for index in 0..count.max(0) {
        let response = fetcher.fetch_url(
            url.as_bytes(),
            options.contains_key("dry-run"),
            true,
            options.contains_key("no-cache"),
        );
        let base = vec![
            ("entity_type", JsonNode::string("url_snapshot")),
            ("schema_version", JsonNode::string(SCHEMA_VERSION)),
            ("source_url", JsonNode::string(url)),
        ];
        let mut fields = base;
        if response.skipped || !response.error.is_empty() {
            fields.push(("ok", JsonNode::boolean(false)));
            fields.push(("error", JsonNode::string(&response.error)));
            fields.push(("error_kind", JsonNode::string(&response.error_kind)));
            fields.push(("skip_reason", JsonNode::string(&response.skip_reason)));
        } else {
            let body = JsonNode::object(vec![("value", JsonNode::string(&response.body))]);
            fields.push(("fields", JsonNode::object(vec![("body", body)])));
        }
        snapshots.push(JsonNode::object(fields));
        if index + 1 < count && interval > 0 {
            std::thread::sleep(std::time::Duration::from_secs(interval as u64));
        }
    }
    Ok(snapshots)
}

/// `runWatch`. The fetcher is built first, before the call.
pub fn run_watch(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    let mut fetcher = Fetcher::new(configured(options)?);
    if args.is_empty() {
        write_stderr(b"watch requires FILE... or a single URL\n");
        return Ok(2);
    }
    let mut snapshots = Vec::new();
    let single_url =
        args.len() == 1 && (args[0].starts_with("http://") || args[0].starts_with("https://"));
    if single_url {
        match collect_from_url(&mut fetcher, &args[0], options) {
            Ok(polled) => snapshots = polled,
            Err(message) => {
                write_stderr(format!("watch: {message}\n").as_bytes());
                return Ok(1);
            }
        }
    } else {
        for path in args {
            if !std::path::Path::new(path).is_file() {
                let mut message = b"watch: file not found: ".to_vec();
                message.extend_from_slice(path.as_bytes());
                message.push(b'\n');
                write_stderr(&message);
                return Ok(1);
            }
            snapshots.push(parse_file(path)?);
        }
    }
    if snapshots.len() < 2 {
        write_stderr(b"watch requires at least two snapshots\n");
        return Ok(2);
    }
    let output = watch_timeline(&snapshots);
    write_result(&output, options)?;
    Ok(0)
}
