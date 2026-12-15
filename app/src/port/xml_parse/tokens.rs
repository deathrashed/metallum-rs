//! Text-ish token scanners: comments, CDATA, PIs, specials, char data and `rawGetTok`.
//!
//! `pub(super)` because `xml_parse` and its other child modules call these;
//! as a child module it sees `XmlParser`'s private fields.

use super::*;

impl XmlParser {
    /// `parseCDATA(my)`
    pub(super) fn parse_cdata(&mut self) {
        let mut pos = self.bufpos + "<![CDATA[".len();
        loop {
            match self.at(pos) {
                b']' => {
                    if self.at(pos + 1) == b']' && self.at(pos + 2) == b'>' {
                        pos += 3;
                        break;
                    }
                    self.a.push(b']');
                    pos += 1;
                }
                EOF => {
                    self.mark_error(XmlErrorKind::EndOfCDataExpected);
                    break;
                }
                b'\r' => {
                    pos = self.handle_cr(pos);
                    self.a.push(b'\n');
                }
                b'\n' => {
                    pos = self.handle_lf(pos);
                    self.a.push(b'\n');
                }
                b'/' => {
                    pos = self.handle_refill_char(pos);
                    self.a.push(b'/');
                }
                other => {
                    self.a.push(other);
                    pos += 1;
                }
            }
        }
        self.bufpos = pos;
        self.kind = XmlEventKind::CData;
    }

    /// `parseComment(my)`
    pub(super) fn parse_comment(&mut self) {
        let report = self.options.report_comments;
        let mut pos = self.bufpos + "<!--".len();
        loop {
            match self.at(pos) {
                b'-' => {
                    if self.at(pos + 1) == b'-' && self.at(pos + 2) == b'>' {
                        pos += 3;
                        break;
                    }
                    if report {
                        self.a.push(b'-');
                    }
                    pos += 1;
                }
                EOF => {
                    self.mark_error(XmlErrorKind::EndOfCommentExpected);
                    break;
                }
                b'\r' => {
                    pos = self.handle_cr(pos);
                    if report {
                        self.a.push(b'\n');
                    }
                }
                b'\n' => {
                    pos = self.handle_lf(pos);
                    if report {
                        self.a.push(b'\n');
                    }
                }
                b'/' => {
                    pos = self.handle_refill_char(pos);
                    if report {
                        self.a.push(b'/');
                    }
                }
                other => {
                    if report {
                        self.a.push(other);
                    }
                    pos += 1;
                }
            }
        }
        self.bufpos = pos;
        self.kind = XmlEventKind::Comment;
    }

    /// `parsePI(my)`; `self.a` holds the name, `self.b` the rest.
    pub(super) fn parse_pi(&mut self) {
        self.bufpos += "<?".len();
        let name = self.parse_name();
        self.a.extend_from_slice(&name);
        let mut pos = self.bufpos;
        self.b.clear();
        loop {
            match self.at(pos) {
                EOF => {
                    self.mark_error(XmlErrorKind::QmGtExpected);
                    break;
                }
                b'?' => {
                    if self.at(pos + 1) == b'>' {
                        pos += 2;
                        break;
                    }
                    self.b.push(b'?');
                    pos += 1;
                }
                b'\r' => {
                    pos = self.handle_cr(pos);
                    self.b.push(b'\n');
                }
                b'\n' => {
                    pos = self.handle_lf(pos);
                    self.b.push(b'\n');
                }
                b'/' => {
                    pos = self.handle_refill_char(pos);
                    self.b.push(b'/');
                }
                other => {
                    self.b.push(other);
                    pos += 1;
                }
            }
        }
        self.bufpos = pos;
        self.kind = XmlEventKind::Pi;
    }

    /// `parseSpecial(my)`: things that start with `<!`
    pub(super) fn parse_special(&mut self) {
        let mut pos = self.bufpos + 2;
        let mut opentags: i32 = 0;
        loop {
            match self.at(pos) {
                EOF => {
                    self.mark_error(XmlErrorKind::GtExpected);
                    break;
                }
                b'<' => {
                    opentags += 1;
                    pos += 1;
                    self.a.push(b'<');
                }
                b'>' => {
                    if opentags <= 0 {
                        pos += 1;
                        break;
                    }
                    opentags -= 1;
                    pos += 1;
                    self.a.push(b'>');
                }
                b'\r' => {
                    pos = self.handle_cr(pos);
                    self.a.push(b'\n');
                }
                b'\n' => {
                    pos = self.handle_lf(pos);
                    self.a.push(b'\n');
                }
                b'/' => {
                    pos = self.handle_refill_char(pos);
                    self.a.push(b'/');
                }
                other => {
                    self.a.push(other);
                    pos += 1;
                }
            }
        }
        self.bufpos = pos;
        self.kind = XmlEventKind::Special;
    }

    /// `parseCharData(my)`
    pub(super) fn parse_char_data(&mut self) {
        let mut pos = self.bufpos;
        loop {
            match self.at(pos) {
                EOF | b'<' | b'&' => break,
                // the specification says that CR-LF, CR are to be transformed to LF
                b'\r' => {
                    pos = self.handle_cr(pos);
                    self.a.push(b'\n');
                }
                b'\n' => {
                    pos = self.handle_lf(pos);
                    self.a.push(b'\n');
                }
                b'/' => {
                    pos = self.handle_refill_char(pos);
                    self.a.push(b'/');
                }
                other => {
                    self.a.push(other);
                    pos += 1;
                }
            }
        }
        self.bufpos = pos;
        self.kind = XmlEventKind::CharData;
    }

    /// `rawGetTok(my)`: one token, no filtering.
    pub(super) fn raw_get_tok(&mut self) {
        self.kind = XmlEventKind::Error;
        self.a.clear();
        let pos = self.bufpos;
        match self.at(pos) {
            b'<' => match self.at(pos + 1) {
                b'/' => self.parse_end_tag(),
                b'!' => {
                    if self.matches_at(pos + 2, b"[CDATA[") {
                        self.parse_cdata();
                    } else if self.at(pos + 2) == b'-' && self.at(pos + 3) == b'-' {
                        self.parse_comment();
                    } else {
                        self.parse_special();
                    }
                }
                b'?' => self.parse_pi(),
                _ => self.parse_tag(),
            },
            b' ' | b'\t' | b'\r' | b'\n' => {
                self.parse_whitespace(false);
                self.kind = XmlEventKind::Whitespace;
            }
            EOF => self.kind = XmlEventKind::Eof,
            b'&' => {
                let entity = self.parse_entity();
                self.a.extend_from_slice(&entity);
            }
            _ => self.parse_char_data(),
        }
        debug_assert_ne!(self.kind, XmlEventKind::Error);
    }
}
