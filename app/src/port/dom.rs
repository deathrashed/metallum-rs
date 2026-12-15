//! DOM queries over the parsed tree.
//!
//! Selector strings and text are byte strings, so everything here works on
//! `&[u8]`. `notin` in `queryAll`/`matchesSimple` is `==` on `XmlNode`
//! refs, i.e. a deep structural comparison, which is what `XmlNode`'s derived
//! `PartialEq` does.

use crate::port::html_parse::parse_html;
use crate::port::node::JsonNode;
use crate::port::normalize::clean_text;
use crate::port::xml_node::XmlNode;

/// ASCII whitespace (`Whitespace`).
const WHITESPACE: [u8; 6] = [b' ', b'\t', 0x0b, b'\r', b'\n', 0x0c];

fn is_whitespace(byte: u8) -> bool {
    WHITESPACE.contains(&byte)
}

/// `strutils.strip` with the default character set.
pub fn strip(value: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = value.len();
    while start < end && is_whitespace(value[start]) {
        start += 1;
    }
    while end > start && is_whitespace(value[end - 1]) {
        end -= 1;
    }
    &value[start..end]
}

/// `strutils.strip(chars = …)`.
pub fn strip_chars<'a>(value: &'a [u8], chars: &[u8]) -> &'a [u8] {
    let mut start = 0;
    let mut end = value.len();
    while start < end && chars.contains(&value[start]) {
        start += 1;
    }
    while end > start && chars.contains(&value[end - 1]) {
        end -= 1;
    }
    &value[start..end]
}

/// `strutils.splitWhitespace`: tokens in order, empty ones dropped.
pub fn split_whitespace(value: &[u8]) -> Vec<&[u8]> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < value.len() {
        if is_whitespace(value[index]) {
            if index > start {
                result.push(&value[start..index]);
            }
            index += 1;
            start = index;
        } else {
            index += 1;
        }
    }
    if index > start {
        result.push(&value[start..index]);
    }
    result
}

/// `strutils.find` for a byte substring.
pub fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .find(|&index| &haystack[index..index + needle.len()] == needle)
}

/// `strutils.contains`.
pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

/// `toLowerAscii` comparison.
pub fn eq_lower(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len() && left.eq_ignore_ascii_case(right)
}

/// `xmltree.attr`: the empty string for a missing attribute.
pub fn node_attr(node: &XmlNode, name: &[u8]) -> Vec<u8> {
    match node.attr(name) {
        Some(value) => value.clone(),
        None => Vec::new(),
    }
}

/// `dom.parseDocument`.
pub fn parse_document(html: &[u8]) -> XmlNode {
    // A parse failure builds `newXmlTree("html", @[])`. The
    // `parsexml` port reports every failure as an error event instead of
    // raising, so there is nothing to catch.
    parse_html(html)
}

/// `dom.elementChildren`.
pub fn element_children(node: &XmlNode) -> Vec<&XmlNode> {
    node.element_children().collect()
}

/// `dom.allElements`: pre-order, the node itself first.
pub fn all_elements(node: &XmlNode) -> Vec<&XmlNode> {
    node.elements().collect()
}

/// `dom.classList`.
fn class_list(node: &XmlNode) -> Vec<Vec<u8>> {
    split_whitespace(&node_attr(node, b"class"))
        .into_iter()
        .map(<[u8]>::to_vec)
        .collect()
}

/// `dom.attrMatch`.
fn attr_match(value: &[u8], op: &[u8], expected: &[u8]) -> bool {
    match op {
        b"" => !value.is_empty(),
        b"=" => value == expected,
        b"*=" => contains(value, expected),
        b"^=" => value.starts_with(expected),
        b"~=" => split_whitespace(value).contains(&expected),
        _ => false,
    }
}

