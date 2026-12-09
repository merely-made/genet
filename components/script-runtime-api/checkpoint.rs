// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTML's "perform a microtask checkpoint", one step list for its two callers:
//! the runtime between tasks, and the dispatch walk after each listener of an
//! event dispatched from a task. There "clean up after running script" finds the
//! JavaScript execution context stack empty (only the host's own frames are
//! left), so the checkpoint runs inside the dispatch, before the next listener.
//!
//! <https://html.spec.whatwg.org/multipage/webappapis.html#perform-a-microtask-checkpoint>

use std::cell::RefCell;
use std::rc::Rc;

use script_engine_api::{MAIN_REALM, RealmId, ScriptEngine};

use crate::{AgentState, PendingTraceEvent, Runtime, SharedHost};

/// What a checkpoint needs from whoever runs it.
pub(crate) trait CheckpointSite {
    /// Every live document realm, the top-level one first.
    fn hosts(&self) -> Vec<(RealmId, SharedHost)>;
    /// Run a realm's private task hook with no arguments.
    fn call_hook(&mut self, realm: RealmId, name: &'static str) -> Result<(), String>;
    /// Run a realm's private task hook with one string argument.
    fn call_hook_with(
        &mut self,
        realm: RealmId,
        name: &'static str,
        arg: &str,
    ) -> Result<(), String>;
    /// Run the job queue to quiescence; the first uncatchable error, if any.
    fn pump(&mut self) -> Option<String>;
    fn report(&mut self, message: &str);
}

/// The checkpoint's steps. A checkpoint reached while one is running does
/// nothing (steps 1 and 2).
pub(crate) fn perform(agent: &RefCell<AgentState>, site: &mut impl CheckpointSite) {
    if agent.borrow().performing_microtask_checkpoint.replace(true) {
        return;
    }
    // Custom element reactions recorded with no reactions scope open (the
    // parser, a native host edit) go to the backup element queue, which the
    // bootstrap processes in a microtask of this checkpoint.
    let reacting = realms_where(site, |host| host.dom.has_reaction_candidates());
    for realm in reacting {
        if let Err(error) = site.call_hook(realm, "__cePump") {
            site.report(&format!("custom element reactions: {error}"));
        }
    }
    image_births(site);
    // MutationObserver: hand the arena's pending record to the registry before
    // the queue is pumped, so "notify mutation observers" is a microtask of
    // *this* checkpoint. Costs nothing until something observes.
    let observing = realms_where(site, |host| host.dom.is_observing());
    for realm in observing {
        if let Err(error) = site.call_hook(realm, "__moPump") {
            site.report(&format!("MutationObserver delivery: {error}"));
        }
    }
    // Step 3: "While the event loop's microtask queue is not empty". The VM
    // owns the queue, budget behaviour, and kept-object cleanup. An error the
    // engine could not throw (a limit, say) would otherwise cost the page its
    // work without a trace: report it like any script failure.
    if let Some(error) = site.pump() {
        site.report(&format!("Job queue error: {error}"));
    }
    // Step 5: "Cleanup Indexed Database transactions", in each global that
    // used IndexedDB since the last checkpoint.
    let cleaning: Vec<RealmId> = site
        .hosts()
        .into_iter()
        .filter_map(|(realm, host)| {
            std::mem::take(&mut host.borrow_mut().idb.cleanup).then_some(realm)
        })
        .collect();
    for realm in cleaning {
        if let Err(error) = site.call_hook(realm, "__idbCleanup") {
            site.report(&format!("IndexedDB cleanup: {error}"));
        }
    }
    agent.borrow().performing_microtask_checkpoint.set(false);
}

/// Start the request of every `img` a document's store allocated since the
/// last pass (parser, clone, markup insertion), in that document's realm.
pub(crate) fn image_births(site: &mut impl CheckpointSite) {
    for (realm, host) in site.hosts() {
        let births = {
            let mut host = host.borrow_mut();
            if !host.dom.has_image_births() {
                continue;
            }
            host.dom.take_image_births()
        };
        let ids = births
            .iter()
            .map(|id| id.raw().to_string())
            .collect::<Vec<_>>()
            .join(",");
        // A realm without image requests (no window) has no hook.
        let _ = site.call_hook_with(realm, "__imgBirths", &ids);
    }
}

fn realms_where(
    site: &impl CheckpointSite,
    test: impl Fn(&crate::HostState) -> bool,
) -> Vec<RealmId> {
    site.hosts()
        .into_iter()
        .filter_map(|(realm, host)| test(&host.borrow()).then_some(realm))
        .collect()
}

/// The runtime's own checkpoint, between tasks.
pub(crate) struct RuntimeSite<'a, E: ScriptEngine>(pub(crate) &'a mut Runtime<E>);

