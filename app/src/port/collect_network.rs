//! The network half of `collect`:
//! `selectedSections`, `CollectRequest`, `runCollectNetwork` and the
//! `runCollect` dispatch between network mode and the file mode.
//!
//! `collectEntity` (the data-only collector) lives in `collect_entity.rs`, and
//! the file aggregation in `collect.rs`; this file is the option/envelope
//! plumbing both share.

use std::collections::HashMap;

use super::args::get_opt;
use super::commands_search::parse_int_option;
use super::config::load_config;
use super::fetch::Fetcher;
use super::node::JsonNode;
use super::output::write_result;
use super::slot_set::SlotSet;

use super::json::to_lower_ascii;

/// `CollectRequest`.
pub struct CollectRequest {
    pub kind: String,
    pub identifier: String,
    pub sections: SlotSet,
    pub max_depth: i64,
    pub profile: String,
    pub dry_run: bool,
    pub refresh: bool,
    pub no_cache: bool,
    pub plan_only: bool,
}

/// `selectedSections`: `--profile complete`, the per-section flags, then the
/// `--include`/`--exclude` overrides; an empty result means `members`.
pub fn selected_sections(options: &HashMap<String, String>) -> SlotSet {
    let mut sections = SlotSet::new();
    let complete = get_opt(options, "profile", "") == "complete";
    if complete {
        sections = super::slot_set::to_hash_set(&[
            "members", "albums", "reviews", "similar", "links", "lyrics",
        ]);
    } else {
        for name in ["members", "albums", "reviews", "similar", "links", "lyrics"] {
            if options.contains_key(name) {
                sections.include(name.as_bytes().to_vec());
            }
        }
    }
    for raw in get_opt(options, "include", "").split(',') {
        let name = super::json::strip_space(raw);
        if !name.is_empty() {
            sections.include(name.as_bytes().to_vec());
        }
    }
    for raw in get_opt(options, "exclude", "").split(',') {
        let name = super::json::strip_space(raw);
        if !name.is_empty() {
            sections.exclude(name.as_bytes());
        }
    }
    if sections.is_empty() {
        sections.include("members".as_bytes().to_vec());
    }
    sections
}

/// `entityFieldValue`: `entity["fields"][name]["value"]` when it is a string.
pub fn entity_field_value(entity: &JsonNode, name: &str) -> Vec<u8> {
    let Some(fields) = entity.get("fields") else {
        return Vec::new();
    };
    if !fields.is_object() {
        return Vec::new();
    }
    let Some(field) = fields.get(name) else {
        return Vec::new();
    };
    match field.get("value").and_then(JsonNode::as_str) {
        Some(value) => value.to_vec(),
        None => Vec::new(),
    }
}

/// `entityUrlOf`.
pub fn entity_url_of(node: &JsonNode) -> Vec<u8> {
    if let Some(resolution) = node.get("resolution")
        && resolution.is_object()
        && let Some(entity) = resolution.get("entity")
        && entity.is_object()
        && let Some(url) = entity.get("url").and_then(JsonNode::as_str)
    {
        return url.to_vec();
    }
    if let Some(entity) = node.get("entity")
        && entity.is_object()
    {
        for key in ["source_url", "canonical_url", "url"] {
            if let Some(value) = entity.get(key).and_then(JsonNode::as_str) {
                return value.to_vec();
            }
        }
    }
    Vec::new()
}

/// `jsonStr`.
pub fn json_str(node: &JsonNode, key: &str, fallback: &str) -> String {
    match node.get(key).and_then(JsonNode::as_str) {
        Some(value) => String::from_utf8_lossy(value).into_owned(),
        None => fallback.to_string(),
    }
}

pub fn options_from_request(request: &CollectRequest) -> HashMap<String, String> {
    let mut options = HashMap::new();
    if request.dry_run {
        options.insert("dry-run".to_string(), "true".to_string());
    }
    if request.refresh {
        options.insert("refresh".to_string(), "true".to_string());
    }
    if request.no_cache {
        options.insert("no-cache".to_string(), "true".to_string());
    }
    options.insert("profile".to_string(), request.profile.clone());
    options.insert("max-depth".to_string(), request.max_depth.to_string());
    for section in request.sections.iter_slots() {
        options.insert(
            String::from_utf8_lossy(section).into_owned(),
            "true".to_string(),
        );
    }
    options
}

/// `runCollectNetwork`: the CLI adapter, including the `--max-requests` and
/// `--max-depth` parsing (both fall back instead of raising).
pub fn run_collect_network(
    args: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    let Some((kind_argument, rest)) = args.split_first() else {
        return super::collect::run_collect_files(args, options);
    };
    let kind = to_lower_ascii(kind_argument);
    let identifier = rest.join(" ");
    let mut config = load_config(&get_opt(options, "config", ""))?;
    config.apply_runtime_overrides(options)?;
    let mut fetcher = Fetcher::new(config);
    if let Some(raw) = options.get("max-requests") {
        let limit = parse_int_option(raw).unwrap_or(-1);
        fetcher.set_request_limit(limit);
    }
    let max_depth = parse_int_option(&get_opt(options, "max-depth", "1")).unwrap_or(1);
    let request = CollectRequest {
        kind,
        identifier,
        sections: selected_sections(options),
        max_depth,
        profile: get_opt(options, "profile", ""),
        dry_run: options.contains_key("dry-run"),
        refresh: options.contains_key("refresh"),
        no_cache: options.contains_key("no-cache"),
        plan_only: options.contains_key("plan"),
    };
    let value = super::collect_entity::collect_entity(&mut fetcher, &request)?;
    write_result(&value, options)?;
    Ok(0)
}

/// `runCollect`: network mode for a known KIND with at least two arguments,
/// file aggregation otherwise.
pub fn run_collect(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    const NET_KINDS: [&str; 6] = ["band", "album", "artist", "label", "member", "person"];
    let network = args.len() >= 2 && NET_KINDS.contains(&to_lower_ascii(&args[0]).as_str());
    if network {
        run_collect_network(args, options)
    } else {
        super::collect::run_collect_files(args, options)
    }
}

#[cfg(test)]
#[path = "collect_network_tests.rs"]
mod tests;
