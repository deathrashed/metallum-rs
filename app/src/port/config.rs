//! INI configuration and defaults.

use std::path::{Path, PathBuf};

use super::json::{strip_chars, strip_space, to_lower_ascii};
use super::node::JsonNode;

#[derive(Clone, Debug)]
pub struct CrawlLimits {
    pub max_depth: i64,
    pub max_pages: i64,
    pub max_links_per_page: i64,
    pub max_pagination_pages: i64,
    pub max_requests: i64,
    pub request_budget_seconds: i64,
    pub wall_clock_budget_seconds: i64,
}

#[derive(Clone, Debug)]
pub struct Policy {
    pub follow_external_links: bool,
    pub follow_dynamic_endpoints: bool,
    pub record_skipped_links: bool,
    pub download_media: bool,
    pub require_robots: bool,
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub allowed_domains: Vec<String>,
    pub allowed_url_patterns: Vec<String>,
    pub blocked_url_patterns: Vec<String>,
    pub transport: String,
    pub user_agent: String,
    pub accept: String,
    pub accept_language: String,
    pub cookie_jar: String,
    pub shared_state_dir: String,
    pub request_pacing_seconds: f64,
    pub concurrency: i64,
    pub timeout_seconds: i64,
    pub retries: i64,
    pub cache_dir: String,
    pub cache_ttl_seconds: i64,
    pub limits: CrawlLimits,
    pub policy: Policy,
}

fn home_dir() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => PathBuf::new(),
    }
}

fn env_dir(key: &str, fallback: &str) -> PathBuf {
    let home = home_dir();
    match std::env::var_os(key) {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => home.join(fallback),
    }
}

fn default_support_root() -> PathBuf {
    let home = home_dir();
    if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("metallum")
    } else {
        env_dir("XDG_DATA_HOME", ".local/share").join("metallum")
    }
}

