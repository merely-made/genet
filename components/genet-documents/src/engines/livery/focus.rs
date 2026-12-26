use genet_events::focus::FocusScope;
use genet_scripted_dom::NodeId;

use super::*;

impl LiveryDocumentSession {
    /// Gives `node` the focus, or takes it from what had it, and has the page show it.
    pub(super) fn set_focused(&mut self, node: Option<NodeId>) {
        if let Some(node) = node.filter(|_| node != self.focused_node) {
            let takes_text = self.focus_scope().takes_text(node);
            self.focus_cue.moved(takes_text, None);
        }
        self.focused_node = node;
        self.show_focus();
    }

    fn focus_scope(&self) -> FocusScope<'_> {
        let dom = self.doc.dom();
        FocusScope::new(dom, dom.document())
    }

    /// A click in the document moves its own focus, so the session's goes back in afterwards.
    pub(super) fn show_focus(&mut self) {
        self.doc
            .set_focus(self.focused_node, self.focus_cue.shows());
    }

    /// A press is about to give `target` the focus, or to take it from everything.
    pub(super) fn note_press(&mut self, target: Option<NodeId>) {
        if target != self.focused_node {
            self.focus_cue.press(target.is_some());
        }
    }

    /// What the pointer held down is let go of without a click.
    pub(super) fn release_pointer(&mut self) {
        self.pressed_submit = None;
        if self.pressed_target.take().is_some() {
            self.doc.set_pointer(None, None);
        }
    }

    pub(super) fn note_key(&mut self, key: &SessionKey, modifiers: SessionModifiers) {
        let chord = modifiers.control || modifiers.meta || modifiers.alt;
        if !chord && *key != SessionKey::Unidentified {
            self.focus_cue.key();
            self.show_focus();
        }
    }

    /// What Tab goes to from here, in the order the page asks for.
    pub(super) fn next_focusable(&self, direction: SessionFocusDirection) -> Option<NodeId> {
        self.focus_scope().sequential_where(
            self.focused_node,
            direction == SessionFocusDirection::Backward,
            true,
            |node| self.doc.rendered_visible(node) && self.doc.fragment_rect(node).is_some(),
        )
    }

    /// Focuses `node` as the keyboard or an assistive technology does: nothing is pressed, and what
    /// has the focus then can be seen.
    pub(super) fn focus_without_press(&mut self, node: NodeId) -> bool {
        if self.focused_node.is_some_and(|focused| focused != node) {
            self.commit_active_edit();
        }
        if !self.doc.dom().is_live(node) || !self.focus_scope().focusable(node) {
            self.set_focused(None);
            self.editor = None;
            self.active_form = None;
            return false;
        }
        self.focus_cue.key();
        if let Some(kind) = self.editable_kind(node) {
            self.activate_editable(node, kind);
        } else {
            self.set_focused(Some(node));
            self.editor = None;
            self.active_form = self.form_ancestor(node);
        }
        self.doc.scroll_accessible_node_into_view(node);
        true
    }

    /// Follows the link that has the focus.
    pub(super) fn follow_focused_link(&mut self) -> Option<SessionClick> {
        let link = self.focused_node.filter(|node| {
            self.tag(*node)
                .is_some_and(|tag| tag.eq_ignore_ascii_case("a"))
                && self.attribute(*node, "href").is_some()
        })?;
        Some(if self.events.is_some() {
            self.authored_click(link, |session| session.click_default(link, None))
        } else {
            self.click_default(link, None)
        })
    }
}
