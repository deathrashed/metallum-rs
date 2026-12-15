use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::options::{fail, ImageOptions};

const AUDIO_EXTENSIONS: [&str; 9] = [
    "flac", "mp3", "m4a", "ogg", "opus", "wav", "aiff", "ape", "alac",
];

#[derive(Debug, Clone)]
pub struct ArtistTarget {
    pub artist_dir: String,
    pub album_evidence: String,
}

fn is_audio_file(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => AUDIO_EXTENSIONS.contains(&ext.to_lowercase().as_str()),
        None => false,
    }
}

fn dir_children(path: &Path) -> Vec<fs::DirEntry> {
    match fs::read_dir(path) {
        Ok(entries) => entries.filter_map(|entry| entry.ok()).collect(),
        Err(_) => Vec::new(),
    }
}

pub fn contains_audio(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    dir_children(path).iter().any(|entry| {
        entry.file_type().map(|t| t.is_file()).unwrap_or(false) && is_audio_file(&entry.path())
    })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_string()
}

fn parent_dir(path: &Path) -> PathBuf {
    path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
}

pub fn clean_album_name(name: &str) -> String {
    let mut result = name.trim().to_string();
    if let Some(separator) = result.find(" - ") {
        if separator > 0 && result[..separator].chars().all(|c| c.is_ascii_digit()) {
            result = result[separator + 3..].trim().to_string();
        }
    }
    if result.ends_with(')') {
        if let Some(open_paren) = result.rfind(" (") {
            if open_paren > 0 {
                result = result[..open_paren].trim().to_string();
            }
        }
    }
    result
}

pub fn album_evidence_for(path: &Path) -> String {
    if !path.is_dir() {
        return String::new();
    }
    let mut albums: Vec<String> = dir_children(path)
        .iter()
        .filter(|entry| entry.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|entry| contains_audio(&entry.path()))
        .map(|entry| clean_album_name(&file_name(&entry.path())))
        .collect();
    albums.sort();
    albums.into_iter().next().unwrap_or_default()
}

pub fn is_artist_folder(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    dir_children(path).iter().any(|entry| {
        entry.file_type().map(|t| t.is_dir()).unwrap_or(false) && contains_audio(&entry.path())
    })
}

pub fn expand_filename(path: &str) -> PathBuf {
    match fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(error) => {
            let message = if error.kind() == std::io::ErrorKind::NotFound {
                "No such file or directory".to_string()
            } else {
                error
                    .to_string()
                    .split(" (os error")
                    .next()
                    .unwrap_or("")
                    .to_string()
            };
            eprintln!("Error: {message}: {path}");
            std::process::exit(1);
        }
    }
}

fn collect_recursive(root: &Path, out: &mut Vec<ArtistTarget>) {
    if is_artist_folder(root) {
        out.push(ArtistTarget {
            artist_dir: root.to_string_lossy().into_owned(),
            album_evidence: album_evidence_for(root),
        });
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in dir_children(&dir) {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let child = entry.path();
            if is_artist_folder(&child) {
                out.push(ArtistTarget {
                    artist_dir: child.to_string_lossy().into_owned(),
                    album_evidence: album_evidence_for(&child),
                });
            }
            stack.push(child);
        }
    }
}

fn target_for(path: &str) -> ArtistTarget {
    let mut absolute = expand_filename(path);
    if absolute.is_file() {
        absolute = parent_dir(&absolute);
    }
    if !absolute.is_dir() {
        fail(&format!(
            "path does not exist or is not a directory: {path}"
        ));
    }
    if contains_audio(&absolute) {
        return ArtistTarget {
            artist_dir: parent_dir(&absolute).to_string_lossy().into_owned(),
            album_evidence: clean_album_name(&file_name(&absolute)),
        };
    }
    ArtistTarget {
        album_evidence: album_evidence_for(&absolute),
        artist_dir: absolute.to_string_lossy().into_owned(),
    }
}

pub fn targets_for(options: &ImageOptions) -> Vec<ArtistTarget> {
    let mut result: Vec<ArtistTarget> = Vec::new();
    for path in &options.paths {
        if options.recursive {
            collect_recursive(&expand_filename(path), &mut result);
        } else {
            result.push(target_for(path));
        }
    }
    if !options.album_evidence.is_empty() {
        for target in &mut result {
            target.album_evidence = options.album_evidence.clone();
        }
    }
    result.sort_by(|a, b| a.artist_dir.cmp(&b.artist_dir));
    let mut unique: Vec<ArtistTarget> = Vec::new();
    for target in result {
        match unique.last_mut() {
            Some(last) if last.artist_dir == target.artist_dir => {
                if last.album_evidence.is_empty() && !target.album_evidence.is_empty() {
                    last.album_evidence = target.album_evidence;
                }
            }
            _ => unique.push(target),
        }
    }
    unique
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = env::var("PATH").unwrap_or_default();
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn executable_path(configured: &str) -> PathBuf {
    if !configured.is_empty() {
        let path = PathBuf::from(configured);
        if !path.is_file() {
            fail(&format!("metallum executable not found: {configured}"));
        }
        return path;
    }
    if let Some(found) = find_in_path("metallum") {
        return found;
    }
    let home = env::var("HOME").unwrap_or_default();
    let from_home = Path::new(&home).join(".local/bin/metallum");
    if from_home.is_file() {
        return from_home;
    }
    fail("could not find metallum; use --metallum PATH or add it to PATH")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_year_and_parenthetical() {
        assert_eq!(
            clean_album_name("1998 - The Sound of Perseverance"),
            "The Sound of Perseverance"
        );
        assert_eq!(clean_album_name(" 1998 - X (Deluxe) "), "X");
        assert_eq!(clean_album_name("Symbolic"), "Symbolic");
        assert_eq!(clean_album_name("Live 2001"), "Live 2001");
    }

    #[test]
    fn audio_and_artist_detection() {
        let base =
            std::env::temp_dir().join(format!("metallum-images-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let album = base.join("Artist/1998 - Album");
        fs::create_dir_all(&album).expect("dirs");
        assert!(!contains_audio(&base.join("Artist")));
        fs::write(album.join("01.flac"), b"").expect("file");
        assert!(contains_audio(&album));
        assert!(!is_artist_folder(&album));
        assert!(is_artist_folder(&base.join("Artist")));
        assert_eq!(album_evidence_for(&base.join("Artist")), "Album");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolves_existing_paths() {
        let resolved = expand_filename(".");
        assert!(resolved.is_absolute());
        assert!(resolved.is_dir());
    }
}
