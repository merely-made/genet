use layout_dom_api::{ElementState, LayoutDom, LocalName, Namespace};

use super::*;

impl<Id: Copy + Eq + Hash> StylePlane<Id> {
    pub(crate) fn follow_editing_focus<D>(&mut self, dom: &D, states: &InteractionStates<Id>)
    where
        D: LayoutDom<NodeId = Id>,
    {
        let focused = focused_editors(dom, states).collect();
        if self.focused_editors != focused {
            self.focused_editors = focused;
            self.invalidate_used_colors();
        }
    }

    pub(crate) fn editing_focus_changes_paint<D>(
        &self,
        dom: &D,
        states: &InteractionStates<Id>,
    ) -> bool
    where
        D: LayoutDom<NodeId = Id>,
    {
        let uses_marker = |owner| {
            self.get(owner)
                .is_some_and(|style| !style.text_overflow.is_clip())
        };
        self.focused_editors.iter().copied().any(uses_marker)
            || focused_editors(dom, states).any(uses_marker)
    }

    pub(super) fn editing_focus_after(&self, cascade: &Self) -> Option<HashSet<Id>> {
        (self.focused_editors != cascade.focused_editors).then(|| cascade.focused_editors.clone())
    }

    pub(crate) fn editing(&self, id: Id) -> bool {
        self.focused_editors.contains(&id)
    }
}

fn focused_editors<'a, D>(
    dom: &'a D,
    states: &'a InteractionStates<D::NodeId>,
) -> impl Iterator<Item = D::NodeId> + 'a
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let text_input = move |id| {
        dom.attribute(id, &Namespace::from(""), &LocalName::from("type"))
            .is_none_or(|kind| {
                [
                    "text", "search", "email", "url", "tel", "password", "number",
                ]
                .iter()
                .any(|known| kind.eq_ignore_ascii_case(known))
            })
    };
    states.focused_nodes().filter(move |&id| {
        dom.is_live(id)
            && (ElementState::ReadWrite.holds(dom, id)
                || dom.element_name(id).is_some_and(|name| {
                    matches!(name.ns.as_str(), "" | "http://www.w3.org/1999/xhtml")
                        && match name.local.as_str() {
                            "textarea" => true,
                            "input" => text_input(id),
                            _ => false,
                        }
                }))
    })
}
