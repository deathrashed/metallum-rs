//! The `validate` command.

use crate::port::dom;
use crate::port::node::JsonNode;
use crate::port::normalize::{content_hash, to_lower_ascii_bytes};
use crate::port::parsers::parse_page;

/// `validateFile`
pub fn validate_file(path: &str, source_url: &[u8], page_type: &[u8]) -> JsonNode {
    if !std::path::Path::new(path).is_file() {
        return failure(path, b"missing_file");
    }
    let html = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => return failure(path, format!("cannot open: {path}").as_bytes()),
    };
    let resolved_source: Vec<u8> = if source_url.is_empty() {
        path.as_bytes().to_vec()
    } else {
        source_url.to_vec()
    };
    let entity = match parse_page(&html, &resolved_source, page_type) {
        Ok(entity) => entity,
        Err(message) => return failure(path, message.as_bytes()),
    };
    let mut required: Vec<&[u8]> = vec![b"name"];
    match entity.entity_type.as_slice() {
        b"album" => required = vec![b"title", b"artist"],
        b"browse" => required = vec![b"title", b"rows"],
        b"label" => required = vec![b"name"],
        b"member" => required = vec![b"name", b"person_url"],
        _ => {}
    }
    let mut missing: Vec<JsonNode> = Vec::new();
    for field in required {
        let absent = match entity.field(field) {
            None => true,
            Some(value) => value.value.is_null(),
        };
        if absent {
            missing.push(JsonNode::string(field));
        }
    }
    JsonNode::object(vec![
        ("path", JsonNode::string(path)),
        (
            "status",
            JsonNode::string(if missing.is_empty() { "pass" } else { "fail" }),
        ),
        ("entity_type", JsonNode::string(&entity.entity_type)),
        ("content_hash", JsonNode::string(content_hash(&html))),
        ("missing_fields", JsonNode::array(missing)),
        (
            "warnings",
            JsonNode::array(entity.warnings.iter().map(JsonNode::string).collect()),
        ),
    ])
}

/// `%*{"path": path, "status": "fail", "error": …}`
fn failure(path: &str, error: &[u8]) -> JsonNode {
    JsonNode::object(vec![
        ("path", JsonNode::string(path)),
        ("status", JsonNode::string("fail")),
        ("error", JsonNode::string(error)),
    ])
}

/// `validateFiles`. The optional `cancel` probe has no caller in the
/// commands yet.
pub fn validate_files(paths: &[String]) -> JsonNode {
    let mut files = JsonNode::array(Vec::new());
    let mut failed = false;
    for path in paths {
        let name = to_lower_ascii_bytes(path.as_bytes());
        let page_type: &[u8] = if dom::contains(&name, b"album") {
            b"album"
        } else if dom::contains(&name, b"label") {
            b"label"
        } else if dom::contains(&name, b"member") {
            b"member"
        } else if dom::contains(&name, b"browse") || dom::contains(&name, b"country") {
            b"browse"
        } else {
            b"artist"
        };
        let item = validate_file(path, b"", page_type);
        let passed = item.get("status").and_then(|node| node.as_str()) == Some(b"pass".as_slice());
        files.push(item);
        if !passed {
            failed = true;
        }
    }
    JsonNode::object(vec![
        (
            "status",
            JsonNode::string(if failed { "fail" } else { "pass" }),
        ),
        ("files", files),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_file(name: &str, body: &[u8]) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("metallum-validate-{}-{name}", std::process::id()));
        std::fs::write(&path, body).expect("write");
        path
    }

    #[test]
    fn missing_file_is_reported() {
        let report = validate_file("no such file", b"", b"artist");
        assert_eq!(
            report.get("error").and_then(|node| node.as_str()),
            Some(b"missing_file".as_slice())
        );
        assert_eq!(
            report.get("status").and_then(|node| node.as_str()),
            Some(b"fail".as_slice())
        );
    }

    #[test]
    fn artist_page_passes_when_name_is_present() {
        let path = scratch_file("band.html", b"<html><h1 class=\"band_name\">X</h1></html>");
        let name = path.to_string_lossy().into_owned();
        let report = validate_file(&name, b"", b"artist");
        assert_eq!(
            report.get("status").and_then(|node| node.as_str()),
            Some(b"pass".as_slice())
        );
        assert_eq!(
            report
                .get("missing_fields")
                .and_then(|node| node.as_array())
                .map(Vec::len),
            Some(0)
        );
        let _ = std::fs::remove_file(&path);

        let files = validate_files(&[name.clone(), "missing-x.html".to_string()]);
        assert_eq!(
            files.get("status").and_then(|node| node.as_str()),
            Some(b"fail".as_slice())
        );
        assert_eq!(
            files
                .get("files")
                .and_then(|node| node.as_array())
                .map(Vec::len),
            Some(2)
        );
    }

    #[test]
    fn album_requires_title_and_artist() {
        let path = scratch_file(
            "album.html",
            b"<html><h1 class=\"album_name\">A</h1></html>",
        );
        let name = path.to_string_lossy().into_owned();
        let report = validate_file(&name, b"", b"album");
        let missing: Vec<String> = report
            .get("missing_fields")
            .and_then(|node| node.as_array())
            .map(|fields| {
                fields
                    .iter()
                    .map(|field| {
                        String::from_utf8_lossy(field.as_str().unwrap_or(b"")).into_owned()
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(missing, vec!["artist".to_string()]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn page_type_is_guessed_from_the_file_name() {
        let album = scratch_file("crown-album.html", b"");
        let name = album.to_string_lossy().into_owned();
        let report = validate_files(&[name]);
        let first = report
            .get("files")
            .and_then(|node| node.as_array())
            .map(|files| files[0].clone())
            .expect("one file");
        assert_eq!(
            first.get("entity_type").and_then(|node| node.as_str()),
            Some(b"album".as_slice())
        );
        let _ = std::fs::remove_file(&album);
    }
}
