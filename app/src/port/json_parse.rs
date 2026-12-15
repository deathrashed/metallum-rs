//! JSON parser.
//!
//! Raw numbers for literals that overflow `BiggestInt` or fail `parseFloat`,
//! byte strings, comments, a leading BOM, and `input(LINE, COL) Error: …`.
//! The lexer lives in `json_lexer`.

use indexmap::IndexMap;

use super::json_lexer::{Parser, Tok};
use super::node::JsonNode;

const DEPTH_LIMIT: usize = 1000;

fn parse_value(parser: &mut Parser, depth: usize) -> Result<JsonNode, String> {
    match parser.tok {
        Tok::Str => {
            let value = parser.take_text();
            parser.get_tok();
            Ok(JsonNode::Str(value))
        }
        Tok::Int => {
            let text = parser.take_text();
            let node = match std::str::from_utf8(&text)
                .ok()
                .and_then(|text| text.parse::<i64>().ok())
            {
                Some(number) => JsonNode::Int(number),
                None => JsonNode::RawNumber(text),
            };
            parser.get_tok();
            Ok(node)
        }
        Tok::Float => {
            let text = parser.take_text();
            let node = match std::str::from_utf8(&text)
                .ok()
                .and_then(|text| text.parse::<f64>().ok())
            {
                Some(number) => JsonNode::Float(number),
                None => JsonNode::RawNumber(text),
            };
            parser.get_tok();
            Ok(node)
        }
        Tok::True => {
            parser.get_tok();
            Ok(JsonNode::Bool(true))
        }
        Tok::False => {
            parser.get_tok();
            Ok(JsonNode::Bool(false))
        }
        Tok::Null => {
            parser.get_tok();
            Ok(JsonNode::Null)
        }
        Tok::CurlyLe => {
            if depth > DEPTH_LIMIT {
                return Err(parser.error_message("}"));
            }
            let mut fields: IndexMap<Vec<u8>, JsonNode> = IndexMap::new();
            parser.get_tok();
            while parser.tok != Tok::CurlyRi {
                if parser.tok != Tok::Str {
                    return Err(parser.error_message("string literal as key"));
                }
                let key = parser.take_text();
                parser.get_tok();
                parser.eat(Tok::Colon)?;
                let value = parse_value(parser, depth + 1)?;
                fields.insert(key, value);
                if parser.tok != Tok::Comma {
                    break;
                }
                parser.get_tok();
            }
            parser.eat(Tok::CurlyRi)?;
            Ok(JsonNode::Object(fields))
        }
        Tok::BracketLe => {
            if depth > DEPTH_LIMIT {
                return Err(parser.error_message("]"));
            }
            let mut items = Vec::new();
            parser.get_tok();
            while parser.tok != Tok::BracketRi {
                items.push(parse_value(parser, depth + 1)?);
                if parser.tok != Tok::Comma {
                    break;
                }
                parser.get_tok();
            }
            parser.eat(Tok::BracketRi)?;
            Ok(JsonNode::Array(items))
        }
        Tok::Error | Tok::CurlyRi | Tok::BracketRi | Tok::Colon | Tok::Comma | Tok::Eof => {
            Err(parser.error_message("{"))
        }
    }
}

/// `parseJson(buffer)`: parse one value and require EOF afterwards.
pub fn parse_json(input: &[u8]) -> Result<JsonNode, String> {
    let mut parser = Parser::new(input);
    parser.skip_bom();
    parser.get_tok();
    let value = parse_value(&mut parser, 0)?;
    parser.eat(Tok::Eof)?;
    Ok(value)
}

