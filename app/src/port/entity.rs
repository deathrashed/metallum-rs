//! HTML entity decoding.
//!
//! The named entities are a sorted static
//! table searched with a two-level binary search; the numeric `&#…;` / `&#x…;`
//! branch follows these `parseInt` / `parseHexInt` acceptance rules
//! (underscores, `0x`/`#` prefixes, full-string consumption, overflow →
//! discarded).

use crate::port::entity_table_0::ENTITY_TABLE_0;
use crate::port::entity_table_1::ENTITY_TABLE_1;
use crate::port::entity_table_2::ENTITY_TABLE_2;
use crate::port::entity_table_3::ENTITY_TABLE_3;
use crate::port::entity_table_4::ENTITY_TABLE_4;
use crate::port::entity_table_5::ENTITY_TABLE_5;

/// The sorted chunks, in table order.
const CHUNKS: [&[(&str, u32)]; 6] = [
    ENTITY_TABLE_0,
    ENTITY_TABLE_1,
    ENTITY_TABLE_2,
    ENTITY_TABLE_3,
    ENTITY_TABLE_4,
    ENTITY_TABLE_5,
];

/// A named entity's code point, `None` for an unknown name.
fn named(entity: &[u8]) -> Option<u32> {
    // Number of chunks whose first name sorts <= `entity`, so the candidate
    // (if any) lives in the last of them.
    let split = CHUNKS.partition_point(|chunk| chunk[0].0.as_bytes() <= entity);
    if split == 0 {
        return None;
    }
    let chunk = CHUNKS[split - 1];
    match chunk.binary_search_by(|probe| probe.0.as_bytes().cmp(entity)) {
        Ok(index) => Some(chunk[index].1),
        Err(_) => None,
    }
}

const MAX_CODE_POINT: i64 = 0x10FFFF;

/// `parseutils.rawParseInt`: optional sign, digits, `_` separators (also
/// trailing ones). `None` when no digit was read or on overflow.
fn raw_parse_int(s: &[u8]) -> Option<(i64, usize)> {
    let mut sign: i64 = -1;
    let mut i = 0;
    if i < s.len() {
        if s[i] == b'+' {
            i += 1;
        } else if s[i] == b'-' {
            i += 1;
            sign = 1;
        }
    }
    if i < s.len() && s[i].is_ascii_digit() {
        let mut b: i64 = 0;
        while i < s.len() && s[i].is_ascii_digit() {
            let c = i64::from(s[i] - b'0');
            if b >= (i64::MIN + c) / 10 {
                b = b * 10 - c;
            } else {
                // `integerOutOfRangeError`
                return None;
            }
            i += 1;
            while i < s.len() && s[i] == b'_' {
                i += 1;
            }
        }
        if sign == -1 && b == i64::MIN {
            return None;
        }
        Some((b * sign, i))
    } else {
        None
    }
}

/// `strutils.parseInt`: the whole string must be consumed.
fn parse_int(s: &[u8]) -> Option<i64> {
    match raw_parse_int(s) {
        Some((value, used)) if used == s.len() => Some(value),
        _ => None,
    }
}

/// `parseutils.parseHex` as `int`: optional `0x`/`0X`/`#` prefix, `_` ignored
/// anywhere, wraps instead of reporting overflow. Returns `(value, used)`.
fn parse_hex(s: &[u8]) -> Option<(i64, usize)> {
    let mut i = 0;
    if i + 1 < s.len() && s[i] == b'0' && (s[i + 1] == b'x' || s[i + 1] == b'X') {
        i += 2;
    } else if i < s.len() && s[i] == b'#' {
        i += 1;
    }
    let mut output: i64 = 0;
    let mut found_digit = false;
    while i < s.len() {
        let digit = match s[i] {
            b'_' => None,
            c @ b'0'..=b'9' => Some(c - b'0'),
            c @ b'a'..=b'f' => Some(c - b'a' + 10),
            c @ b'A'..=b'F' => Some(c - b'A' + 10),
            _ => break,
        };
        if let Some(digit) = digit {
            output = output.wrapping_shl(4) | i64::from(digit);
            found_digit = true;
        }
        i += 1;
    }
    if found_digit { Some((output, i)) } else { None }
}

/// `strutils.parseHexInt`: the whole string must be consumed.
fn parse_hex_int(s: &[u8]) -> Option<i64> {
    match parse_hex(s) {
        Some((value, used)) if used == s.len() => Some(value),
        _ => None,
    }
}

