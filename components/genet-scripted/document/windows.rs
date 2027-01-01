use super::*;
use genet_host_api::{WindowId, WindowRequest};
use script_runtime_api::SharedHost;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
};

pub(super) type Presentations = BTreeMap<WindowId, Weak<RefCell<View>>>;

pub(super) type Admission = (WindowId, WindowRequest, LiveWindow);
type Policy = Rc<dyn Fn(&WindowRequest) -> genet_host_api::WindowAnswer>;

pub(super) struct View {
    children: std::collections::VecDeque<Admission>,
    policy: Rc<RefCell<Option<genet_host_api::WindowPolicy>>>,
    _decision: Policy,
    generation: u64,
    host: SharedHost,
    cssom: LiveryCssom,
    address: String,
    closed: bool,
    pressed: Option<NodeId>,
    input: Vec<(NodeId, Input)>,
    key_cancelled: bool,
}

enum Input {
    Click,
    Focus(bool),
    Key(String, bool, bool, script_runtime_api::FormKeyModifiers),
    Edit(&'static str, String, &'static str),
}

pub struct LiveWindow(Rc<RefCell<View>>);

impl LiveWindow {
    pub fn set_window_policy(&self, policy: genet_host_api::WindowPolicy) {
        self.0.borrow().policy.replace(Some(policy));
    }

    pub fn take_opened_window(&self) -> Option<Admission> {
        self.0.borrow_mut().children.pop_front()
    }

    pub fn revision(&self) -> (u64, u64) {
        let v = self.0.borrow();
        let h = v.host.borrow();
        let (base, changes) = h.dom.pending_mutations();
        (v.generation, base.wrapping_add(changes.len() as u64))
    }

    pub fn with_retained_styled_frame_and_dom<R>(
        &self,
        read: impl FnOnce(
            &genet_scripted_dom::ScriptedDom,
            &genet_livery::StylePlane<NodeId>,
            &genet_livery::LiveryLayout<NodeId>,
            (f32, f32),
            (u32, u32),
        ) -> R,
    ) -> Option<R> {
        let v = self.0.borrow();
        let host = v.host.borrow();
        v.cssom
            .with_retained_styled_frame(|styles, fragments, scroll, viewport| {
                read(&host.dom, styles, fragments, scroll, viewport)
            })
    }

    pub fn links(&self) -> Vec<(String, [f32; 4])> {
        let v = self.0.borrow();
        let host = v.host.borrow();
        let mut links = Vec::new();
        collect_livery_links(&host.dom, host.dom.document(), &v.cssom, &mut links);
        let base = host.document_base_url();
        links
            .into_iter()
            .map(|(href, rect)| {
                (
                    crate::resolve_href(base.as_deref().unwrap_or("about:blank"), &href),
                    rect,
                )
            })
            .collect()
    }

    pub fn address(&self) -> String {
        self.0.borrow().address.clone()
    }
    pub fn closed(&self) -> bool {
        self.0.borrow().closed
    }
    pub fn frame(&self, width: u32, height: u32) -> Result<genet_render::RenderedFrame, String> {
        let view = self.0.borrow();
        if view.closed {
            return Err("window closed".into());
        }
        view.host.borrow_mut().viewport_size = (width as f32, height as f32);
        let mut list = view
            .cssom
            .frame_host(&view.host, width, height)
            .map_err(|e| e.to_string())?;
        if let Some(color) = list.root_canvas_color() {
            list.fill_canvas(color);
        }
        genet_render::translate_frame(&list).map_err(|e| e.to_string())
    }

    pub fn scroll_by(&self, dx: f32, dy: f32) -> bool {
        let v = self.0.borrow();
        !v.closed && v.cssom.scroll_by(dx, dy)
    }

    pub fn text_target(&self, text: &str) -> Option<([f32; 2], [f32; 2])> {
        let v = self.0.borrow();
        if v.closed {
            return None;
        }
        v.cssom.text_target(text)
    }

