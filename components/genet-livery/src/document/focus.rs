use layout_dom_api::{PageFocus, PagePointer};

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
        let before = self.interactions.generation();
        let changed = self.interactions.set_focus(&focus);
        let asked = self.follow_states(before);
        if changed
            && !asked
            && self.layout.as_ref().is_some_and(|layout| {
                layout
                    .styles
                    .editing_focus_changes_paint(&self.dom, &self.interactions)
            })
        {
            self.record_state_damage();
        }
        changed
    }

    /// Puts the pointer over `over`, holding down `pressed`: `:hover` and `:active` follow. Says
    /// whether a rule asks about what changed.
    pub fn set_pointer(&mut self, over: Option<D::NodeId>, pressed: Option<D::NodeId>) -> bool {
        let live = |node: &D::NodeId| self.dom.is_live(*node);
        let pointer = PagePointer::at(&self.dom, over.filter(live), pressed.filter(live));
        let before = self.interactions.generation();
        self.interactions.set_pointer(&pointer);
        self.follow_states(before)
    }

    pub(in crate::document) fn set_target(&mut self, target: Option<D::NodeId>) {
        let before = self.interactions.generation();
        self.interactions.set_target(target);
        self.follow_states(before);
    }

    /// Has the next frame show the states that changed after `before`, if a rule asks about them. A
    /// change that only paints keeps the layout.
    fn follow_states(&mut self, before: u64) -> bool {
        let asked = self
            .style_set
            .asks_about_states(&self.dom, &self.interactions, before);
        if asked {
            self.record_state_damage();
        }
        asked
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