fn default_cache_root() -> PathBuf {
    let home = home_dir();
    if cfg!(target_os = "macos") {
        home.join("Library").join("Caches").join("metallum")
    } else {
        env_dir("XDG_CACHE_HOME", ".cache").join("metallum")
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn join_text(base: &Path, leaf: &str) -> String {
    path_text(&base.join(leaf))
}

pub fn default_config() -> AppConfig {
    let support_root = default_support_root();
    AppConfig {
        allowed_domains: vec![
            "www.metal-archives.com".to_string(),
            "metal-archives.com".to_string(),
        ],
        allowed_url_patterns: vec![
            "^https://(www\\.)?metal-archives\\.com/(bands|albums|labels|members|artists|browse|lists|band|album|label|artist)/".to_string(),
            "^https://(www\\.)?metal-archives\\.com/search/ajax-".to_string(),
            "^https://(www\\.)?metal-archives\\.com/search/ajax-advanced/".to_string(),
            "^https://(www\\.)?metal-archives\\.com/release/ajax-".to_string(),
            "^https://(www\\.)?metal-archives\\.com/review/ajax-".to_string(),
            "^https://(www\\.)?metal-archives\\.com/link/ajax-".to_string(),
            "^https://(www\\.)?metal-archives\\.com/label/ajax-".to_string(),
            "^https://(www\\.)?metal-archives\\.com/band/ajax-".to_string(),
            "^https://(www\\.)?metal-archives\\.com/images/".to_string(),
        ],
        blocked_url_patterns: vec![
            "^javascript:".to_string(),
            "^mailto:".to_string(),
            "/affiliate/".to_string(),
            "/history/".to_string(),
            "/report/".to_string(),
            "/forum/".to_string(),
            "/users/".to_string(),
        ],
        transport: "curl".to_string(),
        user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36".to_string(),
        accept: "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8".to_string(),
        accept_language: "en-US,en;q=0.9".to_string(),
        cookie_jar: join_text(&support_root, "cookies.txt"),
        shared_state_dir: join_text(&support_root, "shared"),
        request_pacing_seconds: 3.0,
        concurrency: 1,
        timeout_seconds: 15,
        retries: 1,
        cache_dir: path_text(&default_cache_root()),
        cache_ttl_seconds: 86400,
        limits: CrawlLimits {
            max_depth: 1,
            max_pages: 25,
            max_links_per_page: 100,
            max_pagination_pages: 3,
            max_requests: 25,
            request_budget_seconds: 180,
            wall_clock_budget_seconds: 300,
        },
        policy: Policy {
            follow_external_links: false,
            follow_dynamic_endpoints: false,
            record_skipped_links: true,
            download_media: false,
            require_robots: true,
        },
    }
}

fn parse_bool(value: &str, fallback: bool) -> bool {
    match to_lower_ascii(strip_space(value)).as_str() {
        "true" | "yes" | "1" | "on" => true,
        "false" | "no" | "0" | "off" => false,
        _ => fallback,
    }
}

fn parse_list(value: &str) -> Vec<String> {
    let mut result = Vec::new();
    for item in value.split(',') {
        let clean = strip_chars(item, &[' ', '\t', '\'', '"', '[', ']']);
        if !clean.is_empty() {
            result.push(clean.to_string());
        }
    }
    result
}

fn parse_int(text: &str) -> Result<i64, String> {
    text.parse::<i64>()
        .map_err(|_| format!("invalid integer: {text}"))
}

fn parse_float(text: &str) -> Result<f64, String> {
    text.parse::<f64>()
        .map_err(|_| format!("invalid float: {text}"))
}

fn unquoted(value: &str) -> String {
    strip_chars(value, &['\'', '"']).to_string()
}

fn apply_config_value(
    config: &mut AppConfig,
    section: &str,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let normalized = to_lower_ascii(key).replace('-', "_");
    match to_lower_ascii(section).as_str() {
        "fetch" => match normalized.as_str() {
            "allowed_domains" => config.allowed_domains = parse_list(value),
            "allowed_url_patterns" => config.allowed_url_patterns = parse_list(value),
            "blocked_url_patterns" => config.blocked_url_patterns = parse_list(value),
            "transport" => config.transport = unquoted(value),
            "user_agent" => config.user_agent = unquoted(value),
            "accept" => config.accept = unquoted(value),
            "accept_language" => config.accept_language = unquoted(value),
            "cookie_jar" => config.cookie_jar = unquoted(value),
            "shared_state_dir" => config.shared_state_dir = unquoted(value),
            "request_pacing_seconds" => config.request_pacing_seconds = parse_float(value)?,
            "concurrency" => config.concurrency = parse_int(value)?.max(1),
            "timeout_seconds" => config.timeout_seconds = parse_int(value)?,
            "retries" => config.retries = parse_int(value)?,
            "cache_dir" => config.cache_dir = unquoted(value),
            "cache_ttl_seconds" => config.cache_ttl_seconds = parse_int(value)?,
            _ => {}
        },
        "limits" => match normalized.as_str() {
            "max_depth" => config.limits.max_depth = parse_int(value)?,
            "max_pages" => config.limits.max_pages = parse_int(value)?,
            "max_links_per_page" => config.limits.max_links_per_page = parse_int(value)?,
            "max_pagination_pages" => config.limits.max_pagination_pages = parse_int(value)?,
            "max_requests" => config.limits.max_requests = parse_int(value)?,
            "request_budget_seconds" => {
                config.limits.request_budget_seconds = parse_int(value)?;
            }
            "wall_clock_budget_seconds" => {
                config.limits.wall_clock_budget_seconds = parse_int(value)?;
            }
            _ => {}
        },
        "policy" => match normalized.as_str() {
            "follow_external_links" => {
                config.policy.follow_external_links =
                    parse_bool(value, config.policy.follow_external_links);
            }
            "follow_dynamic_endpoints" => {
                config.policy.follow_dynamic_endpoints =
                    parse_bool(value, config.policy.follow_dynamic_endpoints);
            }
            "record_skipped_links" => {
                config.policy.record_skipped_links =
                    parse_bool(value, config.policy.record_skipped_links);
            }
            "download_media" => {
                config.policy.download_media = parse_bool(value, config.policy.download_media);
            }
            "require_robots" => {
                config.policy.require_robots = parse_bool(value, config.policy.require_robots);
            }
            _ => {}
        },
        _ => {}
    }
    Ok(())
}

fn anchored_path(value: &str, base_dir: &Path) -> String {
    if value.is_empty() {
        return value.to_string();
    }
    if value == "~" {
        return path_text(&home_dir());
    }
    if let Some(rest) = value.strip_prefix("~/") {
        return path_text(&home_dir().join(rest));
    }
    let path = Path::new(value);
    if path.is_absolute() {
        value.to_string()
    } else {
        path_text(&base_dir.join(value))
    }
}

pub fn load_config(path: &str) -> Result<AppConfig, String> {
    let mut result = default_config();
    if path.is_empty() || !Path::new(path).is_file() {
        return Ok(result);
    }
    let absolute_config = absolute_path(path);
    let base_dir = absolute_config
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let text = match std::fs::read_to_string(&absolute_config) {
        Ok(text) => text,
        Err(_) => return Err(format!("cannot open: {}", absolute_config.display())),
    };
    let mut section = String::new();
    for line in text.split('\n') {
        let clean = strip_space(line);
        if clean.is_empty() || clean.starts_with('#') || clean.starts_with(';') {
            continue;
        }
        if clean.starts_with('[') && clean.ends_with(']') && clean.len() >= 2 {
            section = clean[1..clean.len() - 1].to_string();
        } else if let Some(separator) = clean.find('=')
            && separator > 0
        {
            result.apply_checked(
                &section,
                strip_space(&clean[..separator]),
                strip_space(&clean[separator + 1..]),
            )?;
        }
    }
    result.shared_state_dir = anchored_path(&result.shared_state_dir, &base_dir);
    result.cache_dir = anchored_path(&result.cache_dir, &base_dir);
    result.cookie_jar = anchored_path(&result.cookie_jar, &base_dir);
    Ok(result)
}

impl AppConfig {
    fn apply_checked(&mut self, section: &str, key: &str, value: &str) -> Result<(), String> {
        apply_config_value(self, section, key, value)
    }

    pub fn apply_runtime_overrides(
        &mut self,
        options: &std::collections::HashMap<String, String>,
    ) -> Result<(), String> {
        fn int_override(
            options: &std::collections::HashMap<String, String>,
            name: &str,
            target: &mut i64,
        ) -> Result<(), String> {
            if let Some(value) = options.get(name) {
                *target = parse_int(value)?;
            }
            Ok(())
        }
        int_override(options, "max-depth", &mut self.limits.max_depth)?;
        int_override(options, "max-pages", &mut self.limits.max_pages)?;
        int_override(
            options,
            "max-links-per-page",
            &mut self.limits.max_links_per_page,
        )?;
        int_override(
            options,
            "max-pagination-pages",
            &mut self.limits.max_pagination_pages,
        )?;
        int_override(options, "max-requests", &mut self.limits.max_requests)?;
        int_override(
            options,
            "request-budget-seconds",
            &mut self.limits.request_budget_seconds,
        )?;
        int_override(
            options,
            "wall-clock-budget-seconds",
            &mut self.limits.wall_clock_budget_seconds,
        )?;
        int_override(options, "timeout-seconds", &mut self.timeout_seconds)?;
        int_override(options, "retries", &mut self.retries)?;
        int_override(options, "cache-ttl-seconds", &mut self.cache_ttl_seconds)?;
        int_override(options, "concurrency", &mut self.concurrency)?;
        if self.concurrency < 1 {
            self.concurrency = 1;
        }
        if let Some(value) = options.get("request-pacing-seconds") {
            self.request_pacing_seconds = parse_float(value)?;
        }
        Ok(())
    }
}

fn absolute_path(value: &str) -> PathBuf {
    let path = Path::new(value);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => path.to_path_buf(),
        }
    };
    match std::path::absolute(&joined) {
        Ok(path) => path,
        Err(_) => joined,
    }
}

