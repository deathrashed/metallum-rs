//! The offline commands.

use std::io::Read;

use super::args::{Parsed, get_opt};
use super::config::{AppConfig, config_json, load_config};
use super::discovery::{actions_json, capabilities_json};
use super::entity_types::entity_json;
use super::fetch::{Fetcher, fetch_result_json};
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::output::{emit_result, failure_exit_code, write_stdout};
use super::parsers::parse_page;

fn join_path(base: &str, leaf: &str) -> String {
    std::path::Path::new(base)
        .join(leaf)
        .to_string_lossy()
        .into_owned()
}

pub fn inventory_json() -> JsonNode {
    let project_dir = std::env::var("METALLUM_PROJECT_DIR").unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let download_dir = join_path(&home, "Downloads");
    JsonNode::object(vec![
        ("project", JsonNode::string(project_dir)),
        (
            "reviewed_evidence",
            JsonNode::array(
                [
                    "artist-source.txt",
                    "artist-page.md",
                    "album-source.txt",
                    "album-page.md",
                    "label-source.txt",
                    "label-page.md",
                    "member-source.txt",
                    "member-page.md",
                ]
                .iter()
                .map(|name| JsonNode::string(join_path(&download_dir, name)))
                .collect(),
            ),
        ),
        ("screenshots_reviewed", JsonNode::int(9)),
        ("reused_work", JsonNode::array(Vec::new())),
        (
            "excluded",
            JsonNode::array(vec![
                JsonNode::string("browser automation, CAPTCHA solving, access-control bypasses"),
                JsonNode::string("label contact values from supplied evidence"),
            ]),
        ),
    ])
}

fn canonical_genres() -> Vec<&'static str> {
    vec![
        "Acid",
        "Acoustic",
        "Alternative Metal",
        "Ambient",
        "Anarcho Punk",
        "Atmospheric Black Metal",
        "Atmospheric Doom Metal",
        "Avantgarde",
        "Beatdown Hardcore",
        "Black Metal",
        "Black 'n' Roll",
        "Blackened Crust",
        "Blackened Death Metal",
        "Blackened Doom Metal",
        "Blackened Grindcore",
        "Blackened Heavy Metal",
        "Blackened Sludge",
        "Blackgaze",
        "Brutal Death Metal",
        "Crossover",
        "Crust",
        "Dark Ambient",
        "Dark Metal",
        "Death 'n' Roll",
        "Death Metal",
        "Deathcore",
        "Depressive Black Metal",
        "Doom Metal",
        "Drone Metal",
        "Dungeon Synth",
        "Electric Guitar",
        "Electronic",
        "Epic Doom Metal",
        "Epic Heavy Metal",
        "Experimental",
        "Folk Metal",
        "Funk Metal",
        "Funeral Doom Metal",
        "Gothic Metal",
        "Gothic Rock",
        "Grindcore",
        "Groove Metal",
        "Hard Rock",
        "Hardcore",
        "Heavy Metal",
        "Industrial",
        "Industrial Black Metal",
        "Industrial Metal",
        "Instrumental",
        "Loud Rock",
        "Mathcore",
        "Melodic Black Metal",
        "Melodic Death Metal",
        "Melodic Doom Metal",
        "Melodic Heavy Metal",
        "Melodic Metalcore",
        "Metalcore",
        "Neo-Classical Metal",
        "Neo-folk",
        "New Wave of British Heavy Metal",
        "Noise",
        "Nu Metal",
        "Pagan Black Metal",
        "Pagan Metal",
        "Pirate Metal",
        "Pop Rock",
        "Post-Black Metal",
        "Post-Hardcore",
        "Post-Metal",
        "Power Metal",
        "Power Electronics",
        "Progressive Black Metal",
        "Progressive Death Metal",
        "Progressive Metal",
        "Progressive Rock",
        "Psychedelic Rock",
        "Punk",
        "Raw Black Metal",
        "Rock",
        "Screamo",
        "Shoegaze",
        "Slam Death Metal",
        "Sludge Metal",
        "Southern Metal",
        "Speed Metal",
        "Stoner Metal",
        "Stoner Rock",
        "Symphonic Black Metal",
        "Symphonic Metal",
        "Tech Death",
        "Thrash Metal",
        "Unblack Metal",
        "Viking Metal",
    ]
}

