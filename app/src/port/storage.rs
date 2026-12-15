//! The schema, the three save
//! procedures, the read queries and the crawl manifest.
//!
//! SQL text, column order and `ORDER BY` clauses are part of the on-disk
//! contract, so `ensure_schema` passes the statement text through
//! unchanged and every `save_*` builds the same `INSERT OR REPLACE` string.

use super::config::AppConfig;
use super::entity_types::{ParsedEntity, entity_json, now_utc};
use super::json::compact;
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::slot_table::SlotTable;
use super::sqlite::{Database, quote_sql, quote_sql_text, sql_text};

/// The `ensureSchema` batch, byte for byte: SQLite stores the statement text
/// in `sqlite_master`, so the indentation is visible in the database file.
const SCHEMA_SQL: &str = "    CREATE TABLE IF NOT EXISTS entities(
      canonical_url TEXT PRIMARY KEY,
      entity_type TEXT NOT NULL,
      schema_version TEXT NOT NULL,
      source_url TEXT NOT NULL,
      content_hash TEXT NOT NULL,
      retrieved_at TEXT NOT NULL,
      document_json TEXT NOT NULL,
      raw_html TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS runs(
      run_id TEXT PRIMARY KEY,
      started_at TEXT NOT NULL,
      finished_at TEXT,
      stop_reason TEXT,
      termination TEXT,
      manifest_json TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS checkpoints(
      checkpoint_key TEXT PRIMARY KEY,
      value_json TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );
  ";

/// `RunManifest`. `counts` is a `SlotTable<i64>`, so
/// `manifestJson` emits its keys in slot order.
pub struct RunManifest {
    pub run_id: String,
    pub started_at: Vec<u8>,
    pub finished_at: Vec<u8>,
    pub configured_limits: JsonNode,
    pub counts: SlotTable<i64>,
    pub skipped_urls: Vec<JsonNode>,
    pub failures: Vec<JsonNode>,
    pub duplicate_decisions: Vec<JsonNode>,
    pub stop_reason: String,
    pub termination: String,
    pub checkpoint: String,
}

/// The seven counters `newManifest` inserts, in that order.
pub const COUNT_KEYS: [&str; 7] = [
    "pages",
    "requests",
    "links_seen",
    "links_followed",
    "links_skipped",
    "duplicates",
    "failures",
];

impl RunManifest {
    /// `manifest.counts[key]`
    pub fn count(&self, key: &str) -> i64 {
        self.counts.get(key.as_bytes()).copied().unwrap_or(0)
    }

    /// `inc manifest.counts[key]`
    pub fn bump(&mut self, key: &str) {
        self.bump_by(key, 1);
    }

    /// `manifest.counts[key] += by`
    pub fn bump_by(&mut self, key: &str, by: i64) {
        let next = self.count(key) + by;
        self.counts.insert(key.as_bytes().to_vec(), next);
    }

    /// `manifestJson`: the eleven keys in their fixed order.
    pub fn manifest_json(&self) -> JsonNode {
        let mut counts = JsonNode::object(Vec::new());
        for (key, value) in self.counts.iter_slots() {
            counts.set(key, JsonNode::int(*value));
        }
        JsonNode::object(vec![
            ("run_id", JsonNode::string(self.run_id.as_bytes())),
            ("started_at", JsonNode::string(&self.started_at)),
            ("finished_at", JsonNode::string(&self.finished_at)),
            ("configured_limits", self.configured_limits.clone()),
            ("counts", counts),
            ("skipped_urls", JsonNode::array(self.skipped_urls.clone())),
            ("failures", JsonNode::array(self.failures.clone())),
            (
                "duplicate_decisions",
                JsonNode::array(self.duplicate_decisions.clone()),
            ),
            ("stop_reason", JsonNode::string(self.stop_reason.as_bytes())),
            ("termination", JsonNode::string(self.termination.as_bytes())),
            ("checkpoint", JsonNode::string(self.checkpoint.as_bytes())),
        ])
    }
}

/// `ensureSchema`.
pub fn ensure_schema(database: &Database) -> Result<(), String> {
    database.exec(SCHEMA_SQL)
}

/// `newManifest`.
pub fn new_manifest(config: &AppConfig, run_id: &str) -> RunManifest {
    let mut counts: SlotTable<i64> = SlotTable::new();
    for key in COUNT_KEYS {
        counts.insert(key.as_bytes().to_vec(), 0);
    }
    let limits = JsonNode::object(vec![
        ("max_depth", JsonNode::int(config.limits.max_depth)),
        ("max_pages", JsonNode::int(config.limits.max_pages)),
        (
            "max_links_per_page",
            JsonNode::int(config.limits.max_links_per_page),
        ),
        (
            "max_pagination_pages",
            JsonNode::int(config.limits.max_pagination_pages),
        ),
        ("max_requests", JsonNode::int(config.limits.max_requests)),
        (
            "request_budget_seconds",
            JsonNode::int(config.limits.request_budget_seconds),
        ),
        (
            "wall_clock_budget_seconds",
            JsonNode::int(config.limits.wall_clock_budget_seconds),
        ),
    ]);
    RunManifest {
        run_id: run_id.to_string(),
        started_at: now_utc(),
        finished_at: Vec::new(),
        configured_limits: JsonNode::object(vec![("limits", limits)]),
        counts,
        skipped_urls: Vec::new(),
        failures: Vec::new(),
        duplicate_decisions: Vec::new(),
        stop_reason: String::new(),
        termination: String::new(),
        checkpoint: String::new(),
    }
}

/// `finish`.
pub fn finish(manifest: &mut RunManifest, reason: &str) {
    manifest.finished_at = now_utc();
    manifest.stop_reason = reason.to_string();
    manifest.termination = if reason == "queue_exhausted" {
        "completed".to_string()
    } else {
        "stopped".to_string()
    };
}

/// `saveEntity`.
pub fn save_entity(
    database: &Database,
    entity: &ParsedEntity,
    raw_html: &[u8],
) -> Result<(), String> {
    let document = compact(&entity_json(entity));
    let mut statement = String::from(
        "INSERT OR REPLACE INTO entities(canonical_url, entity_type, schema_version, source_url, content_hash, retrieved_at, document_json, raw_html) VALUES (",
    );
    statement.push_str(&sql_text(&quote_sql(&entity.canonical_url)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&entity.entity_type)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&entity.schema_version)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&entity.source_url)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&entity.content_hash)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&entity.retrieved_at)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&document)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(raw_html)));
    statement.push(')');
    database.exec(&statement)
}