fn strings(values: &[String]) -> JsonNode {
    JsonNode::array(
        values
            .iter()
            .map(|value| JsonNode::string(value.as_str()))
            .collect(),
    )
}

pub fn config_json(config: &AppConfig) -> JsonNode {
    JsonNode::object(vec![
        ("allowed_domains", strings(&config.allowed_domains)),
        (
            "allowed_url_patterns",
            strings(&config.allowed_url_patterns),
        ),
        (
            "blocked_url_patterns",
            strings(&config.blocked_url_patterns),
        ),
        ("transport", JsonNode::string(&config.transport)),
        ("user_agent", JsonNode::string(&config.user_agent)),
        ("accept", JsonNode::string(&config.accept)),
        ("accept_language", JsonNode::string(&config.accept_language)),
        ("cookie_jar", JsonNode::string(&config.cookie_jar)),
        (
            "shared_state_dir",
            JsonNode::string(&config.shared_state_dir),
        ),
        (
            "request_pacing_seconds",
            JsonNode::float(config.request_pacing_seconds),
        ),
        ("concurrency", JsonNode::int(config.concurrency)),
        ("timeout_seconds", JsonNode::int(config.timeout_seconds)),
        ("retries", JsonNode::int(config.retries)),
        ("cache_dir", JsonNode::string(&config.cache_dir)),
        ("cache_ttl_seconds", JsonNode::int(config.cache_ttl_seconds)),
        (
            "limits",
            JsonNode::object(vec![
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
            ]),
        ),
        (
            "policy",
            JsonNode::object(vec![
                (
                    "follow_external_links",
                    JsonNode::boolean(config.policy.follow_external_links),
                ),
                (
                    "follow_dynamic_endpoints",
                    JsonNode::boolean(config.policy.follow_dynamic_endpoints),
                ),
                (
                    "record_skipped_links",
                    JsonNode::boolean(config.policy.record_skipped_links),
                ),
                (
                    "download_media",
                    JsonNode::boolean(config.policy.download_media),
                ),
                (
                    "require_robots",
                    JsonNode::boolean(config.policy.require_robots),
                ),
            ]),
        ),
    ])
}
