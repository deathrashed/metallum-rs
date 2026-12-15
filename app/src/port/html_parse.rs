//! HTML tree construction: `parseHtml`, `parse`,
//! `untilElementEnd` and `expected`, on top of [`crate::port::xml_parse`].
//!
//! The parser is opened exactly as `parseHtml` does it
//! (`reportComments`, `reportWhitespace`, `allowUnquotedAttribs`,
//! `allowEmptyAttribs`), skips a leading `<!…>` (the doctype), builds a
//! synthetic `document` element, and unwraps it when it ends up with a single
//! child. Errors are collected as byte strings ; nothing
//! here prints them.

use crate::port::entity::entity_to_utf8;
use crate::port::html_tags::{HtmlTag, cmp_ignore_case, html_tag, is_single_tag, to_lower_ascii};
use crate::port::xml_node::{Bytes, XmlNode};
use crate::port::xml_parse::{XmlEventKind, XmlParseOptions, XmlParser};

/// `parseHtml(s, filename, errors)`.
pub fn parse_html_with_errors(body: &[u8], filename: &[u8], errors: &mut Vec<Bytes>) -> XmlNode {
    let mut x = XmlParser::new(body, filename, XmlParseOptions::html());
    x.next();
    // skip the DOCTYPE:
    if x.kind == XmlEventKind::Special {
        x.next();
    }

    let mut root = XmlNode::element(b"document".to_vec());
    add_node(&mut root, parse(&mut x, errors));
    while x.kind != XmlEventKind::Eof {
        // little hack to see if we made any progress
        let old_pos = x.bufpos;
        add_node(&mut root, parse(&mut x, errors));
        if x.bufpos == old_pos {
            // force progress!
            x.next();
        }
    }
    if root.len() == 1
        && let Some(only) = root.take_child(0)
    {
        return only;
    }
    root
}

/// `parseHtml(s)`: errors ignored, filename `unknown_html_doc`.
pub fn parse_html(body: &[u8]) -> XmlNode {
    let mut errors = Vec::new();
    parse_html_with_errors(body, b"unknown_html_doc", &mut errors)
}

/// `addNode`
fn add_node(father: &mut XmlNode, son: Option<XmlNode>) {
    if let Some(node) = son {
        father.add(node);
    }
}

/// `expected(x, n)` → `"</tag> expected"` in `errorMsg`'s format.
fn expected(x: &XmlParser, tag: &[u8]) -> Bytes {
    let mut message = Vec::with_capacity(tag.len() + 16);
    message.extend_from_slice(b"</");
    message.extend_from_slice(tag);
    message.extend_from_slice(b"> expected");
    x.error_msg_with(&message)
}

fn element_tag(node: &XmlNode) -> Bytes {
    node.tag().to_vec()
}

