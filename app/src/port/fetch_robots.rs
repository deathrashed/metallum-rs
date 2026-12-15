//! Robots.txt handling: the parser, the per-host cache file
//! (`robots-<host>.txt`) and the crawl-delay promotion into pacing.

use std::path::Path;

use super::fetch::Fetcher;
use super::fetch_curl::perform_curl;
use super::fetch_lock::epoch_now;
use super::normalize::parse_uri;

fn strip_whitespace(value: &[u8]) -> &[u8] {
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

/// `splitLines`: `\n`, `\r` and `\r\n` all end a line.
fn split_lines(text: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < text.len() {
        match text[index] {
            b'\r' => {
                lines.push(&text[start..index]);
                index += 1;
                if index < text.len() && text[index] == b'\n' {
                    index += 1;
                }
                start = index;
            }
            b'\n' => {
                lines.push(&text[start..index]);
                index += 1;
                start = index;
            }
            _ => index += 1,
        }
    }
    lines.push(&text[start..]);
    lines
}

fn parse_float(value: &[u8]) -> Option<f64> {
    std::str::from_utf8(value).ok()?.parse::<f64>().ok()
}

/// `parseRobots`: `(allowed, crawlDelay)` for the `*` group.
pub fn parse_robots(text: &[u8], path: &[u8]) -> (bool, f64) {
    let mut applies = false;
    let mut allowed = true;
    let mut crawl_delay = 0.0_f64;
    for line in split_lines(text) {
        let clean = strip_whitespace(line);
        if clean.is_empty() || clean.starts_with(b"#") {
            continue;
        }
        let Some(separator) = clean.iter().position(|&byte| byte == b':') else {
            continue;
        };
        let key = strip_whitespace(&clean[..separator])
            .iter()
            .map(u8::to_ascii_lowercase)
            .collect::<Vec<u8>>();
        let value = strip_whitespace(&clean[separator + 1..]);
        if key == b"user-agent" {
            applies = value == b"*";
        } else if applies && key == b"disallow" && !value.is_empty() && path.starts_with(value) {
            allowed = false;
        } else if applies
            && key == b"crawl-delay"
            && let Some(delay) = parse_float(value)
        {
            crawl_delay = delay;
        }
    }
    (allowed, crawl_delay)
}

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

/// `$Uri(scheme: …, hostname: …, port: …, path: "/robots.txt")`.
pub fn robots_url(scheme: &[u8], hostname: &[u8], port: &[u8]) -> Vec<u8> {
    let mut url = Vec::new();
    url.extend_from_slice(scheme);
    url.extend_from_slice(b"://");
    url.extend_from_slice(hostname);
    if !port.is_empty() {
        url.push(b':');
        url.extend_from_slice(port);
    }
    url.extend_from_slice(b"/robots.txt");
    url
}

/// `robotsCache`: `cacheDir / ("robots-" & hostname & ".txt")`.
pub fn robots_cache_path(cache_dir: &str, hostname: &[u8]) -> std::path::PathBuf {
    let mut name = b"robots-".to_vec();
    name.extend_from_slice(hostname);
    name.extend_from_slice(b".txt");
    Path::new(cache_dir).join(String::from_utf8_lossy(&name).into_owned())
}

/// `ensureRobots`: decided once per fetcher, cached per host for the TTL.
pub fn ensure_robots(fetcher: &mut Fetcher, url: &[u8]) -> bool {
    if fetcher.robots_checked {
        return fetcher.robots_allowed;
    }
    fetcher.robots_checked = true;
    if !fetcher.config.policy.require_robots {
        fetcher.robots_allowed = true;
        return true;
    }
    let parsed = parse_uri(url);
    let target = robots_url(&parsed.scheme, &parsed.hostname, &parsed.port);
    // robots.txt is the same for every process; a fresh one per invocation cost a whole
    // paced request (crawl delay) each time. Keep the body in the cache dir for the cache TTL.
    let robots_cache = robots_cache_path(&fetcher.config.cache_dir, &parsed.hostname);
    let mut body: Vec<u8> = Vec::new();
    if robots_cache.is_file()
        && epoch_now() - mtime_seconds(&robots_cache) < fetcher.config.cache_ttl_seconds as f64
    {
        body = std::fs::read(&robots_cache).unwrap_or_default();
    }
    if body.is_empty() {
        let response = perform_curl(fetcher, &target);
        if !(200..300).contains(&response.status) {
            fetcher.robots_allowed = false;
            fetcher.robots_reason = format!("robots_unavailable:{}", response.status).into_bytes();
            return false;
        }
        body = response.body;
        let _ = std::fs::create_dir_all(&fetcher.config.cache_dir);
        let _ = std::fs::write(&robots_cache, &body);
    }
    let (allowed, crawl_delay) = parse_robots(&body, &parsed.path);
    fetcher.robots_allowed = allowed;
    if crawl_delay > fetcher.config.request_pacing_seconds {
        fetcher.config.request_pacing_seconds = crawl_delay;
    }
    fetcher.robots_reason = if allowed {
        b"robots_allowed".to_vec()
    } else {
        b"robots_disallow".to_vec()
    };
    allowed
}

// `ensureRobots` also has an `except CatchableError` branch (`robots_error:<msg>`)
// for a `parseUri` failure. It is only reached for URLs that raise, and
// `allowsUrl` has already rejected those (`invalid_url`), so the port has no
// such branch.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::fetch_cache::cache_path;

    #[test]
    fn robots_rules_follow_the_star_group() {
        let text = b"User-agent: Googlebot\nDisallow: /\n\nUser-agent: *\nDisallow: /bands/\nCrawl-delay: 5\n";
        assert_eq!(parse_robots(text, b"/bands/Trivium/6795"), (false, 5.0));
        assert_eq!(parse_robots(text, b"/albums/x/1"), (true, 5.0));
        // `applies` flips per `user-agent` line, but a rule that already
        // matched its group stays matched: the `*` group disallowed `/`.
        assert_eq!(
            parse_robots(
                b"User-agent: *\nDisallow: /\nUser-agent: x\nDisallow: /a\n",
                b"/b"
            ),
            (false, 0.0)
        );
        assert_eq!(
            parse_robots(
                b"User-agent: x\nDisallow: /\nUser-agent: *\nDisallow: /a\n",
                b"/b"
            ),
            (true, 0.0),
            "another group's rules never apply to us"
        );
        // An empty value never disallows, comments and junk lines are skipped.
        assert_eq!(
            parse_robots(b"# c\nUser-agent: *\nDisallow:\nnot a line\nnocolon", b"/x"),
            (true, 0.0)
        );
        // CRLF input, lowercase keys and a bad crawl delay.
        assert_eq!(
            parse_robots(
                b"user-agent: *\r\ndisallow: /private\r\nCrawl-Delay: soon\r\n",
                b"/private/x"
            ),
            (false, 0.0)
        );
    }

    #[test]
    fn robots_cache_names_and_urls_are_exact() {
        assert_eq!(
            robots_cache_path("/tmp/cache", b"www.metal-archives.com"),
            Path::new("/tmp/cache/robots-www.metal-archives.com.txt")
        );
        assert_eq!(
            robots_url(b"https", b"www.metal-archives.com", b""),
            b"https://www.metal-archives.com/robots.txt"
        );
        assert_eq!(
            robots_url(b"http", b"127.0.0.1", b"8080"),
            b"http://127.0.0.1:8080/robots.txt"
        );
        // The response cache and the robots cache live in the same directory.
        assert_eq!(
            cache_path("/tmp/cache", b"u").parent(),
            robots_cache_path("/tmp/cache", b"h").parent()
        );
    }

    #[test]
    fn split_lines_accepts_every_line_ending() {
        assert_eq!(split_lines(b"a\nb"), vec![b"a".as_slice(), b"b".as_slice()]);
        assert_eq!(
            split_lines(b"a\r\nb\rc\n"),
            vec![
                b"a".as_slice(),
                b"b".as_slice(),
                b"c".as_slice(),
                b"".as_slice()
            ]
        );
        assert_eq!(split_lines(b""), vec![b"".as_slice()]);
    }
}
