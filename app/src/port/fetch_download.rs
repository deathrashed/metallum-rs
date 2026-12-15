//! Download path: `runCurlToFile`, `performCurlToFile` and
//! `downloadUrl`. It runs the same `curl` invocation as `runCurl` plus `--fail`
//! and `--output <destination>.metallum-part-<hash>`, then moves the part file
//! into place. The `media` command is the only caller.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use super::config_policy::allows_url;
use super::fetch::{FetchResult, Fetcher};
use super::fetch_curl::{curl_base_args, parse_int_field, run_process, split_fields, strip_bytes};
use super::fetch_lock::{
    acquire_global_slot, epoch_now, release_directory_lock, wait_for_global_pacing,
};
use super::fetch_robots::ensure_robots;
use super::json::float_text;
use super::normalize::{content_hash, to_lower_ascii_bytes};

pub(super) fn path_from_bytes(value: &[u8]) -> PathBuf {
    PathBuf::from(OsString::from_vec(value.to_vec()))
}

/// `createDir(parent)` for a destination path: every ancestor, ignoring the
/// error to report (`createDir` returns `false` there).
fn ensure_parent(destination: &Path) {
    if let Some(parent) = destination.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
}

/// `destination & ".metallum-part-" & contentHash($epochTime())`.
fn part_path(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_os_string().into_vec();
    name.extend_from_slice(b".metallum-part-");
    name.extend_from_slice(&content_hash(float_text(epoch_now()).as_bytes()).into_bytes());
    PathBuf::from(OsString::from_vec(name))
}

