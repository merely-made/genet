use std::any::Any;
use std::cell::{RefCell, RefMut};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use script_engine_api::{
    CallCx, ImportPhase, ImportRequest, ImportToken, ModuleId, NativeErrorKind, RealmId,
};
use url::Url;

use crate::fetch::FetchOutcome;
use crate::request_client::Client;
use crate::scripts::classic::ClassicFetch;
use crate::worker::requests::ForWorker;
use crate::{AgentState, NodeId, SharedHost};

mod content;
mod delivery;
mod fetch;
mod graph;
mod host;
pub(crate) mod import_map;
mod imports;
mod origin;

pub(crate) use delivery::{Delivery, abandon, owns_fetch};
use fetch::ModuleFetch;
pub(crate) use fetch::{Exchange, Unanswered};
pub(crate) use graph::Loader;
pub use host::ModuleRun;
use host::{HostModule, Run, RunId};
use import_map::{ImportMap, ResolvedSpecifiers, Warnings};
pub(crate) use imports::{install, set_import_handler};
pub(crate) use origin::{Credentials, FetchOptions, Origin, Origins};

pub(crate) type ScriptIndex = usize;
pub(crate) type StepId = u64;
type LoadId = u64;

const FIRST_STEP: StepId = 1 << 53;

pub(crate) const STEP: &str = "__moduleStep";
pub(crate) const STEP_AS_TASK: &str = "__moduleTask";

#[derive(Clone)]
pub(crate) struct Held(Rc<dyn Any>);

impl Held {
    pub(crate) fn new<V: 'static>(value: V) -> Self {
        Self(Rc::new(value))
    }

    pub(crate) fn value<V: 'static>(&self) -> &V {
        self.0
            .downcast_ref()
            .expect("a document holds values of its own engine")
    }

    fn share<V: 'static>(self) -> Rc<V> {
        self.0
            .downcast()
            .expect("a document holds values of its own engine")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ModuleType {
    JavaScript,
    Json,
    Text,
}

impl ModuleType {
    fn of(request: &ImportRequest) -> Result<Self, String> {
        let stated = request.attributes.iter().find(|(key, _)| key == "type");
        match stated.map(|(_, value)| value.as_str()) {
            None => Ok(Self::JavaScript),
            Some("json") => Ok(Self::Json),
            Some("text") => Ok(Self::Text),
            Some(value) => Err(format!("\"{value}\" is not a module type")),
        }
    }
}

type ModuleKey = (Url, ModuleType);

struct Dependency {
    request: ImportRequest,
    key: Option<ModuleKey>,
    target: Option<ScriptIndex>,
}

struct ModuleScript {
    record: Option<ModuleId>,
    parse_error: Option<Held>,
    bad_request: Option<(String, Held)>,
    rethrow: Option<Held>,
    origin: Rc<Origin>,
    dependencies: Vec<Dependency>,
    loaded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    Element(NodeId),
    Worker,
    Host(RunId),
}

enum Goal {
    Import(ImportToken, ImportPhase),
    Script(Owner),
}

struct GraphLoad {
    goal: Goal,
    outside: Option<Rc<Client>>,
    root: Option<ScriptIndex>,
    visited: HashSet<ScriptIndex>,
    pending: usize,
}

#[derive(Clone, Copy)]
enum Waiter {
    Root(LoadId),
    Request {
        load: LoadId,
        importer: ScriptIndex,
        index: usize,
    },
}

impl Waiter {
    fn load(self) -> LoadId {
        match self {
            Self::Root(load) | Self::Request { load, .. } => load,
        }
    }
}

enum Entry {
    Fetching(Vec<Waiter>),
    Ready(ScriptIndex),
}

pub(crate) enum ScriptEnd {
    Link(ScriptIndex),
    Ready(ScriptIndex),
    Missing(String),
}

pub(crate) enum Step {
    Classic(Box<ClassicFetch>),
    Module(Box<ModuleFetch>),
    Worker(Box<Exchange>),
    ForWorker(Box<ForWorker>),
    Host(Box<HostModule>),
    Watch(ScriptIndex, Held),
    Root(LoadId, ScriptIndex),
    Ended(Owner, ScriptEnd),
    Settled(u64, FetchOutcome),
    StyleEvents,
    Advance,
}

