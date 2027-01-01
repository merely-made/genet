use genet_events::focus::FocusScope;
use layout_dom_api::LayoutDom;
use script_engine_api::{CallCx, NativeFn, RealmId, ScriptEngine};

use crate::dom::{adoption::find_owner, reflect_pinned};
use crate::form_submission::key_details;
use crate::{AgentState, FormKeyModifiers, HostState, NodeId, Runtime};

/// From the top document of a window down to the document that holds focus.
pub(crate) fn path(agent: &AgentState, root: RealmId) -> impl Iterator<Item = RealmId> + '_ {
    std::iter::successors(Some(root), |realm| {
        let host = agent.hosts.get(realm)?.borrow();
        let frame = host
            .focused_node
            .filter(|&id| host.enters_frame && host.dom.is_connected(id))?;
        agent.frames.shown_by(frame)
    })
}

impl AgentState {
    /// The host only speaks of its own window. Windows opened by the page count as awake.
    fn sleeps(&self, root: RealmId) -> bool {
        self.window_blurred && root == self.frames.top_realm()
    }

    pub(crate) fn host_sleeps(&self, asked: &HostState) -> bool {
        self.window_blurred
            && self
                .hosts
                .iter()
                .find(|(_, host)| std::ptr::eq(host.as_ptr(), asked))
                .is_some_and(|(&realm, _)| self.sleeps(self.frames.root_of(realm)))
    }

    pub(crate) fn focus_is_outside(&self) -> bool {
        self.focus_outside.contains(&self.frames.top_realm())
    }

    fn set_outside(&mut self, root: RealmId, outside: bool) {
        if outside {
            let hosts = &self.hosts;
            self.focus_outside.retain(|realm| hosts.contains_key(realm));
            self.focus_outside.insert(root);
        } else {
            self.focus_outside.remove(&root);
        }
    }
}

pub(crate) struct FocusFact;

