use super::*;

fn tokens(source: &str) -> Vec<(XmlEventKind, Vec<u8>)> {
    let mut parser = XmlParser::new(source.as_bytes(), b"test", XmlParseOptions::html());
    let mut out = Vec::new();
    parser.next();
    while parser.kind != XmlEventKind::Eof {
        out.push((parser.kind, parser.a.clone()));
        parser.next();
    }
    out
}

/// `(kind, a, b)` for every reported token.
fn tokens_with_values(source: &str) -> Vec<(XmlEventKind, Vec<u8>, Vec<u8>)> {
    let mut parser = XmlParser::new(source.as_bytes(), b"test", XmlParseOptions::html());
    let mut out = Vec::new();
    parser.next();
    while parser.kind != XmlEventKind::Eof {
        out.push((parser.kind, parser.a.clone(), parser.b.clone()));
        parser.next();
    }
    out
}

#[test]
fn sticky_name_expected_makes_named_entities_literal() {
    // `<>` makes parseName fail, and `err` stays `errNameExpected` for the
    // rest of the parse; `&eacute;` is then kept as `&` + name.
    let mut parser = XmlParser::new(b"<>Ren&eacute;", b"test", XmlParseOptions::html());
    parser.next();
    assert_eq!(parser.err, XmlErrorKind::NameExpected);
    let mut text = Vec::new();
    let mut kinds = Vec::new();
    while parser.kind != XmlEventKind::Eof {
        kinds.push(parser.kind);
        if parser.kind == XmlEventKind::CharData {
            text.extend_from_slice(&parser.a);
        }
        parser.next();
    }
    // `<>` yields `<` as char data, then an `xmlError` token from the failed
    // `parseName` (`stateError`), then `>Ren` and the literal entity.
    assert_eq!(text, b"<>Ren&eacute");
    assert_eq!(
        kinds,
        vec![
            XmlEventKind::CharData,
            XmlEventKind::Error,
            XmlEventKind::CharData,
            XmlEventKind::CharData,
        ]
    );
}

#[test]
fn named_entity_is_a_token() {
    let events = tokens("&eacute;");
    assert_eq!(events, vec![(XmlEventKind::Entity, b"eacute".to_vec())]);
}

#[test]
fn character_data_events() {
    let events = tokens("a<br/>b");
    assert_eq!(
        events,
        vec![
            (XmlEventKind::CharData, b"a".to_vec()),
            (XmlEventKind::ElementStart, b"br".to_vec()),
            (XmlEventKind::ElementEnd, b"br".to_vec()),
            (XmlEventKind::CharData, b"b".to_vec()),
        ]
    );
}

#[test]
fn attribute_whitespace_is_collapsed() {
    let events = tokens_with_values("<div class=\"a  b\tc\nd\" id=x>");
    assert_eq!(
        events,
        vec![
            (XmlEventKind::ElementOpen, b"div".to_vec(), b"".to_vec()),
            (
                XmlEventKind::Attribute,
                b"class".to_vec(),
                b"a b c d".to_vec()
            ),
            (XmlEventKind::Attribute, b"id".to_vec(), b"x".to_vec()),
            // `a` still holds the last attribute name: `next` does not
            // clear it in the `stateAttr` element-close branch, and neither
            // does the parser (nothing reads it for this token).
            (XmlEventKind::ElementClose, b"id".to_vec(), b"x".to_vec()),
        ]
    );
}

#[test]
fn whitespace_before_a_slash_moves_after_it() {
    // The parser does not flush a pending space before `/`; the
    // next ordinary character flushes it instead.
    let events = tokens_with_values("<a title=\"A /B\" rel=\"A /\" href=\"/x\">");
    assert_eq!(
        events[1],
        (XmlEventKind::Attribute, b"title".to_vec(), b"A/ B".to_vec())
    );
    assert_eq!(
        events[2],
        (XmlEventKind::Attribute, b"rel".to_vec(), b"A/".to_vec())
    );
    assert_eq!(
        events[3],
        (XmlEventKind::Attribute, b"href".to_vec(), b"/x".to_vec())
    );
    // A space after the slash keeps its place.
    let events = tokens_with_values("<a title=\"A/ B\">");
    assert_eq!(
        events[1],
        (XmlEventKind::Attribute, b"title".to_vec(), b"A/ B".to_vec())
    );
}

#[test]
fn empty_attribute_has_an_empty_value() {
    let events = tokens_with_values("<input disabled>");
    assert_eq!(
        events,
        vec![
            (XmlEventKind::ElementOpen, b"input".to_vec(), b"".to_vec()),
            (XmlEventKind::Attribute, b"disabled".to_vec(), b"".to_vec()),
            (
                XmlEventKind::ElementClose,
                b"disabled".to_vec(),
                b"".to_vec()
            ),
        ]
    );
}

#[test]
fn unterminated_attribute_value_is_an_error() {
    let mut parser = XmlParser::new(b"<a href=\"x>", b"test", XmlParseOptions::html());
    parser.next();
    assert_eq!(parser.kind, XmlEventKind::ElementOpen);
    parser.next();
    assert_eq!(parser.kind, XmlEventKind::Attribute);
    assert_eq!(parser.err, XmlErrorKind::QuoteExpected);
}

#[test]
fn comment_and_cdata() {
    let events = tokens("<!-- hi --><![CDATA[x]]>");
    assert_eq!(
        events,
        vec![
            (XmlEventKind::Comment, b" hi ".to_vec()),
            (XmlEventKind::CData, b"x".to_vec()),
        ]
    );
}

#[test]
fn numeric_entity_becomes_char_data() {
    let events = tokens("&#233;");
    assert_eq!(
        events,
        vec![(XmlEventKind::CharData, "é".as_bytes().to_vec())]
    );
}
