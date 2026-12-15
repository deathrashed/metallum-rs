//! Tag, end tag, attribute, name, entity and whitespace scanners.
//!
//! `pub(super)` because `xml_parse` and its other child modules call these;
//! as a child module it sees `XmlParser`'s private fields.

use super::*;

impl XmlParser {
    /// `parseWhitespace(my, skip)`
    pub(super) fn parse_whitespace(&mut self, skip: bool) {
        let mut pos = self.bufpos;
        loop {
            match self.at(pos) {
                b' ' | b'\t' => {
                    if !skip {
                        self.a.push(self.at(pos));
                    }
                    pos += 1;
                }
                // the specification says that CR-LF, CR are to be transformed to LF
                b'\r' => {
                    pos = self.handle_cr(pos);
                    if !skip {
                        self.a.push(b'\n');
                    }
                }
                b'\n' => {
                    pos = self.handle_lf(pos);
                    if !skip {
                        self.a.push(b'\n');
                    }
                }
                _ => break,
            }
        }
        self.bufpos = pos;
    }

    /// `parseName(my, dest)`: the bytes it would have appended to `dest`.
    pub(super) fn parse_name(&mut self) -> Vec<u8> {
        let mut name = Vec::new();
        let mut pos = self.bufpos;
        if !is_name_start_char(self.at(pos)) {
            self.mark_error(XmlErrorKind::NameExpected);
            return name;
        }
        loop {
            name.push(self.at(pos));
            pos += 1;
            if !is_name_char(self.at(pos)) {
                break;
            }
        }
        self.bufpos = pos;
        name
    }

    /// `parseEntity(my, dest)`: the bytes it would have appended to `dest`.
    /// Sets `self.kind` (which a caller may have to restore).
    pub(super) fn parse_entity(&mut self) -> Vec<u8> {
        let mut dest = Vec::new();
        let mut pos = self.bufpos + 1;
        self.kind = XmlEventKind::CharData;
        if self.at(pos) == b'#' {
            const MAX_CODE_POINT: i64 = 0x10FFFF;
            let mut r: i64 = 0;
            pos += 1;
            if self.at(pos) == b'x' {
                pos += 1;
                loop {
                    let digit = match self.at(pos) {
                        c @ b'0'..=b'9' => i64::from(c - b'0'),
                        c @ b'a'..=b'f' => i64::from(c - b'a') + 10,
                        c @ b'A'..=b'F' => i64::from(c - b'A') + 10,
                        _ => break,
                    };
                    // saturate so that overlong numbers cannot overflow
                    if r <= MAX_CODE_POINT {
                        r = (r << 4) | digit;
                    }
                    pos += 1;
                }
            } else {
                while self.at(pos).is_ascii_digit() {
                    if r <= MAX_CODE_POINT {
                        r = r * 10 + i64::from(self.at(pos) - b'0');
                    }
                    pos += 1;
                }
            }
            if !(0..=MAX_CODE_POINT).contains(&r) || (0xD800..=0xDFFF).contains(&r) {
                // not a Unicode scalar value: use the replacement character
                r = 0xFFFD;
            }
            let mut encoded = Vec::with_capacity(4);
            crate::port::entity::push_utf8(&mut encoded, r as u32);
            dest.extend_from_slice(&encoded);
        } else if self.at(pos) == b'l' && self.at(pos + 1) == b't' && self.at(pos + 2) == b';' {
            dest.push(b'<');
            pos += 2;
        } else if self.at(pos) == b'g' && self.at(pos + 1) == b't' && self.at(pos + 2) == b';' {
            dest.push(b'>');
            pos += 2;
        } else if self.at(pos) == b'a'
            && self.at(pos + 1) == b'm'
            && self.at(pos + 2) == b'p'
            && self.at(pos + 3) == b';'
        {
            dest.push(b'&');
            pos += 3;
        } else if self.at(pos) == b'a'
            && self.at(pos + 1) == b'p'
            && self.at(pos + 2) == b'o'
            && self.at(pos + 3) == b's'
            && self.at(pos + 4) == b';'
        {
            dest.push(b'\'');
            pos += 4;
        } else if self.at(pos) == b'q'
            && self.at(pos + 1) == b'u'
            && self.at(pos + 2) == b'o'
            && self.at(pos + 3) == b't'
            && self.at(pos + 4) == b';'
        {
            dest.push(b'"');
            pos += 4;
        } else {
            self.bufpos = pos;
            let mut name = self.parse_name();
            pos = self.bufpos;
            if self.err != XmlErrorKind::NameExpected && self.at(pos) == b';' {
                self.kind = XmlEventKind::Entity;
            } else {
                dest.push(b'&');
            }
            dest.append(&mut name);
        }
        if self.at(pos) == b';' {
            pos += 1;
        } else {
            self.err = XmlErrorKind::SemicolonExpected;
            // do not overwrite `state` here, it's a benign error
        }
        self.bufpos = pos;
        dest
    }

