//! The XML tree node the HTML parser builds.
//!
//! Text is kept as byte strings and the parser copies source bytes verbatim, so
//! tags, attribute names and all text are `Vec<u8>`. Tags and attribute names
//! are names as the parser read them (already lower-cased for tags); they are
//! kept as bytes for the same reason (`NameStartChar` accepts `\128..\255`).
//!
//! `attrs` is empty until the first attribute is set, which only
//! differs from an empty table for `attrs == nil` checks. The port keeps a
//! plain table: every observable operation (`attrsLen`, iteration, `attr`) is
//! identical for the two.

#![expect(dead_code, reason = "some accessors are only used by tests")]

use indexmap::IndexMap;

/// A byte string.
pub type Bytes = Vec<u8>;

/// An element's attributes: an ordered table in
/// case-sensitive mode. Assignment to an existing key keeps its original
/// position and replaces the value (last duplicate wins).
pub type Attrs = IndexMap<Bytes, Bytes>;

/// The node kinds the parser can produce (minus
/// `xnVerbatimText`, which nothing here creates).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XmlNodeKind {
    /// `xnText`
    Text,
    /// `xnElement`
    Element,
    /// `xnCData`
    CData,
    /// `xnEntity`
    Entity,
    /// `xnComment`
    Comment,
    /// The parser's `xmlSpecial` and `xmlPI` events, kept
    /// so a future `dom` port can see them.
    Special,
    /// The parser's `xmlPI` events.
    Pi,
}

/// One XML/HTML node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XmlNode {
    Element {
        tag: Bytes,
        attrs: Attrs,
        children: Vec<XmlNode>,
    },
    Text(Bytes),
    CData(Bytes),
    Comment(Bytes),
    /// `newEntity`: text kept undecoded, `&name;` when printed.
    EntityRef(Bytes),
    /// A processing instruction: `<?name rest?>`.
    Pi {
        name: Bytes,
        rest: Bytes,
    },
    /// `<! ... >` (doctype and friends).
    Special(Bytes),
}

impl XmlNode {
    /// `xmltree.newElement`
    pub fn element(tag: impl Into<Bytes>) -> Self {
        XmlNode::Element {
            tag: tag.into(),
            attrs: Attrs::new(),
            children: Vec::new(),
        }
    }

    /// `xmltree.newText`
    pub fn text(text: impl Into<Bytes>) -> Self {
        XmlNode::Text(text.into())
    }

    /// `xmltree.newCData`
    pub fn cdata(text: impl Into<Bytes>) -> Self {
        XmlNode::CData(text.into())
    }

    /// `xmltree.newComment`
    pub fn comment(text: impl Into<Bytes>) -> Self {
        XmlNode::Comment(text.into())
    }

    /// `xmltree.newEntity`
    pub fn entity_ref(name: impl Into<Bytes>) -> Self {
        XmlNode::EntityRef(name.into())
    }

    /// A `<?name rest?>` processing instruction.
    pub fn pi(name: impl Into<Bytes>, rest: impl Into<Bytes>) -> Self {
        XmlNode::Pi {
            name: name.into(),
            rest: rest.into(),
        }
    }

    /// A `<! ... >` token.
    pub fn special(text: impl Into<Bytes>) -> Self {
        XmlNode::Special(text.into())
    }

    /// `xmltree.kind`
    pub fn kind(&self) -> XmlNodeKind {
        match self {
            XmlNode::Element { .. } => XmlNodeKind::Element,
            XmlNode::Text(_) => XmlNodeKind::Text,
            XmlNode::CData(_) => XmlNodeKind::CData,
            XmlNode::Comment(_) => XmlNodeKind::Comment,
            XmlNode::EntityRef(_) => XmlNodeKind::Entity,
            XmlNode::Pi { .. } => XmlNodeKind::Pi,
            XmlNode::Special(_) => XmlNodeKind::Special,
        }
    }

    /// `xmltree.tag`: the empty string for a non-element.
    pub fn tag(&self) -> &[u8] {
        match self {
            XmlNode::Element { tag, .. } => tag,
            _ => b"",
        }
    }

    /// `xmltree.attrs`
    pub fn attrs(&self) -> &Attrs {
        match self {
            XmlNode::Element { attrs, .. } => attrs,
            _ => empty_attrs(),
        }
    }

    /// `xmltree.attr`
    pub fn attr(&self, key: &[u8]) -> Option<&Bytes> {
        self.attrs().get(key)
    }

    /// `xmltree.attrsLen`
    pub fn attrs_len(&self) -> usize {
        self.attrs().len()
    }

    /// Inserts an attribute the way `result.attrs[key] = value` does.
    pub fn set_attr(&mut self, key: impl Into<Bytes>, value: impl Into<Bytes>) {
        if let XmlNode::Element { attrs, .. } = self {
            attrs.insert(key.into(), value.into());
        }
    }

