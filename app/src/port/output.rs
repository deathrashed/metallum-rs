//! Result emission: rendering to stdout or a file, and the exit-code mapping
//! of the CLI (`failureExitCode`, the error envelope).

use std::collections::HashMap;
use std::io::Write;

use super::args::{get_list_opt, get_opt};
use super::json::pretty;
use super::node::JsonNode;
use super::render::write_rendered;

pub fn write_stdout(text: &[u8]) {
    let _ = std::io::stdout().write_all(text);
}

pub fn write_stderr(text: &[u8]) {
    let _ = std::io::stderr().write_all(text);
}

pub fn render_format(options: &HashMap<String, String>) -> String {
    get_opt(
        options,
        "output-format",
        &get_opt(options, "format", "json"),
    )
}

/// Render with explicit selection/value handling; commands that call
/// `writeRendered` directly use this (they never map the result to a code).
pub fn write_with(
    value: &JsonNode,
    options: &HashMap<String, String>,
    selections: &[String],
    value_only: bool,
) -> Result<(), String> {
    let format = render_format(options);
    let output = get_opt(options, "output", "");
    let view = get_opt(options, "view", "canonical");
    write_rendered(value, &output, &format, &view, selections, value_only)
}

pub fn emit_result(value: &JsonNode, options: &HashMap<String, String>) -> Result<i32, String> {
    write_with(
        value,
        options,
        &get_list_opt(options, "select"),
        options.contains_key("value"),
    )?;
    Ok(failure_exit_code(value))
}

/// `emitResult(value, options, formatOverride)`: the advanced search passes
/// `--output-format` explicitly so `--format` can carry the release formats.
pub fn emit_result_with_format(
    value: &JsonNode,
    options: &HashMap<String, String>,
    format_override: &str,
) -> Result<i32, String> {
    let format = if format_override.is_empty() {
        render_format(options)
    } else {
        format_override.to_string()
    };
    write_rendered(
        value,
        &get_opt(options, "output", ""),
        &format,
        &get_opt(options, "view", "canonical"),
        &get_list_opt(options, "select"),
        options.contains_key("value"),
    )?;
    Ok(failure_exit_code(value))
}

/// `writeRendered` with `--value` honoured and no `--select` projection.
pub fn write_value(value: &JsonNode, options: &HashMap<String, String>) -> Result<(), String> {
    write_with(value, options, &[], options.contains_key("value"))
}

/// `writeRendered` with neither `--select` nor `--value`.
pub fn write_plain(value: &JsonNode, options: &HashMap<String, String>) -> Result<(), String> {
    write_with(value, options, &[], false)
}

/// `writeRendered` with `--select` and `--value`, as `diff`/`schema`/`watch`
/// call it (they return their own exit code afterwards).
pub fn write_result(value: &JsonNode, options: &HashMap<String, String>) -> Result<(), String> {
    write_with(
        value,
        options,
        &get_list_opt(options, "select"),
        options.contains_key("value"),
    )
}

/// The exit code for a result. A result that is not a JSON object is an
/// error: a message on stderr and exit 1.
pub fn failure_exit_code(value: &JsonNode) -> i32 {
    let JsonNode::Object(fields) = value else {
        write_stderr(b"Error: the result is not a JSON object\n");
        return 1;
    };
    let ok = matches!(fields.get(b"ok".as_slice()), Some(JsonNode::Bool(true)));
    if !fields.contains_key(b"ok".as_slice()) || ok {
        return 0;
    }
    let skipped = matches!(
        fields.get(b"skipped".as_slice()),
        Some(JsonNode::Bool(true))
    );
    if skipped {
        let dry_run = matches!(
            fields.get(b"skip_reason".as_slice()),
            Some(JsonNode::Str(reason)) | Some(JsonNode::RawNumber(reason)) if reason.as_slice() == b"dry_run"
        );
        if dry_run {
            return 0;
        }
        return 8;
    }
    let kind = match fields.get(b"error_kind".as_slice()) {
        Some(node) => node.as_str().unwrap_or(b""),
        None => b"",
    };
    match kind {
        b"input" | b"cli" => 2,
        b"resolution" => 3,
        b"access_denied" => 4,
        b"rate_limited" => 5,
        b"http" | b"transport" | b"request" => 6,
        b"parse" => 7,
        b"media" | b"policy" => 8,
        _ => 1,
    }
}

pub fn error_envelope(operation: &str, message: &str) -> Vec<u8> {
    let value = JsonNode::object(vec![
        ("ok", JsonNode::boolean(false)),
        ("operation", JsonNode::string(operation)),
        ("error", JsonNode::string(message)),
        ("error_kind", JsonNode::string("cli")),
        ("retryable", JsonNode::boolean(false)),
    ]);
    let mut text = pretty(&value);
    text.push(b'\n');
    text
}
