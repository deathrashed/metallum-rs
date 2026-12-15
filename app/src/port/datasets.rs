//! Named dataset store.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::json::{pretty, strip_space, to_lower_ascii};
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::output::{write_result, write_stderr};
use super::paths::safe_filename_str;
use super::render::compact_projection;
use super::selector::select_json;
use super::source::parse_file;

const DATASET_SCHEMA_VERSION: &str = "metallum.dataset.v1";

pub struct Dataset {
    pub name: String,
    pub records: JsonNode,
    pub source_files: Vec<String>,
    pub created_at: String,
    pub metadata: JsonNode,
}

pub struct DatasetStore {
    pub root_dir: String,
}

fn home_dir() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => PathBuf::new(),
    }
}

pub fn default_dataset_dir() -> String {
    if cfg!(target_os = "macos") {
        home_dir()
            .join("Library")
            .join("Application Support")
            .join("metallum")
            .join("datasets")
            .to_string_lossy()
            .into_owned()
    } else {
        let base = match std::env::var_os("XDG_DATA_HOME") {
            Some(value) if !value.is_empty() => PathBuf::from(value),
            _ => home_dir().join(".local").join("share"),
        };
        base.join("metallum")
            .join("datasets")
            .to_string_lossy()
            .into_owned()
    }
}

pub fn new_dataset_store(root_dir: &str) -> DatasetStore {
    DatasetStore {
        root_dir: if root_dir.is_empty() {
            default_dataset_dir()
        } else {
            root_dir.to_string()
        },
    }
}

impl DatasetStore {
    fn dataset_path(&self, name: &str) -> PathBuf {
        Path::new(&self.root_dir).join(format!("{}.json", safe_filename_str(name)))
    }

    pub fn save(&self, dataset: &Dataset, overwrite: bool) -> Result<String, String> {
        if dataset.name.is_empty() {
            return Err("dataset_name_required".to_string());
        }
        if !dataset.records.is_array() {
            return Err("dataset_records_not_array".to_string());
        }
        let _ = std::fs::create_dir_all(&self.root_dir);
        let destination = self.dataset_path(&dataset.name);
        if !overwrite && destination.is_file() {
            return Err(format!("dataset_exists:{}", dataset.name));
        }
        let mut text = pretty(&dataset_json(dataset));
        text.push(b'\n');
        std::fs::write(&destination, text)
            .map_err(|_| format!("cannot open: {}", destination.display()))?;
        Ok(destination.to_string_lossy().into_owned())
    }

    pub fn load(&self, name: &str) -> (Dataset, String) {
        let path = self.dataset_path(name);
        if !path.is_file() {
            return (empty_dataset(), format!("dataset_not_found:{name}"));
        }
        let parsed = match std::fs::read(&path)
            .map_err(|_| format!("cannot open: {}", path.display()))
            .and_then(|bytes| parse_json(&bytes))
        {
            Ok(parsed) => parsed,
            Err(error) => return (empty_dataset(), format!("dataset_unreadable:{error}")),
        };
        parse_dataset(&parsed, name)
    }

    pub fn delete(&self, name: &str) -> bool {
        let path = self.dataset_path(name);
        if !path.is_file() {
            return false;
        }
        std::fs::remove_file(path).is_ok()
    }

    pub fn list(&self) -> Vec<String> {
        if !Path::new(&self.root_dir).is_dir() {
            return Vec::new();
        }
        let mut names = Vec::new();
        for path in walk_files(Path::new(&self.root_dir)) {
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(to_lower_ascii)
                != Some(".json".to_string())
            {
                continue;
            }
            let parsed = std::fs::read(&path)
                .map_err(|_| String::new())
                .and_then(|bytes| parse_json(&bytes));
            if let Ok(parsed) = parsed
                && let Some(name) = parsed.get("name").and_then(JsonNode::as_str)
            {
                names.push(String::from_utf8_lossy(name).into_owned());
            }
        }
        names.sort();
        names
    }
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
    files
}

fn empty_dataset() -> Dataset {
    Dataset {
        name: String::new(),
        records: JsonNode::array(Vec::new()),
        source_files: Vec::new(),
        created_at: String::new(),
        metadata: JsonNode::object(Vec::new()),
    }
}