/// `entityToRune`: `0` (`Rune(0)`) for an unknown entity.
pub fn entity_to_rune(entity: &[u8]) -> u32 {
    // the smallest named entity has length 2
    if entity.len() < 2 {
        return 0;
    }
    if entity[0] == b'#' {
        let mut rune_value: i64 = 0;
        match entity[1] {
            b'0'..=b'9' => {
                if let Some(value) = parse_int(&entity[1..]) {
                    rune_value = value;
                }
            }
            b'x' | b'X' => {
                if let Some(value) = parse_hex_int(&entity[2..]) {
                    rune_value = value;
                }
            }
            _ => {}
        }
        if !(0..=MAX_CODE_POINT).contains(&rune_value) {
            // only return legal values
            rune_value = 0;
        }
        return rune_value as u32;
    }
    named(entity).unwrap_or(0)
}

/// `toUTF8(Rune)`: one to four bytes.
pub(crate) fn push_utf8(dest: &mut Vec<u8>, code: u32) {
    let code = if code > MAX_CODE_POINT as u32 {
        0xFFFD
    } else {
        code
    };
    if code < 0x80 {
        dest.push(code as u8);
    } else if code < 0x800 {
        dest.push(0xC0 | (code >> 6) as u8);
        dest.push(0x80 | (code & 0x3F) as u8);
    } else if code < 0x10000 {
        dest.push(0xE0 | (code >> 12) as u8);
        dest.push(0x80 | ((code >> 6) & 0x3F) as u8);
        dest.push(0x80 | (code & 0x3F) as u8);
    } else {
        dest.push(0xF0 | (code >> 18) as u8);
        dest.push(0x80 | ((code >> 12) & 0x3F) as u8);
        dest.push(0x80 | ((code >> 6) & 0x3F) as u8);
        dest.push(0x80 | (code & 0x3F) as u8);
    }
}

/// `entityToUtf8`: `""` when the entity is unknown (or maps to `Rune(0)`).
pub fn entity_to_utf8(entity: &[u8]) -> Vec<u8> {
    let rune = entity_to_rune(entity);
    if rune == 0 {
        return Vec::new();
    }
    let mut result = Vec::with_capacity(4);
    push_utf8(&mut result, rune);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_entities() {
        assert_eq!(entity_to_utf8(b"gt"), b">");
        assert_eq!(entity_to_utf8(b"Uuml"), "Ü".as_bytes());
        assert_eq!(entity_to_utf8(b"quest"), b"?");
        assert_eq!(entity_to_utf8(b"eacute"), "é".as_bytes());
        assert_eq!(entity_to_utf8(b"nbsp"), "\u{a0}".as_bytes());
    }

    #[test]
    fn unknown_and_short_entities() {
        assert_eq!(entity_to_utf8(b""), b"");
        assert_eq!(entity_to_utf8(b"a"), b"");
        assert_eq!(entity_to_utf8(b"nosuchentity"), b"");
        assert_eq!(entity_to_rune(b"nosuchentity"), 0);
    }

    #[test]
    fn numeric_entities() {
        assert_eq!(entity_to_utf8(b"#63"), b"?");
        assert_eq!(entity_to_utf8(b"#931"), "Σ".as_bytes());
        assert_eq!(entity_to_utf8(b"#0931"), "Σ".as_bytes());
        assert_eq!(entity_to_utf8(b"#x3A3"), "Σ".as_bytes());
        assert_eq!(entity_to_utf8(b"#X3a3"), "Σ".as_bytes());
        // Underscores are accepted after a digit and leading zeros.
        assert_eq!(entity_to_utf8(b"#6_3"), b"?");
        assert_eq!(entity_to_utf8(b"#63_"), b"?");
        // out of range, surrogate and malformed values collapse to Rune(0)
        assert_eq!(entity_to_utf8(b"#x110000"), b"");
        // `entityToRune` does not filter surrogates (only `parsexml` does), so
        // `&#xD800;` reaches `toUTF8` and comes out as WTF-8.
        assert_eq!(entity_to_utf8(b"#xD800"), vec![0xED, 0xA0, 0x80]);
        assert_eq!(entity_to_utf8(b"#0"), b"");
        assert_eq!(entity_to_utf8(b"#12a"), b"");
        assert_eq!(entity_to_utf8(b"#-5"), b"");
    }

    #[test]
    fn table_is_sorted() {
        for chunk in CHUNKS {
            for pair in chunk.windows(2) {
                assert!(
                    pair[0].0.as_bytes() < pair[1].0.as_bytes(),
                    "{} !< {}",
                    pair[0].0,
                    pair[1].0
                );
            }
        }
        for pair in CHUNKS.windows(2) {
            let last = pair[0][pair[0].len() - 1].0;
            assert!(last < pair[1][0].0);
        }
    }
}
