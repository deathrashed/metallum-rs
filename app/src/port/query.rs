//! The `query` command.

use std::collections::HashMap;
use std::io::Read;

use super::node::JsonNode;
use super::output::write_stderr;
use super::query_ast::{eval_query, parse_query};
use super::render::write_rendered;
use super::source::parse_file;

pub fn run_query_on(data: &JsonNode, expression: &str) -> Result<JsonNode, String> {
    eval_query(&parse_query(expression), data)
}

pub fn run_query(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    let expression = super::args::get_opt(options, "expr", "");
    if expression.is_empty() {
        return Ok(2);
    }
    let mut data = Vec::new();
    if !args.is_empty() {
        for path in args {
            let parsed = parse_file(path)?;
            match parsed {
                JsonNode::Array(items) => data.extend(items),
                other => data.push(other),
            }
        }
    } else if !stdin_is_tty() {
        let mut buffer = Vec::new();
        std::io::stdin()
            .read_to_end(&mut buffer)
            .map_err(|error| error.to_string())?;
        data = match super::json_parse::parse_json(&buffer)? {
            JsonNode::Array(items) => items,
            other => vec![other],
        };
    } else {
        return Ok(2);
    }

    let output = run_query_on(&JsonNode::array(data), &expression)?;
    let format = super::args::get_opt(options, "format", "json");
    let view = super::args::get_opt(options, "view", "canonical");
    let out_path = super::args::get_opt(options, "output", "");
    write_rendered(&output, &out_path, &format, &view, &[], false)?;
    let _ = write_stderr;
    Ok(0)
}

fn stdin_is_tty() -> bool {
    nix::unistd::isatty(std::io::stdin()).unwrap_or(false)
}