    /// `xmltree.items`: the direct children, in order.
    pub fn children(&self) -> &[XmlNode] {
        match self {
            XmlNode::Element { children, .. } => children,
            _ => &[],
        }
    }

    /// Mutable children (empty for a non-element).
    pub fn children_mut(&mut self) -> &mut [XmlNode] {
        match self {
            XmlNode::Element { children, .. } => children.as_mut_slice(),
            _ => &mut [],
        }
    }

    /// `xmltree.add`
    pub fn add(&mut self, child: XmlNode) {
        if let XmlNode::Element { children, .. } = self {
            children.push(child);
        }
    }

    /// `xmltree.len`: the number of children (`0` for a non-element).
    pub fn len(&self) -> usize {
        self.children().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Takes child `index` out of the node.
    pub fn take_child(&mut self, index: usize) -> Option<XmlNode> {
        match self {
            XmlNode::Element { children, .. } if index < children.len() => {
                Some(children.remove(index))
            }
            _ => None,
        }
    }

    /// `xmltree.text`: the associated text of a text-like node.
    pub fn text_bytes(&self) -> &[u8] {
        match self {
            XmlNode::Text(text)
            | XmlNode::CData(text)
            | XmlNode::Comment(text)
            | XmlNode::EntityRef(text)
            | XmlNode::Special(text) => text,
            XmlNode::Pi { rest, .. } => rest,
            XmlNode::Element { .. } => b"",
        }
    }

    /// `xmltree.innerText`: text and entity content of the subtree,
    /// concatenated; everything else contributes nothing.
    pub fn inner_text(&self) -> Bytes {
        let mut out = Vec::new();
        self.collect_inner_text(&mut out);
        out
    }

    fn collect_inner_text(&self, out: &mut Bytes) {
        match self {
            XmlNode::Text(text) | XmlNode::EntityRef(text) => out.extend_from_slice(text),
            XmlNode::Element { children, .. } => {
                for child in children {
                    child.collect_inner_text(out);
                }
            }
            _ => {}
        }
    }

    /// Direct element children, in order (comments, text and PI skipped).
    pub fn element_children(&self) -> impl Iterator<Item = &XmlNode> {
        self.children()
            .iter()
            .filter(|child| matches!(child, XmlNode::Element { .. }))
    }

    /// Descendant elements in document order (pre-order, self first).
    pub fn elements(&self) -> Elements<'_> {
        Elements { stack: vec![self] }
    }
}

/// Pre-order iterator over element nodes; see [`XmlNode::elements`].
pub struct Elements<'a> {
    stack: Vec<&'a XmlNode>,
}

impl<'a> Iterator for Elements<'a> {
    type Item = &'a XmlNode;

    fn next(&mut self) -> Option<Self::Item> {
        while let Some(node) = self.stack.pop() {
            if let XmlNode::Element { children, .. } = node {
                for child in children.iter().rev() {
                    self.stack.push(child);
                }
                return Some(node);
            }
        }
        None
    }
}

fn empty_attrs() -> &'static Attrs {
    static EMPTY: std::sync::OnceLock<Attrs> = std::sync::OnceLock::new();
    EMPTY.get_or_init(Attrs::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inner_text_concatenates_text_and_entities() {
        let mut root = XmlNode::element(b"p".to_vec());
        root.add(XmlNode::text(b"a".to_vec()));
        let mut child = XmlNode::element(b"b".to_vec());
        child.add(XmlNode::text(b"b".to_vec()));
        child.add(XmlNode::comment(b"ignored".to_vec()));
        root.add(child);
        root.add(XmlNode::entity_ref(b"amp".to_vec()));
        assert_eq!(root.inner_text(), b"abamp");
    }

    #[test]
    fn attrs_keep_insertion_order_and_last_value() {
        let mut node = XmlNode::element(b"div".to_vec());
        node.set_attr(b"class".to_vec(), b"a".to_vec());
        node.set_attr(b"id".to_vec(), b"x".to_vec());
        node.set_attr(b"class".to_vec(), b"b".to_vec());
        let keys: Vec<&[u8]> = node.attrs().keys().map(|k| k.as_slice()).collect();
        assert_eq!(keys, vec![b"class".as_slice(), b"id".as_slice()]);
        assert_eq!(
            node.attr(b"class").map(|v| v.as_slice()),
            Some(b"b".as_slice())
        );
    }

    #[test]
    fn elements_iterates_pre_order() {
        let mut root = XmlNode::element(b"a".to_vec());
        let mut child = XmlNode::element(b"b".to_vec());
        child.add(XmlNode::element(b"c".to_vec()));
        root.add(child);
        let tags: Vec<&[u8]> = root.elements().map(|node| node.tag()).collect();
        assert_eq!(
            tags,
            vec![b"a".as_slice(), b"b".as_slice(), b"c".as_slice()]
        );
    }
}
