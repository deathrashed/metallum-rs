//! The `HtmlTag` enum and its name mapping (`toHtmlTag`,
//! `tagToStr`, `SingleTags`).
//!
//! Only membership tests are used by the parser (the `tagP`/`tagLi`/… rules in
//! `untilElementEnd` and `SingleTags`), so the variants carry full names for
//! the reader's benefit.

/// `HtmlTag`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HtmlTag {
    Unknown,
    A,
    Abbr,
    Acronym,
    Address,
    Applet,
    Area,
    Article,
    Aside,
    Audio,
    B,
    Base,
    Basefont,
    Bdi,
    Bdo,
    Big,
    Blockquote,
    Body,
    Br,
    Button,
    Canvas,
    Caption,
    Center,
    Cite,
    Code,
    Col,
    Colgroup,
    Command,
    Datalist,
    Dd,
    Del,
    Details,
    Dfn,
    Dialog,
    Div,
    Dir,
    Dl,
    Dt,
    Em,
    Embed,
    Fieldset,
    Figcaption,
    Figure,
    Font,
    Footer,
    Form,
    Frame,
    Frameset,
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
    Head,
    Header,
    Hgroup,
    Html,
    Hr,
    I,
    Iframe,
    Img,
    Input,
    Ins,
    Isindex,
    Kbd,
    Keygen,
    Label,
    Legend,
    Li,
    Link,
    Map,
    Mark,
    Menu,
    Meta,
    Meter,
    Nav,
    Nobr,
    Noframes,
    Noscript,
    Object,
    Ol,
    Optgroup,
    Option,
    Output,
    P,
    Param,
    Pre,
    Progress,
    Q,
    Rp,
    Rt,
    Ruby,
    S,
    Samp,
    Script,
    Section,
    Select,
    Small,
    Source,
    Span,
    Strike,
    Strong,
    Style,
    Sub,
    Summary,
    Sup,
    Table,
    Tbody,
    Td,
    Textarea,
    Tfoot,
    Th,
    Thead,
    Time,
    Title,
    Tr,
    Track,
    Tt,
    U,
    Ul,
    Var,
    Video,
    Wbr,
}

/// `toHtmlTag`: the lower-case name to tag mapping.
pub fn to_html_tag(name: &[u8]) -> HtmlTag {
    match name {
        b"a" => HtmlTag::A,
        b"abbr" => HtmlTag::Abbr,
        b"acronym" => HtmlTag::Acronym,
        b"address" => HtmlTag::Address,
        b"applet" => HtmlTag::Applet,
        b"area" => HtmlTag::Area,
        b"article" => HtmlTag::Article,
        b"aside" => HtmlTag::Aside,
        b"audio" => HtmlTag::Audio,
        b"b" => HtmlTag::B,
        b"base" => HtmlTag::Base,
        b"basefont" => HtmlTag::Basefont,
        b"bdi" => HtmlTag::Bdi,
        b"bdo" => HtmlTag::Bdo,
        b"big" => HtmlTag::Big,
        b"blockquote" => HtmlTag::Blockquote,
        b"body" => HtmlTag::Body,
        b"br" => HtmlTag::Br,
        b"button" => HtmlTag::Button,
        b"canvas" => HtmlTag::Canvas,
        b"caption" => HtmlTag::Caption,
        b"center" => HtmlTag::Center,
        b"cite" => HtmlTag::Cite,
        b"code" => HtmlTag::Code,
        b"col" => HtmlTag::Col,
        b"colgroup" => HtmlTag::Colgroup,
        b"command" => HtmlTag::Command,
        b"datalist" => HtmlTag::Datalist,
        b"dd" => HtmlTag::Dd,
        b"del" => HtmlTag::Del,
        b"details" => HtmlTag::Details,
        b"dfn" => HtmlTag::Dfn,
        b"dialog" => HtmlTag::Dialog,
        b"div" => HtmlTag::Div,
        b"dir" => HtmlTag::Dir,
        b"dl" => HtmlTag::Dl,
        b"dt" => HtmlTag::Dt,
        b"em" => HtmlTag::Em,
        b"embed" => HtmlTag::Embed,
        b"fieldset" => HtmlTag::Fieldset,
        b"figcaption" => HtmlTag::Figcaption,
        b"figure" => HtmlTag::Figure,
        b"font" => HtmlTag::Font,
        b"footer" => HtmlTag::Footer,
        b"form" => HtmlTag::Form,
        b"frame" => HtmlTag::Frame,
        b"frameset" => HtmlTag::Frameset,
        b"h1" => HtmlTag::H1,
        b"h2" => HtmlTag::H2,
        b"h3" => HtmlTag::H3,
        b"h4" => HtmlTag::H4,
        b"h5" => HtmlTag::H5,
        b"h6" => HtmlTag::H6,
        b"head" => HtmlTag::Head,
        b"header" => HtmlTag::Header,
        b"hgroup" => HtmlTag::Hgroup,
        b"html" => HtmlTag::Html,
        b"hr" => HtmlTag::Hr,
        b"i" => HtmlTag::I,
        b"iframe" => HtmlTag::Iframe,
        b"img" => HtmlTag::Img,
        b"input" => HtmlTag::Input,
        b"ins" => HtmlTag::Ins,
        b"isindex" => HtmlTag::Isindex,
        b"kbd" => HtmlTag::Kbd,
        b"keygen" => HtmlTag::Keygen,
        b"label" => HtmlTag::Label,
        b"legend" => HtmlTag::Legend,
        b"li" => HtmlTag::Li,
        b"link" => HtmlTag::Link,
        b"map" => HtmlTag::Map,
        b"mark" => HtmlTag::Mark,
        b"menu" => HtmlTag::Menu,
        b"meta" => HtmlTag::Meta,
        b"meter" => HtmlTag::Meter,
        b"nav" => HtmlTag::Nav,
        b"nobr" => HtmlTag::Nobr,
        b"noframes" => HtmlTag::Noframes,
        b"noscript" => HtmlTag::Noscript,
        b"object" => HtmlTag::Object,
        b"ol" => HtmlTag::Ol,
        b"optgroup" => HtmlTag::Optgroup,
        b"option" => HtmlTag::Option,
        b"output" => HtmlTag::Output,
        b"p" => HtmlTag::P,
        b"param" => HtmlTag::Param,
        b"pre" => HtmlTag::Pre,
        b"progress" => HtmlTag::Progress,
        b"q" => HtmlTag::Q,
        b"rp" => HtmlTag::Rp,
        b"rt" => HtmlTag::Rt,
        b"ruby" => HtmlTag::Ruby,
        b"s" => HtmlTag::S,
        b"samp" => HtmlTag::Samp,
        b"script" => HtmlTag::Script,
        b"section" => HtmlTag::Section,
        b"select" => HtmlTag::Select,
        b"small" => HtmlTag::Small,
        b"source" => HtmlTag::Source,
        b"span" => HtmlTag::Span,
        b"strike" => HtmlTag::Strike,
        b"strong" => HtmlTag::Strong,
        b"style" => HtmlTag::Style,
        b"sub" => HtmlTag::Sub,
        b"summary" => HtmlTag::Summary,
        b"sup" => HtmlTag::Sup,
        b"table" => HtmlTag::Table,
        b"tbody" => HtmlTag::Tbody,
        b"td" => HtmlTag::Td,
        b"textarea" => HtmlTag::Textarea,
        b"tfoot" => HtmlTag::Tfoot,
        b"th" => HtmlTag::Th,
        b"thead" => HtmlTag::Thead,
        b"time" => HtmlTag::Time,
        b"title" => HtmlTag::Title,
        b"tr" => HtmlTag::Tr,
        b"track" => HtmlTag::Track,
        b"tt" => HtmlTag::Tt,
        b"u" => HtmlTag::U,
        b"ul" => HtmlTag::Ul,
        b"var" => HtmlTag::Var,
        b"video" => HtmlTag::Video,
        b"wbr" => HtmlTag::Wbr,
        _ => HtmlTag::Unknown,
    }
}