    pub fn pointer(&self, x: f32, y: f32, down: bool) -> bool {
        let mut view = self.0.borrow_mut();
        if view.closed {
            return false;
        }
        let hit = view.cssom.hit_test_host(&view.host, x, y);
        if down {
            view.pressed = hit;
            return hit.is_some();
        }
        let Some(pressed) = view.pressed.take() else {
            return false;
        };
        if hit == Some(pressed) {
            view.host.borrow_mut().pointer = Some((x, y));
            view.input.push((pressed, Input::Click));
        }
        true
    }

    pub fn focus_move(&self, backward: bool) -> bool {
        let mut v = self.0.borrow_mut();
        if v.closed {
            return false;
        }
        let (current, next) = {
            let h = v.host.borrow();
            let current = h.active_focus();
            let next = genet_events::focus::FocusScope::new(&h.dom, h.dom.document())
                .sequential_where(current, backward, true, |node| {
                    v.cssom
                        .fragment_rect(node)
                        .is_some_and(|[_, _, w, h]| w > 0. && h > 0.)
                });
            (current, next)
        };
        if let Some(old) = current {
            v.input.push((old, Input::Focus(false)))
        }
        if let Some(next) = next {
            v.input.push((next, Input::Focus(true)))
        }
        next.is_some()
    }

    pub fn blur(&self) {
        let mut v = self.0.borrow_mut();
        let current = v.host.borrow().active_focus();
        if let Some(old) = current {
            v.input.push((old, Input::Focus(false)))
        }
    }

    pub fn editable(&self) -> bool {
        let v = self.0.borrow();
        let h = v.host.borrow();
        !v.closed
            && h.active_focus()
                .is_some_and(|node| h.dom.can_user_edit_text_control(node))
    }

    pub fn edit(&self, op: &'static str, text: &str, kind: &'static str) -> bool {
        if !self.editable() {
            return false;
        }
        let mut v = self.0.borrow_mut();
        let current = v.host.borrow().active_focus();
        if let Some(node) = current {
            v.input.push((node, Input::Edit(op, text.into(), kind)))
        }
        current.is_some()
    }

    pub fn key(&self, key: &str, down: bool, repeat: bool, mods: [bool; 4]) -> bool {
        let mut v = self.0.borrow_mut();
        let current = v.host.borrow().active_focus();
        if v.closed {
            return false;
        }
        if let Some(node) = current {
            let [alt, ctrl, meta, shift] = mods;
            v.input.push((
                node,
                Input::Key(
                    key.into(),
                    down,
                    repeat,
                    script_runtime_api::FormKeyModifiers {
                        alt,
                        ctrl,
                        meta,
                        shift,
                    },
                ),
            ));
        }
        current.is_some()
    }

    pub fn cancel(&self) -> bool {
        self.0.borrow_mut().pressed.take().is_some()
    }
}

impl<E: ScriptEngine> LiveryScriptedDocument<E> {
    fn window_view(&self, id: WindowId) -> Option<View> {
        let (local, host, address) = self.rt.presented_window(id)?;
        let cssom = local
            .and_then(|realm| self.child_cssoms.borrow().get(&realm).cloned())
            .unwrap_or_else(|| {
                let (w, h) = host.borrow().viewport_size;
                LiveryCssom::install_live_for_host(
                    &host,
                    self.bridge.clone(),
                    address.clone(),
                    ResourceLimits::default(),
                    Device::screen(w, h),
                )
            });
        let policy = Rc::new(RefCell::new(None::<genet_host_api::WindowPolicy>));
        let rules = policy.clone();
        let decision: Policy = Rc::new(move |request| {
            rules
                .borrow()
                .as_ref()
                .map_or(genet_host_api::WindowAnswer::Refuse, |policy| {
                    policy(request)
                })
        });
        self.rt.register_window_policy(id, &decision);
        Some(View {
            children: Default::default(),
            policy,
            _decision: decision,
            generation: 1,
            host,
            cssom,
            address,
            closed: false,
            pressed: None,
            input: Vec::new(),
            key_cancelled: false,
        })
    }

