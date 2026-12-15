//! `crawl.rs`: the stop reasons, the checkpoint JSON, the duplicate decisions
//! and the resume statuses.

use super::*;
use crate::port::store_test_support::{drop_database, fresh_database};

fn dry_run_config() -> AppConfig {
    let mut config = crate::port::config::default_config();
    config.policy.require_robots = false;
    config.cache_dir = std::env::temp_dir()
        .join("metallum-test-crawl-cache")
        .to_string_lossy()
        .into_owned();
    config.shared_state_dir = std::env::temp_dir()
        .join("metallum-test-crawl-shared")
        .to_string_lossy()
        .into_owned();
    config
}

#[test]
fn an_empty_seed_list_exhausts_the_queue_at_once() {
    let (mut database, path) = fresh_database("crawl-empty");
    crate::port::storage::ensure_schema(&database).expect("schema");
    let manifest = crawl(&[], &dry_run_config(), &database, false).expect("crawl");
    assert_eq!(manifest.stop_reason, "queue_exhausted");
    assert_eq!(manifest.termination, "completed");
    assert_eq!(manifest.count("pages"), 0);
    // Seeds are canonicalised before they are queued.
    let seeds = vec!["  https://www.metal-archives.com/bands/X/1#frag  ".to_string()];
    let manifest = crawl(&seeds, &dry_run_config(), &database, true).expect("crawl");
    assert_eq!(manifest.stop_reason, "queue_exhausted");
    // `--dry-run` skips the fetch, so the link counts as skipped.
    assert_eq!(manifest.count("requests"), 1);
    assert_eq!(manifest.count("links_skipped"), 1);
    assert_eq!(
        manifest.skipped_urls[0]
            .get("reason")
            .and_then(JsonNode::as_str),
        Some(b"dry_run".as_slice())
    );
    database.close();
    drop_database(&path);
}

#[test]
fn the_page_and_request_budgets_stop_the_crawl() {
    let (mut database, path) = fresh_database("crawl-budgets");
    crate::port::storage::ensure_schema(&database).expect("schema");
    let seeds = vec!["https://www.metal-archives.com/bands/X/1".to_string()];
    let mut pages = dry_run_config();
    pages.limits.max_pages = 0;
    let manifest = crawl(&seeds, &pages, &database, true).expect("crawl");
    assert_eq!(manifest.stop_reason, "max_pages");
    assert_eq!(manifest.termination, "stopped");
    assert_eq!(manifest.count("requests"), 0);
    let mut requests = dry_run_config();
    requests.limits.max_requests = 0;
    let manifest = crawl(&seeds, &requests, &database, true).expect("crawl");
    assert_eq!(manifest.stop_reason, "max_requests");
    assert_eq!(manifest.count("pages"), 0);
    database.close();
    drop_database(&path);
}

#[test]
fn the_crawl_saves_its_run_and_checkpoint() {
    let (mut database, path) = fresh_database("crawl-store");
    crate::port::storage::ensure_schema(&database).expect("schema");
    let seeds = vec!["https://www.metal-archives.com/bands/X/1".to_string()];
    let manifest = crawl(&seeds, &dry_run_config(), &database, true).expect("crawl");
    assert!(manifest.run_id.starts_with("run-"), "{}", manifest.run_id);
    assert_eq!(manifest.checkpoint, manifest.run_id);
    let runs = crate::port::storage::run_rows(&database).expect("runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0][3], b"queue_exhausted".to_vec());
    // The skipped fetch `continue`s before the checkpoint save, exactly as
    // the loop body does, so this run leaves no checkpoint behind.
    let resume = resume_json(&database).expect("resume");
    assert_eq!(
        resume.get("status").and_then(JsonNode::as_str),
        Some(b"no_checkpoint".as_slice())
    );
    database.close();
    drop_database(&path);
}

#[test]
fn the_checkpoint_lists_the_queue_in_fifo_order() {
    let queue = vec![
        QueueItem {
            url: b"https://x/1".to_vec(),
            depth: 0,
        },
        QueueItem {
            url: b"https://x/2".to_vec(),
            depth: 1,
        },
    ];
    let text =
        String::from_utf8(crate::port::json::compact(&checkpoint_json(&queue))).expect("utf8");
    assert_eq!(
        text,
        "[{\"url\":\"https://x/1\",\"depth\":0},{\"url\":\"https://x/2\",\"depth\":1}]"
    );
}

#[test]
fn the_duplicate_decisions_use_the_recorded_key_order() {
    let url = duplicate_url(b"https://x/1");
    let text = String::from_utf8(crate::port::json::compact(&url)).expect("utf8");
    assert_eq!(
        text,
        "{\"url\":\"https://x/1\",\"decision\":\"duplicate_url\"}"
    );
    let content = duplicate_content(b"https://x/2", b"https://x/1");
    let text = String::from_utf8(crate::port::json::compact(&content)).expect("utf8");
    assert_eq!(
        text,
        "{\"url\":\"https://x/2\",\"decision\":\"duplicate_content\",\"same_as\":\"https://x/1\"}"
    );
}

#[test]
fn resume_reports_absent_and_corrupt_checkpoints() {
    let (mut database, path) = fresh_database("resume-statuses");
    crate::port::storage::ensure_schema(&database).expect("schema");
    let empty = resume_json(&database).expect("resume");
    assert_eq!(
        String::from_utf8(crate::port::json::pretty(&empty)).expect("utf8"),
        "{\n  \"status\": \"no_checkpoint\"\n}"
    );
    database
        .exec(
            "INSERT INTO checkpoints(checkpoint_key, value_json, updated_at) VALUES ('run-1', 'not json', '2026-11-26T18:40:00Z')",
        )
        .expect("insert");
    let corrupt = resume_json(&database).expect("resume");
    assert_eq!(
        String::from_utf8(crate::port::json::pretty(&corrupt)).expect("utf8"),
        "{\n  \"status\": \"corrupt_checkpoint\",\n  \"checkpoint\": \"run-1\"\n}"
    );
    database
        .exec(
            "UPDATE checkpoints SET value_json = '[{\"url\":\"u\",\"depth\":0}]' WHERE checkpoint_key = 'run-1'",
        )
        .expect("update");
    let available = resume_json(&database).expect("resume");
    assert_eq!(
        String::from_utf8(crate::port::json::pretty(&available)).expect("utf8"),
        "{\n  \"status\": \"available\",\n  \"checkpoint\": \"run-1\",\n  \"queue\": [\n    {\n      \"url\": \"u\",\n      \"depth\": 0\n    }\n  ],\n  \"updated_at\": \"2026-11-26T18:40:00Z\"\n}"
    );
    database.close();
    drop_database(&path);
}
