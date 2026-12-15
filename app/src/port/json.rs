//! JSON serialization with a fixed, byte-stable format.
//!
//! `pretty()` indents with two spaces and prints `{}`/`[]` when empty;
//! `compact()` has no whitespace. Floats use the shortest-roundtrip form with a forced
//! trailing `.0`, and escaping works byte by byte like `escapeJsonUnquoted`.

use super::node::JsonNode;

/// The characters `strip_space` removes.
const WHITESPACE: [char; 6] = [' ', '\t', '\x0b', '\r', '\n', '\x0c'];

pub fn is_strip_space(c: char) -> bool {
    WHITESPACE.contains(&c)
}

pub fn strip_space(s: &str) -> &str {
    s.trim_matches(is_strip_space)
}

pub fn strip_chars<'a>(s: &'a str, chars: &[char]) -> &'a str {
    s.trim_matches(|c| chars.contains(&c))
}

pub fn to_lower_ascii(s: &str) -> String {
    s.to_ascii_lowercase()
}

/// Whitespace-separated tokens, empties dropped.
pub fn split_whitespace(s: &str) -> Vec<String> {
    s.split(is_strip_space)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect()
}

/// Appends `s` as a JSON string with this format's escaping.
pub fn escape_json(s: &[u8], out: &mut Vec<u8>) {
    out.push(b'"');
    for &byte in s {
        match byte {
            b'\n' => out.extend_from_slice(b"\\n"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x0c => out.extend_from_slice(b"\\f"),
            b'\t' => out.extend_from_slice(b"\\t"),
            0x0b => out.extend_from_slice(b"\\u000b"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            0x00..=0x07 => {
                out.extend_from_slice(b"\\u000");
                out.push(b'0' + byte);
            }
            14..=31 => {
                out.extend_from_slice(b"\\u00");
                out.extend_from_slice(format!("{byte:02X}").as_bytes());
            }
            _ => out.push(byte),
        }
    }
    out.push(b'"');
}

/// Float text: shortest roundtrip digits, fixed form between 10^-7 and
/// 10^16, scientific otherwise, and a forced `.0` for whole numbers.
pub fn float_text(f: f64) -> String {
    if f.is_nan() {
        return "nan".to_string();
    }
    if f.is_infinite() {
        return if f.is_sign_negative() { "-inf" } else { "inf" }.to_string();
    }
    let negative = f.is_sign_negative();
    if f == 0.0 {
        return if negative { "-0.0" } else { "0.0" }.to_string();
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    let scientific = format!("{:e}", f.abs());
    let Some((mantissa, exponent_text)) = scientific.split_once('e') else {
        return scientific;
    };
    let exponent: i32 = exponent_text.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let num_digits = digits.len() as i32;
    let decimal_point = exponent + 1;
    // The format keeps fixed form from decimal point -6 to
    // 17, i.e. a scientific exponent between -7 and 16.
    let use_fixed = (-6..=17).contains(&decimal_point);
    if use_fixed {
        if decimal_point <= 0 {
            out.push_str("0.");
            for _ in 0..-decimal_point {
                out.push('0');
            }
            out.push_str(&digits);
        } else if decimal_point < num_digits {
            let split = decimal_point as usize;
            out.push_str(&digits[..split]);
            out.push('.');
            out.push_str(&digits[split..]);
        } else {
            out.push_str(&digits);
            for _ in num_digits..decimal_point {
                out.push('0');
            }
            out.push_str(".0");
        }
    } else {
        if num_digits == 1 {
            out.push_str(&digits);
        } else {
            out.push_str(&digits[..1]);
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        if decimal_point - 1 < 0 {
            out.push('-');
        } else {
            out.push('+');
        }
        let k = (decimal_point - 1).unsigned_abs();
        if k < 10 {
            out.push(char::from(b'0' + k as u8));
        } else {
            out.push_str(&format!("{k:02}"));
        }
    }
    out
}

fn write_number(out: &mut Vec<u8>, node: &JsonNode) {
    match node {
        JsonNode::Int(value) => out.extend_from_slice(value.to_string().as_bytes()),
        JsonNode::Float(value) => out.extend_from_slice(float_text(*value).as_bytes()),
        JsonNode::RawNumber(text) => out.extend_from_slice(text),
        _ => {}
    }
}

/// Compact JSON with no whitespace.
pub fn compact(node: &JsonNode) -> Vec<u8> {
    let mut out = Vec::new();
    write_compact(&mut out, node);
    out
}

fn write_compact(out: &mut Vec<u8>, node: &JsonNode) {
    match node {
        JsonNode::Array(items) => {
            out.push(b'[');
            let mut comma = false;
            for item in items {
                if comma {
                    out.push(b',');
                } else {
                    comma = true;
                }
                write_compact(out, item);
            }
            out.push(b']');
        }
        JsonNode::Object(fields) => {
            out.push(b'{');
            let mut comma = false;
            for (key, value) in fields {
                if comma {
                    out.push(b',');
                } else {
                    comma = true;
                }
                escape_json(key, out);
                out.push(b':');
                write_compact(out, value);
            }
            out.push(b'}');
        }
        JsonNode::Str(text) => escape_json(text, out),
        JsonNode::RawNumber(_) | JsonNode::Int(_) | JsonNode::Float(_) => write_number(out, node),
        JsonNode::Bool(value) => out.extend_from_slice(if *value { b"true" } else { b"false" }),
        JsonNode::Null => out.extend_from_slice(b"null"),
    }
}

/// Pretty JSON with the default indent of 2.
pub fn pretty(node: &JsonNode) -> Vec<u8> {
    let mut out = Vec::new();
    write_pretty(&mut out, node, 2, false, 0);
    out
}

fn indent(out: &mut Vec<u8>, count: i64) {
    for _ in 0..count {
        out.push(b' ');
    }
}

fn write_pretty(out: &mut Vec<u8>, node: &JsonNode, step: i64, list_item: bool, current: i64) {
    match node {
        JsonNode::Object(fields) => {
            if list_item {
                indent(out, current);
            }
            if !fields.is_empty() {
                out.push(b'{');
                out.push(b'\n');
                let mut first = true;
                for (key, value) in fields {
                    if !first {
                        out.push(b',');
                        out.push(b'\n');
                    }
                    first = false;
                    indent(out, current + step);
                    escape_json(key, out);
                    out.extend_from_slice(b": ");
                    write_pretty(out, value, step, false, current + step);
                }
                out.push(b'\n');
                indent(out, current);
                out.push(b'}');
            } else {
                out.extend_from_slice(b"{}");
            }
        }
        JsonNode::Array(items) => {
            if list_item {
                indent(out, current);
            }
            if !items.is_empty() {
                out.push(b'[');
                out.push(b'\n');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(b',');
                        out.push(b'\n');
                    }
                    write_pretty(out, item, step, true, current + step);
                }
                out.push(b'\n');
                indent(out, current);
                out.push(b']');
            } else {
                out.extend_from_slice(b"[]");
            }
        }
        _ => {
            if list_item {
                indent(out, current);
            }
            write_compact(out, node);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_indents_two_spaces_and_keeps_empty_brackets() {
        let value = JsonNode::object(vec![
            ("name", JsonNode::string("Isaac")),
            (
                "books",
                JsonNode::array(vec![JsonNode::string("Robot Dreams")]),
            ),
            ("none", JsonNode::array(vec![])),
            ("obj", JsonNode::object(vec![])),
        ]);
        let expected = concat!(
            "{\n",
            "  \"name\": \"Isaac\",\n",
            "  \"books\": [\n",
            "    \"Robot Dreams\"\n",
            "  ],\n",
            "  \"none\": [],\n",
            "  \"obj\": {}\n",
            "}"
        );
        assert_eq!(pretty(&value), expected.as_bytes());
    }

    #[test]
    fn compact_keeps_raw_numbers_unquoted() {
        let value = JsonNode::object(vec![
            ("a", JsonNode::int(1)),
            (
                "b",
                JsonNode::array(vec![
                    JsonNode::boolean(true),
                    JsonNode::Null,
                    JsonNode::string("x"),
                ]),
            ),
            (
                "big",
                JsonNode::RawNumber(b"123456789012345678901234567890".to_vec()),
            ),
        ]);
        assert_eq!(
            compact(&value),
            b"{\"a\":1,\"b\":[true,null,\"x\"],\"big\":123456789012345678901234567890}"
        );
    }

    #[test]
    fn floats_are_exact() {
        assert_eq!(float_text(3.0), "3.0");
        assert_eq!(float_text(0.1), "0.1");
        assert_eq!(float_text(1.5), "1.5");
        assert_eq!(float_text(1000.0), "1000.0");
        assert_eq!(float_text(-0.0), "-0.0");
        assert_eq!(float_text(1e-7), "0.0000001");
        assert_eq!(float_text(1e-8), "1e-8");
        assert_eq!(float_text(1e16), "10000000000000000.0");
        assert_eq!(float_text(1e17), "1e+17");
        assert_eq!(float_text(1e21), "1e+21");
        assert_eq!(float_text(5e-324), "5e-324");
        assert_eq!(float_text(-2.5e-10), "-2.5e-10");
        assert_eq!(float_text(f64::INFINITY), "inf");
        assert_eq!(float_text(f64::NEG_INFINITY), "-inf");
        assert_eq!(float_text(f64::NAN), "nan");
    }

    #[test]
    fn escaping_is_exact() {
        let mut out = Vec::new();
        escape_json("a\n\t\u{1}\u{1f}\"\\é".as_bytes(), &mut out);
        assert_eq!(
            out,
            "\"a\\n\\t\\u0001\\u001F\\\"\\\\é\"".as_bytes(),
            "control bytes are escaped and UTF-8 passes through"
        );
    }
}
