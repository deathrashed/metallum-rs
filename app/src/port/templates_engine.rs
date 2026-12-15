//! Template tokenizer, AST and interpreter.

use std::collections::HashMap;

use super::json::{split_whitespace, strip_space};
use super::node::JsonNode;
use super::templates::{eval_expr, scalar_text};
use super::templates_cond::eval_cond;

enum TplToken {
    Text(String),
    Expr(String),
    Tag(String),
}

fn tokenize(tmpl: &str) -> Vec<TplToken> {
    let bytes = tmpl.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut buffer = String::new();
    while i < bytes.len() {
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if !buffer.is_empty() {
                tokens.push(TplToken::Text(std::mem::take(&mut buffer)));
            }
            let mut j = i + 2;
            while j + 1 < bytes.len() && !(bytes[j] == b'}' && bytes[j + 1] == b'}') {
                j += 1;
            }
            if j + 1 >= bytes.len() {
                buffer.push_str(&String::from_utf8_lossy(&bytes[i..]));

                break;
            }
            let content = String::from_utf8_lossy(&bytes[i + 2..j]).into_owned();
            tokens.push(TplToken::Expr(strip_space(&content).to_string()));
            i = j + 2;
        } else if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'%' {
            if !buffer.is_empty() {
                tokens.push(TplToken::Text(std::mem::take(&mut buffer)));
            }
            let mut j = i + 2;
            while j + 1 < bytes.len() && !(bytes[j] == b'%' && bytes[j + 1] == b'}') {
                j += 1;
            }
            if j + 1 >= bytes.len() {
                buffer.push_str(&String::from_utf8_lossy(&bytes[i..]));

                break;
            }
            let content = String::from_utf8_lossy(&bytes[i + 2..j]).into_owned();
            tokens.push(TplToken::Tag(strip_space(&content).to_string()));
            i = j + 2;
        } else {
            let ch = tmpl[i..].chars().next().unwrap_or('?');
            buffer.push(ch);
            i += ch.len_utf8();
        }
    }
    if !buffer.is_empty() {
        tokens.push(TplToken::Text(buffer));
    }
    tokens
}

fn strip_quotes(text: &str) -> String {
    let bytes = text.as_bytes();
    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') {
        let last = bytes.len() - 1;
        if bytes[last] == bytes[0] {
            return String::from_utf8_lossy(&bytes[1..last]).into_owned();
        }
    }
    text.to_string()
}

enum PNode {
    Text(String),
    Print(String),
    Include(String),
    For {
        var_name: String,
        list_expr: String,
        body: Vec<PNode>,
    },
    If {
        branches: Vec<(String, Vec<PNode>)>,
        els: Vec<PNode>,
    },
}

fn parse_block(tokens: &[TplToken], index: &mut usize, stop: &[&str]) -> Vec<PNode> {
    let mut nodes = Vec::new();
    while *index < tokens.len() {
        match &tokens[*index] {
            TplToken::Text(text) => {
                nodes.push(PNode::Text(text.clone()));
                *index += 1;
            }
            TplToken::Expr(expr) => {
                nodes.push(PNode::Print(expr.clone()));
                *index += 1;
            }
            TplToken::Tag(tag) => {
                let words = split_whitespace(tag);
                if words.is_empty() {
                    *index += 1;
                    continue;
                }
                let keyword = words[0].as_str();
                if stop.contains(&keyword) {
                    return nodes;
                }
                match keyword {
                    "for" => {
                        let var_name = words.get(1).cloned().unwrap_or_default();
                        let list_expr = if words.len() >= 4 {
                            words[3..].join(" ")
                        } else {
                            String::new()
                        };
                        *index += 1;
                        let body = parse_block(tokens, index, &["endfor"]);
                        if let Some(TplToken::Tag(tag)) = tokens.get(*index) {
                            let inner = split_whitespace(tag);
                            if inner.first().map(String::as_str) == Some("endfor") {
                                *index += 1;
                            }
                        }
                        nodes.push(PNode::For {
                            var_name,
                            list_expr,
                            body,
                        });
                    }
                    "if" => {
                        let cond = if words.len() > 1 {
                            words[1..].join(" ")
                        } else {
                            String::new()
                        };
                        let mut branches = Vec::new();
                        let mut els = Vec::new();
                        *index += 1;
                        let body = parse_block(tokens, index, &["elif", "else", "endif"]);
                        branches.push((cond, body));
                        while *index < tokens.len() {
                            let TplToken::Tag(tag) = &tokens[*index] else {
                                break;
                            };
                            let inner = split_whitespace(tag);
                            let Some(keyword2) = inner.first() else {
                                break;
                            };
                            match keyword2.as_str() {
                                "endif" => {
                                    *index += 1;
                                    break;
                                }
                                "else" => {
                                    *index += 1;
                                    els = parse_block(tokens, index, &["endif"]);
                                }
                                "elif" => {
                                    let condition = if inner.len() > 1 {
                                        inner[1..].join(" ")
                                    } else {
                                        String::new()
                                    };
                                    *index += 1;
                                    let body =
                                        parse_block(tokens, index, &["elif", "else", "endif"]);
                                    branches.push((condition, body));
                                }
                                _ => break,
                            }
                        }
                        nodes.push(PNode::If { branches, els });
                    }
                    "include" => {
                        let name = match words.get(1) {
                            Some(word) => strip_quotes(word),
                            None => String::new(),
                        };
                        *index += 1;
                        nodes.push(PNode::Include(name));
                    }
                    _ => {
                        *index += 1;
                    }
                }
            }
        }
    }
    nodes
}

