use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::options::ImageOptions;
use crate::scan::ArtistTarget;

#[derive(Default)]
pub struct ImageStats {
    pub saved: usize,
    pub existing: usize,
    pub unavailable: usize,
    pub failed: usize,
    pub skipped: usize,
}

fn string_field(node: &Value, key: &str) -> String {
    match node.get(key) {
        Some(Value::String(value)) => value.clone(),
        _ => String::new(),
    }
}

fn bool_field(node: &Value, key: &str) -> bool {
    matches!(node.get(key), Some(Value::Bool(true)))
}

fn run_metallum(
    binary: &Path,
    target: &ArtistTarget,
    options: &ImageOptions,
    logo_source: &str,
    photo_source: &str,
) -> (bool, Vec<u8>, Vec<u8>) {
    let artist = Path::new(&target.artist_dir)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_string();
    let mut args: Vec<String> = vec!["media".to_string(), "band".to_string(), artist];
    if !target.album_evidence.is_empty() {
        args.push("--album".to_string());
        args.push(target.album_evidence.clone());
    }
    if !logo_source.is_empty() {
        args.push("--logo".to_string());
        args.push(logo_source.to_string());
    }
    if !photo_source.is_empty() {
        args.push("--photo".to_string());
        args.push(photo_source.to_string());
    }
    if !options.config_path.is_empty() {
        args.push("--config".to_string());
        args.push(options.config_path.clone());
    }
    if options.dry_run {
        args.push("--dry-run".to_string());
    }
    if options.refresh {
        args.push("--refresh".to_string());
    }
    if options.no_cache {
        args.push("--no-cache".to_string());
    }
    match Command::new(binary).args(&args).output() {
        Ok(output) => (output.status.success(), output.stdout, output.stderr),
        Err(_) => (false, Vec::new(), Vec::new()),
    }
}

fn find_magick() -> Option<std::path::PathBuf> {
    let path = std::env::var("PATH").unwrap_or_default();
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join("magick");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn run_magick(args: &[String]) -> bool {
    match find_magick() {
        Some(binary) => Command::new(binary)
            .args(args)
            .status()
            .map(|status| status.success())
            .unwrap_or(false),
        None => false,
    }
}

fn move_file(source: &Path, destination: &Path) -> bool {
    if fs::rename(source, destination).is_ok() {
        return true;
    }
    if fs::copy(source, destination).is_ok() {
        let _ = fs::remove_file(source);
        return true;
    }
    false
}

fn non_empty_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false)
}

fn process_logo(source: &Path, destination: &Path, options: &ImageOptions) -> bool {
    if !source.is_file() {
        return false;
    }
    if !options.clean_logo {
        let mut target = destination.as_os_str().to_os_string();
        target.push(".source");
        return move_file(source, Path::new(&target));
    }
    let args: Vec<String> = vec![
        source.to_string_lossy().into_owned(),
        "-fuzz".to_string(),
        format!("{}%", options.fuzz),
        "-transparent".to_string(),
        options.logo_background.clone(),
        "-bordercolor".to_string(),
        options.logo_background.clone(),
        "-border".to_string(),
        "2".to_string(),
        "-fuzz".to_string(),
        "5%".to_string(),
        "-transparent".to_string(),
        options.logo_background.clone(),
        "-shave".to_string(),
        "2x2".to_string(),
        destination.to_string_lossy().into_owned(),
    ];
    if run_magick(&args) && non_empty_file(destination) {
        let _ = fs::remove_file(source);
        return true;
    }
    false
}

fn process_photo(source: &Path, destination: &Path) -> bool {
    if !source.is_file() {
        return false;
    }
    if find_magick().is_some() {
        let args: Vec<String> = vec![
            source.to_string_lossy().into_owned(),
            "-auto-orient".to_string(),
            destination.to_string_lossy().into_owned(),
        ];
        if run_magick(&args) && non_empty_file(destination) {
            let _ = fs::remove_file(source);
            return true;
        }
        return false;
    }
    move_file(source, destination) && non_empty_file(destination)
}

