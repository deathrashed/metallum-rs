//! Declarative pack directories (`pack.json` manifests).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::json::strip_space;
use super::json_parse::{clone_json, parse_json};
use super::node::JsonNode;
use super::paths::{absolute_path, is_inside_root, join_within_root, safe_relative_path};
use super::templates::lookup;
use super::templates_engine::render_template;

struct PackFileSpec {
    path_template: String,
    template_file: String,
}

struct PackRepeatSpec {
    source: String,
    path_template: String,
    template_file: String,
}

struct PackManifest {
    name: String,
    files: Vec<PackFileSpec>,
    repeats: Vec<PackRepeatSpec>,
}

fn string_field(node: &JsonNode, key: &str) -> String {
    match node.get(key) {
        Some(value) => String::from_utf8_lossy(value.as_str().unwrap_or(b"")).into_owned(),
        None => String::new(),
    }
}

fn load_pack_manifest(pack_dir: &str) -> (PackManifest, String) {
    let mut manifest = PackManifest {
        name: String::new(),
        files: Vec::new(),
        repeats: Vec::new(),
    };
    let manifest_path = Path::new(pack_dir).join("pack.json");
    if !manifest_path.is_file() {
        return (manifest, "missing_manifest:pack.json".to_string());
    }
    let parsed = std::fs::read(&manifest_path)
        .map_err(|_| String::new())
        .and_then(|bytes| parse_json(&bytes));
    let parsed = match parsed {
        Ok(parsed) => parsed,
        Err(error) => return (manifest, format!("invalid_manifest:{error}")),
    };
    if !parsed.is_object() {
        return (manifest, "manifest_not_object".to_string());
    }
    manifest.name = strip_space(&string_field(&parsed, "name")).to_string();
    if manifest.name.is_empty() {
        return (manifest, "manifest_missing_name".to_string());
    }
    if let Some(files) = parsed.get("files") {
        let JsonNode::Array(entries) = files else {
            return (manifest, "files_not_array".to_string());
        };
        for entry in entries {
            if !entry.is_object() {
                return (manifest, "file_entry_not_object".to_string());
            }
            let path_template = strip_space(&string_field(entry, "path")).to_string();
            let template_file = strip_space(&string_field(entry, "template")).to_string();
            if path_template.is_empty() {
                return (manifest, "file_entry_missing_path".to_string());
            }
            if template_file.is_empty() {
                return (
                    manifest,
                    format!("file_entry_missing_template:{path_template}"),
                );
            }
            manifest.files.push(PackFileSpec {
                path_template,
                template_file,
            });
        }
    }
    if let Some(repeats) = parsed.get("repeat") {
        let JsonNode::Array(entries) = repeats else {
            return (manifest, "repeat_not_array".to_string());
        };
        for entry in entries {
            if !entry.is_object() {
                return (manifest, "repeat_entry_not_object".to_string());
            }
            let source = strip_space(&string_field(entry, "source")).to_string();
            let path_template = strip_space(&string_field(entry, "path")).to_string();
            let template_file = strip_space(&string_field(entry, "template")).to_string();
            if source.is_empty() {
                return (manifest, "repeat_entry_missing_source".to_string());
            }
            if path_template.is_empty() {
                return (manifest, "repeat_entry_missing_path".to_string());
            }
            if template_file.is_empty() {
                return (manifest, format!("repeat_entry_missing_template:{source}"));
            }
            manifest.repeats.push(PackRepeatSpec {
                source,
                path_template,
                template_file,
            });
        }
    }
    (manifest, String::new())
}

fn walk_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk_files(&path));
        } else if path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn pack_partials(pack_dir: &str) -> HashMap<String, String> {
    let mut partials = HashMap::new();
    let partial_root = Path::new(pack_dir).join("partials");
    if !partial_root.is_dir() {
        return partials;
    }
    for path in walk_files(&partial_root) {
        let Ok(relative) = path.strip_prefix(&partial_root) else {
            continue;
        };
        let rel = relative.to_string_lossy().into_owned();
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        partials.entry(stem).or_insert_with(|| text.clone());
        partials.insert(rel, text);
    }
    partials
}

fn read_pack_template(pack_dir: &str, name: &str) -> (String, String) {
    let rel = String::from_utf8_lossy(&safe_relative_path(name.as_bytes())).into_owned();
    let full = absolute_path(&Path::new(pack_dir).join(&rel).to_string_lossy());
    if !is_inside_root(pack_dir, &full.to_string_lossy()) {
        return (String::new(), format!("template_escapes_pack_dir:{name}"));
    }
    if !full.is_file() {
        return (String::new(), format!("template_missing:{name}"));
    }
    match std::fs::read(&full) {
        Ok(bytes) => (String::from_utf8_lossy(&bytes).into_owned(), String::new()),
        Err(error) => (String::new(), error.to_string()),
    }
}

fn with_band_context(dataset: &JsonNode) -> Result<JsonNode, String> {
    let mut result = clone_json(dataset)?;
    let Some(entity) = dataset.get("entity") else {
        return Ok(result);
    };
    if !entity.is_object() {
        return Ok(result);
    }
    let Some(fields) = entity.get("fields").and_then(JsonNode::as_object) else {
        return Ok(result);
    };
    let mut band = indexmap::IndexMap::new();
    for (key, field) in fields {
        if let Some(value) = field.get("value")
            && matches!(
                value,
                JsonNode::Str(_)
                    | JsonNode::RawNumber(_)
                    | JsonNode::Int(_)
                    | JsonNode::Float(_)
                    | JsonNode::Bool(_)
            )
        {
            band.insert(key.clone(), clone_json(value)?);
        }
    }
    if !band.is_empty()
        && let JsonNode::Object(map) = &mut result
    {
        map.insert(b"band".to_vec(), JsonNode::Object(band));
    }
    Ok(result)
}