pub fn render_template(
    tmpl: &str,
    context: &JsonNode,
    partials: &HashMap<String, String>,
) -> Result<String, String> {
    let tokens = tokenize(tmpl);
    let mut index = 0;
    let nodes = parse_block(&tokens, &mut index, &[]);
    render_nodes(&nodes, context, partials)
}

fn render_nodes(
    nodes: &[PNode],
    ctx: &JsonNode,
    partials: &HashMap<String, String>,
) -> Result<String, String> {
    let mut result = String::new();
    for node in nodes {
        match node {
            PNode::Text(text) => result.push_str(text),
            PNode::Print(expr) => result.push_str(&scalar_text(&eval_expr(expr, ctx)?)),
            PNode::Include(name) => {
                if let Some(partial) = partials.get(name) {
                    result.push_str(&render_template(partial, ctx, partials)?);
                }
            }
            PNode::For {
                var_name,
                list_expr,
                body,
            } => {
                let list = eval_expr(list_expr, ctx)?;
                if let JsonNode::Array(items) = list {
                    for (position, element) in items.into_iter().enumerate() {
                        let index = position as i64;
                        let mut new_ctx = indexmap::IndexMap::new();
                        if let Some(fields) = ctx.as_object() {
                            for (key, value) in fields {
                                new_ctx.insert(key.clone(), value.clone());
                            }
                        }
                        new_ctx.insert(var_name.as_bytes().to_vec(), element);
                        new_ctx.insert(b"loop_index".to_vec(), JsonNode::int(index));
                        new_ctx.insert(b"loop_index1".to_vec(), JsonNode::int(index + 1));
                        result.push_str(&render_nodes(body, &JsonNode::Object(new_ctx), partials)?);
                    }
                }
            }
            PNode::If { branches, els } => {
                let mut rendered = false;
                for (condition, body) in branches {
                    if eval_cond(condition, ctx)? {
                        result.push_str(&render_nodes(body, ctx, partials)?);
                        rendered = true;
                        break;
                    }
                }
                if !rendered {
                    result.push_str(&render_nodes(els, ctx, partials)?);
                }
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> JsonNode {
        crate::port::json_parse::parse_json(
            br#"{"name":"Trivium","genre":"Metal","count":3,"items":[{"title":"A"},{"title":"B"}],"empty":""}"#,
        )
        .expect("parses")
    }

    #[test]
    fn engine_is_exact() {
        let ctx = context();
        let partials = HashMap::new();
        assert_eq!(
            render_template("{{name | upper}}", &ctx, &partials).unwrap(),
            "TRIVIUM"
        );
        assert_eq!(
            render_template(
                "{% for x in items %}{{x.title}};{% endfor %}",
                &ctx,
                &partials
            )
            .unwrap(),
            "A;B;"
        );
        assert_eq!(
            render_template(
                "{% if count > 2 %}many{% else %}few{% endif %}",
                &ctx,
                &partials
            )
            .unwrap(),
            "many"
        );
        assert_eq!(
            render_template("{{empty | default 0}}", &ctx, &partials).unwrap(),
            "0"
        );
        let mut with_partial = HashMap::new();
        with_partial.insert("header".to_string(), "Band {{name}}".to_string());
        assert_eq!(
            render_template("{% include \"header\" %}:{{genre}}", &ctx, &with_partial).unwrap(),
            "Band Trivium:Metal"
        );
    }
}
