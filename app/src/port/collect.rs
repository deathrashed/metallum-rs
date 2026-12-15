//! Local file aggregation.

use std::collections::HashMap;

use super::json_parse::clone_json;
use super::node::JsonNode;
use super::output::{write_result, write_stderr};
use super::source::parse_file;

pub fn run_collect_files(
    args: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if args.is_empty() {
        write_stderr(b"collect requires FILE... or KIND IDENTIFIER\n");
        return Ok(2);
    }
    let mut results = Vec::new();
    for path in args {
        results.push(parse_file(path)?);
    }
    let profile = super::args::get_opt(options, "profile", "flat");
    if profile == "discography" {
        for entity in &mut results {
            let mut collected: Vec<JsonNode> = Vec::new();
            if entity.is_object() {
                for section in ["relationships", "links"] {
                    if let Some(JsonNode::Array(entries)) = entity.get(section) {
                        for entry in entries {
                            if !entry.is_object() {
                                continue;
                            }
                            let mut matched = false;
                            for field in ["kind", "type"] {
                                if let Some(value) = entry.get(field) {
                                    let text = super::json::to_lower_ascii(
                                        &String::from_utf8_lossy(value.as_str().unwrap_or(b"")),
                                    );
                                    if text.contains("album") || text.contains("discography") {
                                        matched = true;
                                        break;
                                    }
                                }
                            }
                            if matched {
                                collected.push(clone_json(entry)?);
                            }
                        }
                    }
                }
                if let JsonNode::Object(fields) = entity {
                    fields.insert(b"collected".to_vec(), JsonNode::array(collected));
                }
            }
        }
    }

    let count = results.len() as i64;
    let output = JsonNode::object(vec![
        ("ok", JsonNode::boolean(true)),
        ("operation", JsonNode::string("collect")),
        ("profile", JsonNode::string(profile)),
        ("count", JsonNode::int(count)),
        ("results", JsonNode::array(results)),
    ]);
    write_result(&output, options)?;
    Ok(0)
}