/// `cloneJson`: `parseJson($node)`.
pub fn clone_json(node: &JsonNode) -> Result<JsonNode, String> {
    parse_json(&super::json::compact(node))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::json::{compact, pretty};

    fn parse(text: &str) -> Result<JsonNode, String> {
        parse_json(text.as_bytes())
    }

    fn compact_text(text: &str) -> String {
        String::from_utf8(compact(&parse(text).expect("parses"))).expect("utf8")
    }

    #[test]
    fn error_messages_are_exact() {
        assert_eq!(
            parse("{\"a\":1,").unwrap_err(),
            "input(1, 7) Error: string literal as key expected"
        );
        assert_eq!(
            parse("{\"x\":NaN}").unwrap_err(),
            "input(1, 8) Error: { expected"
        );
        assert_eq!(
            parse("{'a':1}").unwrap_err(),
            "input(1, 2) Error: string literal as key expected"
        );
        assert_eq!(
            parse("{\"a\":1} trailing").unwrap_err(),
            "input(1, 16) Error: EOF expected"
        );
        assert_eq!(parse("").unwrap_err(), "input(1, 0) Error: { expected");
        assert_eq!(parse("   ").unwrap_err(), "input(1, 3) Error: { expected");
        assert_eq!(
            parse("/* unterminated").unwrap_err(),
            "input(1, 15) Error: { expected"
        );
        assert_eq!(
            parse("\"\\u12\"").unwrap_err(),
            "input(1, 6) Error: EOF expected"
        );
        assert_eq!(
            parse("{\"s\":\"\\ud800\\u0041\"}").unwrap_err(),
            "input(1, 20) Error: } expected"
        );
    }

    #[test]
    fn big_integers_stay_raw_numbers() {
        let value = parse("{\"n\":123456789012345678901234567890}").unwrap();
        assert_eq!(
            value.get("n"),
            Some(&JsonNode::RawNumber(
                b"123456789012345678901234567890".to_vec()
            ))
        );
        assert_eq!(
            compact_text("{\"n\":123456789012345678901234567890}"),
            "{\"n\":123456789012345678901234567890}"
        );
        assert_eq!(
            String::from_utf8(pretty(&value)).unwrap(),
            "{\n  \"n\": 123456789012345678901234567890\n}"
        );
    }

    #[test]
    fn floats_overflow_to_infinity_and_bad_ones_stay_raw() {
        assert_eq!(
            parse("{\"f\":1e400}").unwrap().get("f"),
            Some(&JsonNode::Float(f64::INFINITY))
        );
        assert_eq!(compact_text("1."), "1.0");
        assert_eq!(compact_text(".5"), "0.5");
        assert_eq!(compact_text("-"), "-");
        assert_eq!(compact_text("1e"), "1e");
        assert_eq!(compact_text("12345678901234567890"), "12345678901234567890");
    }

    #[test]
    fn accepts_lenient_extensions() {
        assert_eq!(compact_text("\u{feff}{\"a\":1}"), "{\"a\":1}");
        assert_eq!(compact_text("// c\n{\"a\":1}"), "{\"a\":1}");
        assert_eq!(compact_text("/* c */{\"a\":1}"), "{\"a\":1}");
        assert_eq!(compact_text("{\"a\":1,}"), "{\"a\":1}");
        assert_eq!(compact_text("[1,2,]"), "[1,2]");
        assert_eq!(compact_text("{\"a\":1,\"a\":2}"), "{\"a\":2}");
    }

    #[test]
    fn string_escapes_and_raw_bytes() {
        assert_eq!(compact_text("{\"s\":\"a\u{1}b\"}"), "{\"s\":\"a\\u0001b\"}");
        assert_eq!(compact_text("{\"s\":\"a\\vb\"}"), "{\"s\":\"a\\u000bb\"}");
        assert_eq!(compact_text("{\"s\":\"a\\xb\"}"), "{\"s\":\"a\\\\xb\"}");
        assert_eq!(
            compact_text("{\"s\":\"\\ud83d\\ude00\"}"),
            "{\"s\":\"\u{1f600}\"}"
        );
    }

    #[test]
    fn lone_low_surrogate_keeps_wtf8_bytes() {
        let value = parse("{\"s\":\"\\udc00\"}").unwrap();
        let bytes = compact(&value);
        assert_eq!(bytes, b"{\"s\":\"\xed\xb0\x80\"}");
    }
}