/// `saveRun`.
pub fn save_run(database: &Database, manifest: &RunManifest) -> Result<(), String> {
    let document = compact(&manifest.manifest_json());
    let mut statement = String::from(
        "INSERT OR REPLACE INTO runs(run_id, started_at, finished_at, stop_reason, termination, manifest_json) VALUES (",
    );
    statement.push_str(&quote_sql_text(&manifest.run_id));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&manifest.started_at)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&manifest.finished_at)));
    statement.push(',');
    statement.push_str(&quote_sql_text(&manifest.stop_reason));
    statement.push(',');
    statement.push_str(&quote_sql_text(&manifest.termination));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&document)));
    statement.push(')');
    database.exec(&statement)
}

/// `saveCheckpoint`.
pub fn save_checkpoint(database: &Database, key: &str, value: &JsonNode) -> Result<(), String> {
    let document = compact(value);
    let mut statement = String::from(
        "INSERT OR REPLACE INTO checkpoints(checkpoint_key, value_json, updated_at) VALUES (",
    );
    statement.push_str(&quote_sql_text(key));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&document)));
    statement.push(',');
    statement.push_str(&sql_text(&quote_sql(&now_utc())));
    statement.push(')');
    database.exec(&statement)
}

/// `entitiesJson`: `ORDER BY canonical_url`, unparseable documents dropped.
pub fn entities_json(database: &Database) -> Result<Vec<JsonNode>, String> {
    let mut entities = Vec::new();
    for row in database.query("SELECT document_json FROM entities ORDER BY canonical_url")? {
        if row.is_empty() {
            continue;
        }
        if let Ok(value) = parse_json(&row[0]) {
            entities.push(value);
        }
    }
    Ok(entities)
}

/// `entityRows`.
pub fn entity_rows(database: &Database) -> Result<Vec<Vec<Vec<u8>>>, String> {
    database.query(
        "SELECT entity_type, canonical_url, content_hash, document_json FROM entities ORDER BY canonical_url",
    )
}

/// `runRows`: no command reads it yet.
#[cfg_attr(not(test), expect(dead_code, reason = "no command reads runRows yet"))]
pub fn run_rows(database: &Database) -> Result<Vec<Vec<Vec<u8>>>, String> {
    database.query(
        "SELECT run_id, started_at, finished_at, stop_reason, termination, manifest_json FROM runs ORDER BY started_at DESC",
    )
}

fn parse_count(value: &[u8]) -> i64 {
    String::from_utf8_lossy(value).trim().parse().unwrap_or(0)
}

/// `auditJson`.
pub fn audit_json(database: &Database) -> Result<JsonNode, String> {
    let mut by_type = JsonNode::object(Vec::new());
    for row in database.query("SELECT entity_type, count(*) FROM entities GROUP BY entity_type")? {
        if row.len() >= 2 {
            by_type.set(&row[0], JsonNode::int(parse_count(&row[1])));
        }
    }
    let entity_count = database.query("SELECT count(*) FROM entities")?;
    let runs = database.query("SELECT count(*) FROM runs")?;
    let checkpoints = database.query("SELECT count(*) FROM checkpoints")?;
    let entity_total = entity_count
        .first()
        .and_then(|row| row.first())
        .map(|value| parse_count(value))
        .unwrap_or(0);
    let run_total = runs
        .first()
        .and_then(|row| row.first())
        .map(|value| parse_count(value))
        .unwrap_or(0);
    let checkpoint_total = checkpoints
        .first()
        .and_then(|row| row.first())
        .map(|value| parse_count(value))
        .unwrap_or(0);
    Ok(JsonNode::object(vec![
        ("entities", by_type),
        ("entity_count", JsonNode::int(entity_total)),
        ("run_count", JsonNode::int(run_total)),
        ("checkpoint_count", JsonNode::int(checkpoint_total)),
    ]))
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
