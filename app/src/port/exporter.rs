//! The json, csv and markdown dumps of
//! the SQLite store.
//!
//! The three formats are byte-exact: `exportJson` writes `$items & "\n"`,
//! `exportCsv` ends every line with `"\n"` through `join "\n" & "\n"`, and
//! `exportMarkdown` writes `join "\n"` with no trailing newline.

use super::json::compact;
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::sqlite::Database;
use super::storage::{entities_json, entity_rows};

/// `csvEscape`.
pub fn csv_escape(value: &[u8]) -> Vec<u8> {
    let mut clean = Vec::with_capacity(value.len());
    for byte in value {
        if *byte == b'"' {
            clean.push(b'"');
        }
        clean.push(*byte);
    }
    if clean.contains(&b',') || clean.contains(&b'"') || clean.contains(&b'\n') {
        let mut quoted = Vec::with_capacity(clean.len() + 2);
        quoted.push(b'"');
        quoted.extend_from_slice(&clean);
        quoted.push(b'"');
        return quoted;
    }
    clean
}

fn write_file(path: &str, contents: &[u8]) -> Result<(), String> {
    std::fs::write(path, contents).map_err(|_| format!("cannot open: {path}"))
}

/// `exportJson`.
pub fn export_json(database: &Database, output: &str) -> Result<(), String> {
    let mut items = JsonNode::array(Vec::new());
    for entity in entities_json(database)? {
        items.push(entity);
    }
    let mut text = compact(&items);
    text.push(b'\n');
    write_file(output, &text)
}

/// `exportCsv`.
pub fn export_csv(database: &Database, output: &str) -> Result<(), String> {
    let mut lines: Vec<Vec<u8>> =
        vec![b"entity_type,canonical_url,content_hash,document_json".to_vec()];
    for row in entity_rows(database)? {
        if row.len() >= 4 {
            let mut line: Vec<u8> = Vec::new();
            for (index, cell) in row.iter().take(4).enumerate() {
                if index > 0 {
                    line.push(b',');
                }
                line.extend_from_slice(&csv_escape(cell));
            }
            lines.push(line);
        }
    }
    let mut text = lines.join(&b"\n"[..]);
    text.push(b'\n');
    write_file(output, &text)
}

/// `value["value"].getStr("")`: only a JSON string contributes text.
fn scalar_text(value: &JsonNode) -> &[u8] {
    match value {
        JsonNode::Str(text) => text,
        _ => b"",
    }
}

/// The lines `exportMarkdown` adds for one stored entity, or `None` when the
/// `parseJson`/`fields`/`value` lookups raise `CatchableError`.
fn markdown_entity(document: &[u8]) -> Option<Vec<Vec<u8>>> {
    let entity = parse_json(document).ok()?;
    let fields = entity.get("fields")?.as_object()?.clone();
    let mut collected = Vec::with_capacity(fields.len());
    for (key, value) in &fields {
        let field = value.get("value")?;
        if field.is_null() {
            continue;
        }
        let mut line = b"- **".to_vec();
        line.extend_from_slice(key);
        line.extend_from_slice(b":** ");
        line.extend_from_slice(scalar_text(field));
        collected.push(line);
    }
    Some(collected)
}

/// `exportMarkdown`.
pub fn export_markdown(database: &Database, output: &str) -> Result<(), String> {
    let mut lines: Vec<Vec<u8>> = vec![
        b"# Metallum export".to_vec(),
        Vec::new(),
        b"Generated from the local SQLite store.".to_vec(),
        Vec::new(),
    ];
    for row in entity_rows(database)? {
        if row.len() < 4 {
            continue;
        }
        let mut heading = b"## ".to_vec();
        heading.extend_from_slice(&row[0]);
        heading.extend_from_slice(b": ");
        heading.extend_from_slice(&row[1]);
        lines.push(heading);
        lines.push(Vec::new());
        match markdown_entity(&row[3]) {
            Some(field_lines) => lines.extend(field_lines),
            None => lines.push(b"- Unable to render malformed stored entity".to_vec()),
        }
        lines.push(Vec::new());
    }
    write_file(output, &lines.join(&b"\n"[..]))
}

/// `exportStore`.
pub fn export_store(database: &Database, output: &str, format: &str) -> Result<(), String> {
    match super::json::to_lower_ascii(format).as_str() {
        "json" => export_json(database, output),
        "csv" => export_csv(database, output),
        "markdown" | "md" => export_markdown(database, output),
        _ => Err(format!("unsupported export format: {format}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_escaping_quotes_commas_and_newlines() {
        assert_eq!(csv_escape(b"plain"), b"plain".to_vec());
        assert_eq!(csv_escape(b"a,b"), b"\"a,b\"".to_vec());
        assert_eq!(csv_escape(b"a\"b"), b"\"a\"\"b\"".to_vec());
        assert_eq!(csv_escape(b"a\nb"), b"\"a\nb\"".to_vec());
        assert_eq!(csv_escape(b"a b"), b"a b".to_vec());
    }

    #[test]
    fn scalar_text_only_reads_strings() {
        assert_eq!(scalar_text(&JsonNode::string(b"x")), b"x");
        assert_eq!(scalar_text(&JsonNode::int(4)), b"");
        assert_eq!(scalar_text(&JsonNode::Null), b"");
    }

    #[test]
    fn markdown_fields_skip_null_values_and_keep_document_order() {
        let document = br#"{"fields":{"b":{"value":"two"},"a":{"value":null},"c":{"value":3}}}"#;
        let lines = markdown_entity(document).expect("renderable");
        // A non-null non-string value still emits its bullet, with no text.
        assert_eq!(lines, vec![b"- **b:** two".to_vec(), b"- **c:** ".to_vec()]);
    }

    #[test]
    fn a_malformed_document_is_not_renderable() {
        assert!(markdown_entity(b"not json").is_none());
        assert!(markdown_entity(br#"{"no_fields":{}}"#).is_none());
        assert!(markdown_entity(br#"{"fields":{"a":{}}}"#).is_none());
    }
}
