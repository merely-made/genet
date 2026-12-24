use layout_dom_api::PageFocus;

use super::*;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    /// Gives `node` the focus, or nothing at all, and says whether the focus shows there
    /// (`:focus-visible`). A change that only paints keeps the layout.
    pub fn set_focus(&mut self, node: Option<D::NodeId>, shows: bool) -> bool {
        let focus = node
            .filter(|node| self.dom.is_live(*node))
            .map(|node| PageFocus::on(&self.dom, node, shows))
            .unwrap_or_default();
        let changed = self.interactions.set_focus(&focus);
        if changed {
            self.record_state_damage();
        }
        changed
    }

    pub(in crate::document) fn focusable_ancestor(&self, node: D::NodeId) -> Option<D::NodeId> {
        std::iter::successors(Some(node), |id| self.dom.parent(*id))
            .find(|id| self.is_focusable(*id))
    }

    fn is_focusable(&self, id: D::NodeId) -> bool {
        if self.dom.kind(id) != NodeKind::Element {
            return false;
        }
        let Some(name) = self.dom.element_name(id) else {
            return false;
        };
        let local = name.local.as_str();
        local.eq_ignore_ascii_case("a") && self.attribute(id, "href").is_some()
            || matches!(
                local.to_ascii_lowercase().as_str(),
                "button" | "input" | "select" | "textarea"
            )
            || self.attribute(id, "tabindex").is_some()
    }
}
