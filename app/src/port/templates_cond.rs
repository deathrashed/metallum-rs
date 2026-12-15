//! Condition tokenizer/evaluator for `{% if %}` in templates.

use super::node::JsonNode;
use super::templates::{lookup, scalar_text};

#[derive(Clone, PartialEq)]
enum CondTok {
    Word(String),
    Str(String),
    Num(String),
    Op(String),
    LParen,
    RParen,
}

fn is_alpha_ascii(byte: u8) -> bool {
    byte.is_ascii_alphabetic()
}

fn tokenize_cond(text: &str) -> Vec<CondTok> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b' ' {
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            let quote = c;
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            tokens.push(CondTok::Str(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if c == b'(' {
            tokens.push(CondTok::LParen);
            i += 1;
            continue;
        }
        if c == b')' {
            tokens.push(CondTok::RParen);
            i += 1;
            continue;
        }
        if matches!(c, b'=' | b'!' | b'<' | b'>') {
            if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                tokens.push(CondTok::Op(
                    String::from_utf8_lossy(&bytes[i..i + 2]).into_owned(),
                ));
                i += 2;
            } else {
                tokens.push(CondTok::Op((c as char).to_string()));
                i += 1;
            }
            continue;
        }
        if is_alpha_ascii(c) || c == b'_' {
            let start = i;
            while i < bytes.len()
                && (is_alpha_ascii(bytes[i])
                    || bytes[i].is_ascii_digit()
                    || matches!(bytes[i], b'_' | b'.'))
            {
                i += 1;
            }
            tokens.push(CondTok::Word(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            tokens.push(CondTok::Num(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
            continue;
        }
        i += 1;
    }
    tokens
}

fn truthy(node: &JsonNode) -> bool {
    match node {
        JsonNode::Null => false,
        JsonNode::Bool(value) => *value,
        JsonNode::Str(text) | JsonNode::RawNumber(text) => !text.is_empty(),
        JsonNode::Int(value) => *value != 0,
        JsonNode::Float(value) => *value != 0.0,
        JsonNode::Array(items) => !items.is_empty(),
        JsonNode::Object(fields) => !fields.is_empty(),
    }
}

fn numeric_value(node: &JsonNode) -> Option<f64> {
    match node {
        JsonNode::Int(value) => Some(*value as f64),
        JsonNode::Float(value) => Some(*value),
        JsonNode::Str(text) | JsonNode::RawNumber(text) => {
            std::str::from_utf8(text).ok()?.parse::<f64>().ok()
        }
        _ => None,
    }
}

fn compare_values(a: &JsonNode, b: &JsonNode, op: &str) -> JsonNode {
    if let (Some(x), Some(y)) = (numeric_value(a), numeric_value(b)) {
        return JsonNode::boolean(match op {
            "==" => x == y,
            "!=" => x != y,
            "<" => x < y,
            ">" => x > y,
            "<=" => x <= y,
            ">=" => x >= y,
            _ => false,
        });
    }
    let xs = scalar_text(a);
    let ys = scalar_text(b);
    JsonNode::boolean(match op {
        "==" => xs == ys,
        "!=" => xs != ys,
        "<" => xs < ys,
        ">" => xs > ys,
        "<=" => xs <= ys,
        ">=" => xs >= ys,
        _ => false,
    })
}

struct CondParser<'a> {
    tokens: &'a [CondTok],
    index: usize,
    ctx: &'a JsonNode,
}

impl<'a> CondParser<'a> {
    fn parse_or(&mut self) -> Result<JsonNode, String> {
        let mut result = self.parse_and()?;
        while self.index < self.tokens.len() {
            match &self.tokens[self.index] {
                CondTok::Word(word) if word == "or" => {
                    self.index += 1;
                    let rhs = self.parse_and()?;
                    result = JsonNode::boolean(truthy(&result) || truthy(&rhs));
                }
                _ => break,
            }
        }
        Ok(result)
    }

    fn parse_and(&mut self) -> Result<JsonNode, String> {
        let mut result = self.parse_not()?;
        while self.index < self.tokens.len() {
            match &self.tokens[self.index] {
                CondTok::Word(word) if word == "and" => {
                    self.index += 1;
                    let rhs = self.parse_not()?;
                    result = JsonNode::boolean(truthy(&result) && truthy(&rhs));
                }
                _ => break,
            }
        }
        Ok(result)
    }

    fn parse_not(&mut self) -> Result<JsonNode, String> {
        if let Some(CondTok::Word(word)) = self.tokens.get(self.index)
            && word == "not"
        {
            self.index += 1;
            let value = self.parse_not()?;
            return Ok(JsonNode::boolean(!truthy(&value)));
        }
        self.parse_cmp()
    }

    fn parse_cmp(&mut self) -> Result<JsonNode, String> {
        let left = self.parse_primary()?;
        if let Some(CondTok::Op(op)) = self.tokens.get(self.index) {
            let op = op.clone();
            self.index += 1;
            let right = self.parse_primary()?;
            return Ok(compare_values(&left, &right, &op));
        }
        Ok(left)
    }

    fn parse_primary(&mut self) -> Result<JsonNode, String> {
        let Some(token) = self.tokens.get(self.index).cloned() else {
            return Ok(JsonNode::Null);
        };
        match token {
            CondTok::LParen => {
                self.index += 1;
                let value = self.parse_or()?;
                if matches!(self.tokens.get(self.index), Some(CondTok::RParen)) {
                    self.index += 1;
                }
                Ok(value)
            }
            CondTok::Str(text) => {
                self.index += 1;
                Ok(JsonNode::string(text))
            }
            CondTok::Num(text) => {
                self.index += 1;
                if text.contains('.') {
                    match text.parse::<f64>() {
                        Ok(value) => Ok(JsonNode::float(value)),
                        Err(error) => Err(error.to_string()),
                    }
                } else {
                    match text.parse::<i64>() {
                        Ok(value) => Ok(JsonNode::int(value)),
                        Err(error) => Err(error.to_string()),
                    }
                }
            }
            CondTok::Word(word) => {
                self.index += 1;
                match word.as_str() {
                    "true" => Ok(JsonNode::boolean(true)),
                    "false" => Ok(JsonNode::boolean(false)),
                    _ => lookup(self.ctx, &word),
                }
            }
            CondTok::Op(_) | CondTok::RParen => {
                self.index += 1;
                Ok(JsonNode::Null)
            }
        }
    }
}

pub(super) fn eval_cond(cond: &str, ctx: &JsonNode) -> Result<bool, String> {
    let tokens = tokenize_cond(cond);
    let mut parser = CondParser {
        tokens: &tokens,
        index: 0,
        ctx,
    };
    Ok(truthy(&parser.parse_or()?))
}
