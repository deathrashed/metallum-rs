//! JSON lexer with `input(LINE, COL)` errors.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tok {
    Error,
    Eof,
    Str,
    Int,
    Float,
    True,
    False,
    Null,
    CurlyLe,
    CurlyRi,
    BracketLe,
    BracketRi,
    Colon,
    Comma,
}

pub(super) fn tok_to_str(tok: Tok) -> &'static str {
    match tok {
        Tok::Error => "invalid token",
        Tok::Eof => "EOF",
        Tok::Str => "string literal",
        Tok::Int => "int literal",
        Tok::Float => "float literal",
        Tok::True => "true",
        Tok::False => "false",
        Tok::Null => "null",
        Tok::CurlyLe => "{",
        Tok::CurlyRi => "}",
        Tok::BracketLe => "[",
        Tok::BracketRi => "]",
        Tok::Colon => ":",
        Tok::Comma => ",",
    }
}

fn is_digit(byte: u8) -> bool {
    byte.is_ascii_digit()
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn hex_value(byte: u8) -> Option<i64> {
    match byte {
        b'0'..=b'9' => Some((byte - b'0') as i64),
        b'a'..=b'f' => Some((byte - b'a' + 10) as i64),
        b'A'..=b'F' => Some((byte - b'A' + 10) as i64),
        _ => None,
    }
}

fn add_utf8(out: &mut Vec<u8>, rune: i64) {
    let value = rune;
    if value <= 0x7f {
        out.push(value as u8);
    } else if value <= 0x7ff {
        out.push(((value >> 6) | 0b1100_0000) as u8);
        out.push(((value & 0x3f) | 0b1000_0000) as u8);
    } else if value <= 0xffff {
        out.push(((value >> 12) | 0b1110_0000) as u8);
        out.push((((value >> 6) & 0x3f) | 0b1000_0000) as u8);
        out.push(((value & 0x3f) | 0b1000_0000) as u8);
    } else if value <= 0x001f_ffff {
        out.push(((value >> 18) | 0b1111_0000) as u8);
        out.push((((value >> 12) & 0x3f) | 0b1000_0000) as u8);
        out.push((((value >> 6) & 0x3f) | 0b1000_0000) as u8);
        out.push(((value & 0x3f) | 0b1000_0000) as u8);
    } else if value <= 0x03ff_ffff {
        out.push(((value >> 24) | 0b1111_1000) as u8);
        out.push((((value >> 18) & 0x3f) | 0b1000_0000) as u8);
        out.push((((value >> 12) & 0x3f) | 0b1000_0000) as u8);
        out.push((((value >> 6) & 0x3f) | 0b1000_0000) as u8);
        out.push(((value & 0x3f) | 0b1000_0000) as u8);
    } else if value <= 0x7fff_ffff {
        out.push(((value >> 30) | 0b1111_1100) as u8);
        out.push((((value >> 24) & 0x3f) | 0b1000_0000) as u8);
        out.push((((value >> 18) & 0x3f) | 0b1000_0000) as u8);
        out.push((((value >> 12) & 0x3f) | 0b1000_0000) as u8);
        out.push((((value >> 6) & 0x3f) | 0b1000_0000) as u8);
        out.push(((value & 0x3f) | 0b1000_0000) as u8);
    }
}

pub(super) struct Parser<'a> {
    buf: &'a [u8],
    bufpos: usize,
    line_start: usize,
    line_number: i64,
    a: Vec<u8>,
    pub(super) tok: Tok,
}

impl<'a> Parser<'a> {
    pub(super) fn new(buf: &'a [u8]) -> Self {
        Parser {
            buf,
            bufpos: 0,
            line_start: 0,
            line_number: 1,
            a: Vec::new(),
            tok: Tok::Eof,
        }
    }

    pub(super) fn skip_bom(&mut self) {
        if self.buf.starts_with(&[0xef, 0xbb, 0xbf]) {
            self.bufpos = 3;
            self.line_start = 3;
        }
    }

