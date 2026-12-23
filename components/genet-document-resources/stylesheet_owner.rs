use genet_static_dom::xml::pseudo_attributes;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind, QualName};

const XHTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct InlineStylesheet {
    pub(crate) text: String,
    pub(crate) media: Option<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct StylesheetLink {
    pub(crate) href: String,
    pub(crate) media: Option<String>,
}

pub(crate) fn inline_stylesheet<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
) -> Option<InlineStylesheet> {
    let name = element_name(dom, node)?;
    let owns_sheet = matches!(name.ns.as_str(), XHTML | SVG)
        && name.local.as_str() == "style"
        && attribute(dom, node, "type")
            .is_none_or(|value| value.is_empty() || value.eq_ignore_ascii_case("text/css"));
    owns_sheet.then(|| InlineStylesheet {
        text: dom.child_text_content(node),
        media: present(attribute(dom, node, "media")),
    })
}

pub(crate) fn stylesheet_link<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<StylesheetLink> {
    if dom.kind(node) == NodeKind::ProcessingInstruction {
        return prolog_link(dom, node);
    }
    let name = element_name(dom, node)?;
    let relation = |wanted: &str| {
        attribute(dom, node, "rel").is_some_and(|rel| {
            rel.split_ascii_whitespace()
                .any(|token| token.eq_ignore_ascii_case(wanted))
        })
    };
    let links_sheet = name.ns.as_str() == XHTML
        && name.local.as_str() == "link"
        && is_css_type(attribute(dom, node, "type"))
        && attribute(dom, node, "disabled").is_none()
        && relation("stylesheet")
        && !relation("alternate");
    if !links_sheet {
        return None;
    }
    link(attribute(dom, node, "href"), attribute(dom, node, "media"))
}

fn prolog_link<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<StylesheetLink> {
    if dom.processing_instruction_target(node)? != "xml-stylesheet"
        || dom.parent(node) != Some(dom.document())
    {
        return None;
    }
    let mut earlier = dom.prev_sibling(node);
    while let Some(sibling) = earlier {
        if dom.kind(sibling) == NodeKind::Element {
            return None;
        }
        earlier = dom.prev_sibling(sibling);
    }
    let attributes = pseudo_attributes(dom.text(node)?)?;
    let value = |name: &str| {
        attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    if value("alternate") == Some("yes") || !is_css_type(value("type")) {
        return None;
    }
    link(value("href"), value("media"))
}

fn link(href: Option<&str>, media: Option<&str>) -> Option<StylesheetLink> {
    Some(StylesheetLink {
        href: present(href)?,
        media: present(media),
    })
}

fn present(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn is_css_type(value: Option<&str>) -> bool {
    value.is_none_or(|value| {
        let essence = value.split(';').next().unwrap_or("").trim();
        essence.is_empty() || essence.eq_ignore_ascii_case("text/css")
    })
}

fn element_name<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<&QualName> {
    (dom.kind(node) == NodeKind::Element)
        .then(|| dom.element_name(node))
        .flatten()
}

fn attribute<'a, D: LayoutDom>(dom: &'a D, node: D::NodeId, name: &str) -> Option<&'a str> {
    dom.attribute(node, &Namespace::default(), &LocalName::from(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use genet_static_dom::StaticDocument;

    fn links(document: &StaticDocument) -> Vec<StylesheetLink> {
        fn collect<D: LayoutDom>(dom: &D, node: D::NodeId, out: &mut Vec<StylesheetLink>) {
            out.extend(stylesheet_link(dom, node));
            for child in dom.dom_children(node) {
                collect(dom, child, out);
            }
        }
        let mut out = Vec::new();
        collect(document, document.document(), &mut out);
        out
    }

    fn styles(document: &StaticDocument) -> Vec<String> {
        fn collect<D: LayoutDom>(dom: &D, node: D::NodeId, out: &mut Vec<String>) {
            out.extend(inline_stylesheet(dom, node).map(|sheet| sheet.text));
            for child in dom.dom_children(node) {
                collect(dom, child, out);
            }
        }
        let mut out = Vec::new();
        collect(document, document.document(), &mut out);
        out
    }

    fn hrefs(document: &StaticDocument) -> Vec<String> {
        links(document).into_iter().map(|link| link.href).collect()
    }

    #[test]
    fn prolog_instructions_link_css_sheets() {
        let document = StaticDocument::parse_xml(
            r#"<?xml-stylesheet href="a.css" type="text/css" media=" print "?>
            <?xml-stylesheet href="data:text/css,&#x41;&amp;&apos;"?>
            <?xml-stylesheet href="style.xsl" type="text/xsl"?>
            <?xml-stylesheet href="other.css" alternate="yes" title="Other"?>
            <?xml-stylesheet type="text/css"?>
            <?xml-stylesheet href=broken.css?>
            <root><?xml-stylesheet href="inside.css"?></root>
            <?xml-stylesheet href="after.css"?>"#,
        );
        assert_eq!(
            links(&document),
            [
                StylesheetLink {
                    href: "a.css".into(),
                    media: Some("print".into()),
                },
                StylesheetLink {
                    href: "data:text/css,A&'".into(),
                    media: None,
                },
            ]
        );
    }

    #[test]
    fn a_style_element_holds_its_own_text_only() {
        let document = StaticDocument::parse_xml(
            r#"<root xmlns:h="http://www.w3.org/1999/xhtml">
            <h:style>a{}<!-- b{} --><![CDATA[c{}]]><?d d{}?><h:i>e{}</h:i></h:style>
            <h:style type="text/plain">f{}</h:style>
            <h:style type="text/css; charset=utf-8">i{}</h:style>
            <h:style type=" text/css">j{}</h:style>
            <h:style type="">k{}</h:style>
            <style>g{}</style>
            <s:style xmlns:s="http://www.w3.org/2000/svg" type="TEXT/CSS">h{}</s:style></root>"#,
        );
        assert_eq!(styles(&document), ["a{}c{}", "k{}", "h{}"]);
    }

    #[test]
    fn a_style_element_carries_its_media() {
        let document = StaticDocument::parse("<style media=' print '></style>");
        let style = document
            .first_tag(document.document(), "style")
            .expect("the style element");
        let sheet = inline_stylesheet(&document, style).expect("its sheet");
        assert_eq!(sheet.media.as_deref(), Some("print"));
    }

    #[test]
    fn a_link_needs_the_html_namespace_and_a_css_type() {
        let document = StaticDocument::parse_xml(
            r#"<root xmlns:h="http://www.w3.org/1999/xhtml">
            <h:link rel="icon STYLESHEET" href="a.css" type=""/>
            <h:link rel="stylesheet" href="b.css" type="text/plain"/>
            <h:link rel="icon" href="c.css"/>
            <h:link rel="Alternate stylesheet" title="Other" href="other.css"/>
            <h:link rel="stylesheet" href=" "/>
            <h:link rel="stylesheet" href="off.css" disabled=""/>
            <h:link rel="stylesheet" href="e.css" type="text/css; charset=utf-8"/>
            <link rel="stylesheet" href="d.css"/></root>"#,
        );
        assert_eq!(hrefs(&document), ["a.css", "e.css"]);
    }
}