/// `dom.matchesSimple`.
pub fn matches_simple(node: &XmlNode, selector: &[u8]) -> bool {
    let mut token = strip(selector);
    if let Some(pseudo) = find(token, b":") {
        token = &token[..pseudo];
    }
    if token.is_empty() {
        return true;
    }
    let mut tag: &[u8] = b"";
    let mut index = 0;
    while index < token.len() && !matches!(token[index], b'#' | b'.' | b'[') {
        index += 1;
    }
    if index > 0 {
        tag = &token[..index];
    }
    if !tag.is_empty() && tag != b"*" && !eq_lower(node.tag(), tag) {
        return false;
    }
    while index < token.len() {
        match token[index] {
            b'#' => {
                let start = index + 1;
                index += 1;
                while index < token.len() && !matches!(token[index], b'#' | b'.' | b'[') {
                    index += 1;
                }
                if node_attr(node, b"id") != token[start..index] {
                    return false;
                }
            }
            b'.' => {
                let start = index + 1;
                index += 1;
                while index < token.len() && !matches!(token[index], b'#' | b'.' | b'[') {
                    index += 1;
                }
                if !class_list(node)
                    .iter()
                    .any(|name| name.as_slice() == &token[start..index])
                {
                    return false;
                }
            }
            b'[' => {
                let Some(offset) = find(&token[index..], b"]") else {
                    return false;
                };
                let close = index + offset;
                let expr = strip(&token[index + 1..close]);
                let mut position = find(expr, b"*=");
                if position.is_none() {
                    position = find(expr, b"^=");
                }
                if position.is_none() {
                    position = find(expr, b"~=");
                }
                if position.is_none() {
                    position = find(expr, b"=");
                }
                let mut op: &[u8] = b"";
                let mut name = expr;
                let mut expected: &[u8] = b"";
                if let Some(position) = position {
                    op = if expr[position] == b'=' {
                        b"="
                    } else {
                        &expr[position..position + 2]
                    };
                    name = strip(&expr[..position]);
                    expected = strip_chars(&expr[position + op.len()..], b"'\" ");
                }
                if !attr_match(&node_attr(node, name), op, expected) {
                    return false;
                }
                index = close + 1;
            }
            _ => index += 1,
        }
    }
    true
}

fn replace_byte(value: &[u8], from: u8, to: u8) -> Vec<u8> {
    value
        .iter()
        .map(|&byte| if byte == from { to } else { byte })
        .collect()
}

/// `dom.queryAll`: comma groups, `>` read as whitespace, a descendant scan per
/// token, de-duplicated with `notin` (structural equality).
pub fn query_all<'a>(root: &'a XmlNode, selector: &[u8]) -> Vec<&'a XmlNode> {
    let mut result: Vec<&XmlNode> = Vec::new();
    for part in selector.split(|&byte| byte == b',') {
        let part = replace_byte(part, b'>', b' ');
        let mut current: Vec<&XmlNode> = vec![root];
        for token in split_whitespace(&part) {
            let mut next: Vec<&XmlNode> = Vec::new();
            for parent in &current {
                for candidate in all_elements(parent) {
                    if matches_simple(candidate, token) && !next.contains(&candidate) {
                        next.push(candidate);
                    }
                }
            }
            current = next;
        }
        for node in current {
            if !result.contains(&node) {
                result.push(node);
            }
        }
    }
    result
}

/// `dom.queryOne`.
pub fn query_one<'a>(root: &'a XmlNode, selector: &[u8]) -> Option<&'a XmlNode> {
    query_all(root, selector).into_iter().next()
}

/// `dom.nodeText` for a node that is never nil.
pub fn node_text(node: &XmlNode) -> Vec<u8> {
    clean_text(&node.inner_text())
}

/// `dom.nodeText` where nil is allowed (`queryOne`'s result).
pub fn node_text_opt(node: Option<&XmlNode>) -> Vec<u8> {
    match node {
        Some(node) => node_text(node),
        None => Vec::new(),
    }
}

/// `dom.attrOrEmpty` where nil is allowed (`queryOne`'s result).
pub fn attr_or_empty(node: Option<&XmlNode>, name: &[u8]) -> Vec<u8> {
    match node {
        Some(node) => node_attr(node, name),
        None => Vec::new(),
    }
}

/// `dom.directTextPair`.
pub fn direct_text_pair(container: &XmlNode) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut result = Vec::new();
    for dl in query_all(container, b"dl") {
        let children = element_children(dl);
        let mut index = 0;
        while index + 1 < children.len() {
            if eq_lower(children[index].tag(), b"dt") && eq_lower(children[index + 1].tag(), b"dd")
            {
                result.push((node_text(children[index]), node_text(children[index + 1])));
                index += 2;
            } else {
                index += 1;
            }
        }
    }
    result
}

