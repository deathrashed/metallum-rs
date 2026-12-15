//! Curl subprocess: the exact argument vector, the
//! metadata `--write-out` parse, and curl/http failure classification.

use std::ffi::OsString;
use std::io::Read;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::config::AppConfig;
use super::fetch::{FetchResult, Fetcher};
use super::fetch_lock::{acquire_global_slot, epoch_now, release_directory_lock};
use super::json::float_text;
use super::normalize::content_hash;

/// `strip()` for a byte string: `Whitespace` from both ends.
pub fn strip_bytes(value: &[u8]) -> &[u8] {
    const WHITESPACE: [u8; 6] = [b' ', b'\t', b'\n', b'\r', 0x0b, 0x0c];
    let mut start = 0;
    let mut end = value.len();
    while start < end && WHITESPACE.contains(&value[start]) {
        start += 1;
    }
    while end > start && WHITESPACE.contains(&value[end - 1]) {
        end -= 1;
    }
    &value[start..end]
}

fn os_string(value: &[u8]) -> OsString {
    OsString::from_vec(value.to_vec())
}

/// `curlBaseArgs`.
pub fn curl_base_args(config: &AppConfig) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "--location".into(),
        "--silent".into(),
        "--show-error".into(),
        "--compressed".into(),
        "--user-agent".into(),
        config.user_agent.clone().into(),
        "--header".into(),
        format!("Accept: {}", config.accept).into(),
        "--header".into(),
        format!("Accept-Language: {}", config.accept_language).into(),
        "--connect-timeout".into(),
        config.timeout_seconds.to_string().into(),
        "--max-time".into(),
        config.timeout_seconds.to_string().into(),
    ];
    if !config.cookie_jar.is_empty() {
        args.push("--cookie".into());
        args.push(config.cookie_jar.clone().into());
        args.push("--cookie-jar".into());
        args.push(config.cookie_jar.clone().into());
    }
    args
}

/// `classifyStatus`.
pub fn classify_status(result: &mut FetchResult, exit_code: i64, stderr_text: &[u8]) {
    if exit_code != 0 && result.status == 0 {
        result.error = format!(
            "curl_exit_{exit_code}:{}",
            String::from_utf8_lossy(strip_bytes(stderr_text))
        )
        .into_bytes();
        result.error_kind = b"transport".to_vec();
        result.retryable = true;
    } else if !(200..300).contains(&result.status) {
        result.error = format!("http_{}", result.status).into_bytes();
        if result.status == 403 {
            result.error_kind = b"access_denied".to_vec();
            result.retryable = false;
        } else if result.status == 429 {
            result.error_kind = b"rate_limited".to_vec();
            result.retryable = true;
        } else {
            result.error_kind = b"http".to_vec();
            result.retryable = result.status >= 500;
        }
    }
}

pub(super) struct Exchange {
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
    pub(super) exit_code: i64,
}

pub(super) fn run_process(args: &[OsString]) -> Result<Exchange, ()> {
    let mut child = Command::new("curl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| ())?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_end(&mut stdout);
    }
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_end(&mut stderr);
    }
    let status = child.wait().map_err(|_| ())?;
    let exit_code = match (
        status.code(),
        std::os::unix::process::ExitStatusExt::signal(&status),
    ) {
        (Some(code), _) => i64::from(code),
        (None, Some(signal)) => 128 + i64::from(signal),
        (None, None) => 1,
    };
    Ok(Exchange {
        stdout,
        stderr,
        exit_code,
    })
}

/// Integer parsing of one field: the whole text, or the fallback.
pub(super) fn parse_int_field(text: &[u8], fallback: i64) -> i64 {
    match std::str::from_utf8(text) {
        Ok(text) => text.parse::<i64>().unwrap_or(fallback),
        Err(_) => fallback,
    }
}

/// `--write-out` payload, `split('\t')`.
pub(super) fn split_fields(metadata: &[u8]) -> Vec<&[u8]> {
    let mut fields: Vec<&[u8]> = metadata.split(|&byte| byte == b'\t').collect();
    if fields.is_empty() {
        fields.push(b"");
    }
    fields
}

fn temporary_path(url: &[u8]) -> PathBuf {
    let mut stamp = url.to_vec();
    stamp.extend_from_slice(float_text(epoch_now()).as_bytes());
    std::env::temp_dir().join(format!("metallum-{}.body", content_hash(&stamp)))
}

/// `runCurl`.
pub fn run_curl(fetcher: &mut Fetcher, url: &[u8]) -> FetchResult {
    if !fetcher.charge_network_request() {
        return Fetcher::budget_result(url);
    }
    let temporary = temporary_path(url);
    let mut args = curl_base_args(&fetcher.config);
    args.push("--write-out".into());
    args.push("%{http_code}\t%{content_type}\t%{url_effective}".into());
    args.push("--output".into());
    args.push(temporary.clone().into_os_string());
    args.push(os_string(url));

    let result = match run_process(&args) {
        Err(()) => FetchResult {
            url: url.to_vec(),
            // `osproc` reports "Could not start process: <command>".
            error: b"curl_unavailable:Could not start process: curl".to_vec(),
            error_kind: b"transport".to_vec(),
            retryable: true,
            ..FetchResult::default()
        },
        Ok(exchange) => {
            if !temporary.is_file() {
                FetchResult {
                    url: url.to_vec(),
                    error: format!(
                        "curl_exit_{}:{}",
                        exchange.exit_code,
                        String::from_utf8_lossy(strip_bytes(&exchange.stderr))
                    )
                    .into_bytes(),
                    error_kind: b"transport".to_vec(),
                    retryable: true,
                    ..FetchResult::default()
                }
            } else {
                match std::fs::read(&temporary) {
                    Err(_) => FetchResult {
                        url: url.to_vec(),
                        error: b"curl_unavailable:Could not read the response body".to_vec(),
                        error_kind: b"transport".to_vec(),
                        retryable: true,
                        ..FetchResult::default()
                    },
                    Ok(body) => {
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
                            content_hash: content_hash(&body).into_bytes(),
                            body,
                            ..FetchResult::default()
                        };
                        classify_status(&mut response, exchange.exit_code, &exchange.stderr);
                        response
                    }
                }
            }
        }
    };
    let _ = std::fs::remove_file(&temporary);
    result
}

