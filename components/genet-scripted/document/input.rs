use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDom;
use script_engine_api::{RealmId, ScriptEngine};
use script_runtime_api::FormKeyModifiers;

use super::{LiveryScriptedDocument, ScrollKey, report_runtime_task_error};

impl<E: ScriptEngine> LiveryScriptedDocument<E> {
    pub fn scroll_at(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        if self.lifecycle.frozen {
            return false;
        }
        self.send_pointer_work();
        let moved = self.rt.wheel_at(x, y, dx, dy).unwrap_or_else(|error| {
            report_runtime_task_error(&mut self.rt, "wheel", error);
            false
        });
        self.flush_dom_capture();
        moved
    }

    pub fn set_window_focus(&mut self, focused: bool) {
        if let Err(error) = self.rt.set_window_focus(focused) {
            report_runtime_task_error(&mut self.rt, "window focus", error);
        }
        self.flush_dom_capture();
    }

    pub fn scroll_for_key(&mut self, key: ScrollKey) -> bool {
        self.rt.scroll_from_focus(|height| match key {
            ScrollKey::Up => (0.0, -40.0),
            ScrollKey::Down => (0.0, 40.0),
            ScrollKey::Left => (-40.0, 0.0),
            ScrollKey::Right => (40.0, 0.0),
            ScrollKey::PageUp => (0.0, -height * 0.9),
            ScrollKey::PageDown => (0.0, height * 0.9),
            ScrollKey::Home => (-f32::MAX, -f32::MAX),
            ScrollKey::End => (-f32::MAX, f32::MAX),
        })
    }

    pub fn window_has_focus(&self) -> bool {
        self.rt.window_has_focus()
    }

    fn read_field<T>(&self, read: impl FnOnce(RealmId, &ScriptedDom, NodeId) -> T) -> Option<T> {
        if !self.window_has_focus() {
            return None;
        }
        let realm = self.rt.focused_place();
        let node = self.rt.focused_node()?;
        let host = self.rt.host_in_realm(realm).ok()?;
        let host = host.borrow();
        Some(read(realm, &host.dom, node))
    }

    pub fn clear_host_focus(&mut self) {
        if let Some(node) = self.rt.focused_node() {
            let _ = self.rt.dispatch_host_focus_step(node.raw(), false);
            self.rt.finish_host_input();
        }
    }

    pub fn focus_host_node(&mut self, node: NodeId) -> bool {
        self.rt.dispatch_pointer_focus(node.raw()).unwrap_or(false)
            && self.rt.focused_node().is_some()
    }

    pub fn host_editable_focus(&self) -> bool {
        self.read_field(|_, dom, node| dom.can_user_edit_text_control(node))
            .unwrap_or(false)
    }

    pub fn host_text_input_state(&self) -> Option<genet_render::text_input::SessionTextInputState> {
        self.read_field(|realm, dom, node| {
            let editing = dom.form_control_editing_value(node)?;
            let focus = match editing.selection_direction {
                layout_dom_api::SelectionDirection::Backward => editing.selection_start,
                _ => editing.selection_end,
            }
            .unwrap_or_else(|| editing.value.encode_utf16().count().min(u32::MAX as usize) as u32);
            let byte = genet_scripted_dom::form_edit_byte_offset_from_utf16(&editing.value, focus);
            let mut caret = self.cssom_of(realm)?.text_control_caret(dom, node, byte)?;
            let mut place = realm;
            while place != self.rt.top_realm() {
                let child = self.rt.host_in_realm(place).ok()?;
                let (outer, parent, owner) = child.borrow().embedding_element(place)?;
                let geometry = parent.borrow().geometry.clone()?;
                let origin = geometry.point_places(owner.raw(), 0.0, 0.0)?.in_content_box;
                caret[0] -= origin[0];
                caret[1] -= origin[1];
                place = outer;
            }
            genet_render::text_input::text_input_state(dom, node, caret)
        })?
    }

    pub fn host_selected_text(&self) -> Option<String> {
        self.read_field(|_, dom, node| genet_render::text_input::selected_text(dom, node))
            .flatten()
            .or_else(|| self.text_under_selection())
    }

    pub fn host_has_focus(&self) -> bool {
        self.window_has_focus() && self.rt.focused_node().is_some()
    }

    pub fn host_focused_is_textarea(&self) -> bool {
        self.read_field(|_, dom, node| {
            dom.element_name(node)
                .is_some_and(|name| name.local.as_str() == "textarea")
        })
        .unwrap_or(false)
    }

    fn editable(&self) -> Option<NodeId> {
        self.read_field(|_, dom, node| dom.can_user_edit_text_control(node).then_some(node))?
    }

    pub fn host_text_input(&mut self, operation: &str, text: &str, input_type: &str) -> bool {
        let Some(node) = self.editable() else {
            return false;
        };
        let result = self
            .rt
            .dispatch_host_text_edit(node.raw(), operation, text, input_type);
        self.finish_host_key();
        result.is_ok_and(|value| value != "rejected")
    }

    pub fn host_composition(&mut self, phase: &str, text: &str) -> bool {
        let Some(node) = self.editable() else {
            return false;
        };
        let _ = self.rt.dispatch_host_composition(node.raw(), phase, text);
        self.rt.finish_host_input();
        self.rt.focused_node() == Some(node)
    }

    pub fn host_has_preedit(&self) -> bool {
        self.rt.is_composing()
    }

    pub fn cancel_host_preedit(&mut self) -> bool {
        if !self.rt.is_composing() {
            return false;
        }
        if let Some(node) = self.rt.focused_node() {
            let _ = self
                .rt
                .dispatch_host_composition(node.raw(), "compositionend", "");
        }
        self.rt.finish_host_input();
        true
    }

    pub fn move_host_focus(&mut self, backward: bool) -> bool {
        self.move_focus(backward, true)
    }

    pub fn move_focus(&mut self, backward: bool, wrap: bool) -> bool {
        self.rt.move_focus(backward, wrap).unwrap_or(false)
    }

    pub fn dispatch_host_key(
        &mut self,
        key: &str,
        down: bool,
        repeat: bool,
        alt: bool,
        ctrl: bool,
        meta: bool,
        shift: bool,
    ) -> bool {
        if !self.window_has_focus() {
            return false;
        }
        let modifiers = FormKeyModifiers {
            alt,
            ctrl,
            meta,
            shift,
        };
        let allowed = self
            .rt
            .dispatch_focused_key_step(key, down, repeat, modifiers)
            .unwrap_or(false);
        self.drain_validation_reports();
        self.flush_dom_capture();
        !allowed
    }
}