fn dataset_json(dataset: &Dataset) -> JsonNode {
    JsonNode::object(vec![
        ("schema", JsonNode::string(DATASET_SCHEMA_VERSION)),
        ("name", JsonNode::string(&dataset.name)),
        ("created_at", JsonNode::string(&dataset.created_at)),
        (
            "source_files",
            JsonNode::array(dataset.source_files.iter().map(JsonNode::string).collect()),
        ),
        ("metadata", dataset.metadata.clone()),
        ("records", dataset.records.clone()),
    ])
}

fn parse_dataset(node: &JsonNode, fallback_name: &str) -> (Dataset, String) {
    if !node.is_object() {
        return (empty_dataset(), "dataset_not_object".to_string());
    }
    let Some(records) = node.get("records") else {
        return (empty_dataset(), "dataset_missing_records".to_string());
    };
    if !records.is_array() {
        return (empty_dataset(), "dataset_missing_records".to_string());
    }
    let name = match node.get("name") {
        Some(value) => String::from_utf8_lossy(value.as_str().unwrap_or(b"")).into_owned(),
        None => fallback_name.to_string(),
    };
    let created_at = match node.get("created_at") {
        Some(value) => String::from_utf8_lossy(value.as_str().unwrap_or(b"")).into_owned(),
        None => String::new(),
    };
    let source_files = match node.get("source_files") {
        Some(JsonNode::Array(items)) => items
            .iter()
            .map(|item| String::from_utf8_lossy(item.as_str().unwrap_or(b"")).into_owned())
            .collect(),
        _ => Vec::new(),
    };
    let metadata = match node.get("metadata") {
        Some(value) => value.clone(),
        None => JsonNode::object(Vec::new()),
    };
    let mut dataset = Dataset {
        name,
        records: records.clone(),
        source_files,
        created_at,
        metadata,
    };
    if dataset.name.is_empty() {
        dataset.name = fallback_name.to_string();
    }
    (dataset, String::new())
}

fn now_utc() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let remainder = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        remainder / 3600,
        (remainder % 3600) / 60,
        remainder % 60
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn build_dataset_records(
    args: &[String],
    fields_option: &str,
) -> Result<(JsonNode, Vec<String>), String> {
    let mut field_exprs: Vec<String> = Vec::new();
    if !fields_option.is_empty() {
        for item in fields_option.split(',') {
            let value = strip_space(item);
            if !value.is_empty() {
                field_exprs.push(value.to_string());
            }
        }
    }
    let mut records = Vec::new();
    for path in args {
        let entity = parse_file(path)?;
        let record = if !field_exprs.is_empty() {
            select_json(&entity, &field_exprs)?
        } else {
            compact_projection(&entity)?
        };
        records.push(record);
    }
    Ok((JsonNode::array(records), args.to_vec()))
}

fn emit_rendered(value: &JsonNode, options: &HashMap<String, String>) -> Result<(), String> {
    write_result(value, options)
}

fn run_dataset_save(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if args.is_empty() {
        write_stderr(b"dataset save requires FILE...\n");
        return Ok(2);
    }
    let name = super::args::get_opt(options, "name", "");
    if name.is_empty() {
        write_stderr(b"dataset save requires --name N\n");
        return Ok(2);
    }
    let (records, sources) =
        build_dataset_records(args, &super::args::get_opt(options, "fields", ""))?;
    let store = new_dataset_store(&super::args::get_opt(options, "store", ""));
    let count = records.as_array().map(Vec::len).unwrap_or(0) as i64;
    let dataset = Dataset {
        name: name.clone(),
        records,
        source_files: sources,
        created_at: now_utc(),
        metadata: JsonNode::object(Vec::new()),
    };
    let path = match store.save(&dataset, true) {
        Ok(path) => path,
        Err(error) => {
            let mut message = b"dataset save failed: ".to_vec();
            message.extend_from_slice(error.as_bytes());
            message.push(b'\n');
            write_stderr(&message);
            return Ok(2);
        }
    };
    let output = JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("dataset_save")),
        ("name", JsonNode::string(&name)),
        ("count", JsonNode::int(count)),
        ("path", JsonNode::string(path)),
    ]);
    emit_rendered(&output, options)?;
    Ok(0)
}

