//! The shared transport, its request
//! budget, the session warm-up and the canonical fetch envelope.
//!
//! `downloadUrl`/`runCurlToFile` (the media downloads) are in
//! `fetch_download.rs`; nothing in `get`/`fetch` reaches them.

use std::collections::HashMap;

use super::config::AppConfig;
use super::config_policy::allows_url;
use super::fetch_budget::RequestBudget;
use super::fetch_cache::{cached_result, session_warmed_up, write_cache};
use super::fetch_curl::perform_curl;
use super::fetch_robots::ensure_robots;
use super::node::JsonNode;
use super::normalize::{content_hash, to_lower_ascii_bytes};

/// `FetchResult`, in byte strings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FetchResult {
    pub url: Vec<u8>,
    pub effective_url: Vec<u8>,
    pub status: i64,
    pub content_type: Vec<u8>,
    pub body: Vec<u8>,
    pub content_hash: Vec<u8>,
    pub cache_hit: bool,
    pub skipped: bool,
    pub skip_reason: Vec<u8>,
    pub error: Vec<u8>,
    pub error_kind: Vec<u8>,
    pub retryable: bool,
}

impl FetchResult {
    /// `FetchResult(url: url)`: everything else at its default.
    pub fn new(url: &[u8]) -> Self {
        FetchResult {
            url: url.to_vec(),
            ..FetchResult::default()
        }
    }

    /// `FetchResult(url: url, skipped: true, skipReason: reason)`.
    pub fn skipped(url: &[u8], reason: &[u8]) -> Self {
        FetchResult {
            url: url.to_vec(),
            skipped: true,
            skip_reason: reason.to_vec(),
            ..FetchResult::default()
        }
    }
}

/// `Fetcher`.
pub struct Fetcher {
    pub config: AppConfig,
    pub budget: RequestBudget,
    pub fixture_bodies: HashMap<Vec<u8>, Vec<u8>>,
    /// The start of the last request; nothing reads it.
    pub(crate) last_request: f64,
    pub(crate) robots_checked: bool,
    pub(crate) robots_allowed: bool,
    pub(crate) robots_reason: Vec<u8>,
}

impl Fetcher {
    /// `newFetcher`.
    pub fn new(config: AppConfig) -> Self {
        let robots_allowed = !config.policy.require_robots;
        let robots_reason: &[u8] = if config.policy.require_robots {
            b"robots_not_checked"
        } else {
            b"robots_not_required"
        };
        Fetcher {
            budget: RequestBudget {
                limit: config.limits.max_requests,
                ..RequestBudget::default()
            },
            config,
            fixture_bodies: HashMap::new(),
            last_request: 0.0,
            robots_checked: false,
            robots_allowed,
            robots_reason: robots_reason.to_vec(),
        }
    }

    /// `unsupportedTransport`.
    pub(super) fn unsupported_transport(&self, url: &[u8]) -> FetchResult {
        FetchResult {
            url: url.to_vec(),
            error: format!("unsupported_transport:{}", self.config.transport).into_bytes(),
            error_kind: b"input".to_vec(),
            retryable: false,
            ..FetchResult::default()
        }
    }

    /// `ensureSession`: seed a `PHPSESSID` cookie via a homepage handshake so
    /// every follow-up request carries the same session. No-op when the jar is
    /// already warm or no jar is configured.
    pub fn ensure_session(&mut self, dry_run: bool) -> FetchResult {
        if session_warmed_up(&self.config) {
            return FetchResult {
                url: b"session".to_vec(),
                status: 200,
                ..FetchResult::default()
            };
        }
        let home: &[u8] = b"https://www.metal-archives.com/";
        let (allowed, reason) = allows_url(&self.config, home);
        if !allowed {
            return FetchResult::skipped(home, reason.as_bytes());
        }
        if dry_run {
            return FetchResult::skipped(home, b"dry_run");
        }
        if !ensure_robots(self, home) {
            let reason = self.robots_reason.clone();
            return FetchResult::skipped(home, &reason);
        }
        let response = perform_curl(self, home);
        if (200..300).contains(&response.status) && session_warmed_up(&self.config) {
            FetchResult {
                url: home.to_vec(),
                effective_url: response.effective_url,
                status: 200,
                content_type: response.content_type,
                ..FetchResult::default()
            }
        } else {
            FetchResult {
                url: home.to_vec(),
                status: response.status,
                error: response.error,
                error_kind: response.error_kind,
                retryable: response.retryable,
                ..FetchResult::default()
            }
        }
    }

