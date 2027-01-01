use layout_dom_api::LayoutDom;
use script_engine_api::ScriptEngine;

use crate::{HostState, NodeId, Runtime, SharedHost};

#[derive(Default)]
pub(crate) struct ViewEvents {
    size: Option<(f32, f32)>,
    scroll: (f32, f32),
}

impl HostState {
    fn resized(&self) -> bool {
        self.view_events
            .size
            .is_some_and(|size| size != self.viewport_size)
    }

    fn scrolled(&self) -> bool {
        self.view_events.scroll != self.viewport_scroll
            || self
                .geometry
                .as_ref()
                .is_some_and(|g| g.has_scroll_targets())
    }
}

fn scroll_here(host: &SharedHost, node: NodeId, dx: f32, dy: f32) -> bool {
    let geometry = host.borrow().geometry.clone();
    if let Some(offset) = geometry.and_then(|g| g.scroll_from(node.raw(), dx, dy)) {
        host.borrow_mut().viewport_scroll = offset;
        return true;
    }
    false
}

impl<E: ScriptEngine> Runtime<E> {
    /// Dispatches one wheel event. Cancellation consumes the input before any default action.
    pub fn wheel_at(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> Result<bool, E::Error> {
        let path = self.aim_from_top((x.into(), y.into()));
        let Some(hit) = path.last() else {
            return Ok(false);
        };
        if !self.dispatch_wheel_event(
            hit.node.raw(),
            hit.place.0,
            hit.place.1,
            dx.into(),
            dy.into(),
            0,
        )? {
            return Ok(true);
        }
        for spot in path.into_iter().rev() {
            let Ok(host) = self.host_in_realm(spot.realm) else {
                continue;
            };
            if scroll_here(&host, spot.node, dx, dy) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn scroll_from_focus(&self, delta: impl Fn(f32) -> (f32, f32)) -> bool {
        if !self.window_has_focus() || self.agent.borrow().focus_is_outside() {
            return false;
        }
        let path: Vec<_> = crate::focus::path(&self.agent.borrow(), self.top_realm()).collect();
        for realm in path.into_iter().rev() {
            let Ok(host) = self.host_in_realm(realm) else {
                continue;
            };
            let (node, height) = {
                let h = host.borrow();
                let node = h
                    .focused_node
                    .or(h.focus_start)
                    .filter(|&id| h.dom.is_connected(id))
                    .unwrap_or_else(|| h.dom.document());
                (node, h.viewport_size.1)
            };
            let (dx, dy) = delta(height);
            if scroll_here(&host, node, dx, dy) {
                return true;
            }
        }
        false
    }

    pub(crate) fn view_events_pending(&self) -> bool {
        self.document_realms().into_iter().any(|realm| {
            self.host_in_realm(realm).is_ok_and(|host| {
                let host = host.borrow();
                host.resized() || host.scrolled()
            })
        })
    }

    /// Take the whole turn before listeners can enqueue work for the next one.
    pub(crate) fn send_view_events(&mut self) -> Result<(), E::Error> {
        let mut windows = Vec::new();
        let mut scrollers = Vec::new();
        for realm in self.document_realms() {
            let Ok(host) = self.host_in_realm(realm) else {
                continue;
            };
            let mut host = host.borrow_mut();
            let doc = host.dom.document();
            if host.resized() {
                windows.push((realm, doc));
            }
            host.view_events.size = Some(host.viewport_size);
            if !host.scrolled() {
                continue;
            }
            let mut targets = host
                .geometry
                .as_ref()
                .map(|g| g.take_scroll_targets())
                .unwrap_or_default();
            if host.viewport_scroll != host.view_events.scroll && !targets.contains(&None) {
                targets.push(None);
            }
            host.view_events.scroll = host.viewport_scroll;
            for target in targets {
                scrollers.push((realm, target.map(NodeId::from_raw).unwrap_or(doc)));
            }
        }
        for (kind, targets) in [
            ("resize", &windows),
            ("scroll", &scrollers),
            ("scrollend", &scrollers),
        ] {
            for &(realm, target) in targets {
                if self.host_in_realm(realm).is_ok_and(|h| {
                    let host = h.borrow();
                    host.dom.document() == target || host.dom.is_connected(target)
                }) {
                    self.private_form_host(target.raw(), "viewEvent", kind)?;
                }
            }
        }
        Ok(())
    }
}
