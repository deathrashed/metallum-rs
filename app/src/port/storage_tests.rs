//! `storage.rs`: the schema text, the saves, the read queries, the audit shape
//! and the run manifest.

use super::*;
use crate::port::config::default_config;
use crate::port::entity_types::{ParsedEntity, empty_field};
use crate::port::slot_table::SlotTable;
use crate::port::store_test_support::{drop_database, fresh_database};

fn sample_entity(canonical_url: &[u8], entity_type: &[u8]) -> ParsedEntity {
    let mut entity = ParsedEntity {
        entity_type: entity_type.to_vec(),
        schema_version: ParsedEntity::schema_version(),
        source_url: canonical_url.to_vec(),
        canonical_url: canonical_url.to_vec(),
        retrieved_at: b"2026-11-26T18:40:00Z".to_vec(),
        content_hash: b"ABCDEF".to_vec(),
        fields: SlotTable::new(),
        raw_fields: JsonNode::object(Vec::new()),
        links: Vec::new(),
        relationships: Vec::new(),
        warnings: Vec::new(),
    };
    entity
        .fields
        .insert(b"name".to_vec(), empty_field(canonical_url, b"dt:Name:"));
    entity
}

#[test]
fn the_schema_keeps_its_statement_text() {
    let (mut database, path) = fresh_database("schema");
    ensure_schema(&database).expect("schema");
    // Re-running the batch is a no-op, like `CREATE TABLE IF NOT EXISTS`.
    ensure_schema(&database).expect("schema again");
    let rows = database
        .query("SELECT type, name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .expect("master");
    let names: Vec<String> = rows
        .iter()
        .map(|row| String::from_utf8_lossy(&row[1]).into_owned())
        .collect();
    assert_eq!(names, vec!["checkpoints", "entities", "runs"]);
    let sql = database
        .query("SELECT sql FROM sqlite_master WHERE name = 'entities'")
        .expect("sql");
    let text = String::from_utf8_lossy(&sql[0][0]).into_owned();
    assert!(text.starts_with("CREATE TABLE entities(\n"), "{text}");
    assert!(
        text.contains("\n      canonical_url TEXT PRIMARY KEY,\n"),
        "{text}"
    );
    assert!(text.ends_with("\n    )"), "{text}");
    database.close();
    drop_database(&path);
}

#[test]
fn audit_of_an_empty_store_has_every_total() {
    let (mut database, path) = fresh_database("audit-empty");
    ensure_schema(&database).expect("schema");
    let text = String::from_utf8(crate::port::json::pretty(
        &audit_json(&database).expect("audit"),
    ))
    .expect("utf8");
    assert_eq!(
        text,
        "{\n  \"entities\": {},\n  \"entity_count\": 0,\n  \"run_count\": 0,\n  \"checkpoint_count\": 0\n}"
    );
    database.close();
    drop_database(&path);
}

#[test]
fn saved_entities_read_back_in_canonical_url_order() {
    let (mut database, path) = fresh_database("entities");
    ensure_schema(&database).expect("schema");
    let first = sample_entity(b"https://x/b/1", b"artist");
    let second = sample_entity(b"https://x/b/2", b"album");
    save_entity(&database, &second, b"<html>2</html>").expect("save 2");
    save_entity(&database, &first, b"<html>1</html>").expect("save 1");
    let entities = entities_json(&database).expect("entities");
    assert_eq!(entities.len(), 2);
    assert_eq!(
        entities[0].get("canonical_url").and_then(JsonNode::as_str),
        Some(b"https://x/b/1".as_slice())
    );
    let rows = entity_rows(&database).expect("rows");
    assert_eq!(rows[0][0], b"artist".to_vec());
    assert_eq!(rows[1][0], b"album".to_vec());
    assert_eq!(rows[0][2], b"ABCDEF".to_vec());
    let audit = audit_json(&database).expect("audit");
    assert_eq!(
        audit.get("entity_count").and_then(JsonNode::as_int),
        Some(2)
    );
    let by_type = audit.get("entities").expect("entities object");
    assert_eq!(by_type.get("album").and_then(JsonNode::as_int), Some(1));
    database.close();
    drop_database(&path);
}

#[test]
fn a_quoted_url_survives_as_one_value() {
    let (mut database, path) = fresh_database("quotes");
    ensure_schema(&database).expect("schema");
    let entity = sample_entity(b"https://x/O'Brien/1", b"artist");
    save_entity(&database, &entity, b"body").expect("save");
    let rows = entity_rows(&database).expect("rows");
    assert_eq!(rows[0][1], b"https://x/O'Brien/1".to_vec());
    database.close();
    drop_database(&path);
}

#[test]
fn runs_and_checkpoints_round_trip() {
    let (mut database, path) = fresh_database("runs");
    ensure_schema(&database).expect("schema");
    let mut manifest = new_manifest(&default_config(), "run-1795718400");
    finish(&mut manifest, "max_pages");
    save_run(&database, &manifest).expect("save run");
    let rows = run_rows(&database).expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][0], b"run-1795718400".to_vec());
    assert_eq!(rows[0][3], b"max_pages".to_vec());
    assert_eq!(rows[0][4], b"stopped".to_vec());
    assert!(rows[0][5].starts_with(b"{\"run_id\":\"run-1795718400\","));
    save_checkpoint(
        &database,
        "run-1795718400",
        &JsonNode::array(vec![JsonNode::object(vec![
            ("url", JsonNode::string(b"u")),
            ("depth", JsonNode::int(1)),
        ])]),
    )
    .expect("save checkpoint");
    let stored = database
        .query("SELECT value_json FROM checkpoints")
        .expect("checkpoints");
    assert_eq!(stored[0][0], b"[{\"url\":\"u\",\"depth\":1}]".to_vec());
    let audit = audit_json(&database).expect("audit");
    assert_eq!(audit.get("run_count").and_then(JsonNode::as_int), Some(1));
    assert_eq!(
        audit.get("checkpoint_count").and_then(JsonNode::as_int),
        Some(1)
    );
    database.close();
    drop_database(&path);
}

