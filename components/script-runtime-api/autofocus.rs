// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{LayoutDom, Runtime, ScriptEngine};
use genet_events::focus::FocusScope;

impl<E: ScriptEngine> Runtime<E> {
    pub(super) fn autofocus_pending(&self) -> bool {
        let agent = self.agent.borrow();
        agent.hosts.iter().any(|(&realm, host)| {
            agent.frames.document_is_active(realm)
                && !host.borrow().dom.autofocus_candidates().is_empty()
        })
    }

    /// Flush in rendering order, before taking the animation callback snapshot.
    /// Drop every host borrow before dispatch: focus handlers can remove a
    /// frame, move focus again, or synchronously insert another candidate.
    pub(super) fn flush_autofocus(&mut self) -> Result<(), E::Error> {
        if !self.autofocus_pending() {
            return Ok(());
        }
        let mut realms = vec![self.top_realm()];
        let mut next = 0;
        while next < realms.len() {
            let realm = realms[next];
            next += 1;
            realms.extend(self.frame_realms(realm).into_iter().map(|(_, id)| id));
        }
        for realm in realms {
            let Ok(host) = self.host_in_realm(realm) else {
                continue;
            };
            let target = {
                let mut host = host.borrow_mut();
                if host.dom.autofocus_candidates().is_empty() {
                    continue;
                }
                if !self.agent.borrow().frames.autofocus_allowed(realm) {
                    host.dom.finish_autofocus(false);
                    continue;
                }
                let scope = FocusScope::new(&host.dom, host.dom.document());
                let target = scope.autofocus();
                let done = target.is_some() || host.focused_node.is_some();
                host.dom.finish_autofocus(done);
                target
            };
            if let Some(id) = target {
                self.call_event_task(realm, "__flushAutofocus", &[&id.raw().to_string()])
                    .map_err(|error| self.engine_error(&error.to_string()))?;
                self.perform_microtask_checkpoint();
            }
        }
        Ok(())
    }
}
