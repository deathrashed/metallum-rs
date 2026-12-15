//! Small file/stdin helpers matching `os.readFile` / `readAll` messages.

use std::io::Read;

use super::json_parse::parse_json;
use super::node::JsonNode;

pub fn read_bytes(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        let mut buffer = Vec::new();
        std::io::stdin()
            .read_to_end(&mut buffer)
            .map_err(|error| error.to_string())?;
        return Ok(buffer);
    }
    std::fs::read(path).map_err(|_| format!("cannot open: {path}"))
}

pub fn read_text(path: &str) -> Result<String, String> {
    let bytes = read_bytes(path)?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

pub fn parse_file(path: &str) -> Result<JsonNode, String> {
    parse_json(&std::fs::read(path).map_err(|_| format!("cannot open: {path}"))?)
}
