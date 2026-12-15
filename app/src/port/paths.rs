//! The central safe-path policy.

use std::path::{Component, Path, PathBuf};

fn char_safe(byte: u8) -> bool {
    if byte >= 0x80 {
        return true;
    }
    if byte == 0x20 {
        return true;
    }
    if byte.is_ascii_digit() || byte.is_ascii_uppercase() || byte.is_ascii_lowercase() {
        return true;
    }
    matches!(
        byte,
        b'-' | b'_'
            | b'.'
            | b'('
            | b')'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'&'
            | b'+'
            | b','
            | b'\''
            | b'#'
            | b'!'
            | b'@'
            | b'%'
            | b'='
            | b';'
            | b'~'
            | b'^'
    )
}

fn strip_bytes<'a>(value: &'a [u8], chars: &[u8]) -> &'a [u8] {
    let mut start = 0;
    let mut end = value.len();
    while start < end && chars.contains(&value[start]) {
        start += 1;
    }
    while end > start && chars.contains(&value[end - 1]) {
        end -= 1;
    }
    &value[start..end]
}

pub fn safe_filename(raw: &[u8]) -> Vec<u8> {
    let mut result: Vec<u8> = raw
        .iter()
        .map(|&byte| if char_safe(byte) { byte } else { b'_' })
        .collect();
    result = strip_bytes(&result, b" \t\n\r").to_vec();
    if result.is_empty() || result == b"." || result == b".." {
        result = b"untitled".to_vec();
    }
    result
}

pub fn safe_filename_str(raw: &str) -> String {
    String::from_utf8_lossy(&safe_filename(raw.as_bytes())).into_owned()
}

fn split_components(raw: &[u8]) -> Vec<Vec<u8>> {
    let mut components = Vec::new();
    let mut current = Vec::new();
    for &byte in raw {
        if byte == b'/' || byte == b'\\' {
            components.push(std::mem::take(&mut current));
        } else {
            current.push(byte);
        }
    }
    components.push(current);
    components
}

pub fn safe_relative_path(raw: &[u8]) -> Vec<u8> {
    let mut components: Vec<Vec<u8>> = Vec::new();
    for part in split_components(raw) {
        if part.is_empty() || part == b"." || part == b".." {
            continue;
        }
        let clean = safe_filename(&part);
        components.push(clean);
    }
    if components.is_empty() {
        return b"untitled".to_vec();
    }
    let mut out = Vec::new();
    for (index, component) in components.iter().enumerate() {
        if index > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(component);
    }
    out
}

pub fn safe_relative_path_str(raw: &str) -> String {
    String::from_utf8_lossy(&safe_relative_path(raw.as_bytes())).into_owned()
}

/// `os.absolutePath`-style normalization: absolute plus `.`/`..` collapsed.
pub fn absolute_path(value: &str) -> PathBuf {
    let path = Path::new(value);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => path.to_path_buf(),
        }
    };
    let mut normalized = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn starts_with_path(candidate: &Path, root: &Path) -> bool {
    candidate
        .strip_prefix(root)
        .map(|rest| !rest.as_os_str().is_empty())
        .unwrap_or(false)
}

pub fn is_inside_root(root: &str, candidate: &str) -> bool {
    let r = absolute_path(root);
    let c = absolute_path(candidate);
    if r.as_os_str().is_empty() {
        return false;
    }
    if c == r {
        return true;
    }
    // Lexical containment. Symlink escapes are not followed here because the
    // paths this port creates are freshly built under an existing output dir.
    if !starts_with_path(&c, &r) {
        return false;
    }
    true
}

pub fn join_within_root(root: &str, relative: &str) -> Result<PathBuf, String> {
    let safe = safe_relative_path_str(relative);
    let result = absolute_path(&Path::new(root).join(&safe).to_string_lossy());
    let text = result.to_string_lossy().into_owned();
    if !is_inside_root(root, &text) {
        return Err(format!("generated path escapes output root: {relative}"));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_filename_sanitizes_separators_and_traversal() {
        assert_eq!(safe_filename_str("Dethrashed"), "Dethrashed");
        assert_eq!(safe_filename_str("Mötley Crüe"), "Mötley Crüe");
        assert_eq!(safe_filename_str("a/b"), "a_b");
        assert_eq!(safe_filename_str(".."), "untitled");
        assert_eq!(safe_filename_str("  "), "untitled");
    }

    #[test]
    fn safe_relative_path_drops_navigation_and_keeps_components() {
        assert_eq!(safe_relative_path_str("a/../b"), "a/b");
        assert_eq!(safe_relative_path_str("/etc/passwd"), "etc/passwd");
        assert_eq!(safe_relative_path_str(""), "untitled");
    }
}