/// `SingleTags`: tags that need no end tag.
pub fn is_single_tag(tag: HtmlTag) -> bool {
    matches!(
        tag,
        HtmlTag::Area
            | HtmlTag::Base
            | HtmlTag::Basefont
            | HtmlTag::Br
            | HtmlTag::Col
            | HtmlTag::Frame
            | HtmlTag::Hr
            | HtmlTag::Img
            | HtmlTag::Isindex
            | HtmlTag::Link
            | HtmlTag::Meta
            | HtmlTag::Param
            | HtmlTag::Wbr
            | HtmlTag::Source
    )
}

/// `strutils.toLowerAscii`, which only touches `A`..`Z`.
pub fn to_lower_ascii(text: &[u8]) -> Vec<u8> {
    text.iter().map(|byte| byte.to_ascii_lowercase()).collect()
}

/// `htmlTag(s)`: `s` is lower-cased unless it already is.
pub fn html_tag(name: &[u8]) -> HtmlTag {
    if name.iter().all(u8::is_ascii_lowercase) {
        to_html_tag(name)
    } else {
        to_html_tag(&to_lower_ascii(name))
    }
}

/// `strutils.cmpIgnoreCase(a, b) == 0`
pub fn cmp_ignore_case(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| x.eq_ignore_ascii_case(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_lookup_is_case_insensitive() {
        assert_eq!(html_tag(b"br"), HtmlTag::Br);
        assert_eq!(html_tag(b"BR"), HtmlTag::Br);
        assert_eq!(html_tag(b"Br"), HtmlTag::Br);
        assert_eq!(html_tag(b"nosuchtag"), HtmlTag::Unknown);
        assert_eq!(html_tag(b""), HtmlTag::Unknown);
    }

    #[test]
    fn single_tags() {
        assert!(is_single_tag(html_tag(b"br")));
        assert!(is_single_tag(html_tag(b"img")));
        assert!(!is_single_tag(html_tag(b"div")));
    }

    #[test]
    fn cmp_ignore_case_matches_strutils() {
        assert!(cmp_ignore_case(b"DIV", b"div"));
        assert!(!cmp_ignore_case(b"div", b"dive"));
        assert!(!cmp_ignore_case(b"div", b"dib"));
    }
}
