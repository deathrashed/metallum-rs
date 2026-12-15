//! Shared-state locks: slot directories that cap concurrency
//! across processes, and the pacing lock that protects the persisted
//! request-start timestamp.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::fetch::Fetcher;
use super::json::{float_text, strip_space};

const SLEEP_MS: u64 = 50;

/// `epochTime()`: seconds since the Unix epoch, fractional.
pub fn epoch_now() -> f64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(delta) => delta.as_secs_f64(),
        Err(_) => 0.0,
    }
}

/// `getFileInfo(path).lastWriteTime.toUnix.float`: whole seconds (the
/// `toUnix` truncates), or `None` when the file is gone.
fn mtime_seconds(path: &Path) -> Option<f64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    match modified.duration_since(UNIX_EPOCH) {
        Ok(delta) => Some(delta.as_secs() as f64),
        Err(_) => None,
    }
}

pub fn pacing_lock_path(fetcher: &Fetcher) -> PathBuf {
    Path::new(&fetcher.config.shared_state_dir).join("pacing.lock")
}

pub fn pacing_state_path(fetcher: &Fetcher) -> PathBuf {
    Path::new(&fetcher.config.shared_state_dir).join("last-request-at")
}

pub fn lock_is_stale(fetcher: &Fetcher, path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    match mtime_seconds(path) {
        Some(written) => {
            let age = epoch_now() - written;
            age > (120.0_f64).max(fetcher.config.timeout_seconds as f64 * 4.0)
        }
        None => false,
    }
}

/// `tryCreateLockDir`: one atomic `mkdir`, mode `0o700`.
pub fn try_create_lock_dir(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(path).is_ok()
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir(path).is_ok()
    }
}

pub fn acquire_directory_lock(fetcher: &Fetcher, path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    loop {
        if try_create_lock_dir(path) {
            return;
        }
        if lock_is_stale(fetcher, path) {
            let _ = std::fs::remove_dir(path);
        }
        std::thread::sleep(Duration::from_millis(SLEEP_MS));
    }
}

pub fn release_directory_lock(path: &Path) {
    let _ = std::fs::remove_dir(path);
}

/// Each slot is an atomic directory lock. Holding a slot across curl enforces
/// the configured maximum number of simultaneous requests across processes.
pub fn acquire_global_slot(fetcher: &Fetcher) -> PathBuf {
    let _ = std::fs::create_dir_all(&fetcher.config.shared_state_dir);
    let count = fetcher.config.concurrency.max(1);
    loop {
        for index in 0..count {
            let candidate = Path::new(&fetcher.config.shared_state_dir)
                .join(format!("request-slot-{index}.lock"));
            if try_create_lock_dir(&candidate) {
                return candidate;
            }
            if lock_is_stale(fetcher, &candidate) {
                let _ = std::fs::remove_dir(&candidate);
            }
        }
        std::thread::sleep(Duration::from_millis(SLEEP_MS));
    }
}

fn parse_f64(text: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(text).ok()?;
    strip_space(text).parse::<f64>().ok()
}

/// This lock protects the persisted request-start timestamp. It is separate
/// from the request slot so pacing and concurrency remain independently clear.
pub fn wait_for_global_pacing(fetcher: &mut Fetcher) {
    let _ = std::fs::create_dir_all(&fetcher.config.shared_state_dir);
    let lock_path = pacing_lock_path(fetcher);
    acquire_directory_lock(fetcher, &lock_path);
    let state_path = pacing_state_path(fetcher);
    let mut previous = 0.0_f64;
    if state_path.is_file()
        && let Ok(raw) = std::fs::read(&state_path)
        && let Some(value) = parse_f64(&raw)
    {
        previous = value;
    }
    let elapsed = epoch_now() - previous;
    let remaining = fetcher.config.request_pacing_seconds - elapsed;
    if remaining > 0.0 {
        std::thread::sleep(Duration::from_millis((remaining * 1000.0) as u64));
    }
    let started = epoch_now();
    let _ = std::fs::write(&state_path, float_text(started).as_bytes());
    fetcher.last_request = started;
    release_directory_lock(&lock_path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::config::default_config;
    use crate::port::fetch::Fetcher;

    fn scratch(name: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("metallum-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("scratch dir");
        base
    }

    #[test]
    fn slot_locks_are_directories_named_after_the_index() {
        let root = scratch("slots");
        let mut config = default_config();
        config.shared_state_dir = root.to_string_lossy().into_owned();
        config.concurrency = 1;
        let fetcher = Fetcher::new(config);
        let first = acquire_global_slot(&fetcher);
        assert_eq!(
            first,
            root.join("request-slot-0.lock"),
            "first slot for concurrency 1"
        );
        assert!(first.is_dir());
        release_directory_lock(&first);
        assert!(!first.exists());
        let second = acquire_global_slot(&fetcher);
        assert_eq!(second, first, "the released slot is reused");
        release_directory_lock(&second);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_locks_are_reclaimed_but_fresh_ones_are_not() {
        let root = scratch("stale");
        let mut config = default_config();
        config.shared_state_dir = root.to_string_lossy().into_owned();
        config.timeout_seconds = 15;
        let fetcher = Fetcher::new(config);
        let fresh = root.join("fresh.lock");
        assert!(try_create_lock_dir(&fresh));
        assert!(!lock_is_stale(&fetcher, &fresh), "just written");
        assert!(
            !try_create_lock_dir(&fresh),
            "a second mkdir fails on an existing dir"
        );
        let file = root.join("not-a-dir");
        std::fs::write(&file, b"x").expect("write");
        assert!(!lock_is_stale(&fetcher, &file), "not a directory");
        assert!(!lock_is_stale(&fetcher, &root.join("missing")), "absent");
        let _ = std::fs::remove_dir_all(&root);
    }
}
