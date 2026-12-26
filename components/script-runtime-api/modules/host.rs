use std::rc::Rc;

use script_engine_api::{
    ExecutionObservation, ExecutionPhase, NativeErrorKind, ObservedExecution, RealmError, RealmId,
    ScriptEngine,
};
use url::Url;

use super::content::Content;
use super::{
    Entry, FetchOptions, Goal, Held, Loader, ModuleType, Origin, Owner, Page, ScriptIndex, Step,
};
use crate::Runtime;
use crate::checkpoint::{self, RunningScript};
use crate::scripts::{self, ScriptResult};

pub(crate) type RunId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleRun {
    realm: RealmId,
    id: RunId,
}

pub(crate) struct HostModule {
    run: RunId,
    url: Url,
    text: String,
}

#[derive(Clone)]
pub(super) enum Run {
    Loading,
    Failed(ExecutionPhase, Held),
    Evaluating(ScriptIndex, Held),
}

pub(super) fn begin<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    module: HostModule,
) {
    let HostModule { run, url, text } = module;
    let key = (url.clone(), ModuleType::JavaScript);
    let origin = Origin {
        realm: loader.page.realm,
        base_url: url,
        options: FetchOptions::default(),
    };
    let script = loader.create(Content::JavaScript(text), origin);
    let load = {
        let mut modules = loader.page.modules();
        if !matches!(modules.map.get(&key), Some(Entry::Fetching(_))) {
            modules.map.insert(key, Entry::Ready(script));
        }
        modules.open(Goal::Script(Owner::Host(run)), None)
    };
    loader.root_found(load, script);
}

pub(super) fn ready<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    run: RunId,
    result: ScriptResult,
) {
    let page = loader.page.clone();
    let is_watched = page.modules().runs.contains_key(&run);
    {
        let _running = RunningScript::enter(&page.agent);
        match result {
            ScriptResult::Module(script) if is_watched => {
                let state = evaluate(loader, script);
                page.modules().runs.insert(run, state);
            },
            ScriptResult::Module(script) => scripts::run_module(loader, script),
            ScriptResult::Missing(message) if is_watched => {
                let message = format!("Failed to load the module {message}");
                let error = Held::new(loader.error(NativeErrorKind::TypeError, &message));
                let state = Run::Failed(ExecutionPhase::Load, error);
                page.modules().runs.insert(run, state);
            },
            ScriptResult::Missing(message) => {
                let line = format!("Script load failed: {message}");
                page.host.borrow_mut().console.push(line);
            },
            ScriptResult::Classic(_) => {},
        }
    }
    checkpoint::clean_up_after_script::<E>(loader.cx, &page.agent);
}

fn evaluate<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    script: ScriptIndex,
) -> Run {
    let phase = {
        let modules = loader.page.modules();
        let script = &modules.scripts[script];
        match (&script.parse_error, &script.rethrow) {
            (Some(_), _) => ExecutionPhase::Parse,
            (None, Some(_)) => ExecutionPhase::Resolution,
            (None, None) => ExecutionPhase::Runtime,
        }
    };
    match scripts::evaluate_module(loader, script) {
        Ok(promise) => Run::Evaluating(script, Held::new(promise)),
        Err(error) => Run::Failed(phase, error),
    }
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn start_module(
        &mut self,
        realm: RealmId,
        source: &str,
        url: &str,
    ) -> Result<ModuleRun, RealmError> {
        let page = Page::of(&self.agent, realm).ok_or(RealmError::NoSuchRealm(realm))?;
        let url = Url::parse(url)
            .map_err(|_| RealmError::Refused("a module needs an absolute address"))?;
        let run = self.agent.borrow_mut().modules.next_step();
        page.modules().runs.insert(run, Run::Loading);
        let module = HostModule {
            run,
            url,
            text: source.to_owned(),
        };
        self.take_module_step(&page, Step::Host(Box::new(module)))?;
        loop {
            let step = page.modules().answered_step_for(Owner::Host(run));
            let Some(step) = step else {
                return Ok(ModuleRun { realm, id: run });
            };
            self.run_module_step(realm, step)?;
        }
    }

    pub fn observe_module(&mut self, run: ModuleRun) -> ObservedExecution<Rc<E::Value>> {
        let state = Page::of(&self.agent, run.realm)
            .and_then(|page| page.modules().runs.get(&run.id).cloned());
        let (phase, thrown) = match state {
            None => return ExecutionObservation::Unsupported.into(),
            Some(Run::Loading) => return ExecutionObservation::Pending.into(),
            Some(Run::Failed(phase, error)) => (phase, error.share::<E::Value>()),
            Some(Run::Evaluating(_, promise)) => {
                match self.engine.settled_promise(promise.value()) {
                    None => return ExecutionObservation::Pending.into(),
                    Some(Ok(())) => return ExecutionObservation::Completed.into(),
                    Some(Err(reason)) => (ExecutionPhase::Runtime, Rc::new(reason)),
                }
            },
        };
        let native_error = self.engine.native_error_kind(&thrown);
        ObservedExecution {
            observation: ExecutionObservation::Failed {
                phase,
                native_error,
            },
            thrown: Some(thrown),
        }
    }

    pub fn leave_module(&mut self, run: ModuleRun) {
        let Some(page) = Page::of(&self.agent, run.realm) else {
            return;
        };
        let state = page.modules().runs.remove(&run.id);
        let Some(Run::Evaluating(script, promise)) = state else {
            return;
        };
        if self.engine.settled_promise(promise.value()).is_none() {
            let _ = self.take_module_step(&page, Step::Watch(script, promise));
        }
    }

    fn take_module_step(&mut self, page: &Page, step: Step) -> Result<(), RealmError> {
        let id = self.agent.borrow_mut().modules.next_step();
        page.modules().steps.insert(id, step);
        self.run_module_step(page.realm, id)
    }
}