/// `runCurlToFile`.
pub fn run_curl_to_file(fetcher: &mut Fetcher, url: &[u8], destination: &[u8]) -> FetchResult {
    if !fetcher.charge_network_request() {
        return Fetcher::budget_result(url);
    }
    let target = path_from_bytes(destination);
    ensure_parent(&target);
    let temporary = part_path(&target);
    let mut args = curl_base_args(&fetcher.config);
    args.push("--fail".into());
    args.push("--write-out".into());
    args.push("%{http_code}\t%{content_type}\t%{url_effective}".into());
    args.push("--output".into());
    args.push(temporary.clone().into_os_string());
    args.push(OsString::from_vec(url.to_vec()));

    let result = match run_process(&args) {
        Err(()) => FetchResult {
            url: url.to_vec(),
            error: b"curl_unavailable:Could not start process: curl".to_vec(),
            error_kind: b"transport".to_vec(),
            retryable: true,
            ..FetchResult::default()
        },
        Ok(exchange) => {
            let metadata = split_fields(&exchange.stdout);
            let mut status = 0;
            let mut content_type: Vec<u8> = Vec::new();
            let mut effective_url = url.to_vec();
            if let Some(first) = metadata.first() {
                status = parse_int_field(first, 0);
            }
            if let Some(second) = metadata.get(1) {
                content_type = second.to_vec();
            }
            if let Some(third) = metadata.get(2) {
                let clean = strip_bytes(third);
                if !clean.is_empty() {
                    effective_url = clean.to_vec();
                }
            }
            let mut response = FetchResult {
                url: url.to_vec(),
                effective_url,
                status,
                content_type,
                ..FetchResult::default()
            };
            super::fetch_curl::classify_status(&mut response, exchange.exit_code, &exchange.stderr);
            if response.error.is_empty() && temporary.is_file() {
                if target.is_file() {
                    let _ = std::fs::remove_file(&target);
                }
                let _ = std::fs::rename(&temporary, &target);
            } else if response.error.is_empty() {
                response.error = b"download_missing_output".to_vec();
                response.error_kind = b"transport".to_vec();
                response.retryable = true;
            }
            response
        }
    };
    if temporary.is_file() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// `performCurlToFile`: one slot held across curl, behind the pacing lock.
pub fn perform_curl_to_file(fetcher: &mut Fetcher, url: &[u8], destination: &[u8]) -> FetchResult {
    let slot = acquire_global_slot(fetcher);
    wait_for_global_pacing(fetcher);
    let result = run_curl_to_file(fetcher, url, destination);
    release_directory_lock(&slot);
    result
}

/// `fixtureLookupToFile`: the deterministic transport writes the saved body.
fn fixture_lookup_to_file(fetcher: &mut Fetcher, url: &[u8], destination: &[u8]) -> FetchResult {
    if !fetcher.charge_network_request() {
        return Fetcher::budget_result(url);
    }
    match fetcher.fixture_bodies.get(url) {
        Some(body) => {
            let target = path_from_bytes(destination);
            ensure_parent(&target);
            let _ = std::fs::write(&target, body);
            FetchResult {
                url: url.to_vec(),
                effective_url: url.to_vec(),
                status: 200,
                content_type: b"text/html".to_vec(),
                ..FetchResult::default()
            }
        }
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

/// `downloadUrl`: policy, dry-run, the media-download switch, robots, then the
/// paced download with retries.
pub fn download_url(
    fetcher: &mut Fetcher,
    url: &[u8],
    destination: &[u8],
    dry_run: bool,
    explicit_media_request: bool,
) -> FetchResult {
    let transport = to_lower_ascii_bytes(fetcher.config.transport.as_bytes());
    if transport != b"curl" && transport != b"fixture" {
        return fetcher.unsupported_transport(url);
    }
    let (allowed, reason) = allows_url(&fetcher.config, url);
    if !allowed {
        fetcher.budget.skipped += 1;
        return FetchResult::skipped(url, reason.as_bytes());
    }
    if dry_run {
        fetcher.budget.skipped += 1;
        return FetchResult::skipped(url, b"dry_run");
    }
    if !explicit_media_request && !fetcher.config.policy.download_media {
        fetcher.budget.skipped += 1;
        return FetchResult::skipped(url, b"media_download_disabled");
    }
    if !ensure_robots(fetcher, url) {
        fetcher.budget.skipped += 1;
        let reason = fetcher.robots_reason.clone();
        return FetchResult::skipped(url, &reason);
    }
    if transport == b"fixture" {
        return fixture_lookup_to_file(fetcher, url, destination);
    }
    let mut last = FetchResult {
        url: url.to_vec(),
        error: b"download_failed".to_vec(),
        error_kind: b"request".to_vec(),
        retryable: true,
        ..FetchResult::default()
    };
    let mut attempt: i64 = 0;
    while attempt <= fetcher.config.retries {
        last = perform_curl_to_file(fetcher, url, destination);
        if (200..300).contains(&last.status) && last.error.is_empty() {
            return last;
        }
        if !last.retryable {
            return last;
        }
        if attempt < fetcher.config.retries {
            let delay = ((attempt + 1) * 250) as u64;
            std::thread::sleep(std::time::Duration::from_millis(delay));
        }
        attempt += 1;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::config::default_config;

    const IMAGE: &[u8] = b"https://www.metal-archives.com/images/6/7/9/5/6795_logo.jpg";

    #[test]
    fn the_part_file_is_named_after_the_destination() {
        let path = part_path(Path::new("./logo.png"));
        let name = path.to_string_lossy().into_owned();
        assert!(name.starts_with("./logo.png.metallum-part-"), "{name}");
        let hash = &name["./logo.png.metallum-part-".len()..];
        assert_eq!(hash.len(), 40);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn a_dry_run_never_spawns_curl() {
        let mut fetcher = Fetcher::new(default_config());
        let result = download_url(&mut fetcher, IMAGE, b"/tmp/never.png", true, true);
        assert!(result.skipped);
        assert_eq!(result.skip_reason, b"dry_run");
        assert_eq!(fetcher.budget.skipped, 1);
        assert_eq!(fetcher.budget.network_requests, 0);
    }

    #[test]
    fn an_exhausted_budget_reports_the_budget_error() {
        let mut config = default_config();
        config.limits.max_requests = 0;
        let mut fetcher = Fetcher::new(config);
        let result = run_curl_to_file(&mut fetcher, IMAGE, b"/tmp/never.png");
        assert_eq!(result.error, b"budget_exceeded");
        assert_eq!(result.error_kind, b"budget");
        assert!(!result.retryable);
        assert_eq!(fetcher.budget.network_requests, 0);
    }

    #[test]
    fn a_fixture_download_writes_the_body() {
        let mut config = default_config();
        config.transport = "fixture".to_string();
        config.cache_dir = std::env::temp_dir()
            .join("metallum-test-download-cache")
            .to_string_lossy()
            .into_owned();
        config.shared_state_dir = std::env::temp_dir()
            .join("metallum-test-download-shared")
            .to_string_lossy()
            .into_owned();
        config.policy.require_robots = false;
        let mut fetcher = Fetcher::new(config);
        fetcher
            .fixture_bodies
            .insert(IMAGE.to_vec(), b"GIF89a".to_vec());
        let directory = std::env::temp_dir().join("metallum-test-download-out");
        let destination = directory.join("logo.gif");
        let bytes = destination.to_string_lossy().into_owned();
        let result = download_url(&mut fetcher, IMAGE, bytes.as_bytes(), false, true);
        assert_eq!(result.status, 200);
        assert!(result.error.is_empty());
        assert_eq!(std::fs::read(&destination).ok(), Some(b"GIF89a".to_vec()));
        let _ = std::fs::remove_file(&destination);
        let missing = download_url(
            &mut fetcher,
            b"https://www.metal-archives.com/images/missing.png",
            bytes.as_bytes(),
            false,
            true,
        );
        assert_eq!(missing.error, b"fixture_missing");
        assert_eq!(missing.status, 404);
        assert_eq!(missing.error_kind, b"input");
    }

    #[test]
    fn the_media_switch_only_affects_implicit_requests() {
        let mut config = default_config();
        config.policy.download_media = false;
        config.policy.require_robots = false;
        config.transport = "fixture".to_string();
        let mut fetcher = Fetcher::new(config);
        let implicit = download_url(&mut fetcher, IMAGE, b"/tmp/a", false, false);
        assert_eq!(implicit.skip_reason, b"media_download_disabled");
        assert!(implicit.skipped);
    }
}