    /// `fixtureLookup`: the deterministic in-memory transport. It never touches
    /// the network or pacing but still charges the budget.
    fn fixture_lookup(&mut self, url: &[u8]) -> FetchResult {
        if !self.charge_network_request() {
            return Fetcher::budget_result(url);
        }
        match self.fixture_bodies.get(url) {
            Some(body) => FetchResult {
                url: url.to_vec(),
                effective_url: url.to_vec(),
                status: 200,
                content_type: b"text/html".to_vec(),
                content_hash: content_hash(body).into_bytes(),
                body: body.clone(),
                ..FetchResult::default()
            },
            None => FetchResult {
                url: url.to_vec(),
                status: 404,
                error: b"fixture_missing".to_vec(),
                error_kind: b"input".to_vec(),
                retryable: false,
                ..FetchResult::default()
            },
        }
    }

    /// `fetchUrl`: policy, cache, robots, session, then paced curl with retries.
    pub fn fetch_url(
        &mut self,
        url: &[u8],
        dry_run: bool,
        refresh: bool,
        no_cache: bool,
    ) -> FetchResult {
        self.budget.logical_attempts += 1;
        let transport = to_lower_ascii_bytes(self.config.transport.as_bytes());
        if transport != b"curl" && transport != b"fixture" {
            return self.unsupported_transport(url);
        }
        let (allowed, reason) = allows_url(&self.config, url);
        if !allowed {
            self.budget.skipped += 1;
            return FetchResult::skipped(url, reason.as_bytes());
        }
        if dry_run {
            self.budget.skipped += 1;
            return FetchResult::skipped(url, b"dry_run");
        }
        if !refresh && !no_cache {
            let cached = cached_result(self, url);
            if cached.cache_hit {
                self.budget.cache_hits += 1;
                return cached;
            }
        }
        if !ensure_robots(self, url) {
            self.budget.skipped += 1;
            let reason = self.robots_reason.clone();
            return FetchResult::skipped(url, &reason);
        }
        if transport == b"fixture" {
            let fixture = self.fixture_lookup(url);
            if (200..300).contains(&fixture.status) && !no_cache {
                write_cache(self, &fixture);
            }
            return fixture;
        }
        let _ = self.ensure_session(dry_run);
        let mut last = FetchResult {
            url: url.to_vec(),
            error: b"request_failed".to_vec(),
            error_kind: b"request".to_vec(),
            retryable: true,
            ..FetchResult::default()
        };
        let mut attempt: i64 = 0;
        while attempt <= self.config.retries {
            last = perform_curl(self, url);
            if (200..300).contains(&last.status) {
                if !no_cache {
                    write_cache(self, &last);
                }
                return last;
            }
            if !last.retryable {
                return last;
            }
            if attempt < self.config.retries {
                let delay = ((attempt + 1) * 250) as u64;
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            attempt += 1;
        }
        last
    }
}

/// `fetchResultJson`: the canonical `metallum.v1`
/// fetch envelope, in this key order.
pub fn fetch_result_json(response: &FetchResult, include_body: bool) -> JsonNode {
    let ok =
        response.error.is_empty() && !response.skipped && (200..300).contains(&response.status);
    JsonNode::object(vec![
        ("ok", JsonNode::boolean(ok)),
        ("operation", JsonNode::string("get")),
        ("url", JsonNode::string(&response.url)),
        ("effective_url", JsonNode::string(&response.effective_url)),
        ("status", JsonNode::int(response.status)),
        ("content_type", JsonNode::string(&response.content_type)),
        ("content_hash", JsonNode::string(&response.content_hash)),
        ("cache_hit", JsonNode::boolean(response.cache_hit)),
        ("skipped", JsonNode::boolean(response.skipped)),
        ("skip_reason", JsonNode::string(&response.skip_reason)),
        ("error", JsonNode::string(&response.error)),
        ("error_kind", JsonNode::string(&response.error_kind)),
        ("retryable", JsonNode::boolean(response.retryable)),
        ("body_length", JsonNode::int(response.body.len() as i64)),
        (
            "body",
            JsonNode::string(if include_body {
                response.body.as_slice()
            } else {
                b""
            }),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::config::default_config;

    const TRIVIUM: &[u8] = b"https://www.metal-archives.com/bands/Trivium/6795";

    #[test]
    fn envelope_key_order_and_body_truncation() {
        let response = FetchResult {
            url: TRIVIUM.to_vec(),
            effective_url: TRIVIUM.to_vec(),
            status: 200,
            content_type: b"text/html; charset=UTF-8".to_vec(),
            content_hash: b"2C21D6".to_vec(),
            cache_hit: true,
            body: b"<html></html>".to_vec(),
            ..FetchResult::default()
        };
        let envelope = fetch_result_json(&response, false);
        let Some(fields) = envelope.as_object() else {
            panic!("the envelope is an object");
        };
        let keys: Vec<String> = fields
            .keys()
            .map(|key| String::from_utf8_lossy(key).into_owned())
            .collect();
        assert_eq!(
            keys,
            [
                "ok",
                "operation",
                "url",
                "effective_url",
                "status",
                "content_type",
                "content_hash",
                "cache_hit",
                "skipped",
                "skip_reason",
                "error",
                "error_kind",
                "retryable",
                "body_length",
                "body",
            ]
        );
        let without = fetch_result_json(&response, false);
        assert_eq!(
            without.get("body").and_then(JsonNode::as_str),
            Some(b"".as_slice())
        );
        assert_eq!(
            without.get("body_length").and_then(JsonNode::as_int),
            Some(13)
        );
        let with = fetch_result_json(&response, true);
        assert_eq!(
            with.get("body").and_then(JsonNode::as_str),
            Some(b"<html></html>".as_slice())
        );
        assert_eq!(with.get("ok"), Some(&JsonNode::boolean(true)));
        assert_eq!(
            with.get("operation").and_then(JsonNode::as_str),
            Some(b"get".as_slice())
        );
    }

    #[test]
    fn ok_requires_a_2xx_without_error_or_skip() {
        let base = FetchResult {
            status: 200,
            url: TRIVIUM.to_vec(),
            ..FetchResult::default()
        };
        assert_eq!(
            fetch_result_json(&base, false).get("ok"),
            Some(&JsonNode::boolean(true))
        );
        for broken in [
            FetchResult {
                error: b"http_500".to_vec(),
                ..base.clone()
            },
            FetchResult {
                skipped: true,
                ..base.clone()
            },
            FetchResult {
                status: 404,
                ..base.clone()
            },
        ] {
            assert_eq!(
                fetch_result_json(&broken, false).get("ok"),
                Some(&JsonNode::boolean(false))
            );
        }
    }

    #[test]
    fn policy_skips_happen_before_anything_else() {
        let mut fetcher = Fetcher::new(default_config());
        let skipped = fetcher.fetch_url(b"https://example.com/", false, false, false);
        assert!(skipped.skipped);
        assert_eq!(skipped.skip_reason, b"domain_not_allowed");
        assert_eq!(fetcher.budget.skipped, 1);
        assert_eq!(fetcher.budget.logical_attempts, 1);
        assert_eq!(fetcher.budget.network_requests, 0);
        let dry = fetcher.fetch_url(TRIVIUM, true, false, false);
        assert_eq!(dry.skip_reason, b"dry_run");
        assert_eq!(fetcher.budget.skipped, 2);
        assert_eq!(fetcher.budget.network_requests, 0);
    }

    #[test]
    fn an_unknown_transport_is_an_input_error() {
        let mut config = default_config();
        config.transport = "carrier-pigeon".to_string();
        let mut fetcher = Fetcher::new(config);
        let result = fetcher.fetch_url(TRIVIUM, false, false, false);
        assert_eq!(result.error, b"unsupported_transport:carrier-pigeon");
        assert_eq!(result.error_kind, b"input");
        assert!(!result.retryable);
        assert_eq!(fetcher.budget.logical_attempts, 1);
        assert_eq!(fetcher.budget.skipped, 0);
    }

    #[test]
    fn robots_decide_skips_when_the_policy_requires_them() {
        let mut config = default_config();
        config.cache_dir = "/nonexistent-metallum-cache-dir".to_string();
        config.shared_state_dir = std::env::temp_dir()
            .join("metallum-test-shared")
            .to_string_lossy()
            .into_owned();
        config.policy.require_robots = false;
        let fetcher = Fetcher::new(config);
        assert!(fetcher.robots_allowed);
        assert_eq!(fetcher.robots_reason, b"robots_not_required");
        let mut config = fetcher.config.clone();
        config.policy.require_robots = true;
        let fetcher = Fetcher::new(config);
        assert!(!fetcher.robots_allowed);
        assert_eq!(fetcher.robots_reason, b"robots_not_checked");
    }
}