#[derive(Default)]
pub(crate) struct ModuleState {
    pub(crate) parser_loads: bool,
    import_map: ImportMap,
    resolved: ResolvedSpecifiers,
    map: HashMap<ModuleKey, Entry>,
    scripts: Vec<ModuleScript>,
    wasm: HashMap<ModuleId, ScriptIndex>,
    bytes: Vec<u8>,
    loads: BTreeMap<LoadId, GraphLoad>,
    last_load: LoadId,
    runs: BTreeMap<RunId, Run>,
    steps: BTreeMap<StepId, Step>,
}

impl ModuleState {
    pub(crate) fn resolve(&mut self, specifier: &str, base: &Url) -> Result<Url, String> {
        self.import_map.resolve(specifier, base, &mut self.resolved)
    }

    pub(crate) fn integrity(&self, url: &Url) -> &str {
        self.import_map.integrity(url)
    }

    pub(crate) fn register(&mut self, map: ImportMap) -> Vec<String> {
        let mut warnings = Vec::new();
        self.import_map
            .merge(map, &self.resolved, &mut Warnings(&mut warnings));
        warnings
    }

    pub(crate) fn base_url(&self, script: ScriptIndex) -> &Url {
        &self.scripts[script].origin.base_url
    }

    pub(crate) fn record(&self, script: ScriptIndex) -> Option<ModuleId> {
        self.scripts[script].record
    }

    pub(crate) fn error_to_rethrow(&self, script: ScriptIndex) -> Option<Held> {
        self.scripts[script].rethrow.clone()
    }

    fn add(&mut self, origin: Rc<Origin>) -> ScriptIndex {
        self.scripts.push(ModuleScript {
            record: None,
            parse_error: None,
            bad_request: None,
            rethrow: None,
            origin,
            dependencies: Vec::new(),
            loaded: false,
        });
        self.scripts.len() - 1
    }

    fn open(&mut self, goal: Goal, outside: Option<Rc<Client>>) -> LoadId {
        self.last_load += 1;
        self.loads.insert(
            self.last_load,
            GraphLoad {
                goal,
                outside,
                root: None,
                visited: HashSet::new(),
                pending: 1,
            },
        );
        self.last_load
    }

    fn resolve_dependencies(
        &mut self,
        script: ScriptIndex,
    ) -> Result<(), (NativeErrorKind, String)> {
        let script = &mut self.scripts[script];
        if script.dependencies.iter().all(|known| known.key.is_some()) {
            return Ok(());
        }
        let mut keys = Vec::with_capacity(script.dependencies.len());
        for Dependency { request, .. } in &script.dependencies {
            if let Some((key, _)) = request.attributes.iter().find(|(key, _)| key != "type") {
                return Err((
                    NativeErrorKind::SyntaxError,
                    format!("\"{key}\" is not an import attribute"),
                ));
            }
            let base = &script.origin.base_url;
            let key = self
                .import_map
                .resolve(&request.specifier, base, &mut self.resolved)
                .and_then(|url| Ok((url, ModuleType::of(request)?)))
                .map_err(|message| (NativeErrorKind::TypeError, message))?;
            keys.push(key);
        }
        for (dependency, key) in script.dependencies.iter_mut().zip(keys) {
            dependency.key = Some(key);
        }
        Ok(())
    }

    fn enter(&mut self, load: LoadId, script: ScriptIndex, path: &mut Vec<(ScriptIndex, usize)>) {
        let Some(load) = self.loads.get_mut(&load) else {
            return;
        };
        let known = &self.scripts[script];
        if known.loaded || !load.visited.insert(script) {
            load.pending -= 1;
        } else {
            load.pending += known.dependencies.len();
            path.push((script, 0));
        }
    }

    fn leave(&mut self, load: LoadId) {
        if let Some(load) = self.loads.get_mut(&load) {
            load.pending -= 1;
        }
    }

    fn follow(
        &mut self,
        load: LoadId,
        importer: ScriptIndex,
        index: usize,
        path: &mut Vec<(ScriptIndex, usize)>,
    ) {
        let dependency = &self.scripts[importer].dependencies[index];
        match (dependency.request.phase, dependency.target) {
            (ImportPhase::Evaluation, Some(target)) => self.enter(load, target, path),
            _ => self.leave(load),
        }
    }

