//! The four store commands: `crawl`, `export`, `resume`, `audit`.
//!
//! All four open the SQLite file the same way (`openDatabase` + `ensureSchema`);
//! only `crawl` creates the parent directory, and only `export` prints the
//! output path.

use std::collections::HashMap;

use super::args::get_opt;
use super::crawl::{crawl, resume_json};
use super::exporter::export_store;
use super::output::{emit_result, write_stdout};
use super::sqlite::{Database, open_database};
use super::storage::{audit_json, ensure_schema};

fn open_with_schema(path: &str) -> Result<Database, String> {
    let database = open_database(path)?;
    ensure_schema(&database)?;
    Ok(database)
}

/// `crawl URL... [--db PATH] [--dry-run]`
pub fn run_crawl(positionals: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err("crawl requires URL...".to_string());
    }
    let config = super::commands::configured(options)?;
    let db_path = get_opt(options, "db", "data/metallum.sqlite");
    let parent = std::path::Path::new(&db_path)
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !parent.is_empty() {
        std::fs::create_dir_all(&parent)
            .map_err(|_| format!("cannot create directory: {parent}"))?;
    }
    let mut database = open_with_schema(&db_path)?;
    let manifest = crawl(
        positionals,
        &config,
        &database,
        options.contains_key("dry-run"),
    )?;
    emit_result(&manifest.manifest_json(), options)?;
    database.close();
    Ok(0)
}

/// `export [--db PATH] [--format FORMAT] [--output PATH]`
pub fn run_export(
    _positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    let db_path = get_opt(options, "db", "data/metallum.sqlite");
    let format = get_opt(options, "format", "json");
    let output = get_opt(options, "output", &format!("export.{format}"));
    let mut database = open_with_schema(&db_path)?;
    export_store(&database, &output, &format)?;
    database.close();
    write_stdout(format!("{output}\n").as_bytes());
    Ok(0)
}

/// `resume [--db PATH]`
pub fn run_resume(
    _positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    let db_path = get_opt(options, "db", "data/metallum.sqlite");
    let mut database = open_with_schema(&db_path)?;
    let value = resume_json(&database)?;
    emit_result(&value, options)?;
    database.close();
    Ok(0)
}

/// `audit [--db PATH]`
pub fn run_audit(
    _positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    let db_path = get_opt(options, "db", "data/metallum.sqlite");
    let mut database = open_with_schema(&db_path)?;
    let value = audit_json(&database)?;
    emit_result(&value, options)?;
    database.close();
    Ok(0)
}
