//! `RequestBudget` and its accounting procs, split out of
//! `fetch.rs` to keep every file under the 500-line limit.

use super::fetch::{FetchResult, Fetcher};
use super::node::JsonNode;

/// `RequestBudget`: every transport execution charges the same counter.
#[derive(Clone, Debug, Default)]
pub struct RequestBudget {
    /// `-1` means unlimited.
    pub limit: i64,
    pub network_requests: i64,
    pub logical_attempts: i64,
    pub cache_hits: i64,
    pub skipped: i64,
    pub exceeded: bool,
}

impl Fetcher {
    /// `setRequestLimit`: negative means unlimited.
    pub fn set_request_limit(&mut self, limit: i64) {
        self.budget.limit = limit;
    }

    /// `budgetRemaining`: `int.high` when the budget is unlimited.
    pub fn budget_remaining(&self) -> i64 {
        if self.budget.limit < 0 {
            i64::MAX
        } else {
            (self.budget.limit - self.budget.network_requests).max(0)
        }
    }

    pub fn budget_exceeded(&self) -> bool {
        self.budget.exceeded
    }

    /// `budgetJson`: machine-readable accounting for envelopes/stats blocks.
    pub fn budget_json(&self) -> JsonNode {
        JsonNode::object(vec![
            ("limit", JsonNode::int(self.budget.limit)),
            (
                "network_requests",
                JsonNode::int(self.budget.network_requests),
            ),
            (
                "logical_attempts",
                JsonNode::int(self.budget.logical_attempts),
            ),
            ("cache_hits", JsonNode::int(self.budget.cache_hits)),
            ("skipped", JsonNode::int(self.budget.skipped)),
            ("remaining", JsonNode::int(self.budget_remaining())),
            ("exceeded", JsonNode::boolean(self.budget.exceeded)),
        ])
    }

    /// `chargeNetworkRequest`: a rejected charge never increments the counter.
    pub fn charge_network_request(&mut self) -> bool {
        if self.budget.limit >= 0 && self.budget.network_requests >= self.budget.limit {
            self.budget.exceeded = true;
            return false;
        }
        self.budget.network_requests += 1;
        true
    }

    /// `budgetResult`.
    pub fn budget_result(url: &[u8]) -> FetchResult {
        FetchResult {
            url: url.to_vec(),
            error: b"budget_exceeded".to_vec(),
            error_kind: b"budget".to_vec(),
            retryable: false,
            ..FetchResult::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::config::default_config;
    use crate::port::json::compact;

    #[test]
    fn budget_counters_and_limits() {
        let mut config = default_config();
        config.limits.max_requests = 2;
        let mut fetcher = Fetcher::new(config);
        assert_eq!(fetcher.budget.limit, 2);
        assert_eq!(fetcher.budget_remaining(), 2);
        assert!(fetcher.charge_network_request());
        assert!(fetcher.charge_network_request());
        assert!(!fetcher.charge_network_request(), "third charge is refused");
        assert_eq!(fetcher.budget.network_requests, 2);
        assert_eq!(fetcher.budget_remaining(), 0);
        assert!(fetcher.budget_exceeded());
        let json = compact(&fetcher.budget_json());
        assert_eq!(
            String::from_utf8_lossy(&json),
            "{\"limit\":2,\"network_requests\":2,\"logical_attempts\":0,\"cache_hits\":0,\"skipped\":0,\"remaining\":0,\"exceeded\":true}"
        );
        fetcher.set_request_limit(-1);
        assert_eq!(fetcher.budget_remaining(), i64::MAX);
        assert!(fetcher.charge_network_request());
    }

    #[test]
    fn budget_exhaustion_is_a_permanent_fetch_failure() {
        let result = Fetcher::budget_result(b"https://example.com/");
        assert_eq!(result.url, b"https://example.com/");
        assert_eq!(result.error, b"budget_exceeded");
        assert_eq!(result.error_kind, b"budget");
        assert!(!result.retryable);
        assert_eq!(result.status, 0);
    }
}