    fn next_unknown(
        &mut self,
        load: LoadId,
        path: &mut Vec<(ScriptIndex, usize)>,
    ) -> Option<(ScriptIndex, usize)> {
        while let Some((script, index)) = path.pop() {
            match self.scripts[script].dependencies.get(index) {
                None => self.leave(load),
                Some(dependency) => {
                    path.push((script, index + 1));
                    if dependency.target.is_none() {
                        return Some((script, index));
                    }
                    self.follow(load, script, index, path);
                },
            }
        }
        None
    }

    fn is_waited_for(&self, step: &Step, owner: Owner) -> bool {
        let wants = |load: &LoadId| {
            self.loads
                .get(load)
                .is_some_and(|load| matches!(load.goal, Goal::Script(known) if known == owner))
        };
        match step {
            Step::Root(load, _) => wants(load),
            Step::Ended(known, _) => *known == owner,
            Step::Classic(fetch) => Owner::Element(fetch.node) == owner,
            Step::Module(fetch) => match self.map.get(&fetch.key) {
                Some(Entry::Fetching(waiters)) => {
                    waiters.iter().any(|waiter| wants(&waiter.load()))
                },
                _ => false,
            },
            Step::Worker(_)
            | Step::ForWorker(_)
            | Step::Host(_)
            | Step::Watch(..)
            | Step::Settled(..)
            | Step::StyleEvents
            | Step::Advance => false,
        }
    }

    fn steps_for(&self, owner: Owner) -> impl Iterator<Item = StepId> + '_ {
        self.steps
            .iter()
            .filter(move |(_, step)| self.is_waited_for(step, owner))
            .map(|(&id, _)| id)
    }

    pub(crate) fn step_for(&self, element: NodeId) -> Option<StepId> {
        self.steps_for(Owner::Element(element)).next()
    }

    fn answered_step_for(&self, owner: Owner) -> Option<StepId> {
        self.steps_for(owner)
            .find(|&id| self.unanswered(id).is_none())
    }
}

pub(crate) struct Wake {
    pub(crate) realm: RealmId,
    pub(crate) step: StepId,
    pub(crate) hook: &'static str,
}

#[derive(Default)]
pub(crate) struct AgentModules {
    pub(crate) origins: Origins,
    pub(crate) wakes: Vec<Wake>,
    pub(crate) steps: Rc<std::cell::Cell<u64>>,
}

impl AgentModules {
    fn next_step(&mut self) -> StepId {
        let step = self.steps.get() + 1;
        self.steps.set(step);
        FIRST_STEP + step
    }

    pub(crate) fn remove_realm(&mut self, realm: RealmId) {
        self.origins.remove_realm(realm);
        self.wakes.retain(|wake| wake.realm != realm);
    }
}

#[derive(Clone)]
pub(crate) struct Page {
    pub(crate) agent: Rc<RefCell<AgentState>>,
    pub(crate) host: SharedHost,
    pub(crate) realm: RealmId,
}

impl Page {
    pub(crate) fn of(agent: &Rc<RefCell<AgentState>>, realm: RealmId) -> Option<Self> {
        let host = agent.borrow().hosts.get(&realm).cloned()?;
        Some(Self {
            agent: agent.clone(),
            host,
            realm,
        })
    }

    pub(crate) fn current<C: CallCx + ?Sized>(cx: &mut C) -> Option<Self> {
        let host = crate::dom::adoption::current_host(cx)?;
        let agent = host.borrow().agent.upgrade()?;
        let realm = cx.current_realm();
        Some(Self { agent, host, realm })
    }

    pub(crate) fn modules(&self) -> RefMut<'_, ModuleState> {
        RefMut::map(self.host.borrow_mut(), |host| &mut host.modules)
    }

    pub(crate) fn base_url(&self) -> Url {
        self.host
            .borrow()
            .document_base_url()
            .and_then(|url| Url::parse(&url).ok())
            .unwrap_or_else(|| Url::parse("about:blank").expect("about:blank is a URL"))
    }

    fn wake(&self, step: StepId, hook: &'static str) {
        self.agent.borrow_mut().modules.wakes.push(Wake {
            realm: self.realm,
            step,
            hook,
        });
    }

    pub(crate) fn queue(&self, step: Step, hook: &'static str) {
        let id = self.agent.borrow_mut().modules.next_step();
        self.modules().steps.insert(id, step);
        self.wake(id, hook);
    }
}
