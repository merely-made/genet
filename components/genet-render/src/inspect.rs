use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

pub use document_session_api::{ContentReport, OutlineEntry};

pub fn content_report<D: LayoutDom>(dom: &D) -> ContentReport {
    let mut report = ContentReport::default();
    walk(dom, dom.document(), 0, &mut report);
    report
}

fn is_metadata(tag: &str) -> bool {
    matches!(
        tag,
        "head" | "style" | "script" | "title" | "meta" | "link" | "base" | "html"
    )
}

fn walk<D: LayoutDom>(dom: &D, node: D::NodeId, depth: usize, report: &mut ContentReport) {
    let mut child_depth = depth;
    if let Some(tag) = dom.element_name(node).map(|q| q.local.as_str().to_string()) {
        if !is_metadata(&tag) {
            report.outline.push(OutlineEntry {
                depth,
                role: role_of(&tag),
                name: direct_text(dom, node),
            });
            child_depth = depth + 1;
        }
        match tag.as_str() {
            "title" => {
                let text = direct_text(dom, node);
                if !text.is_empty() {
                    report.title = Some(text);
                }
            },
            "a" => {
                if let Some(href) =
                    dom.attribute(node, &Namespace::default(), &LocalName::from("href"))
                {
                    report.links.push(href.to_string());
                }
            },
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let text = direct_text(dom, node);
                if !text.is_empty() {
                    report.headings.push(text);
                }
            },
            _ => {},
        }
    }
    for child in dom.dom_children(node) {
        walk(dom, child, child_depth, report);
    }
}

fn role_of(tag: &str) -> &'static str {
    match tag {
        "a" => "link",
        "button" => "button",
        "input" | "textarea" => "textbox",
        "p" => "paragraph",
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => "heading",
        "ul" | "ol" => "list",
        "li" => "listitem",
        "img" => "image",
        "label" => "label",
        "nav" => "navigation",
        "header" => "banner",
        "footer" => "contentinfo",
        "main" => "main",
        "section" | "article" => "region",
        _ => "group",
    }
}

fn direct_text<D: LayoutDom>(dom: &D, node: D::NodeId) -> String {
    let mut name = String::new();
    for child in dom.dom_children(node) {
        if dom.kind(child) == NodeKind::Text {
            if let Some(text) = dom.text(child) {
                name.push_str(text);
            }
        }
    }
    name.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use genet_static_dom::StaticDocument;

    #[test]
    fn report_reads_structure() {
        let doc = StaticDocument::parse(
            "<title>Demo</title><h1>Heading</h1><p>a para</p>\
             <a href=\"/next\">link</a><a href=\"https://x.test/\">x</a>",
        );
        let report = content_report(&doc);
        assert_eq!(report.title.as_deref(), Some("Demo"));
        assert_eq!(report.headings, vec!["Heading"]);
        assert_eq!(report.links, vec!["/next", "https://x.test/"]);
        assert!(
            report
                .outline
                .iter()
                .any(|e| e.role == "heading" && e.name == "Heading"),
            "the heading is in the outline: {:?}",
            report.outline,
        );
        assert!(
            report.outline.iter().any(|e| e.role == "link"),
            "the links are in the outline"
        );
        assert!(
            report
                .outline
                .iter()
                .any(|e| e.role == "paragraph" && e.name == "a para")
        );
    }

    #[test]
    fn empty_document_reports_empty() {
        let doc = StaticDocument::parse("<div></div>");
        let report = content_report(&doc);
        assert!(report.title.is_none());
        assert!(report.links.is_empty());
        assert!(report.headings.is_empty());
    }
}