fn download_status(payload: &Value, kind: &str) -> String {
    let downloads = match payload.get("downloads") {
        Some(Value::Array(items)) => items,
        _ => return "missing".to_string(),
    };
    for item in downloads {
        if string_field(item, "kind") == kind {
            if bool_field(item, "ok") {
                return "ok".to_string();
            }
            return string_field(item, "error");
        }
    }
    "missing".to_string()
}

pub fn process_target(binary: &Path, target: &ArtistTarget, options: &ImageOptions) -> ImageStats {
    let mut stats = ImageStats::default();
    let artist_dir = Path::new(&target.artist_dir);
    let artist = artist_dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_string();
    let logo_destination = artist_dir.join("logo.png");
    let photo_destination = artist_dir.join("artist.jpg");
    let wants_logo = !options.photos_only;
    let wants_photo = !options.logos_only;
    let logo_source = artist_dir.join(".metallum-logo-source");
    let photo_source = artist_dir.join(".metallum-photo-source");
    let request_logo = wants_logo && (options.force || !logo_destination.exists());
    let request_photo = wants_photo && (options.force || !photo_destination.exists());

    if !request_logo && wants_logo {
        stats.existing += 1;
    }
    if !request_photo && wants_photo {
        stats.existing += 1;
    }
    if !request_logo && !request_photo {
        println!("{artist}: already complete");
        return stats;
    }

    if logo_source.exists() {
        let _ = fs::remove_file(&logo_source);
    }
    if photo_source.exists() {
        let _ = fs::remove_file(&photo_source);
    }
    let logo_arg = if request_logo {
        logo_source.to_string_lossy().into_owned()
    } else {
        String::new()
    };
    let photo_arg = if request_photo {
        photo_source.to_string_lossy().into_owned()
    } else {
        String::new()
    };
    let (invocation_ok, stdout, stderr) =
        run_metallum(binary, target, options, &logo_arg, &photo_arg);
    if !invocation_ok {
        stats.failed += 1;
        let stderr_text = String::from_utf8_lossy(&stderr).trim().to_string();
        let detail = if !stderr_text.is_empty() {
            stderr_text
        } else {
            String::from_utf8_lossy(&stdout).trim().to_string()
        };
        eprintln!("{artist}: metallum failed ({detail})");
        return stats;
    }

    let payload: Value = match serde_json::from_slice(&stdout) {
        Ok(value) => value,
        Err(_) => {
            stats.failed += 1;
            eprintln!("{artist}: metallum returned invalid JSON");
            return stats;
        }
    };
    let logo_status = if request_logo {
        download_status(&payload, "logo")
    } else {
        "not_requested".to_string()
    };
    let photo_status = if request_photo {
        download_status(&payload, "photo")
    } else {
        "not_requested".to_string()
    };
    let has_download_status = logo_status != "missing" || photo_status != "missing";
    if !bool_field(&payload, "ok") && !has_download_status {
        stats.failed += 1;
        eprintln!("{artist}: {}", string_field(&payload, "error"));
        return stats;
    }
    if options.dry_run {
        stats.skipped += 1;
        println!("{artist}: dry-run ({})", target.album_evidence);
        return stats;
    }

    let mut saved: Vec<&str> = Vec::new();
    if request_logo {
        if logo_status == "not_available" {
            stats.unavailable += 1;
        } else if logo_status != "ok" && logo_status != "missing" {
            stats.failed += 1;
        } else if process_logo(&logo_source, &logo_destination, options) {
            saved.push("logo");
        } else {
            stats.failed += 1;
        }
    }
    if request_photo {
        if photo_status == "not_available" {
            stats.unavailable += 1;
        } else if photo_status != "ok" && photo_status != "missing" {
            stats.failed += 1;
        } else if process_photo(&photo_source, &photo_destination) {
            saved.push("artist");
        } else {
            stats.failed += 1;
        }
    }
    stats.saved = saved.len();
    if stats.failed > 0 {
        println!(
            "{artist}: saved {}; failed {}",
            saved.join(", "),
            stats.failed
        );
    } else if !saved.is_empty() {
        println!("{artist}: saved {}", saved.join(", "));
    }
    stats
}
