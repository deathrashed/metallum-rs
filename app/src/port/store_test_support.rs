//! Shared test helpers for the store units: a fresh SQLite file per test.

#![cfg(test)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::sqlite::{Database, open_database};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A unique, empty path under the system temp directory.
pub fn fresh_path(label: &str) -> PathBuf {
    let count = COUNTER.fetch_add(1, Ordering::SeqCst);
    let mut path = std::env::temp_dir();
    path.push(format!(
        "metallum-store-test-{}-{label}-{count}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

/// An open database at a fresh path, plus that path.
pub fn fresh_database(label: &str) -> (Database, PathBuf) {
    let path = fresh_path(label);
    let database = open_database(&path.to_string_lossy()).expect("an openable database");
    (database, path)
}

/// Remove a test database file (and its journal) once a test is done.
pub fn drop_database(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("sqlite-journal"));
}
