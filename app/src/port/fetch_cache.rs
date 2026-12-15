//! Response cache (`<SHA1(url) uppercase>.json`) and the
//! `PHPSESSID` session warm-up check.

use std::path::{Path, PathBuf};

use super::config::AppConfig;
use super::fetch::{FetchResult, Fetcher};
use super::fetch_lock::epoch_now;
use super::json::compact;
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::normalize::content_hash;

fn mtime_seconds(path: &Path) -> f64 {
    match std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
    {
        Some(modified) => match modified.duration_since(std::time::UNIX_EPOCH) {
            Ok(delta) => delta.as_secs() as f64,
            Err(_) => 0.0,
        },
        None => 0.0,
    }
}

/// `cachePath`: `cacheDir / (contentHash(url) & ".json")`.
pub fn cache_path(cache_dir: &str, url: &[u8]) -> PathBuf {
    Path::new(cache_dir).join(format!("{}.json", content_hash(url)))
}

/// `cachedResult`.
pub fn cached_result(fetcher: &Fetcher, url: &[u8]) -> FetchResult {
    cached_result_at(fetcher, url, epoch_now())
}

/// `cachedResult` with the clock passed in, so the TTL rule is testable.
pub fn cached_result_at(fetcher: &Fetcher, url: &[u8], now: f64) -> FetchResult {
    let path = cache_path(&fetcher.config.cache_dir, url);
    if !path.is_file() {
        return FetchResult::new(url);
    }
    let Ok(bytes) = std::fs::read(&path) else {
        return FetchResult::new(url);
    };
    let Ok(cached) = parse_json(&bytes) else {
        return FetchResult::new(url);
    };
    // Reading indexes the node (`cached["status"]`); a cache file that is not an
    // object trips an assertion there. The port treats it as a miss.
    if !cached.is_object() {
        return FetchResult::new(url);
    }
    let cached_at = match cached.get("cached_at") {
        Some(node) => node.as_float().unwrap_or(0.0),
        None => mtime_seconds(&path),
    };
    if fetcher.config.cache_ttl_seconds > 0
        && now - cached_at > fetcher.config.cache_ttl_seconds as f64
    {
        return FetchResult::new(url);
    }
    let (Some(status), Some(content_type), Some(body), Some(hash)) = (
        cached.get("status"),
        cached.get("content_type"),
        cached.get("body"),
        cached.get("content_hash"),
    ) else {
        return FetchResult::new(url);
    };
    let effective_url = match cached.get("effective_url") {
        Some(node) => node.as_str().map(<[u8]>::to_vec).unwrap_or_default(),
        None => url.to_vec(),
    };
    FetchResult {
        url: url.to_vec(),
        effective_url,
        status: status.as_int().unwrap_or(0),
        content_type: content_type
            .as_str()
            .map(<[u8]>::to_vec)
            .unwrap_or_default(),
        body: body.as_str().map(<[u8]>::to_vec).unwrap_or_default(),
        content_hash: hash.as_str().map(<[u8]>::to_vec).unwrap_or_default(),
        cache_hit: true,
        ..FetchResult::default()
    }
}

/// `writeCache`: one line with no whitespace.
pub fn write_cache(fetcher: &Fetcher, response: &FetchResult) {
    let _ = std::fs::create_dir_all(&fetcher.config.cache_dir);
    let value = JsonNode::object(vec![
        ("url", JsonNode::string(&response.url)),
        ("effective_url", JsonNode::string(&response.effective_url)),
        ("status", JsonNode::int(response.status)),
        ("content_type", JsonNode::string(&response.content_type)),
        ("body", JsonNode::string(&response.body)),
        ("content_hash", JsonNode::string(&response.content_hash)),
        ("cached_at", JsonNode::float(epoch_now())),
    ]);
    let path = cache_path(&fetcher.config.cache_dir, &response.url);
    let _ = std::fs::write(path, compact(&value));
}

