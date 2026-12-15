//! Paths, filters and CLI.

use std::collections::HashMap;

use super::json::{float_text, split_whitespace, strip_space};
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::output::write_stderr;
use super::render::write_rendered;
use super::source::read_text;
use super::templates_engine::render_template;

pub(super) fn scalar_text(node: &JsonNode) -> String {
    match node {
        JsonNode::Str(text) | JsonNode::RawNumber(text) => {
            String::from_utf8_lossy(text).into_owned()
        }
        JsonNode::Int(value) => value.to_string(),
        JsonNode::Float(value) => float_text(*value),
        JsonNode::Bool(value) => (if *value { "true" } else { "false" }).to_string(),
        _ => String::new(),
    }
}

pub fn lookup(node: &JsonNode, path: &str) -> Result<JsonNode, String> {
    let mut current = node.clone();
    for raw in path.split('.') {
        let segment = strip_space(raw);
        if segment.is_empty() {
            return Ok(JsonNode::Null);
        }
        match &current {
            JsonNode::Array(items) => {
                if segment.bytes().any(|byte| !byte.is_ascii_digit()) {
                    return Ok(JsonNode::Null);
                }
                let index = match segment.parse::<i64>() {
                    Ok(index) => index,
                    Err(error) => return Err(error.to_string()),
                };
                if index < 0 || index as usize >= items.len() {
                    return Ok(JsonNode::Null);
                }
                current = items[index as usize].clone();
            }
            JsonNode::Object(fields) => match fields.get(segment.as_bytes()) {
                Some(value) => current = value.clone(),
                None => return Ok(JsonNode::Null),
            },
            _ => return Ok(JsonNode::Null),
        }
    }
    Ok(current)
}

fn apply_filter(node: &JsonNode, name: &str, args: &[String]) -> JsonNode {
    match name {
        "upper" => match node.as_str() {
            Some(text) => JsonNode::Str(text.iter().map(u8::to_ascii_uppercase).collect()),
            None => node.clone(),
        },
        "lower" => match node.as_str() {
            Some(text) => JsonNode::Str(text.iter().map(u8::to_ascii_lowercase).collect()),
            None => node.clone(),
        },
        "trim" => match node.as_str() {
            Some(text) => JsonNode::Str(
                strip_space(&String::from_utf8_lossy(text))
                    .as_bytes()
                    .to_vec(),
            ),
            None => node.clone(),
        },
        "default" => {
            let empty_string = matches!(node, JsonNode::Str(text) if text.is_empty());
            if node.is_null() || empty_string {
                JsonNode::string(args.join(" "))
            } else {
                node.clone()
            }
        }
        _ => node.clone(),
    }
}

pub(super) fn eval_expr(expression: &str, ctx: &JsonNode) -> Result<JsonNode, String> {
    let parts: Vec<&str> = expression.split('|').collect();
    let mut node = lookup(ctx, strip_space(parts[0]))?;
    for part in &parts[1..] {
        let filter = strip_space(part);
        if filter.is_empty() {
            continue;
        }
        let words = split_whitespace(filter);
        if words.is_empty() {
            continue;
        }
        let args = if words.len() > 1 {
            words[1..].to_vec()
        } else {
            Vec::new()
        };
        node = apply_filter(&node, &words[0], &args);
    }
    Ok(node)
}

fn render_songlist(input: &JsonNode) -> Result<String, String> {
    let songs = lookup(input, "songs")?;
    let items = match songs {
        JsonNode::Array(items) => items,
        _ => Vec::new(),
    };
    let mut lines = Vec::new();
    for item in items {
        let context = JsonNode::object(vec![("songs", item)]);
        lines.push(render_template(
            "{{songs.position}} {{songs.title}}",
            &context,
            &HashMap::new(),
        )?);
    }
    Ok(lines.join("\n"))
}

fn load_partials(path: &str) -> HashMap<String, String> {
    let mut partials = HashMap::new();
    if path.is_empty() || !std::path::Path::new(path).is_file() {
        return partials;
    }
    let parsed = std::fs::read(path)
        .map_err(|_| String::new())
        .and_then(|bytes| parse_json(&bytes));
    if let Ok(JsonNode::Object(fields)) = parsed {
        for (key, value) in fields {
            if let Some(text) = value.as_str() {
                partials.insert(
                    String::from_utf8_lossy(&key).into_owned(),
                    String::from_utf8_lossy(text).into_owned(),
                );
            }
        }
    }
    partials
}

fn stdin_has_data() -> bool {
    !nix::unistd::isatty(std::io::stdin()).unwrap_or(false)
}

pub fn run_template(args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    let input = if !args.is_empty() && args[0] != "-" {
        super::source::parse_file(&args[0])?
    } else if (!args.is_empty() && args[0] == "-") || stdin_has_data() {
        let mut buffer = Vec::new();
        use std::io::Read;
        std::io::stdin()
            .read_to_end(&mut buffer)
            .map_err(|error| error.to_string())?;
        parse_json(&buffer)?
    } else {
        return Ok(2);
    };

    let partials = load_partials(&super::args::get_opt(options, "partials", ""));
    let rendered = if let Some(path) = options.get("template-file") {
        render_template(&read_text(path)?, &input, &partials)?
    } else {
        let template = super::args::get_opt(options, "template", "");
        if !template.is_empty() {
            if std::path::Path::new(&template).is_file() {
                render_template(&read_text(&template)?, &input, &partials)?
            } else {
                match builtin_template(&template, &input, &partials)? {
                    Some(rendered) => rendered,
                    None => return Ok(2),
                }
            }
        } else if let Some(name) = options.get("name") {
            match builtin_template(name, &input, &partials)? {
                Some(rendered) => rendered,
                None => return Ok(2),
            }
        } else {
            write_stderr(b"template requires -t/--template, --template-file, or --name\n");
            return Ok(2);
        }
    };

    let format = super::args::get_opt(options, "format", "text");
    let output = super::args::get_opt(options, "output", "");
    let view = super::args::get_opt(options, "view", "canonical");
    write_rendered(
        &JsonNode::string(rendered),
        &output,
        &format,
        &view,
        &[],
        false,
    )?;
    Ok(0)
}

fn builtin_template(
    name: &str,
    input: &JsonNode,
    partials: &HashMap<String, String>,
) -> Result<Option<String>, String> {
    match name {
        "songlist" => Ok(Some(render_songlist(input)?)),
        "bandcard" => Ok(Some(render_template(
            "Name: {{name}}\nGenre: {{genre}}\nActive: {{active_bands.0.name}}",
            input,
            partials,
        )?)),
        _ => {
            let mut message = b"unknown template: ".to_vec();
            message.extend_from_slice(name.as_bytes());
            message.push(b'\n');
            write_stderr(&message);
            Ok(None)
        }
    }
}
