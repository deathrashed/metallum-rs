//! The bounded crawl into SQLite and the
//! checkpoint resume query.
//!
//! The crawl is a FIFO queue with per-iteration budget checks, a `visited` set
//! of URLs, a `seen_content` map keyed by content hash, and the link policy
//! from the config (`allowsUrl`, external links, dynamic endpoints,
//! pagination). Every decision it makes is recorded in the run manifest, whose
//! key order comes from the slot table (`storage.rs`).

use std::collections::{HashMap, HashSet};

use super::config::AppConfig;
use super::config_policy::allows_url;
use super::fetch::Fetcher;
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::normalize::{canonicalize_url, to_lower_ascii_bytes};
use super::parsers::parse_page;
use super::sqlite::Database;
use super::storage::{RunManifest, finish, new_manifest, save_checkpoint, save_entity, save_run};

struct QueueItem {
    url: Vec<u8>,
    depth: i64,
}

/// The crawl frontier and the two counters the link policy reads.
struct Frontier {
    queue: Vec<QueueItem>,
    queued: HashSet<Vec<u8>>,
    pagination_followed: i64,
}

/// `"run-" & $int(epochTime())`.
fn run_id_now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    format!("run-{seconds}")
}

fn now_seconds() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs_f64())
        .unwrap_or(0.0)
}

/// `checkpointJson`.
fn checkpoint_json(queue: &[QueueItem]) -> JsonNode {
    JsonNode::array(
        queue
            .iter()
            .map(|item| {
                JsonNode::object(vec![
                    ("url", JsonNode::string(&item.url)),
                    ("depth", JsonNode::int(item.depth)),
                ])
            })
            .collect(),
    )
}

/// The `{"url", "decision": "duplicate_url"}` entry.
fn duplicate_url(url: &[u8]) -> JsonNode {
    JsonNode::object(vec![
        ("url", JsonNode::string(url)),
        ("decision", JsonNode::string("duplicate_url")),
    ])
}