/// `sessionWarmedUp`.
pub fn session_warmed_up(config: &AppConfig) -> bool {
    let jar = &config.cookie_jar;
    if jar.is_empty() {
        return true;
    }
    let Ok(content) = std::fs::read(jar) else {
        return false;
    };
    content
        .windows(b"PHPSESSID".len())
        .any(|window| window == b"PHPSESSID")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::config::default_config;

    fn scratch(name: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("metallum-cache-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("scratch dir");
        base
    }

    fn fetcher_in(dir: &Path) -> Fetcher {
        let mut config = default_config();
        config.cache_dir = dir.to_string_lossy().into_owned();
        config.cache_ttl_seconds = 86400;
        Fetcher::new(config)
    }

    const TRIVIUM: &[u8] = b"https://www.metal-archives.com/bands/Trivium/6795";

    #[test]
    fn cache_path_is_the_uppercase_sha1_of_the_url() {
        let path = cache_path("/tmp/cache", TRIVIUM);
        assert_eq!(
            path,
            Path::new("/tmp/cache/25230EC1C9F76515F96B50BE266243F16BB721B4.json")
        );
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        assert_eq!(name.len(), 40 + ".json".len());
        assert_eq!(
            path.file_stem().unwrap_or_default(),
            "25230EC1C9F76515F96B50BE266243F16BB721B4"
        );
        assert!(name.ends_with(".json"), "the extension stays lowercase");
    }

    #[test]
    fn cache_files_round_trip_with_their_key_order() {
        let dir = scratch("round-trip");
        let fetcher = fetcher_in(&dir);
        let response = FetchResult {
            url: TRIVIUM.to_vec(),
            effective_url: TRIVIUM.to_vec(),
            status: 200,
            content_type: b"text/html; charset=UTF-8".to_vec(),
            body: b"<html>hi</html>".to_vec(),
            content_hash: b"ABC".to_vec(),
            ..FetchResult::default()
        };
        write_cache(&fetcher, &response);
        let raw = std::fs::read(cache_path(&fetcher.config.cache_dir, TRIVIUM)).expect("cache");
        let text = String::from_utf8(raw).expect("utf8");
        // One line, no spaces.
        let (prefix, stamp) = text
            .split_once("\"cached_at\":")
            .unwrap_or((text.as_str(), ""));
        assert_eq!(
            prefix,
            "{\"url\":\"https://www.metal-archives.com/bands/Trivium/6795\",\"effective_url\":\"https://www.metal-archives.com/bands/Trivium/6795\",\"status\":200,\"content_type\":\"text/html; charset=UTF-8\",\"body\":\"<html>hi</html>\",\"content_hash\":\"ABC\","
        );
        assert!(!text.contains('\n'), "a cache file is one line");
        assert!(stamp.ends_with('}'), "{stamp}");
        assert!(
            stamp[..stamp.len() - 1].parse::<f64>().is_ok(),
            "cached_at is a float: {stamp}"
        );
        let hit = cached_result_at(&fetcher, TRIVIUM, epoch_now());
        assert!(hit.cache_hit);
        assert_eq!(hit.status, 200);
        assert_eq!(hit.body, b"<html>hi</html>");
        assert_eq!(hit.content_hash, b"ABC");
        assert!(!hit.skipped, "a cache hit is not a skip");
        assert!(hit.skip_reason.is_empty());
        assert!(hit.error.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ttl_decides_freshness_from_cached_at() {
        let dir = scratch("ttl");
        let fetcher = fetcher_in(&dir);
        let path = cache_path(&fetcher.config.cache_dir, TRIVIUM);
        let value = JsonNode::object(vec![
            ("url", JsonNode::string(TRIVIUM)),
            ("effective_url", JsonNode::string(TRIVIUM)),
            ("status", JsonNode::int(200)),
            ("content_type", JsonNode::string("text/html")),
            ("body", JsonNode::string("page")),
            ("content_hash", JsonNode::string("ABC")),
            ("cached_at", JsonNode::float(1000.0)),
        ]);
        std::fs::write(&path, compact(&value)).expect("write cache");
        assert!(
            cached_result_at(&fetcher, TRIVIUM, 1000.0 + 86_399.0).cache_hit,
            "inside the TTL"
        );
        assert!(
            !cached_result_at(&fetcher, TRIVIUM, 1000.0 + 86_401.0).cache_hit,
            "past the TTL"
        );
        // A zero TTL means "never expires".
        let mut never = fetcher_in(&dir);
        never.config.cache_ttl_seconds = 0;
        assert!(cached_result_at(&never, TRIVIUM, 1.0e12).cache_hit);
        // Without cached_at the file's mtime is the timestamp.
        let no_stamp = JsonNode::object(vec![
            ("status", JsonNode::int(200)),
            ("content_type", JsonNode::string("text/html")),
            ("body", JsonNode::string("page")),
            ("content_hash", JsonNode::string("ABC")),
        ]);
        std::fs::write(&path, compact(&no_stamp)).expect("write cache");
        assert!(cached_result_at(&fetcher, TRIVIUM, epoch_now()).cache_hit);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_or_broken_cache_file_is_not_a_hit() {
        let dir = scratch("broken");
        let fetcher = fetcher_in(&dir);
        assert!(!cached_result_at(&fetcher, TRIVIUM, 1.0).cache_hit);
        let path = cache_path(&fetcher.config.cache_dir, TRIVIUM);
        std::fs::write(&path, b"{not json").expect("write");
        assert!(!cached_result_at(&fetcher, TRIVIUM, 1.0).cache_hit);
        std::fs::write(&path, b"[1, 2]").expect("write");
        assert!(!cached_result_at(&fetcher, TRIVIUM, 1.0).cache_hit);
        std::fs::write(&path, b"{\"status\": 200}").expect("write");
        assert!(
            !cached_result_at(&fetcher, TRIVIUM, 1.0).cache_hit,
            "every field the reader needs must be present"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_warm_up_looks_for_phpsessid() {
        let dir = scratch("jar");
        let jar = dir.join("cookies.txt");
        let mut config = default_config();
        config.cookie_jar = jar.to_string_lossy().into_owned();
        std::fs::write(&jar, b"# Netscape HTTP Cookie File\n").expect("write");
        assert!(!session_warmed_up(&config), "empty jar");
        std::fs::write(
            &jar,
            b"www.metal-archives.com\tFALSE\t/\tFALSE\t0\tPHPSESSID\tabc\n",
        )
        .expect("write");
        assert!(session_warmed_up(&config));
        config.cookie_jar = String::new();
        assert!(session_warmed_up(&config), "no jar configured");
        config.cookie_jar = dir.join("missing.txt").to_string_lossy().into_owned();
        assert!(!session_warmed_up(&config), "jar not written yet");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
