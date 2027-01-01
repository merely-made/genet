use std::cell::RefCell;
use std::rc::Rc;

use script_engine_api::{MAIN_REALM, RealmId, ScriptEngine};

use crate::modules::Page;
use crate::style_events;
use crate::{AgentState, PendingTraceEvent, Runtime, SharedHost};

pub(crate) trait CheckpointSite {
    fn hosts(&self) -> Vec<(RealmId, SharedHost)>;
    fn call_hook(&mut self, realm: RealmId, name: &'static str) -> Result<(), String>;
    fn call_hook_with(
        &mut self,
        realm: RealmId,
        name: &'static str,
        arg: &str,
    ) -> Result<(), String>;
    fn pump(&mut self) -> Option<String>;
    fn report(&mut self, message: &str);
}

pub(crate) fn perform(agent: &Rc<RefCell<AgentState>>, site: &mut impl CheckpointSite) {
    if agent.borrow().performing_microtask_checkpoint.replace(true) {
        return;
    }
    let reacting = realms_where(site, |host| host.dom.has_reaction_candidates());
    for realm in reacting {
        if let Err(error) = site.call_hook(realm, "__cePump") {
            site.report(&format!("custom element reactions: {error}"));
        }
    }
    image_births(site);
    details_toggles(site);
    let observing = realms_where(site, |host| {
        host.dom.is_observing() || host.dom.has_slot_changes()
    });
    for realm in observing {
        if let Err(error) = site.call_hook(realm, "__moPump") {
            site.report(&format!("MutationObserver delivery: {error}"));
        }
    }
    loop {
        if let Some(error) = site.pump() {
            site.report(&format!("Job queue error: {error}"));
        }
        start_loading(agent, site);
        let wakes = std::mem::take(&mut agent.borrow_mut().modules.wakes);
        if wakes.is_empty() {
            break;
        }
        for wake in wakes {
            if let Err(error) = site.call_hook_with(wake.realm, wake.hook, &wake.step.to_string()) {
                site.report(&format!("Module loading: {error}"));
            }
        }
    }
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

fn start_loading(agent: &Rc<RefCell<AgentState>>, site: &impl CheckpointSite) {
    for (realm, host) in site.hosts() {
        style_events::collect(agent, realm, &host, false);
        let holds_requests = {
            let host = host.borrow();
            !host.held_fetches.is_empty() || !host.modules.held().is_empty()
        };
        if let Some(page) = holds_requests.then(|| Page::of(agent, realm)).flatten() {
            page.start_waiting();
        }
    }
}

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
        let _ = site.call_hook_with(realm, "__imgBirths", &ids);
    }
}

pub(crate) fn details_toggles(site: &mut impl CheckpointSite) {
    for (realm, host) in site.hosts() {
        let changes = {
            let mut host = host.borrow_mut();
            if !host.dom.has_details_changes() {
                continue;
            }
            crate::dom::top_layer::details_line(host.dom.take_details_changes())
        };
        let _ = site.call_hook_with(realm, "__detailsToggles", &changes);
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
                host.borrow_mut().log_line(format!(
                    "Uncaught: {message} (error reporting failed: {error})"
                ));
            }
        }
    }
}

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

pub(crate) struct RunningScript(Rc<RefCell<AgentState>>);

impl RunningScript {
    pub(crate) fn enter(agent: &Rc<RefCell<AgentState>>) -> Self {
        let depth = &agent.borrow().listener_depth;
        depth.set(depth.get() + 1);
        Self(agent.clone())
    }
}

impl Drop for RunningScript {
    fn drop(&mut self) {
        let depth = &self.0.borrow().listener_depth;
        depth.set(depth.get().saturating_sub(1));
    }
}

pub(crate) fn no_script_is_running(agent: &RefCell<AgentState>) -> bool {
    let agent = agent.borrow();
    agent.event_task_depth.get() > 0
        && agent.listener_depth.get() == 0
        && !agent.performing_microtask_checkpoint.get()
}

pub(crate) fn clean_up_after_script<'cx, E: ScriptEngine + 'cx>(
    cx: &mut E::CallCx<'cx>,
    agent: &Rc<RefCell<AgentState>>,
) {
    if no_script_is_running(agent) {
        perform_from_call::<E>(cx, agent);
    }
}

pub(crate) fn image_births_from_call<'cx, E: ScriptEngine + 'cx>(
    cx: &mut E::CallCx<'cx>,
    agent: &Rc<RefCell<AgentState>>,
) {
    image_births(&mut CallSite::<E> { cx, agent });
}

pub(crate) fn perform_from_call<'cx, E: ScriptEngine + 'cx>(
    cx: &mut E::CallCx<'cx>,
    agent: &Rc<RefCell<AgentState>>,
) {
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