    pub fn take_opened_window(&mut self) -> Option<Admission> {
        self.receive_windows();
        self.new_windows.pop_front()
    }

    fn receive_windows(&mut self) {
        while let Some((source, id, request)) = self.rt.take_window_admission() {
            let Some(view) = self.window_view(id) else {
                continue;
            };
            let view = Rc::new(RefCell::new(view));
            self.windows.insert(id, Rc::downgrade(&view));
            let child = (id, request, LiveWindow(view));
            if let Some(source) = source {
                if let Some(owner) = self.windows.get(&source).and_then(Weak::upgrade) {
                    owner.borrow_mut().children.push_back(child);
                }
            } else {
                self.new_windows.push_back(child);
            }
        }
    }

    pub fn retire_opener(&mut self) -> Result<(), String> {
        self.lifecycle.resume();
        self.lifecycle.set_hidden(false);
        self.new_windows.clear();
        self.rt
            .retire_host_window()
            .map_err(|error| self.rt.describe_error(&error))?;
        Ok(())
    }

    pub(super) fn retire_presentations(&self) {
        for view in self.windows.values().filter_map(Weak::upgrade) {
            view.borrow_mut().closed = true;
        }
    }

    pub(super) fn window_input_pending(&self) -> bool {
        self.windows
            .values()
            .any(|view| view.upgrade().is_none_or(|v| !v.borrow().input.is_empty()))
    }

    pub(super) fn dispatch_window_input(&mut self) {
        for (&id, view) in &self.windows {
            let Some(view) = view.upgrade() else {
                if let Err(e) = self.rt.dismiss_window(id) {
                    report_runtime_task_error(&mut self.rt, "window close", e)
                }
                continue;
            };
            let mut v = view.borrow_mut();
            let input = std::mem::take(&mut v.input);
            let host = v.host.clone();
            for (node, action) in input {
                let result = self.rt.with_window_input(id, &host, node, |rt, node| {
                    let raw = node.raw();
                    match action {
                        Input::Click => {
                            v.key_cancelled = false;
                            rt.dispatch_pointer_focus(raw)?;
                            if host.borrow().dom.is_live(node) {
                                rt.dispatch_pointer_activation(raw, None)?;
                            }
                        },
                        Input::Focus(focused) => {
                            if focused {
                                rt.note_focus_key(node);
                            }
                            if rt.dispatch_host_focus_step(raw, focused)? && focused {
                                host.borrow_mut().focus_to_show = Some(node);
                            }
                        },
                        Input::Key(key, down, repeat, mods) => {
                            if host.borrow().active_focus() != Some(node) {
                                return Ok(());
                            }
                            let allowed =
                                rt.dispatch_host_key_step(raw, &key, down, repeat, mods)?;
                            v.key_cancelled = down && !allowed;
                        },
                        Input::Edit(op, text, kind) => {
                            if !v.key_cancelled && host.borrow().active_focus() == Some(node) {
                                rt.dispatch_host_text_edit(raw, op, &text, kind)?;
                            }
                        },
                    }
                    rt.finish_host_input();
                    Ok(())
                });
                if let Err(e) = result {
                    report_runtime_task_error(&mut self.rt, "window input", e)
                }
            }
        }
    }

    pub(super) fn refresh_presentations(&mut self) {
        let mut retired = Vec::new();
        for (&id, slot) in &self.windows {
            let Some(view) = slot.upgrade() else {
                retired.push(id);
                continue;
            };
            let mut v = view.borrow_mut();
            match self.rt.presented_window(id) {
                None => {
                    v.closed = true;
                    retired.push(id);
                },
                Some((_, host, url)) if Rc::ptr_eq(&v.host, &host) => v.address = url,
                Some(_) => {
                    if let Some(mut next) = self.window_view(id) {
                        next.generation = v.generation.wrapping_add(1);
                        next.children = std::mem::take(&mut v.children);
                        next.policy.replace(v.policy.take());
                        *v = next
                    }
                },
            }
        }
        for id in retired {
            self.windows.remove(&id);
        }
        self.receive_windows();
    }
}
