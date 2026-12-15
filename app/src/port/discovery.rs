//! The offline capability registries.

use super::command_specs::SPECS;
use super::node::JsonNode;
use super::types::SCHEMA_VERSION;

fn sort_by_name(items: &mut [JsonNode]) {
    items.sort_by(|left, right| {
        let left = left.get("name").and_then(JsonNode::as_str).unwrap_or(b"");
        let right = right.get("name").and_then(JsonNode::as_str).unwrap_or(b"");
        left.cmp(right)
    });
}

fn strings(values: &[&[u8]]) -> JsonNode {
    JsonNode::array(values.iter().map(JsonNode::string).collect())
}

fn option(name: &str, values: &[&[u8]], description: &str) -> JsonNode {
    JsonNode::object(vec![
        ("name", JsonNode::string(name)),
        ("values", strings(values)),
        ("description", JsonNode::string(description)),
    ])
}

fn engine_module(name: &str, kind: &str, note: &str) -> JsonNode {
    JsonNode::object(vec![
        ("name", JsonNode::string(name)),
        ("kind", JsonNode::string(kind)),
        ("note", JsonNode::string(note)),
    ])
}

pub fn capabilities_json() -> JsonNode {
    let mut commands: Vec<JsonNode> = SPECS
        .iter()
        .map(|spec| {
            JsonNode::object(vec![
                ("name", JsonNode::string(spec.name)),
                ("summary", JsonNode::string(spec.summary)),
                ("kind", JsonNode::string(spec.kind)),
                ("entity_target", JsonNode::string(spec.entity_target)),
                ("module", JsonNode::string(spec.module)),
                ("recursive", JsonNode::boolean(spec.recursive)),
            ])
        })
        .collect();
    sort_by_name(&mut commands);
    let command_count = commands.len() as i64;

    let universal_options = JsonNode::array(vec![
        option(
            "-f/--format",
            &[
                b"json",
                b"json-pretty",
                b"jsonl",
                b"compact",
                b"text",
                b"table",
                b"markdown",
            ],
            "Output serialization for rendered JSON.",
        ),
        option(
            "-o/--output",
            &[b"PATH"],
            "Write output to PATH instead of stdout.",
        ),
        option(
            "-s/--select",
            &[b"dotted.field.path"],
            "Project dotted normalized fields (comma list; repeats allowed).",
        ),
        option(
            "--value",
            &[],
            "Emit selected values without JSON/provenance envelopes.",
        ),
        option(
            "--view",
            &[b"canonical", b"compact"],
            "Full provenance envelopes or compact field values.",
        ),
        option("--config", &[b"PATH"], "Load configuration from PATH."),
        option("--refresh", &[], "Bypass cache for network fetches."),
        option("--no-cache", &[], "Do not read from or write to the cache."),
        option(
            "--dry-run",
            &[],
            "Resolve and report URLs without fetching.",
        ),
    ]);

    let engine_modules = JsonNode::array(vec![
        engine_module(
            "selector",
            "offline",
            "Dotted-path projection over entities/fields.",
        ),
        engine_module(
            "render",
            "offline",
            "Serialize JSON to json/pretty/jsonl/compact/text/table/markdown.",
        ),
        engine_module(
            "query_ast",
            "offline",
            "Parsed query AST for where/select/sort/limit pipelines.",
        ),
        engine_module(
            "collect",
            "network",
            "Recursive band/release collection plus local aggregation.",
        ),
        engine_module(
            "datasets",
            "offline",
            "Named, normalized dataset construction and store.",
        ),
        engine_module(
            "capabilities",
            "network",
            "Metal Archives dynamic endpoints (discography/lyrics/reviews/...).",
        ),
        engine_module(
            "schema",
            "offline",
            "Aggregates the metallum.v1 observed field catalog.",
        ),
        engine_module("diff", "offline", "Field-level delta between two entities."),
        engine_module(
            "watch",
            "offline",
            "Field-change timeline across snapshots.",
        ),
        engine_module("crawl", "network", "Bounded crawl into SQLite."),
        engine_module(
            "fetch",
            "network",
            "Shared policy-checked, paced, cached transport.",
        ),
        engine_module(
            "search",
            "network",
            "Normalized search and Advanced Search.",
        ),
        engine_module("parsers", "offline", "HTML -> metallum.v1 entity parsing."),
        engine_module(
            "templates",
            "offline",
            "Template packs for rendering saved JSON.",
        ),
        engine_module(
            "entity_service",
            "network",
            "Resolve + fetch + parse one entity.",
        ),
        engine_module(
            "normalize",
            "offline",
            "Key normalization and value cleanup.",
        ),
        engine_module(
            "render_packs",
            "offline",
            "Built-in + declarative dataset render packs.",
        ),
        engine_module(
            "paths",
            "offline",
            "Central safe filename/relative-path policy.",
        ),
    ]);

    let plugin_protocol = JsonNode::object(vec![
        ("version", JsonNode::string("metallum-plugin.v1")),
        (
            "boundary",
            JsonNode::string("JSON on stdin/stdout; diagnostics and progress on stderr"),
        ),
        (
            "actions_source",
            JsonNode::string("metallum actions -f json"),
        ),
        (
            "capabilities_source",
            JsonNode::string("metallum capabilities -f json"),
        ),
        ("schema_source", JsonNode::string("metallum schema -f json")),
        (
            "executable_prefix",
            JsonNode::string("metallum-action-<name>"),
        ),
        (
            "note",
            JsonNode::string(
                "Stable action/data boundaries for future external plugin processes (deemon, discogs, lastfm, swinsian, ...).",
            ),
        ),
    ]);

    JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("capabilities")),
        ("schema_version", JsonNode::string(SCHEMA_VERSION)),
        ("commands", JsonNode::Array(commands)),
        ("command_count", JsonNode::int(command_count)),
        ("universal_options", universal_options),
        ("engine_modules", engine_modules),
        ("plugin_protocol", plugin_protocol),
    ])
}

pub fn actions_json() -> JsonNode {
    let mut actions: Vec<JsonNode> = SPECS
        .iter()
        .filter(|spec| spec.action)
        .map(|spec| {
            let flags = JsonNode::array(
                spec.flags
                    .iter()
                    .map(|flag| JsonNode::string(*flag))
                    .collect(),
            );
            JsonNode::object(vec![
                ("name", JsonNode::string(spec.name)),
                ("target", JsonNode::string(spec.entity_target)),
                ("kind", JsonNode::string("network")),
                ("recursive", JsonNode::boolean(spec.recursive)),
                ("flags", flags),
            ])
        })
        .collect();
    sort_by_name(&mut actions);
    let action_count = actions.len() as i64;

    JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("actions")),
        ("schema_version", JsonNode::string(SCHEMA_VERSION)),
        (
            "plugin_protocol_version",
            JsonNode::string("metallum-plugin.v1"),
        ),
        ("actions", JsonNode::Array(actions)),
        ("action_count", JsonNode::int(action_count)),
    ])
}