/// The `{"url", "decision": "duplicate_content", "same_as"}` entry.
fn duplicate_content(url: &[u8], same_as: &[u8]) -> JsonNode {
    JsonNode::object(vec![
        ("url", JsonNode::string(url)),
        ("decision", JsonNode::string("duplicate_content")),
        ("same_as", JsonNode::string(same_as)),
    ])
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn skip(manifest: &mut RunManifest, url: &[u8], reason: &[u8]) {
    manifest.bump("links_skipped");
    manifest.skipped_urls.push(JsonNode::object(vec![
        ("url", JsonNode::string(url)),
        ("reason", JsonNode::string(reason)),
    ]));
}

fn failure(manifest: &mut RunManifest, url: &[u8], error: &[u8]) {
    manifest.bump("failures");
    manifest.failures.push(JsonNode::object(vec![
        ("url", JsonNode::string(url)),
        ("error", JsonNode::string(error)),
    ]));
}

/// The fallible work for one fetched page: parse, store, then walk
/// the links. An error here is a `parse:<msg>` failure, as the
/// `except CatchableError` branch records it.
fn store_page(
    manifest: &mut RunManifest,
    config: &AppConfig,
    database: &Database,
    frontier: &mut Frontier,
    item: &QueueItem,
    body: &[u8],
) -> Result<(), String> {
    let entity = parse_page(body, &item.url, b"auto")?;
    save_entity(database, &entity, body)?;
    for link in &entity.links {
        manifest.bump("links_seen");
        if manifest.count("links_followed")
            >= config.limits.max_links_per_page * manifest.count("pages")
        {
            skip(manifest, &link.url, b"max_links_per_page");
            continue;
        }
        let (allowed, reason) = allows_url(config, &link.url);
        if !allowed || link.url.is_empty() {
            manifest.bump("links_skipped");
            if config.policy.record_skipped_links {
                manifest.skipped_urls.push(JsonNode::object(vec![
                    ("url", JsonNode::string(&link.url)),
                    ("reason", JsonNode::string(reason)),
                ]));
            }
            continue;
        }
        if !config.policy.follow_external_links && !contains(&link.url, b"metal-archives.com") {
            manifest.bump("links_skipped");
            continue;
        }
        let lower = to_lower_ascii_bytes(&link.url);
        let is_dynamic = contains(&lower, b"/ajax-")
            || contains(&lower, b"/ajax/")
            || contains(&lower, b"/review/ajax-")
            || contains(&lower, b"/link/ajax-");
        if is_dynamic && !config.policy.follow_dynamic_endpoints {
            manifest.bump("links_skipped");
            if config.policy.record_skipped_links {
                manifest.skipped_urls.push(JsonNode::object(vec![
                    ("url", JsonNode::string(&link.url)),
                    ("reason", JsonNode::string("dynamic_endpoint_disabled")),
                ]));
            }
            continue;
        }
        let is_pagination = contains(&lower, b"page=") || contains(&lower, b"/page/");
        if is_pagination && frontier.pagination_followed >= config.limits.max_pagination_pages {
            manifest.bump("links_skipped");
            if config.policy.record_skipped_links {
                manifest.skipped_urls.push(JsonNode::object(vec![
                    ("url", JsonNode::string(&link.url)),
                    ("reason", JsonNode::string("max_pagination_pages")),
                ]));
            }
            continue;
        }
        if item.depth < config.limits.max_depth && !frontier.queued.contains(&link.url) {
            frontier.queued.insert(link.url.clone());
            frontier.queue.push(QueueItem {
                url: link.url.clone(),
                depth: item.depth + 1,
            });
            manifest.bump("links_followed");
            if is_pagination {
                frontier.pagination_followed += 1;
            }
        }
    }
    Ok(())
}

/// `crawl`: seeds → queue → fetch → store, until a budget or the queue runs
/// out. `dry_run` comes from `options.hasKey("dry-run")`.
pub fn crawl(
    seeds: &[String],
    config: &AppConfig,
    database: &Database,
    dry_run: bool,
) -> Result<RunManifest, String> {
    let run_id = run_id_now();
    let mut manifest = new_manifest(config, &run_id);
    let mut frontier = Frontier {
        queue: Vec::new(),
        queued: HashSet::new(),
        pagination_followed: 0,
    };
    for seed in seeds {
        let canonical = canonicalize_url(seed.as_bytes(), b"");
        if !canonical.is_empty() && !frontier.queued.contains(&canonical) {
            frontier.queued.insert(canonical.clone());
            frontier.queue.push(QueueItem {
                url: canonical,
                depth: 0,
            });
        }
    }
    let mut visited: HashSet<Vec<u8>> = HashSet::new();
    let mut seen_content: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    let started = now_seconds();
    let mut client = Fetcher::new(config.clone());
    while !frontier.queue.is_empty() {
        if manifest.count("pages") >= config.limits.max_pages {
            finish(&mut manifest, "max_pages");
            break;
        }
        if manifest.count("requests") >= config.limits.max_requests {
            finish(&mut manifest, "max_requests");
            break;
        }
        let elapsed = now_seconds() - started;
        if elapsed >= config.limits.wall_clock_budget_seconds as f64 {
            finish(&mut manifest, "wall_clock_budget");
            break;
        }
        if elapsed >= config.limits.request_budget_seconds as f64 {
            finish(&mut manifest, "request_budget");
            break;
        }
        let item = frontier.queue.remove(0);
        if visited.contains(&item.url) {
            manifest.bump("duplicates");
            manifest.duplicate_decisions.push(duplicate_url(&item.url));
            continue;
        }
        visited.insert(item.url.clone());
        if item.depth > config.limits.max_depth {
            skip(&mut manifest, &item.url, b"max_depth");
            continue;
        }
        manifest.bump("requests");
        let response = client.fetch_url(&item.url, dry_run, false, false);
        if response.skipped {
            let reason = response.skip_reason.clone();
            skip(&mut manifest, &item.url, &reason);
            continue;
        }
        if !response.error.is_empty() {
            let error = response.error.clone();
            failure(&mut manifest, &item.url, &error);
            continue;
        }
        manifest.bump("pages");
        if let Some(original) = seen_content.get(&response.content_hash) {
            let same_as = original.clone();
            manifest.bump("duplicates");
            manifest
                .duplicate_decisions
                .push(duplicate_content(&item.url, &same_as));
        } else {
            seen_content.insert(response.content_hash.clone(), item.url.clone());
            if let Err(message) = store_page(
                &mut manifest,
                config,
                database,
                &mut frontier,
                &item,
                &response.body,
            ) {
                let error = format!("parse:{message}");
                failure(&mut manifest, &item.url, error.as_bytes());
            }
        }
        save_checkpoint(database, &run_id, &checkpoint_json(&frontier.queue))?;
    }
    if manifest.stop_reason.is_empty() {
        finish(&mut manifest, "queue_exhausted");
    }
    manifest.checkpoint = run_id;
    save_run(database, &manifest)?;
    Ok(manifest)
}

/// `resumeJson`: the newest checkpoint, its queue, or a corrupt/absent status.
pub fn resume_json(database: &Database) -> Result<JsonNode, String> {
    let rows = database.query(
        "SELECT checkpoint_key, value_json, updated_at FROM checkpoints ORDER BY updated_at DESC LIMIT 1",
    )?;
    let Some(row) = rows.first() else {
        return Ok(JsonNode::object(vec![(
            "status",
            JsonNode::string("no_checkpoint"),
        )]));
    };
    let checkpoint = row.first().cloned().unwrap_or_default();
    // The whole `available` object is built inside the fallible block, so a short row
    // is a corrupt checkpoint just like an unparseable queue.
    let parsed = row
        .get(1)
        .and_then(|value| parse_json(value).ok())
        .zip(row.get(2).cloned());
    match parsed {
        Some((queue, updated_at)) => Ok(JsonNode::object(vec![
            ("status", JsonNode::string("available")),
            ("checkpoint", JsonNode::string(&checkpoint)),
            ("queue", queue),
            ("updated_at", JsonNode::string(&updated_at)),
        ])),
        None => Ok(JsonNode::object(vec![
            ("status", JsonNode::string("corrupt_checkpoint")),
            ("checkpoint", JsonNode::string(&checkpoint)),
        ])),
    }
}

#[cfg(test)]
#[path = "crawl_tests.rs"]
mod tests;