/// `performCurl`: one slot held across curl, behind the shared pacing lock.
pub fn perform_curl(fetcher: &mut Fetcher, url: &[u8]) -> FetchResult {
    let slot = acquire_global_slot(fetcher);
    super::fetch_lock::wait_for_global_pacing(fetcher);
    let result = run_curl(fetcher, url);
    release_directory_lock(&slot);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::config::default_config;

    fn args_text(config: &AppConfig) -> Vec<String> {
        curl_base_args(config)
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn curl_arguments_are_exact() {
        let mut config = default_config();
        config.cookie_jar = String::new();
        let expected = vec![
            "--location",
            "--silent",
            "--show-error",
            "--compressed",
            "--user-agent",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
            "--header",
            "Accept: text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            "--header",
            "Accept-Language: en-US,en;q=0.9",
            "--connect-timeout",
            "15",
            "--max-time",
            "15",
        ];
        assert_eq!(args_text(&config), expected);
        config.timeout_seconds = 7;
        let with_timeout = args_text(&config);
        assert_eq!(
            &with_timeout[with_timeout.len() - 4..],
            ["--connect-timeout", "7", "--max-time", "7"]
        );
    }

    #[test]
    fn cookie_jar_adds_both_cookie_flags() {
        let mut config = default_config();
        config.cookie_jar = "/tmp/jar.txt".to_string();
        let args = args_text(&config);
        let tail = &args[args.len() - 4..];
        assert_eq!(
            tail,
            ["--cookie", "/tmp/jar.txt", "--cookie-jar", "/tmp/jar.txt"]
        );
    }

    #[test]
    fn failure_classification_is_exact() {
        let cases: &[(i64, i64, &str, &str, bool)] = &[
            // exit code, status, error kind, error, retryable
            (7, 0, "transport", "curl_exit_7:curl: (7) boom", true),
            (0, 403, "access_denied", "http_403", false),
            (0, 429, "rate_limited", "http_429", true),
            (0, 404, "http", "http_404", false),
            (0, 500, "http", "http_500", true),
            (0, 503, "http", "http_503", true),
        ];
        for (exit_code, status, kind, error, retryable) in cases {
            let mut result = FetchResult {
                status: *status,
                ..FetchResult::default()
            };
            classify_status(&mut result, *exit_code, b"curl: (7) boom\n");
            assert_eq!(result.error_kind, kind.as_bytes(), "kind for {status}");
            assert_eq!(result.error, error.as_bytes(), "error for {status}");
            assert_eq!(result.retryable, *retryable, "retryable for {status}");
        }
        let mut ok = FetchResult {
            status: 200,
            ..FetchResult::default()
        };
        classify_status(&mut ok, 0, b"");
        assert!(ok.error.is_empty());
        assert!(ok.error_kind.is_empty());
        assert!(!ok.retryable);
    }

    #[test]
    fn metadata_is_split_on_tabs_and_stripped() {
        assert_eq!(split_fields(b""), vec![b"".as_slice()]);
        assert_eq!(
            split_fields(b"200\ttext/html; charset=UTF-8\thttps://x/y\n"),
            vec![
                b"200".as_slice(),
                b"text/html; charset=UTF-8".as_slice(),
                b"https://x/y\n".as_slice()
            ]
        );
        assert_eq!(strip_bytes(b"  https://x/y\r\n"), b"https://x/y");
        assert_eq!(parse_int_field(b"000", 0), 0);
        assert_eq!(parse_int_field(b"200", 0), 200);
        assert_eq!(parse_int_field(b"", 0), 0);
    }

    #[test]
    fn temporary_path_is_named_after_the_url_stamp() {
        let path = temporary_path(b"https://www.metal-archives.com/bands/Trivium/6795");
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        assert!(name.starts_with("metallum-"), "{name}");
        assert!(name.ends_with(".body"), "{name}");
        assert_eq!(name.len(), "metallum-".len() + 40 + ".body".len());
    }

    #[test]
    fn an_exhausted_budget_never_spawns_curl() {
        let mut config = default_config();
        config.limits.max_requests = 0;
        let mut fetcher = Fetcher::new(config);
        let result = run_curl(&mut fetcher, b"https://www.metal-archives.com/bands/x/1");
        assert_eq!(result.error, b"budget_exceeded");
        assert_eq!(result.error_kind, b"budget");
        assert!(!result.retryable);
        assert_eq!(result.status, 0);
        assert_eq!(fetcher.budget.network_requests, 0);
        assert!(fetcher.budget.exceeded);
    }
}
