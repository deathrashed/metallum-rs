//! A lenient XML/HTML event parser. Derived from MIT-licensed code; see
//! `THIRD_PARTY_LICENSES`.
//!
//! `parsexml` reads through `lexbase.BaseLexer`, which compacts its 8 KiB buffer
//! at newlines and `/` and keeps a `'\0'` end marker. Nothing in the scanner
//! depends on where those refills happen (they only decide how much text is in
//! memory), so the port parses the whole input at once: every read past the end
//! of the data answers `'\0'`, exactly like the end marker. `handleCR`,
//! `handleLF` and `handleRefillChar` still advance the way `lexbase` does.
//!
//! Everything is byte oriented: `a`/`b`/`c` are `Vec<u8>`.

#![expect(dead_code, reason = "some accessors are only used by tests")]

mod tags;
mod tokens;

/// `lexbase.EndOfFile`
const EOF: u8 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XmlEventKind {
    Error,
    Eof,
    CharData,
    Whitespace,
    Comment,
    Pi,
    ElementStart,
    ElementEnd,
    ElementOpen,
    Attribute,
    ElementClose,
    CData,
    Entity,
    Special,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XmlErrorKind {
    None,
    EndOfCDataExpected,
    NameExpected,
    SemicolonExpected,
    QmGtExpected,
    GtExpected,
    EqExpected,
    QuoteExpected,
    EndOfCommentExpected,
    AttributeValueExpected,
}

impl XmlErrorKind {
    /// `parsexml.errorMessages`
    pub fn message(self) -> &'static str {
        match self {
            XmlErrorKind::None => "no error",
            XmlErrorKind::EndOfCDataExpected => "']]>' expected",
            XmlErrorKind::NameExpected => "name expected",
            XmlErrorKind::SemicolonExpected => "';' expected",
            XmlErrorKind::QmGtExpected => "'?>' expected",
            XmlErrorKind::GtExpected => "'>' expected",
            XmlErrorKind::EqExpected => "'=' expected",
            XmlErrorKind::QuoteExpected => "'\"' or \"'\" expected",
            XmlErrorKind::EndOfCommentExpected => "'-->' expected",
            XmlErrorKind::AttributeValueExpected => "attribute value expected",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParserState {
    Start,
    Normal,
    CharData,
    Attr,
    EmptyElementTag,
    Error,
}

/// `XmlParseOption`
#[derive(Clone, Copy, Debug, Default)]
pub struct XmlParseOptions {
    pub report_whitespace: bool,
    pub report_comments: bool,
    pub allow_unquoted_attribs: bool,
    pub allow_empty_attribs: bool,
}

impl XmlParseOptions {
    /// The set `parseHtml` opens the parser with.
    pub fn html() -> Self {
        XmlParseOptions {
            report_whitespace: true,
            report_comments: true,
            allow_unquoted_attribs: true,
            allow_empty_attribs: true,
        }
    }
}

/// `parsexml.XmlParser` (the `BaseLexer` fields collapsed to `buf`/`bufpos`).
pub struct XmlParser {
    pub buf: Vec<u8>,
    pub bufpos: usize,
    pub line_number: usize,
    line_start: usize,
    /// `my.a`: char data, element/attribute name, comment, CDATA, PI name.
    pub a: Vec<u8>,
    /// `my.b`: attribute value, PI rest.
    pub b: Vec<u8>,
    /// `my.c`: an element name saved while attributes are parsed.
    c: Vec<u8>,
    pub kind: XmlEventKind,
    /// Sticky: once set, only `mark_error` and the benign `';'` error change it.
    pub err: XmlErrorKind,
    pub state: ParserState,
    c_is_empty: bool,
    options: XmlParseOptions,
    filename: Vec<u8>,
}

fn is_name_start_char(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b':' || c >= 0x80
}

fn is_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b':' | 0x80..=0xFF)
}

/// `parseAttribute`'s `disallowedChars` for an unquoted value. Note that
/// `'\L'`/`'\l'` are both LF and `'\F'`/`'\f'` both form feed; CR is allowed.
fn disallowed_in_unquoted(c: u8) -> bool {
    matches!(
        c,
        b'"' | b'\'' | b'`' | b'=' | b'<' | b'>' | b' ' | 0 | b'\t' | 0x0A | 0x0C
    )
}

impl XmlParser {
    /// `open(my, input, filename, options)`: reads the whole stream, then
    /// `skipUtf8Bom`.
    pub fn new(input: &[u8], filename: &[u8], options: XmlParseOptions) -> Self {
        let mut buf = input.to_vec();
        buf.push(EOF);
        let bom = buf.len() >= 3 && buf[0] == 0xEF && buf[1] == 0xBB && buf[2] == 0xBF;
        let start = if bom { 3 } else { 0 };
        XmlParser {
            buf,
            bufpos: start,
            line_number: 1,
            line_start: start,
            a: Vec::new(),
            b: Vec::new(),
            c: Vec::new(),
            kind: XmlEventKind::Error,
            err: XmlErrorKind::None,
            state: ParserState::Start,
            c_is_empty: true,
            options,
            filename: filename.to_vec(),
        }
    }

    /// `my.buf[pos]`, `'\0'` past the end of the data.
    fn at(&self, pos: usize) -> u8 {
        self.buf.get(pos).copied().unwrap_or(EOF)
    }

    /// `my.buf[start..start+pattern.len()] == pattern`
    fn matches_at(&self, start: usize, pattern: &[u8]) -> bool {
        pattern
            .iter()
            .enumerate()
            .all(|(offset, byte)| self.at(start + offset) == *byte)
    }

    fn mark_error(&mut self, kind: XmlErrorKind) {
        self.err = kind;
        self.state = ParserState::Error;
    }

    /// `lexbase.handleCR`: skip the CR and a following LF.
    fn handle_cr(&mut self, pos: usize) -> usize {
        self.line_number += 1;
        let mut result = pos + 1;
        if self.at(result) == b'\n' {
            result += 1;
        }
        self.line_start = result;
        result
    }

    /// `lexbase.handleLF`: skip the LF only (a CRLF is handled by `handle_cr`).
    fn handle_lf(&mut self, pos: usize) -> usize {
        self.line_number += 1;
        let result = pos + 1;
        self.line_start = result;
        result
    }

    /// `lexbase.handleRefillChar`: continue after `/`.
    fn handle_refill_char(&mut self, pos: usize) -> usize {
        pos + 1
    }

    /// `getColNumber`
    pub fn get_column(&self) -> usize {
        self.bufpos.abs_diff(self.line_start)
    }

    /// `errorMsg`, as a byte string.
    pub fn error_msg(&self) -> Vec<u8> {
        self.error_msg_with(self.err.message().as_bytes())
    }

    /// `errorMsg(my, msg)`
    pub fn error_msg_with(&self, msg: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.filename.len() + msg.len() + 16);
        out.extend_from_slice(&self.filename);
        out.push(b'(');
        out.extend_from_slice(self.line_number.to_string().as_bytes());
        out.extend_from_slice(b", ");
        out.extend_from_slice(self.get_column().to_string().as_bytes());
        out.extend_from_slice(b") Error: ");
        out.extend_from_slice(msg);
        out
    }

    /// `errorMsgExpected(my, tag)` → `"<tag> expected"`.
    pub fn error_msg_expected(&self, tag: &[u8]) -> Vec<u8> {
        let mut msg = Vec::with_capacity(tag.len() + 16);
        msg.push(b'<');
        msg.extend_from_slice(tag);
        msg.extend_from_slice(b"> expected");
        self.error_msg_with(&msg)
    }

    // the token scanners live in `xml_parse/tokens.rs` to keep files small
    fn get_tok(&mut self) {
        loop {
            self.raw_get_tok();
            match self.kind {
                XmlEventKind::Comment => {
                    if self.options.report_comments {
                        break;
                    }
                }
                XmlEventKind::Whitespace => {
                    // whitespace within character data is part of it, otherwise
                    // it only separates markup (bug #25462)
                    if self.options.report_whitespace || self.state == ParserState::CharData {
                        break;
                    }
                }
                _ => break,
            }
        }
    }

    fn track_char_data(&mut self) {
        // the parser is within character data when the last token, whitespace
        // and comments aside, was character data or an entity reference: a
        // comment interrupts character data but does not end it
        if matches!(self.state, ParserState::Normal | ParserState::CharData) {
            match self.kind {
                XmlEventKind::CharData | XmlEventKind::Entity => {
                    self.state = ParserState::CharData;
                }
                XmlEventKind::Comment | XmlEventKind::Whitespace => {}
                _ => self.state = ParserState::Normal,
            }
        }
    }

    /// `parsexml.next`
    pub fn next(&mut self) {
        match self.state {
            ParserState::Normal | ParserState::CharData => {
                self.get_tok();
                self.track_char_data();
            }
            ParserState::Start => {
                self.state = ParserState::Normal;
                self.get_tok();
                if self.kind == XmlEventKind::Pi && self.a.as_slice() == b"xml" {
                    // just skip the first `<?xml >` processing instruction
                    self.get_tok();
                }
                self.track_char_data();
            }
            ParserState::Attr => {
                // parse an attribute key-value pair:
                if self.at(self.bufpos) == b'>' {
                    self.kind = XmlEventKind::ElementClose;
                    self.bufpos += 1;
                    self.state = ParserState::Normal;
                } else if self.at(self.bufpos) == b'/' {
                    self.bufpos = self.handle_refill_char(self.bufpos);
                    if self.at(self.bufpos) == b'>' {
                        self.kind = XmlEventKind::ElementClose;
                        self.bufpos += 1;
                        self.state = ParserState::EmptyElementTag;
                    } else {
                        self.mark_error(XmlErrorKind::GtExpected);
                    }
                } else {
                    self.parse_attribute();
                    // state remains the same
                }
            }
            ParserState::EmptyElementTag => {
                self.state = ParserState::Normal;
                self.kind = XmlEventKind::ElementEnd;
                if !self.c_is_empty {
                    self.a = self.c.clone();
                }
            }
            ParserState::Error => {
                self.kind = XmlEventKind::Error;
                self.state = ParserState::Normal;
            }
        }
    }

    /// The current token's char data / name / value (`rawData` / `rawData2`).
    pub fn raw_data(&self) -> &[u8] {
        &self.a
    }

    pub fn raw_data2(&self) -> &[u8] {
        &self.b
    }
}

#[cfg(test)]
mod tests;
