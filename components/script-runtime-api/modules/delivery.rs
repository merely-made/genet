use script_engine_api::{RealmError, RealmId, ScriptEngine};

use super::{FIRST_STEP, Page, STEP, StepId};
use crate::fetch::FetchOutcome;
use crate::{AgentState, Runtime};

pub(crate) enum Delivery<'a> {
    Head(FetchOutcome),
    Bytes(&'a [u8]),
    End,
    Outcome(FetchOutcome),
}

pub(crate) fn owns_fetch(id: u64) -> bool {
    id >= FIRST_STEP
}

pub(crate) fn abandon(agent: &mut AgentState, realm: RealmId) {
    if let Some(host) = agent.hosts.get(&realm) {
        let mut host = host.borrow_mut();
        let modules = std::mem::take(&mut host.modules);
        if let Some(handler) = &host.fetch {
            for id in modules.in_flight() {
                handler.cancel(id);
            }
        }
    }
    agent.modules.remove_realm(realm);
}

impl<E: ScriptEngine> Runtime<E> {
    pub(crate) fn deliver_to_module(
        &mut self,
        id: StepId,
        delivery: Delivery<'_>,
    ) -> Result<(), RealmError> {
        let realm = self.agent.borrow().fetch_realms.get(&id).copied();
        let Some(page) = realm.and_then(|realm| Page::of(&self.agent, realm)) else {
            return Ok(());
        };
        let done = matches!(delivery, Delivery::End | Delivery::Outcome(_));
        {
            let mut modules = page.modules();
            match delivery {
                Delivery::Head(head) => modules.begin_response(id, head),
                Delivery::Bytes(bytes) => modules.receive(id, bytes),
                Delivery::End => modules.end_response(id),
                Delivery::Outcome(outcome) => modules.answer(id, outcome),
            }
        }
        if !done {
            let handler = page.host.borrow().fetch.clone();
            if let Some(handler) = handler {
                handler.request_chunk(id);
            }
            return Ok(());
        }
        self.agent.borrow_mut().fetch_realms.remove(&id);
        self.run_module_step(page.realm, id)
    }

    pub(crate) fn run_module_step(&mut self, realm: RealmId, id: StepId) -> Result<(), RealmError> {
        if Page::of(&self.agent, realm).is_some_and(|page| page.answer_worker(id)) {
            return Ok(());
        }
        let result = self.call_event_task(realm, STEP, &[&id.to_string()]);
        self.perform_microtask_checkpoint();
        result.map(drop)
    }

    pub(crate) fn pending_module_fetches(&self, realm: RealmId) -> usize {
        Page::of(&self.agent, realm).map_or(0, |page| {
            let modules = page.modules();
            modules.held().len() + modules.in_flight().len()
        })
    }

    pub(crate) fn fail_module_fetches(&mut self, realm: RealmId) {
        let Some(page) = Page::of(&self.agent, realm) else {
            return;
        };
        page.host.borrow_mut().held_fetches.clear();
        let open = {
            let modules = page.modules();
            [modules.in_flight(), modules.waiting()].concat()
        };
        for id in open {
            page.modules().answer(id, FetchOutcome::network_error());
            self.agent.borrow_mut().fetch_realms.remove(&id);
            let _ = self.run_module_step(realm, id);
        }
    }
}