/// `dom.directRows`.
pub fn direct_rows(table: &XmlNode, _source_url: &[u8]) -> Vec<JsonNode> {
    let mut headers: Vec<JsonNode> = Vec::new();
    for header in query_all(table, b"thead th") {
        headers.push(JsonNode::string(node_text(header)));
    }
    let mut result: Vec<JsonNode> = Vec::new();
    for row in query_all(table, b"tbody tr, tr.lineupRow") {
        let cells: Vec<&XmlNode> = element_children(row)
            .into_iter()
            .filter(|cell| eq_lower(cell.tag(), b"td") || eq_lower(cell.tag(), b"th"))
            .collect();
        if cells.is_empty() {
            continue;
        }
        let values: Vec<JsonNode> = cells
            .iter()
            .map(|cell| JsonNode::string(node_text(cell)))
            .collect();
        let links: Vec<JsonNode> = query_all(row, b"a[href]")
            .into_iter()
            .map(|anchor| {
                JsonNode::object(vec![
                    ("text", JsonNode::string(node_text(anchor))),
                    ("raw_url", JsonNode::string(node_attr(anchor, b"href"))),
                ])
            })
            .collect();
        result.push(JsonNode::object(vec![
            ("cells", JsonNode::array(values)),
            ("headers", JsonNode::array(headers.clone())),
            ("links", JsonNode::array(links)),
            ("raw_text", JsonNode::string(node_text(row))),
        ]));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(html: &str) -> XmlNode {
        parse_document(html.as_bytes())
    }

    #[test]
    fn query_all_matches_simple_selectors() {
        let tree = document(
            "<div id=\"main\" class=\"a b\"><p class=\"a\">x</p><p>y</p><a href=\"/z\" title=\"t\">z</a></div>",
        );
        let tags = |selector: &str| -> Vec<String> {
            query_all(&tree, selector.as_bytes())
                .into_iter()
                .map(|node| String::from_utf8_lossy(node.tag()).into_owned())
                .collect()
        };
        assert_eq!(tags("p"), vec!["p", "p"]);
        assert_eq!(tags("div p.a"), vec!["p"]);
        assert_eq!(tags("#main p"), vec!["p", "p"]);
        assert_eq!(tags(".a"), vec!["div", "p"]);
        assert_eq!(tags("a[href]"), vec!["a"]);
        assert_eq!(tags("a[href*='z']"), vec!["a"]);
        assert_eq!(tags("a[href^='/']"), vec!["a"]);
        assert_eq!(tags("a[href='nope']"), Vec::<String>::new());
        assert_eq!(tags("a[title]"), vec!["a"]);
        assert_eq!(tags("p, a"), vec!["p", "p", "a"]);
        assert_eq!(tags("div > p"), vec!["p", "p"]);
        assert_eq!(tags("P"), vec!["p", "p"]);
        assert_eq!(tags("p:first"), vec!["p", "p"]);
    }

    #[test]
    fn query_all_dedupes() {
        // two structurally identical anchors: `notin` drops the second one
        let tree = document("<div><a href=\"/x\">X</a><a href=\"/x\">X</a></div>");
        assert_eq!(query_all(&tree, b"a[href]").len(), 1);
    }

    #[test]
    fn text_pair_and_rows() {
        let tree = document(
            "<dl><dt>Country of origin:</dt><dd>United States</dd><dt>Themes:</dt><dd>A, B</dd></dl>",
        );
        let pairs = direct_text_pair(&tree);
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].0, b"Country of origin:");
        assert_eq!(pairs[1].1, b"A, B");

        let table = document(
            "<table><thead><tr><th>Year</th></tr></thead><tbody><tr><td>2005</td><td>Album</td></tr></tbody></table>",
        );
        let rows = direct_rows(&table, b"");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(
            row.get("headers").and_then(|n| n.as_array()).map(Vec::len),
            Some(1)
        );
        assert_eq!(
            row.get("cells")
                .and_then(|n| n.as_array())
                .and_then(|cells| cells[0].as_str().map(<[u8]>::to_vec)),
            Some(b"2005".to_vec())
        );
    }

    #[test]
    fn node_text_cleans_whitespace() {
        let tree = document("<p>  a   b\u{a0}c &nbsp;d </p>");
        assert_eq!(node_text(&tree), b"a b c d");
        assert_eq!(node_text_opt(None), b"");
        assert_eq!(attr_or_empty(None, b"href"), b"");
    }
}
