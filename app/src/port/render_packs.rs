//! The `pack` command.

use std::collections::HashMap;
use std::path::Path;

use super::json::to_lower_ascii;
use super::node::JsonNode;
use super::output::write_stderr;
use super::pack_builtin::render_pack;
use super::pack_declarative::render_pack_dir;
use super::render::write_rendered;
use super::source::parse_file;

fn expand_tilde(value: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    if value == "~" {
        return home;
    }
    if let Some(rest) = value.strip_prefix("~/") {
        return format!("{home}/{rest}");
    }
    value.to_string()
}

fn resolve_pack_argument(
    value: &str,
    dataset: &JsonNode,
    output_dir: &str,
) -> Result<JsonNode, String> {
    let expanded = expand_tilde(value);
    let expanded_path = Path::new(&expanded);
    let mut pack_dir = String::new();
    if expanded_path.is_file()
        && expanded_path
            .extension()
            .map(|ext| format!(".{}", to_lower_ascii(&ext.to_string_lossy())))
            .as_deref()
            == Some(".json")
    {
        pack_dir = expanded_path
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default();
    } else if expanded_path.is_dir() && expanded_path.join("pack.json").is_file() {
        pack_dir = expanded;
    }
    if pack_dir.is_empty() {
        let user_root = Path::new(&std::env::var("HOME").unwrap_or_default())
            .join(".config")
            .join("metallum")
            .join("packs")
            .join(value);
        if user_root.is_dir() && user_root.join("pack.json").is_file() {
            pack_dir = user_root.to_string_lossy().into_owned();
        }
    }
    if !pack_dir.is_empty() {
        return render_pack_dir(&pack_dir, dataset, output_dir);
    }
    render_pack(value, dataset, output_dir)
}

pub fn run_pack(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if args.is_empty() {
        write_stderr(b"pack requires a dataset FILE\n");
        return Ok(2);
    }
    let dataset_path = &args[0];
    if !Path::new(dataset_path).is_file() {
        let mut message = b"dataset file not found: ".to_vec();
        message.extend_from_slice(dataset_path.as_bytes());
        message.push(b'\n');
        write_stderr(&message);
        return Ok(2);
    }
    let dataset = parse_file(dataset_path)?;
    let pack_name = super::args::get_opt(options, "pack", "");
    if pack_name.is_empty() {
        write_stderr(b"pack requires --pack NAME_OR_DIR (obsidian|blogger|archive|PATH)\n");
        return Ok(2);
    }
    let output_dir = super::args::get_opt(options, "output", ".");
    let summary = resolve_pack_argument(&pack_name, &dataset, &output_dir)?;
    let format = super::args::get_opt(options, "format", "json");
    let view = super::args::get_opt(options, "view", "canonical");
    write_rendered(&summary, "", &format, &view, &[], false)?;
    let ok = matches!(summary.get("ok"), Some(JsonNode::Bool(true)));
    Ok(if ok { 0 } else { 1 })
}