    /// `buf[pos]` with the lexer's `EndOfFile` sentinel past the end.
    fn at(&self, pos: usize) -> u8 {
        match self.buf.get(pos) {
            Some(byte) => *byte,
            None => 0,
        }
    }

    fn add_span(&self, dst: &mut Vec<u8>, start: usize, end: usize) {
        let stop = end.min(self.buf.len());
        let begin = start.min(stop);
        if stop > begin {
            dst.extend_from_slice(&self.buf[begin..stop]);
        }
    }

    fn handle_cr(&mut self, pos: usize) -> usize {
        self.line_number += 1;
        let mut result = pos + 1;
        if self.at(result) == b'\n' {
            result += 1;
        }
        self.line_start = result;
        result
    }

    fn handle_lf(&mut self, pos: usize) -> usize {
        self.line_number += 1;
        let result = pos + 1;
        self.line_start = result;
        result
    }

    pub(super) fn error_message(&self, message: &str) -> String {
        let column = self.bufpos.abs_diff(self.line_start);
        format!(
            "input({}, {}) Error: {} expected",
            self.line_number, column, message
        )
    }

    /// Moves the pending literal text out (`p.a`).
    pub(super) fn take_text(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.a)
    }

    fn skip(&mut self) {
        let mut pos = self.bufpos;
        loop {
            match self.at(pos) {
                b'/' => {
                    if self.at(pos + 1) == b'/' {
                        pos += 2;
                        loop {
                            match self.at(pos) {
                                0 => break,
                                b'\r' => {
                                    pos = self.handle_cr(pos);
                                    break;
                                }
                                b'\n' => {
                                    pos = self.handle_lf(pos);
                                    break;
                                }
                                _ => pos += 1,
                            }
                        }
                    } else if self.at(pos + 1) == b'*' {
                        pos += 2;
                        loop {
                            match self.at(pos) {
                                0 => break,
                                b'\r' => pos = self.handle_cr(pos),
                                b'\n' => pos = self.handle_lf(pos),
                                b'*' => {
                                    pos += 1;
                                    if self.at(pos) == b'/' {
                                        pos += 1;
                                        break;
                                    }
                                }
                                _ => pos += 1,
                            }
                        }
                    } else {
                        break;
                    }
                }
                b' ' | b'\t' => pos += 1,
                b'\r' => pos = self.handle_cr(pos),
                b'\n' => pos = self.handle_lf(pos),
                _ => break,
            }
        }
        self.bufpos = pos;
    }

    fn parse_escaped_utf16(&self, pos: &mut usize) -> i64 {
        let mut result = 0;
        for _ in 0..4 {
            match hex_value(self.at(*pos)) {
                Some(value) => {
                    result = (result << 4) | value;
                    *pos += 1;
                }
                None => return -1,
            }
        }
        result
    }

    fn parse_string(&mut self) -> Tok {
        let mut result = Tok::Str;
        let mut pos = self.bufpos + 1;
        let mut span_start = pos;
        let mut value: Vec<u8> = Vec::new();
        loop {
            match self.at(pos) {
                0 => {
                    self.add_span(&mut value, span_start, pos);
                    result = Tok::Error;
                    break;
                }
                b'"' => {
                    self.add_span(&mut value, span_start, pos);
                    pos += 1;
                    break;
                }
                b'\\' => {
                    self.add_span(&mut value, span_start, pos);
                    let escaped = self.at(pos + 1);
                    match escaped {
                        b'\\' | b'"' | b'\'' | b'/' => {
                            value.push(escaped);
                            pos += 2;
                        }
                        b'b' => {
                            value.push(0x08);
                            pos += 2;
                        }
                        b'f' => {
                            value.push(0x0c);
                            pos += 2;
                        }
                        b'n' => {
                            value.push(b'\n');
                            pos += 2;
                        }
                        b'r' => {
                            value.push(b'\r');
                            pos += 2;
                        }
                        b't' => {
                            value.push(b'\t');
                            pos += 2;
                        }
                        b'v' => {
                            value.push(0x0b);
                            pos += 2;
                        }
                        b'u' => {
                            pos += 2;
                            let mut rune = self.parse_escaped_utf16(&mut pos);
                            if rune < 0 {
                                break;
                            }
                            if (rune & 0xfc00) == 0xd800 {
                                if self.at(pos) != b'\\' || self.at(pos + 1) != b'u' {
                                    break;
                                }
                                pos += 2;
                                let second = self.parse_escaped_utf16(&mut pos);
                                if (second & 0xfc00) == 0xdc00 && second > 0 {
                                    rune = 0x10000 + (((rune - 0xd800) << 10) | (second - 0xdc00));
                                } else {
                                    break;
                                }
                            }
                            add_utf8(&mut value, rune);
                        }
                        _ => {
                            value.push(b'\\');
                            pos += 1;
                        }
                    }
                    span_start = pos;
                }
                b'\r' => {
                    self.add_span(&mut value, span_start, pos);
                    pos = self.handle_cr(pos);
                    value.push(b'\r');
                    span_start = pos;
                }
                b'\n' => {
                    self.add_span(&mut value, span_start, pos);
                    pos = self.handle_lf(pos);
                    value.push(b'\n');
                    span_start = pos;
                }
                _ => pos += 1,
            }
        }
        self.bufpos = pos;
        self.a = value;
        result
    }

    fn parse_number(&mut self) {
        let mut pos = self.bufpos;
        if self.at(pos) == b'-' {
            self.a.push(b'-');
            pos += 1;
        }
        if self.at(pos) == b'.' {
            self.a.extend_from_slice(b"0.");
            pos += 1;
        } else {
            while is_digit(self.at(pos)) {
                self.a.push(self.at(pos));
                pos += 1;
            }
            if self.at(pos) == b'.' {
                self.a.push(b'.');
                pos += 1;
            }
        }
        while is_digit(self.at(pos)) {
            self.a.push(self.at(pos));
            pos += 1;
        }
        if self.at(pos) == b'E' || self.at(pos) == b'e' {
            self.a.push(self.at(pos));
            pos += 1;
            if self.at(pos) == b'+' || self.at(pos) == b'-' {
                self.a.push(self.at(pos));
                pos += 1;
            }
            while is_digit(self.at(pos)) {
                self.a.push(self.at(pos));
                pos += 1;
            }
        }
        self.bufpos = pos;
    }

    fn parse_name(&mut self) {
        let mut pos = self.bufpos;
        if is_ident_start(self.at(pos)) {
            while is_ident_char(self.at(pos)) {
                self.a.push(self.at(pos));
                pos += 1;
            }
        }
        self.bufpos = pos;
    }

    pub(super) fn get_tok(&mut self) -> Tok {
        self.a.clear();
        self.skip();
        let result = match self.at(self.bufpos) {
            b'-' | b'.' | b'0'..=b'9' => {
                self.parse_number();
                if self.a.iter().any(|byte| matches!(byte, b'.' | b'e' | b'E')) {
                    Tok::Float
                } else {
                    Tok::Int
                }
            }
            b'"' => self.parse_string(),
            b'[' => {
                self.bufpos += 1;
                Tok::BracketLe
            }
            b'{' => {
                self.bufpos += 1;
                Tok::CurlyLe
            }
            b']' => {
                self.bufpos += 1;
                Tok::BracketRi
            }
            b'}' => {
                self.bufpos += 1;
                Tok::CurlyRi
            }
            b',' => {
                self.bufpos += 1;
                Tok::Comma
            }
            b':' => {
                self.bufpos += 1;
                Tok::Colon
            }
            0 => Tok::Eof,
            byte if is_ident_start(byte) => {
                self.parse_name();
                match self.a.as_slice() {
                    b"null" => Tok::Null,
                    b"true" => Tok::True,
                    b"false" => Tok::False,
                    _ => Tok::Error,
                }
            }
            _ => {
                self.bufpos += 1;
                Tok::Error
            }
        };
        self.tok = result;
        result
    }

    pub(super) fn eat(&mut self, tok: Tok) -> Result<(), String> {
        if self.tok == tok {
            self.get_tok();
            Ok(())
        } else {
            Err(self.error_message(tok_to_str(tok)))
        }
    }
}