pub fn genres_json() -> JsonNode {
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("genres")),
        (
            "note",
            JsonNode::string(
                "Canonical Metal Archives genre list. Genre browsing itself is cookie-gated; use 'search band --genre' / 'resolve band --genre' to filter by genre.",
            ),
        ),
        (
            "genres",
            JsonNode::array(
                canonical_genres()
                    .iter()
                    .map(|genre| JsonNode::string(*genre))
                    .collect(),
            ),
        ),
    ])
}

fn stdin_is_tty() -> bool {
    nix::unistd::isatty(std::io::stdin()).unwrap_or(false)
}

/// `localSource`: "file://" & path.absolutePath when that starts
/// with "/", else the path as given.
fn local_source(path: &str) -> String {
    let absolute = if path.starts_with('/') {
        path.to_string()
    } else {
        let root = std::env::current_dir()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default();
        join_path(&root, path)
    };
    if absolute.starts_with('/') {
        format!("file://{absolute}")
    } else {
        path.to_string()
    }
}

/// `parse FILE [--page-type TYPE] [--source-url URL]`
fn run_parse(
    positionals: &[String],
    options: &std::collections::HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err("parse requires FILE".to_string());
    }
    let path = &positionals[0];
    let html = std::fs::read(path).map_err(|_| format!("cannot open: {path}"))?;
    let source_url = get_opt(options, "source-url", &local_source(path));
    let page_type = get_opt(options, "page-type", "auto");
    let entity = parse_page(&html, source_url.as_bytes(), page_type.as_bytes())?;
    emit_result(&entity_json(&entity), options)
}

/// `validate FILE...`
fn run_validate(
    positionals: &[String],
    options: &std::collections::HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err("validate requires FILE...".to_string());
    }
    let report = super::validate::validate_files(positionals);
    emit_result(&report, options)?;
    let failed = report.get("status").and_then(|node| node.as_str()) == Some(b"fail".as_slice());
    Ok(if failed { 1 } else { 0 })
}

fn read_stdin() -> Result<Vec<u8>, String> {
    let mut buffer = Vec::new();
    std::io::stdin()
        .read_to_end(&mut buffer)
        .map_err(|error| error.to_string())?;
    Ok(buffer)
}

/// `configured`: `loadConfig` plus the runtime overrides.
pub(super) fn configured(
    options: &std::collections::HashMap<String, String>,
) -> Result<AppConfig, String> {
    let mut config = load_config(&get_opt(options, "config", ""))?;
    config.apply_runtime_overrides(options)?;
    Ok(config)
}

/// `fetch URL`: the fetch envelope without the body.
fn run_fetch(
    positionals: &[String],
    options: &std::collections::HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err("fetch requires URL".to_string());
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let response = fetcher.fetch_url(
        positionals[0].as_bytes(),
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    );
    emit_result(&fetch_result_json(&response, false), options)
}

/// `get URL`: raw/text/json pass the body through, everything else prints the
/// envelope. `--json` merges the parsed body, and a parse failure becomes
/// `response_is_not_json:<msg>` with exit 7.
fn run_get(
    positionals: &[String],
    options: &std::collections::HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err("get requires URL".to_string());
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let response = fetcher.fetch_url(
        positionals[0].as_bytes(),
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    );
    let output = get_opt(options, "output", "");
    let raw = options.contains_key("raw");
    let text = options.contains_key("text");
    let as_json = options.contains_key("json");
    let envelope = fetch_result_json(&response, !(raw || text || as_json));
    let code = failure_exit_code(&envelope);
    if code != 0 || response.skipped {
        return emit_result(&envelope, options);
    }
    if raw || text {
        if output.is_empty() {
            write_stdout(&response.body);
        } else {
            let _ = std::fs::write(&output, &response.body);
        }
        return Ok(0);
    }
    if as_json {
        match parse_json(&response.body) {
            Ok(value) => {
                let mut json_envelope = envelope;
                json_envelope.set(b"json", value);
                emit_result(&json_envelope, options)?;
                return Ok(0);
            }
            Err(message) => {
                let mut parse_error = envelope;
                parse_error.set(b"ok", JsonNode::boolean(false));
                parse_error.set(
                    b"error",
                    JsonNode::string(format!("response_is_not_json:{message}")),
                );
                parse_error.set(b"error_kind", JsonNode::string("parse"));
                emit_result(&parse_error, options)?;
                return Ok(7);
            }
        }
    }
    emit_result(&envelope, options)?;
    Ok(0)
}