impl<E: ScriptEngine> CheckpointSite for RuntimeSite<'_, E> {
    fn hosts(&self) -> Vec<(RealmId, SharedHost)> {
        std::iter::once((self.0.top_realm(), self.0.host.clone()))
            .chain(self.0.child_hosts())
            .collect()
    }
    fn call_hook(&mut self, realm: RealmId, name: &'static str) -> Result<(), String> {
        self.0
            .call_task(realm, name, &[])
            .map(drop)
            .map_err(|error| error.to_string())
    }
    fn call_hook_with(
        &mut self,
        realm: RealmId,
        name: &'static str,
        arg: &str,
    ) -> Result<(), String> {
        self.0
            .call_task(realm, name, &[arg])
            .map(drop)
            .map_err(|error| error.to_string())
    }
    fn pump(&mut self) -> Option<String> {
        self.0.engine.pump_microtasks();
        self.0.engine.take_pump_error()
    }
    fn report(&mut self, message: &str) {
        self.0.report_script_exception(message, None);
    }
}

/// A checkpoint run from inside a native call: the dispatch walk's, after a
/// listener of an event dispatched from a task returns.
struct CallSite<'a, 'cx, E: ScriptEngine + 'cx> {
    cx: &'a mut E::CallCx<'cx>,
    agent: &'a RefCell<AgentState>,
}

impl<'cx, E: ScriptEngine + 'cx> CallSite<'_, 'cx, E> {
    fn call(&mut self, realm: RealmId, name: &'static str, args: &[&str]) -> Result<(), String> {
        let hook = self
            .agent
            .borrow()
            .task_hooks
            .get(&(realm, name))
            .cloned()
            .ok_or("private task hook is unavailable")?;
        let function = hook
            .downcast_ref::<E::Value>()
            .ok_or("private task hook belongs to another engine")?;
        let args = args
            .iter()
            .map(|arg| script_engine_api::CallCx::make_string(&mut *self.cx, arg))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("{error:?}"))?;
        E::call_from_call(self.cx, function, function, &args)
            .map(drop)
            .map_err(|error| format!("{error:?}"))
    }
}

impl<'cx, E: ScriptEngine + 'cx> CheckpointSite for CallSite<'_, 'cx, E> {
    fn hosts(&self) -> Vec<(RealmId, SharedHost)> {
        let agent = self.agent.borrow();
        let top = agent.frames.top_realm();
        agent
            .hosts
            .get(&top)
            .map(|host| (top, host.clone()))
            .into_iter()
            .chain(
                agent
                    .hosts
                    .iter()
                    .filter(|(&realm, _)| realm != top && realm != MAIN_REALM)
                    .map(|(&realm, host)| (realm, host.clone())),
            )
            .collect()
    }
    fn call_hook(&mut self, realm: RealmId, name: &'static str) -> Result<(), String> {
        self.call(realm, name, &[])
    }
    fn call_hook_with(
        &mut self,
        realm: RealmId,
        name: &'static str,
        arg: &str,
    ) -> Result<(), String> {
        self.call(realm, name, &[arg])
    }
    fn pump(&mut self) -> Option<String> {
        E::pump_microtasks_from_call(self.cx).unwrap_or_else(|error| Some(error.to_string()))
    }
    fn report(&mut self, message: &str) {
        let top = self.agent.borrow().frames.top_realm();
        if let Err(error) = self.call(top, "__reportScriptException", &[message, ""]) {
            let host = self.agent.borrow().hosts.get(&top).cloned();
            if let Some(host) = host {
                host.borrow_mut().console.push(format!(
                    "Uncaught: {message} (error reporting failed: {error})"
                ));
            }
        }
    }
}

/// A host task that fires events, open while it runs. A listener of an event
/// dispatched inside one returns to a stack holding only the host's frames, so
/// the dispatch walk performs a checkpoint before the next listener. Opened by
/// the runtime around a task hook, or by script for a task the bootstrap queued
/// itself (`eventTask`).
pub(crate) struct EventTask(Rc<RefCell<AgentState>>);

impl EventTask {
    pub(crate) fn enter(agent: &Rc<RefCell<AgentState>>) -> Self {
        let depth = &agent.borrow().event_task_depth;
        depth.set(depth.get() + 1);
        Self(agent.clone())
    }
}

impl Drop for EventTask {
    fn drop(&mut self) {
        let depth = &self.0.borrow().event_task_depth;
        depth.set(depth.get().saturating_sub(1));
    }
}

/// Run a checkpoint from inside a native call, traced like the runtime's.
pub(crate) fn perform_from_call<'cx, E: ScriptEngine + 'cx>(
    cx: &mut E::CallCx<'cx>,
    agent: &Rc<RefCell<AgentState>>,
) {
    // A dispatch started inside a checkpoint has nothing to do here.
    if agent.borrow().performing_microtask_checkpoint.get() {
        return;
    }
    trace(agent, "start");
    perform(agent, &mut CallSite::<E> { cx, agent });
    trace(agent, "end");
}

fn trace(agent: &RefCell<AgentState>, phase: &str) {
    agent.borrow_mut().pending_trace.push(PendingTraceEvent {
        boundary: "listener_checkpoint".to_string(),
        phase: phase.to_string(),
        detail: None,
    });
}
