use super::{SVG, attribute, html_name, parent_or_host};
use crate::LayoutDom;

const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// The language tag of an element, or `None` when nobody says it. An empty tag says that the
/// language is unknown.
pub fn element_language<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Option<&str> {
    let mut at = Some(id);
    while let Some(element) = at {
        if let Some(tag) = own_language(dom, element) {
            return Some(tag);
        }
        at = parent_or_host(dom, element);
    }
    pragma_language(dom)
}

fn own_language<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Option<&str> {
    let namespace = dom.element_name(id)?.ns.as_str();
    let xml = dom.attributes(id).find_map(|attribute| {
        (attribute.name.ns.as_str() == XML && attribute.name.local.as_str() == "lang")
            .then_some(attribute.value)
    });
    xml.or_else(|| {
        matches!(namespace, super::HTML | SVG)
            .then(|| attribute(dom, id, "lang"))
            .flatten()
    })
}

fn pragma_language<D: LayoutDom + ?Sized>(dom: &D) -> Option<&str> {
    let child = |parent: D::NodeId, name: &str| {
        let mut children = dom.dom_children(parent);
        children.find(|&child| html_name(dom, child) == Some(name))
    };
    let head = child(child(dom.document(), "html")?, "head")?;
    let pragmas = dom.dom_children(head).filter_map(|meta| {
        let names = html_name(dom, meta) == Some("meta")
            && attribute(dom, meta, "http-equiv")?.eq_ignore_ascii_case("content-language");
        let content = attribute(dom, meta, "content").filter(|text| names && !text.contains(','));
        content?.split_ascii_whitespace().next()
    });
    pragmas.last()
}

/// Whether `range` takes in `language`, by the extended filtering of RFC 4647.
pub fn language_matches(range: &str, language: Option<&str>) -> bool {
    let language = language.unwrap_or_default();
    if range.is_empty() || language.is_empty() {
        return range.is_empty() && language.is_empty();
    }
    if language.split('-').any(|subtag| subtag.len() > 8) {
        return false;
    }
    let mut tags = language.split('-');
    let mut wanted = range.split('-');
    let same = |wanted: &str, tag: &str| wanted == "*" || wanted.eq_ignore_ascii_case(tag);
    if !wanted
        .next()
        .zip(tags.next())
        .is_some_and(|(a, b)| same(a, b))
    {
        return false;
    }
    wanted.filter(|subtag| *subtag != "*").all(|subtag| {
        for tag in tags.by_ref() {
            if subtag.eq_ignore_ascii_case(tag) {
                return true;
            }
            if tag.len() == 1 {
                return false;
            }
        }
        false
    })
}