#[test]
fn the_manifest_lists_its_keys_in_slot_order() {
    let manifest = new_manifest(&default_config(), "run-1");
    let value = manifest.manifest_json();
    let keys: Vec<String> = value
        .as_object()
        .expect("object")
        .keys()
        .map(|key| String::from_utf8_lossy(key).into_owned())
        .collect();
    assert_eq!(
        keys,
        vec![
            "run_id",
            "started_at",
            "finished_at",
            "configured_limits",
            "counts",
            "skipped_urls",
            "failures",
            "duplicate_decisions",
            "stop_reason",
            "termination",
            "checkpoint"
        ]
    );
    let counts = value.get("counts").expect("counts");
    let count_keys: Vec<String> = counts
        .as_object()
        .expect("object")
        .keys()
        .map(|key| String::from_utf8_lossy(key).into_owned())
        .collect();
    assert_eq!(count_keys.len(), COUNT_KEYS.len());
    for key in COUNT_KEYS {
        assert!(count_keys.contains(&key.to_string()), "{key} missing");
    }
    assert_eq!(manifest.count("pages"), 0);
    let limits = value.get("configured_limits").expect("limits");
    let inner = limits.get("limits").expect("limits object");
    let limit_keys: Vec<String> = inner
        .as_object()
        .expect("object")
        .keys()
        .map(|key| String::from_utf8_lossy(key).into_owned())
        .collect();
    assert_eq!(
        limit_keys,
        vec![
            "max_depth",
            "max_pages",
            "max_links_per_page",
            "max_pagination_pages",
            "max_requests",
            "request_budget_seconds",
            "wall_clock_budget_seconds"
        ]
    );
}

#[test]
fn finish_sets_the_termination_from_the_stop_reason() {
    let mut manifest = new_manifest(&default_config(), "run-2");
    assert!(manifest.started_at.len() == 20);
    assert!(manifest.finished_at.is_empty());
    finish(&mut manifest, "queue_exhausted");
    assert_eq!(manifest.termination, "completed");
    assert_eq!(manifest.stop_reason, "queue_exhausted");
    let mut other = new_manifest(&default_config(), "run-3");
    finish(&mut other, "max_requests");
    assert_eq!(other.termination, "stopped");
}

#[test]
fn counters_increment_in_place() {
    let mut manifest = new_manifest(&default_config(), "run-4");
    manifest.bump("pages");
    manifest.bump("pages");
    manifest.bump_by("failures", 3);
    assert_eq!(manifest.count("pages"), 2);
    assert_eq!(manifest.count("failures"), 3);
    assert_eq!(manifest.count("links_seen"), 0);
    let counts = manifest.manifest_json();
    let pages = counts
        .get("counts")
        .and_then(|counts| counts.get("pages"))
        .and_then(JsonNode::as_int);
    assert_eq!(pages, Some(2));
}