pub fn run_command(parsed: &Parsed) -> Result<i32, String> {
    match parsed.command.as_str() {
        "capabilities" => emit_result(&capabilities_json(), &parsed.options),
        "actions" => emit_result(&actions_json(), &parsed.options),
        "config" => {
            let config = configured(&parsed.options)?;
            let value = JsonNode::object(vec![
                ("ok", JsonNode::boolean(true)),
                ("operation", JsonNode::string("config")),
                ("config", config_json(&config)),
            ]);
            emit_result(&value, &parsed.options)
        }
        "inventory" => emit_result(&inventory_json(), &parsed.options),
        "genres" => emit_result(&genres_json(), &parsed.options),
        "render" => {
            let input = if !parsed.positionals.is_empty() {
                let path = &parsed.positionals[0];
                std::fs::read(path).map_err(|_| format!("cannot open: {path}"))?
            } else if stdin_is_tty() {
                return Err("render requires FILE or piped JSON".to_string());
            } else {
                read_stdin()?
            };
            let value = parse_json(&input)?;
            emit_result(&value, &parsed.options)
        }
        "diff" => super::diff::run_diff(&parsed.positionals, &parsed.options),
        "schema" => super::schema::run_schema(&parsed.positionals, &parsed.options),
        "watch" => super::watch::run_watch(&parsed.positionals, &parsed.options),
        "query" => super::query::run_query(&parsed.positionals, &parsed.options),
        "expand" => super::expand::run_expand(&parsed.positionals, &parsed.options),
        "join" => super::join::run_join(&parsed.positionals, &parsed.options),
        "dataset" => super::datasets::run_dataset(&parsed.positionals, &parsed.options),
        "template" => super::templates::run_template(&parsed.positionals, &parsed.options),
        "pack" => super::render_packs::run_pack(&parsed.positionals, &parsed.options),
        "collect" => super::collect_network::run_collect(&parsed.positionals, &parsed.options),
        "parse" => run_parse(&parsed.positionals, &parsed.options),
        "validate" => run_validate(&parsed.positionals, &parsed.options),
        "fetch" => run_fetch(&parsed.positionals, &parsed.options),
        "get" => run_get(&parsed.positionals, &parsed.options),
        "search" => super::commands_search::run_search(&parsed.positionals, &parsed.options),
        "resolve" => super::commands_search::run_resolve(&parsed.positionals, &parsed.options),
        "band" | "album" | "label" | "member" => super::commands_entity::run_entity(
            &parsed.command,
            &parsed.positionals,
            &parsed.options,
        ),
        "everything" => {
            super::commands_capabilities::run_everything(&parsed.positionals, &parsed.options)
        }
        "discography" => {
            super::commands_capabilities::run_discography(&parsed.positionals, &parsed.options)
        }
        "lyrics" => super::commands_capabilities::run_lyrics(&parsed.positionals, &parsed.options),
        "media" => super::commands_capabilities::run_media(&parsed.positionals, &parsed.options),
        "reviews" | "similar" | "links" => super::commands_capabilities::run_band_section(
            &parsed.command,
            &parsed.positionals,
            &parsed.options,
        ),
        "roster" => super::commands_capabilities::run_roster(&parsed.positionals, &parsed.options),
        "genre-browse" => {
            super::commands_capabilities::run_genre_browse(&parsed.positionals, &parsed.options)
        }
        "crawl" => super::commands_store::run_crawl(&parsed.positionals, &parsed.options),
        "export" => super::commands_store::run_export(&parsed.positionals, &parsed.options),
        "resume" => super::commands_store::run_resume(&parsed.positionals, &parsed.options),
        "audit" => super::commands_store::run_audit(&parsed.positionals, &parsed.options),
        "http" => super::http_server::run_http(&parsed.positionals, &parsed.options),
        _ => Ok(0),
    }
}