/// `untilElementEnd(x, result, errors)`
fn until_element_end(x: &mut XmlParser, result: &mut XmlNode, errors: &mut Vec<Bytes>) {
    let tag = element_tag(result);
    let result_tag = html_tag(&tag);
    // we parsed e.g. `<br>` and don't really expect a `</br>`:
    if is_single_tag(result_tag)
        && (x.kind != XmlEventKind::ElementEnd || !cmp_ignore_case(x.raw_data(), &tag))
    {
        return;
    }
    loop {
        match x.kind {
            XmlEventKind::ElementStart | XmlEventKind::ElementOpen => {
                let child_tag = html_tag(x.raw_data());
                let stop = match result_tag {
                    // some tags are common to have no `</end>`, like `<li>` but
                    // allow `<p>` in `<dd>`, `<dt>` and `<li>` in next case
                    HtmlTag::P | HtmlTag::Input | HtmlTag::Option => matches!(
                        child_tag,
                        HtmlTag::Li
                            | HtmlTag::P
                            | HtmlTag::Dt
                            | HtmlTag::Dd
                            | HtmlTag::Input
                            | HtmlTag::Option
                    ),
                    HtmlTag::Dd | HtmlTag::Dt | HtmlTag::Li => matches!(
                        child_tag,
                        HtmlTag::Li | HtmlTag::Dt | HtmlTag::Dd | HtmlTag::Input | HtmlTag::Option
                    ),
                    HtmlTag::Td | HtmlTag::Th => matches!(
                        child_tag,
                        HtmlTag::Tr | HtmlTag::Td | HtmlTag::Th | HtmlTag::Tfoot | HtmlTag::Thead
                    ),
                    HtmlTag::Tr => child_tag == HtmlTag::Tr,
                    HtmlTag::Optgroup => {
                        matches!(child_tag, HtmlTag::Option | HtmlTag::Optgroup)
                    }
                    _ => false,
                };
                if stop {
                    errors.push(expected(x, &tag));
                    break;
                }
                add_node(result, parse(x, errors));
            }
            XmlEventKind::ElementEnd => {
                if !cmp_ignore_case(x.raw_data(), &tag) {
                    errors.push(expected(x, &tag));
                    // this seems to do better match error corrections in browsers:
                    while matches!(x.kind, XmlEventKind::ElementEnd | XmlEventKind::Whitespace) {
                        if x.kind == XmlEventKind::ElementEnd && cmp_ignore_case(x.raw_data(), &tag)
                        {
                            break;
                        }
                        x.next();
                    }
                }
                x.next();
                break;
            }
            XmlEventKind::Eof => {
                errors.push(expected(x, &tag));
                break;
            }
            _ => add_node(result, parse(x, errors)),
        }
    }
}