fn run_dataset_list(options: &HashMap<String, String>) -> Result<i32, String> {
    let store = new_dataset_store(&super::args::get_opt(options, "store", ""));
    let mut entries = Vec::new();
    for name in store.list() {
        let (dataset, load_error) = store.load(&name);
        if !load_error.is_empty() {
            continue;
        }
        let count = dataset.records.as_array().map(Vec::len).unwrap_or(0) as i64;
        entries.push(JsonNode::object(vec![
            ("name", JsonNode::string(&dataset.name)),
            ("created_at", JsonNode::string(&dataset.created_at)),
            ("records", JsonNode::int(count)),
        ]));
    }
    let count = entries.len() as i64;
    let output = JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("dataset_list")),
        ("count", JsonNode::int(count)),
        ("datasets", JsonNode::array(entries)),
    ]);
    emit_rendered(&output, options)?;
    Ok(0)
}

fn run_dataset_show(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if args.is_empty() {
        write_stderr(b"dataset show requires NAME\n");
        return Ok(2);
    }
    let store = new_dataset_store(&super::args::get_opt(options, "store", ""));
    let (dataset, load_error) = store.load(&args[0]);
    if !load_error.is_empty() {
        let mut message = b"dataset show failed: ".to_vec();
        message.extend_from_slice(load_error.as_bytes());
        message.push(b'\n');
        write_stderr(&message);
        let value = JsonNode::object(vec![
            ("ok", JsonNode::boolean(false)),
            ("operation", JsonNode::string("dataset_show")),
            ("error", JsonNode::string(&load_error)),
            ("error_kind", JsonNode::string("input")),
        ]);
        emit_rendered(&value, options)?;
        return Ok(2);
    }
    let count = dataset.records.as_array().map(Vec::len).unwrap_or(0) as i64;
    let output = JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("dataset_show")),
        ("name", JsonNode::string(&dataset.name)),
        ("created_at", JsonNode::string(&dataset.created_at)),
        ("count", JsonNode::int(count)),
        ("records", dataset.records),
    ]);
    emit_rendered(&output, options)?;
    Ok(0)
}

fn run_dataset_delete(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if args.is_empty() {
        write_stderr(b"dataset delete requires NAME\n");
        return Ok(2);
    }
    let store = new_dataset_store(&super::args::get_opt(options, "store", ""));
    let removed = store.delete(&args[0]);
    let mut entries = vec![
        ("ok", JsonNode::boolean(removed)),
        ("operation", JsonNode::string("dataset_delete")),
        ("name", JsonNode::string(&args[0])),
    ];
    if !removed {
        entries.push(("error", JsonNode::string("dataset_not_found")));
        entries.push(("error_kind", JsonNode::string("input")));
    }
    emit_rendered(&JsonNode::object(entries), options)?;
    Ok(if removed { 0 } else { 2 })
}

pub fn run_dataset(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if args.is_empty() {
        write_stderr(b"dataset requires FILE... or a subcommand (save|list|show|delete)\n");
        return Ok(2);
    }
    match to_lower_ascii(strip_space(&args[0])).as_str() {
        "save" => return run_dataset_save(&args[1..], options),
        "list" => return run_dataset_list(options),
        "show" => return run_dataset_show(&args[1..], options),
        "delete" => return run_dataset_delete(&args[1..], options),
        _ => {}
    }

    let name = super::args::get_opt(options, "name", "untitled");
    let (records, _) = build_dataset_records(args, &super::args::get_opt(options, "fields", ""))?;
    let count = records.as_array().map(Vec::len).unwrap_or(0) as i64;
    let output = JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("dataset")),
        ("name", JsonNode::string(&name)),
        ("count", JsonNode::int(count)),
        ("records", records),
    ]);

    let format = super::args::get_opt(
        options,
        "output-format",
        &super::args::get_opt(options, "format", "json"),
    );
    let lowered = to_lower_ascii(strip_space(&format));
    let rendered = if lowered == "jsonl" || lowered == "ndjson" {
        match output.get("records") {
            Some(records) => records.clone(),
            None => output.clone(),
        }
    } else {
        output
    };
    emit_rendered(&rendered, options)?;
    Ok(0)
}