fn pack_item_context(ctx: &JsonNode, var_name: &str, item: &JsonNode) -> Result<JsonNode, String> {
    let mut map = indexmap::IndexMap::new();
    if let Some(fields) = ctx.as_object() {
        for (key, value) in fields {
            map.insert(key.clone(), clone_json(value)?);
        }
    }
    if let Some(fields) = item.as_object() {
        for (key, value) in fields {
            map.insert(key.clone(), clone_json(value)?);
        }
        if let Some(JsonNode::Object(release)) = item.get("release") {
            for (key, value) in release {
                map.insert(key.clone(), clone_json(value)?);
            }
        }
    }
    map.insert(var_name.as_bytes().to_vec(), clone_json(item)?);
    Ok(JsonNode::Object(map))
}

fn error_entry(kind: &str, key: &str, value: &str, error: &str) -> JsonNode {
    JsonNode::object(vec![
        ("kind", JsonNode::string(kind)),
        (key, JsonNode::string(value)),
        ("error", JsonNode::string(error)),
    ])
}

pub(super) fn render_pack_dir(
    pack_dir: &str,
    dataset: &JsonNode,
    output_dir: &str,
) -> Result<JsonNode, String> {
    let _ = std::fs::create_dir_all(output_dir);
    let (manifest, load_error) = load_pack_manifest(pack_dir);
    if !load_error.is_empty() {
        return Ok(JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("error", JsonNode::string("pack_invalid")),
            ("error_kind", JsonNode::string("input")),
            ("detail", JsonNode::string(load_error)),
            ("pack_dir", JsonNode::string(pack_dir)),
        ]));
    }
    let partials = pack_partials(pack_dir);
    let ctx = with_band_context(dataset)?;
    let mut files: Vec<JsonNode> = Vec::new();
    let mut errors: Vec<JsonNode> = Vec::new();
    let mut rendered = 0i64;

    for spec in &manifest.files {
        let rel = strip_space(&render_template(&spec.path_template, &ctx, &partials)?).to_string();
        if rel.is_empty() {
            errors.push(error_entry(
                "file",
                "path_template",
                &spec.path_template,
                "empty_output_path",
            ));
            continue;
        }
        let (template, template_error) = read_pack_template(pack_dir, &spec.template_file);
        if !template_error.is_empty() {
            errors.push(error_entry(
                "file",
                "path_template",
                &spec.path_template,
                &template_error,
            ));
            continue;
        }
        match join_within_root(output_dir, &rel) {
            Ok(destination) => {
                if let Some(parent) = destination.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let text = render_template(&template, &ctx, &partials)?;
                std::fs::write(&destination, text.as_bytes()).map_err(|error| error.to_string())?;
                files.push(JsonNode::Str(safe_relative_path(rel.as_bytes())));
                rendered += 1;
            }
            Err(error) => {
                errors.push(error_entry(
                    "file",
                    "path_template",
                    &spec.path_template,
                    &error,
                ));
            }
        }
    }

    for repeat in &manifest.repeats {
        let list = lookup(dataset, &repeat.source)?;
        if !list.is_array() {
            let message = if list.is_null() {
                "source_missing"
            } else {
                "source_not_array"
            };
            errors.push(error_entry("repeat", "source", &repeat.source, message));
            continue;
        }
        let (template, template_error) = read_pack_template(pack_dir, &repeat.template_file);
        if !template_error.is_empty() {
            errors.push(error_entry(
                "repeat",
                "source",
                &repeat.source,
                &template_error,
            ));
            continue;
        }
        for (position, item) in list
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .enumerate()
        {
            let index = position as i64;
            let mut item_ctx = pack_item_context(&ctx, "item", item)?;
            if let JsonNode::Object(map) = &mut item_ctx {
                map.insert(b"loop_index".to_vec(), JsonNode::int(index));
                map.insert(b"loop_index1".to_vec(), JsonNode::int(index + 1));
            }
            let rel = strip_space(&render_template(
                &repeat.path_template,
                &item_ctx,
                &partials,
            )?)
            .to_string();
            if rel.is_empty() {
                let mut entry =
                    error_entry("repeat", "source", &repeat.source, "empty_output_path");
                if let JsonNode::Object(map) = &mut entry {
                    map.insert(b"index".to_vec(), JsonNode::int(index));
                }
                errors.push(entry);
            } else {
                match join_within_root(output_dir, &rel) {
                    Ok(destination) => {
                        if let Some(parent) = destination.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let text = render_template(&template, &item_ctx, &partials)?;
                        std::fs::write(&destination, text.as_bytes())
                            .map_err(|error| error.to_string())?;
                        files.push(JsonNode::Str(safe_relative_path(rel.as_bytes())));
                        rendered += 1;
                    }
                    Err(error) => {
                        errors.push(error_entry("repeat", "source", &repeat.source, &error));
                    }
                }
            }
        }
    }

    let file_count = files.len() as i64;
    let error_count = errors.len() as i64;
    Ok(JsonNode::object(vec![
        ("ok", JsonNode::boolean(rendered > 0)),
        ("pack", JsonNode::string(&manifest.name)),
        ("pack_dir", JsonNode::string(pack_dir)),
        ("output_dir", JsonNode::string(output_dir)),
        ("file_count", JsonNode::int(file_count)),
        ("files", JsonNode::array(files)),
        ("error_count", JsonNode::int(error_count)),
        ("errors", JsonNode::array(errors)),
    ]))
}