    /// `parseTag(my)`: `<name` plus, when a name follows, the attribute state.
    pub(super) fn parse_tag(&mut self) {
        self.bufpos += 1;
        let name = self.parse_name();
        self.a.extend_from_slice(&name);
        // if we have no name, do not interpret the '<':
        if self.a.is_empty() {
            self.kind = XmlEventKind::CharData;
            self.a.push(b'<');
            return;
        }
        self.parse_whitespace(true);
        if is_name_start_char(self.at(self.bufpos)) {
            // an attribute follows:
            self.kind = XmlEventKind::ElementOpen;
            self.state = ParserState::Attr;
            self.c = self.a.clone(); // save for later
            self.c_is_empty = false;
        } else {
            self.kind = XmlEventKind::ElementStart;
            let slash = self.at(self.bufpos) == b'/';
            if slash {
                self.bufpos = self.handle_refill_char(self.bufpos);
            }
            if slash && self.at(self.bufpos) == b'>' {
                self.bufpos += 1;
                self.state = ParserState::EmptyElementTag;
                self.c.clear();
                self.c_is_empty = true;
            } else if self.at(self.bufpos) == b'>' {
                self.bufpos += 1;
            } else {
                self.mark_error(XmlErrorKind::GtExpected);
            }
        }
    }

    /// `parseEndTag(my)`: `</name>`.
    pub(super) fn parse_end_tag(&mut self) {
        self.bufpos = self.handle_refill_char(self.bufpos + 1);
        let name = self.parse_name();
        self.a.extend_from_slice(&name);
        self.parse_whitespace(true);
        if self.at(self.bufpos) == b'>' {
            self.bufpos += 1;
        } else {
            self.mark_error(XmlErrorKind::GtExpected);
        }
        self.kind = XmlEventKind::ElementEnd;
    }

    /// `parseAttribute(my)`: `key = value`, quoted or unquoted, or an empty
    /// attribute; `self.a` is the key and `self.b` the value.
    pub(super) fn parse_attribute(&mut self) {
        self.kind = XmlEventKind::Attribute;
        self.a.clear();
        self.b.clear();
        let name = self.parse_name();
        self.a.extend_from_slice(&name);
        // if we have no name, we have '<tag attr= key %&$$%':
        if self.a.is_empty() {
            self.mark_error(XmlErrorKind::GtExpected);
            return;
        }

        let start_pos = self.bufpos;
        self.parse_whitespace(true);
        if self.at(self.bufpos) != b'=' {
            if !self.options.allow_empty_attribs
                || (self.at(self.bufpos) != b'>' && self.bufpos == start_pos)
            {
                self.mark_error(XmlErrorKind::EqExpected);
            }
            return;
        }

        self.bufpos += 1;
        self.parse_whitespace(true);

        let mut pos = self.bufpos;
        if self.at(pos) == b'\'' || self.at(pos) == b'"' {
            let quote = self.at(pos);
            let mut pending_space = false;
            pos += 1;
            loop {
                match self.at(pos) {
                    EOF => {
                        self.mark_error(XmlErrorKind::QuoteExpected);
                        break;
                    }
                    b'&' => {
                        if pending_space {
                            self.b.push(b' ');
                            pending_space = false;
                        }
                        self.bufpos = pos;
                        let entity = self.parse_entity();
                        self.b.extend_from_slice(&entity);
                        // parseEntity overwrites my.kind!
                        self.kind = XmlEventKind::Attribute;
                        pos = self.bufpos;
                    }
                    b' ' | b'\t' => {
                        pending_space = true;
                        pos += 1;
                    }
                    b'\r' => {
                        pos = self.handle_cr(pos);
                        pending_space = true;
                    }
                    b'\n' => {
                        pos = self.handle_lf(pos);
                        pending_space = true;
                    }
                    b'/' => {
                        // The parser moves a pending space past the
                        // slash instead of flushing it first: `A /B` parses as
                        // `A/ B`. The pixel-level intent is a report title
                        // like "Slowly We Rot/ Cause of Death", so keep it.
                        pos = self.handle_refill_char(pos);
                        self.b.push(b'/');
                    }
                    other => {
                        if other == quote {
                            pos += 1;
                            break;
                        }
                        if pending_space {
                            self.b.push(b' ');
                            pending_space = false;
                        }
                        self.b.push(other);
                        pos += 1;
                    }
                }
            }
        } else if self.options.allow_unquoted_attribs {
            let start_pos = pos;
            loop {
                let c = self.at(pos);
                if disallowed_in_unquoted(c) {
                    break;
                }
                if c == b'&' {
                    self.bufpos = pos;
                    let entity = self.parse_entity();
                    self.b.extend_from_slice(&entity);
                    // parseEntity overwrites my.kind!
                    self.kind = XmlEventKind::Attribute;
                    pos = self.bufpos;
                } else if c == b'/' {
                    pos = self.handle_refill_char(pos);
                    self.b.push(b'/');
                } else {
                    self.b.push(c);
                    pos += 1;
                }
            }
            if pos == start_pos {
                self.mark_error(XmlErrorKind::AttributeValueExpected);
            }
        } else {
            self.mark_error(XmlErrorKind::QuoteExpected);
            // error corrections: guess what was meant
            while self.at(pos) != b'>' && self.at(pos) > b' ' {
                self.b.push(self.at(pos));
                if self.at(pos) == b'/' {
                    pos = self.handle_refill_char(pos);
                } else {
                    pos += 1;
                }
            }
        }
        self.bufpos = pos;
        self.parse_whitespace(true);
    }
}