impl<E: ScriptEngine> NativeFn<E> for FocusFact {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(raw) = cx.reflector_data(&value) else {
            return Ok(cx.make_null());
        };
        let node = find_owner(cx, raw)?;
        let what = cx.arg(1);
        let what = cx.value_to_string(&what)?;
        let Some(agent) = node.host().borrow().agent.upgrade() else {
            return Ok(cx.make_null());
        };
        let realm = node.owner_realm();
        let root = agent.borrow().frames.root_of(realm);
        if matches!(what.as_str(), "leave" | "enter") {
            agent.borrow_mut().set_outside(root, what == "leave");
            return Ok(cx.make_null());
        }
        let id = {
            let a = agent.borrow();
            let document = |a: &AgentState, r| a.hosts.get(&r).map(|h| h.borrow().dom.document());
            match what.as_str() {
                "holder" if !a.focus_outside.contains(&root) => {
                    path(&a, root).last().and_then(|r| document(&a, r))
                },
                "shown" => a.frames.shown_by(node.id()).and_then(|r| document(&a, r)),
                "place" => document(&a, realm),
                "around" => node
                    .host()
                    .borrow()
                    .embedding_element(realm)
                    .map(|(_, _, frame)| frame),
                "has" => {
                    let has = !a.sleeps(root)
                        && !a.focus_outside.contains(&root)
                        && path(&a, root).any(|r| r == realm);
                    return cx.make_string(if has { "1" } else { "" });
                },
                "sleeping" => return cx.make_string(if a.sleeps(root) { "1" } else { "" }),
                _ => None,
            }
        };
        match id {
            Some(id) => reflect_pinned::<E>(cx, id.raw()),
            None => Ok(cx.make_null()),
        }
    }
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn focused_place(&self) -> RealmId {
        path(&self.agent.borrow(), self.top_realm())
            .last()
            .expect("top document")
    }

    pub fn window_has_focus(&self) -> bool {
        !self.agent.borrow().window_blurred
    }

    pub fn focused_node(&self) -> Option<NodeId> {
        self.focused_target().1
    }

    /// Resolve both parts of the target before a listener can change focus.
    pub fn focused_target(&self) -> (RealmId, Option<NodeId>) {
        let realm = self.focused_place();
        let node = self.host_in_realm(realm).ok().and_then(|host| {
            let host = host.borrow();
            host.focused_node
                .filter(|&id| FocusScope::new(&host.dom, host.dom.document()).available(id))
        });
        (realm, node)
    }

    fn focus_document(&self, realm: RealmId) -> Option<NodeId> {
        Some(self.host_in_realm(realm).ok()?.borrow().dom.document())
    }

    pub fn set_window_focus(&mut self, focused: bool) -> Result<(), E::Error> {
        if self.window_has_focus() == focused {
            return Ok(());
        }
        let realm = self.focused_place();
        self.agent.borrow_mut().window_blurred = !focused;
        if !self.agent.borrow().focus_is_outside() {
            if let Some(doc) = self.focus_document(realm) {
                self.private_form_host(
                    doc.raw(),
                    "windowFocus",
                    if focused { "yes" } else { "no" },
                )?;
            }
        }
        Ok(())
    }

    /// Looks for the next candidate in one document, respecting its own tabindex scopes.
    fn tab_stop(&self, realm: RealmId, after: Option<NodeId>, back: bool) -> Option<NodeId> {
        let host = self.host_in_realm(realm).ok()?;
        let geometry = host.borrow().geometry.clone();
        if let Some(g) = geometry
            .as_ref()
            .filter(|_| host.borrow().focus_to_show.is_some())
        {
            g.viewport_scroll();
        }
        let host = host.borrow();
        let scope = FocusScope::new(&host.dom, host.dom.document());
        scope.sequential_where(after, back, false, |node| {
            geometry
                .as_ref()
                .is_none_or(|g| g.rendered_for_focus(node.raw()))
        })
    }

    fn tab_from(
        &self,
        mut realm: RealmId,
        mut after: Option<NodeId>,
        back: bool,
    ) -> Option<NodeId> {
        loop {
            if let Some(mut next) = self.tab_stop(realm, after, back) {
                loop {
                    let shown = self.agent.borrow().frames.shown_by(next);
                    let Some(child) = shown else {
                        return Some(next);
                    };
                    let Some(inner) = self.tab_stop(child, None, back) else {
                        return self.focus_document(child);
                    };
                    next = inner;
                }
            }
            let host = self.host_in_realm(realm).ok()?;
            let (parent, _, frame) = host.borrow().embedding_element(realm)?;
            realm = parent;
            after = Some(frame);
        }
    }

    pub fn move_focus(&mut self, back: bool, wrap: bool) -> Result<bool, E::Error> {
        if !self.window_has_focus() {
            return Ok(false);
        }
        let (realm, node) = self.focused_target();
        let after = node.or_else(|| {
            if self.agent.borrow().focus_is_outside() {
                return None;
            }
            let host = self.host_in_realm(realm).ok()?;
            let host = host.borrow();
            host.focus_start.filter(|&id| host.dom.is_connected(id))
        });
        let next = self.tab_from(realm, after, back).or_else(|| {
            if wrap {
                self.tab_from(self.top_realm(), None, back)
            } else {
                None
            }
        });
        if let Some(next) = next {
            self.note_focus_key(next);
            return self.private_form_host(next.raw(), "focusTab", "");
        }
        if let Some(doc) = self.focus_document(self.top_realm()) {
            self.private_form_host(doc.raw(), "focusOutside", "")?;
        }
        Ok(false)
    }

    pub fn dispatch_focused_key_step(
        &mut self,
        key: &str,
        down: bool,
        repeat: bool,
        modifiers: FormKeyModifiers,
    ) -> Result<bool, E::Error> {
        if !self.window_has_focus() {
            return Ok(false);
        }
        let Some(doc) = self.focus_document(self.focused_place()) else {
            return Ok(false);
        };
        self.note_key(doc.raw(), key, down, modifiers);
        let details = key_details(key, down, repeat, modifiers);
        Ok(self
            .private_form_host_result(doc.raw(), "focusKey", &details, false)?
            .is_some_and(|value| value != "false"))
    }

    pub fn dispatch_focused_key(
        &mut self,
        key: &str,
        down: bool,
        repeat: bool,
        modifiers: FormKeyModifiers,
    ) -> Result<bool, E::Error> {
        let allowed = self.dispatch_focused_key_step(key, down, repeat, modifiers)?;
        if allowed && down && key == "Tab" && !modifiers.alt && !modifiers.meta && !modifiers.ctrl {
            self.move_focus(modifiers.shift, false)?;
        }
        self.finish_host_input();
        Ok(allowed)
    }
}
