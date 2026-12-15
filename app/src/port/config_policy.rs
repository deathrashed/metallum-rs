//! `allowsUrl`, kept beside `config.rs` (whose 500-line budget
//! it would overflow).

use regex::bytes::Regex;

use super::config::AppConfig;
use super::normalize::{parse_uri, to_lower_ascii_bytes};

/// `url.find(re(pattern)) >= 0` for one policy pattern. This raises a
/// `RegexError` (an uncaught defect) when a configured pattern does not
/// compile; the port treats that as "no match" instead of aborting.
fn pattern_matches(pattern: &str, url: &[u8]) -> bool {
    match Regex::new(pattern) {
        Ok(regex) => regex.is_match(url),
        Err(_) => false,
    }
}

/// `allowsUrl`: `(allowed, reason)` with the reason texts. It answers
/// `invalid_url` when `parseUri` raises; the port's parser is total (it never
/// raises), so every input reaches the domain check, which is what `parseUri`
/// does for anything it accepts.
pub fn allows_url(config: &AppConfig, url: &[u8]) -> (bool, &'static str) {
    let parsed = parse_uri(url);
    let hostname = to_lower_ascii_bytes(&parsed.hostname);
    if !config
        .allowed_domains
        .iter()
        .any(|domain| domain.as_bytes() == hostname.as_slice())
    {
        return (false, "domain_not_allowed");
    }
    for pattern in &config.blocked_url_patterns {
        if pattern_matches(pattern, url) {
            return (false, "blocked_pattern");
        }
    }
    if !config.allowed_url_patterns.is_empty() {
        let matched = config
            .allowed_url_patterns
            .iter()
            .any(|pattern| pattern_matches(pattern, url));
        if !matched {
            return (false, "not_in_allowlist");
        }
    }
    (true, "allowed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::config::default_config;

    #[test]
    fn policy_reasons_are_exact() {
        let config = default_config();
        let cases: &[(&str, bool, &str)] = &[
            (
                "https://www.metal-archives.com/bands/Trivium/6795",
                true,
                "allowed",
            ),
            ("https://metal-archives.com/albums/x/1", true, "allowed"),
            (
                "https://www.metal-archives.com/search/ajax-band-search/?s=trivium",
                true,
                "allowed",
            ),
            ("https://example.com/", false, "domain_not_allowed"),
            ("héllo wörld", false, "domain_not_allowed"),
            ("", false, "domain_not_allowed"),
            (
                "https://www.metal-archives.com/forum/x",
                false,
                "blocked_pattern",
            ),
            (
                "https://www.metal-archives.com/users/rd",
                false,
                "blocked_pattern",
            ),
            (
                "https://www.metal-archives.com/...",
                false,
                "not_in_allowlist",
            ),
            (
                "https://www.metal-archives.com/robots.txt",
                false,
                "not_in_allowlist",
            ),
        ];
        for (url, allowed, reason) in cases {
            let (got_allowed, got_reason) = allows_url(&config, url.as_bytes());
            assert_eq!((got_allowed, got_reason), (*allowed, *reason), "{url}");
        }
    }

    #[test]
    fn hostname_is_lowercased_before_the_domain_check() {
        let config = default_config();
        // The domain check lowercases the host; the allowlist patterns are
        // the pattern, which is case sensitive, so the URL stops there.
        assert_eq!(
            allows_url(
                &config,
                b"https://WWW.Metal-Archives.COM/bands/Trivium/6795"
            ),
            (false, "not_in_allowlist")
        );
    }
}