/// `parse(x, errors)`; `None` is a missing node, which `addNode` drops.
fn parse(x: &mut XmlParser, errors: &mut Vec<Bytes>) -> Option<XmlNode> {
    match x.kind {
        XmlEventKind::Comment => {
            let node = XmlNode::comment(x.raw_data().to_vec());
            x.next();
            Some(node)
        }
        XmlEventKind::CharData | XmlEventKind::Whitespace => {
            let node = XmlNode::text(x.raw_data().to_vec());
            x.next();
            Some(node)
        }
        // we just ignore processing instructions for now
        XmlEventKind::Pi | XmlEventKind::Special => {
            x.next();
            None
        }
        XmlEventKind::Error => {
            errors.push(x.error_msg());
            x.next();
            None
        }
        XmlEventKind::ElementStart => {
            let mut node = XmlNode::element(to_lower_ascii(x.raw_data()));
            x.next();
            until_element_end(x, &mut node, errors);
            Some(node)
        }
        XmlEventKind::ElementEnd => {
            let mut message = b"unexpected ending tag: ".to_vec();
            message.extend_from_slice(x.raw_data());
            // note: no `next` here; `parseHtml`'s force-progress loop handles it
            errors.push(x.error_msg_with(&message));
            None
        }
        XmlEventKind::ElementOpen => {
            let mut node = XmlNode::element(to_lower_ascii(x.raw_data()));
            x.next();
            // `result.attrs = newStringTable()`: the node starts with an empty
            // table, so there is nothing to replace.
            loop {
                match x.kind {
                    XmlEventKind::Attribute => {
                        node.set_attr(x.raw_data().to_vec(), x.raw_data2().to_vec());
                        x.next();
                    }
                    XmlEventKind::ElementClose => {
                        x.next();
                        break;
                    }
                    XmlEventKind::Error => {
                        errors.push(x.error_msg());
                        x.next();
                        break;
                    }
                    _ => {
                        errors.push(x.error_msg_with(b"'>' expected"));
                        x.next();
                        break;
                    }
                }
            }
            until_element_end(x, &mut node, errors);
            Some(node)
        }
        XmlEventKind::Attribute | XmlEventKind::ElementClose => {
            errors.push(x.error_msg_with(b"<some_tag> expected"));
            x.next();
            None
        }
        XmlEventKind::CData => {
            let node = XmlNode::cdata(x.raw_data().to_vec());
            x.next();
            Some(node)
        }
        XmlEventKind::Entity => {
            let decoded = entity_to_utf8(x.raw_data());
            let node = if decoded.is_empty() {
                None
            } else {
                Some(XmlNode::text(decoded))
            };
            x.next();
            node
        }
        XmlEventKind::Eof => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(node: &XmlNode) -> String {
        String::from_utf8_lossy(&node.inner_text()).into_owned()
    }

    fn tags(node: &XmlNode) -> Vec<String> {
        node.elements()
            .map(|element| String::from_utf8_lossy(element.tag()).into_owned())
            .collect()
    }

    #[test]
    fn named_entities_are_decoded() {
        let tree = parse_html(b"<p>Ren&eacute; Miville</p>");
        assert_eq!(text_of(&tree), "René Miville");
    }

    #[test]
    fn sticky_name_expected_leaves_the_entity_literal() {
        // `<>` sets errNameExpected; it is sticky, so `&eacute;` is not a token
        // and ends up literally (`&` + name, with the `;` eaten).
        let tree = parse_html(b"<>Ren&eacute; Miville");
        assert_eq!(text_of(&tree), "<>Ren&eacute Miville");
    }

    #[test]
    fn attribute_whitespace_collapses() {
        let tree = parse_html(b"<div class=\"a  b\tc\nd\" title=x>");
        assert_eq!(
            tree.attr(b"class").map(|value| value.as_slice()),
            Some(b"a b c d".as_slice())
        );
        assert_eq!(
            tree.attr(b"title").map(|value| value.as_slice()),
            Some(b"x".as_slice())
        );
    }

    #[test]
    fn last_duplicate_attribute_wins() {
        let tree = parse_html(b"<div class=\"a\" class=\"b\">");
        assert_eq!(tree.attrs_len(), 1);
        assert_eq!(
            tree.attr(b"class").map(|value| value.as_slice()),
            Some(b"b".as_slice())
        );
    }

    #[test]
    fn empty_attribute_has_no_value() {
        let tree = parse_html(b"<input disabled>");
        assert_eq!(tree.attrs_len(), 1);
        assert_eq!(
            tree.attr(b"disabled").map(|value| value.as_slice()),
            Some(b"".as_slice())
        );
    }

    #[test]
    fn comments_and_cdata_become_nodes_but_only_text_and_cdata_count() {
        let tree = parse_html(b"<p>x<!--c-->y<![CDATA[z]]></p>");
        assert_eq!(
            tree.children()
                .iter()
                .map(|child| child.kind())
                .collect::<Vec<_>>(),
            vec![
                crate::port::xml_node::XmlNodeKind::Text,
                crate::port::xml_node::XmlNodeKind::Comment,
                crate::port::xml_node::XmlNodeKind::Text,
                crate::port::xml_node::XmlNodeKind::CData,
            ]
        );
        // `innerText` counts text and entities only; CDATA is a sibling node
        assert_eq!(text_of(&tree), "xy");
        assert_eq!(
            tree.children()[3].text_bytes(),
            b"z",
            "the CDATA node keeps its bytes"
        );
    }

    #[test]
    fn single_child_document_is_unwrapped() {
        let tree = parse_html(b"<html><body>x</body></html>");
        assert_eq!(tree.tag(), b"html");
        assert_eq!(tags(&tree), vec!["html", "body"]);
    }

    #[test]
    fn several_children_stay_under_document() {
        let tree = parse_html(b"<p>a</p><p>b</p>");
        assert_eq!(tree.tag(), b"document");
        assert_eq!(tree.len(), 2);
    }

    #[test]
    fn script_text_is_parsed_as_markup() {
        // `parsexml` has no raw-text elements: a `<` inside script data starts
        // an element, which is why the tree gains this `<style>`.
        let tree = parse_html(b"<script>a= '<style type=\"text/css\">x';</script>");
        assert_eq!(tags(&tree), vec!["script", "style"]);
    }

    #[test]
    fn single_tags_need_no_end_tag() {
        let tree = parse_html(b"<div><br><img src=x>tail</div>");
        assert_eq!(tags(&tree), vec!["div", "br", "img"]);
        assert_eq!(text_of(&tree), "tail");
    }

    #[test]
    fn p_is_closed_by_li() {
        // two top-level children, so the synthetic `document` stays
        let tree = parse_html(b"<p>one<li>two");
        assert_eq!(tags(&tree), vec!["document", "p", "li"]);
    }
}
