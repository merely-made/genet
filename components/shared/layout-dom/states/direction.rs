use super::forms::InputType;
use super::{attribute, html_name, parent_or_host};
use crate::LayoutDom;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TextDirection {
    Ltr,
    Rtl,
}

impl TextDirection {
    pub fn of<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Self {
        dom.element_direction(id)
            .unwrap_or_else(|| Self::written(dom, id))
    }

    /// The element around `node`, or `node` itself, whose direction its text decides.
    pub fn decided_by_text<D: LayoutDom + ?Sized>(dom: &D, node: D::NodeId) -> Option<D::NodeId> {
        let mut at = Some(node);
        while let Some(id) = at {
            if let Some(name) = html_name(dom, id) {
                let dir = attribute(dom, id, "dir").unwrap_or_default();
                let is = |value: &str| dir.eq_ignore_ascii_case(value);
                if is("ltr") || is("rtl") {
                    return None;
                }
                if is("auto") || name == "bdi" {
                    return Some(id);
                }
            }
            at = parent_or_host(dom, id);
        }
        None
    }

    /// The direction as the attributes alone give it: `dir="auto"` counts as left to right.
    fn written<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Self {
        let mut at = Some(id);
        while let Some(element) = at {
            let name = html_name(dom, element);
            let dir = name.and_then(|_| attribute(dom, element, "dir"));
            let is = |value: &str| dir.is_some_and(|dir| dir.eq_ignore_ascii_case(value));
            if is("rtl") {
                return Self::Rtl;
            }
            let has_own = match name {
                Some("bdi") => true,
                Some("input") => InputType::of(dom, element).name() == "tel",
                _ => false,
            };
            if has_own || is("ltr") || is("auto") {
                return Self::Ltr;
            }
            at = parent_or_host(dom, element);
        }
        Self::Ltr
    }
}
