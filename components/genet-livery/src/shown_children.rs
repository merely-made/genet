//! Children that have no box though no style hides them.

use layout_dom_api::{DomMutation, FormControl, LayoutDom, LocalName, Namespace, QualName};

/// Those of the `children` of `parent` that can have a box. A form control draws its own content.
/// The page sheet hides the elements in a closed `details`, but its text has no style to hide.
pub(crate) fn shown_children<'a, D: LayoutDom>(
    dom: &'a D,
    parent: D::NodeId,
    children: impl IntoIterator<Item = D::NodeId> + 'a,
) -> impl Iterator<Item = D::NodeId> + 'a {
    let hides_all = FormControl::of(dom, parent).is_some_and(FormControl::hides_children);
    let hides_text = dom.element_name(parent).is_some_and(is_details)
        && (dom.attribute(parent, &Namespace::from(""), &LocalName::from("open"))).is_none();
    children
        .into_iter()
        .filter(move |child| !hides_all && !(hides_text && dom.kind(*child).is_text()))
}

/// Whether an element draws its text as a field that a person edits, not as its children.
pub(crate) fn is_text_area<D: LayoutDom>(dom: &D, id: D::NodeId) -> bool {
    dom.element_name(id).is_some_and(|name| {
        name.ns.as_str() == "http://www.w3.org/1999/xhtml" && name.local.as_str() == "textarea"
    })
}

fn is_details(name: &QualName) -> bool {
    name.ns.as_str() == "http://www.w3.org/1999/xhtml" && name.local.as_str() == "details"
}

/// Whether a change opened or closed a `details`, which makes or removes boxes.
pub(crate) fn opens_details<D: LayoutDom>(dom: &D, change: &DomMutation<D::NodeId>) -> bool {
    matches!(change, DomMutation::AttributeChanged { node, name, .. }
        if name.ns.as_str().is_empty()
            && name.local.as_str() == "open"
            && dom.is_live(*node)
            && dom.element_name(*node).is_some_and(is_details))
}
