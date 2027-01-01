use std::rc::Rc;

use script_engine_api::{
    CallCx, ImportPhase, ImportToken, ModuleError, NativeErrorKind, ScriptEngine, ScriptOrigin,
};

use super::content::Content;
use super::fetch::{Accepted, ModuleFetch, Want};
use super::{
    Credentials, FetchOptions, Goal, Held, LoadId, ModuleKey, ModuleType, Origin, Owner, Page,
    STEP_AS_TASK, ScriptEnd, ScriptIndex, Step, StepId, Waiter, host,
};
use crate::fetch::{FetchOutcome, encode_outcome};
use crate::request_client::Client;
use crate::scripts::{self, ScriptResult, classic};
use crate::{NodeId, document_load, style_events, worker};

struct Failure {
    value: Held,
    rethrow: bool,
    message: String,
}

enum Found {
    Known,
    Later,
    Failed,
}

pub(crate) struct Loader<'a, 'cx, E: ScriptEngine + 'cx> {
    pub(crate) cx: &'a mut E::CallCx<'cx>,
    pub(crate) page: Page,
    in_task: bool,
}

impl<'a, 'cx, E: ScriptEngine + 'cx> Loader<'a, 'cx, E> {
    pub(crate) fn new(cx: &'a mut E::CallCx<'cx>, page: Page) -> Self {
        Self {
            cx,
            page,
            in_task: false,
        }
    }

    pub(crate) fn step(&mut self, id: StepId) {
        let step = self.page.modules().take_step(id);
        self.in_task = true;
        match step {
            Some(Step::Classic(fetch)) => classic::settle(self, *fetch),
            Some(Step::Module(fetch)) => self.settle(*fetch),
            Some(Step::Worker(exchange)) => worker::script::settle(self, *exchange),
            Some(Step::ForWorker(asked)) => asked.answer(&self.page),
            Some(Step::Host(module)) => host::begin(self, *module),
            Some(Step::Watch(script, promise)) => {
                scripts::watch_module(self, script, promise.value());
            },
            Some(Step::Root(load, script)) => self.root_found(load, script),
            Some(Step::Ended(owner, end)) => self.end_script(owner, end),
            Some(Step::Settled(id, outcome)) => self.settle_page_fetch(id, &outcome),
            Some(Step::StyleEvents) => style_events::send(self),
            Some(Step::Advance) | None => {},
        }
        document_load::advance(self);
        self.in_task = false;
    }

    fn settle_page_fetch(&mut self, id: u64, outcome: &FetchOutcome) {
        self.page.agent.borrow_mut().fetch_realms.remove(&id);
        let outcome = encode_outcome(outcome);
        let _ = self.hook("__fetchSettle", &[&id.to_string(), &outcome]);
    }

    pub(crate) fn thrown(&mut self, error: ModuleError<E::Value>) -> E::Value {
        match error {
            ModuleError::Thrown(value) | ModuleError::Unparsed(value) => value,
            ModuleError::Unsupported => self.error(
                NativeErrorKind::Error,
                "Module scripts are unsupported by this engine",
            ),
            error => self.error(NativeErrorKind::Error, &error.to_string()),
        }
    }

    pub(crate) fn error(&mut self, kind: NativeErrorKind, message: &str) -> E::Value {
        if let Ok(value) = E::make_error_from_call(self.cx, kind, message) {
            return value;
        }
        match self.cx.make_string(message) {
            Ok(value) => value,
            Err(_) => self.cx.undefined(),
        }
    }

    pub(crate) fn hook(&mut self, name: &'static str, args: &[&str]) -> Result<E::Value, E::Error> {
        let hook = self
            .page
            .agent
            .borrow()
            .task_hooks
            .get(&(self.page.realm, name))
            .cloned();
        let hook = hook
            .as_ref()
            .and_then(|hook| hook.downcast_ref::<E::Value>());
        let Some(hook) = hook else {
            return Err(self.cx.error("a private script hook is unavailable"));
        };
        let args = args
            .iter()
            .map(|arg| self.cx.make_string(arg))
            .collect::<Result<Vec<_>, _>>()?;
        E::call_from_call(self.cx, hook, hook, &args)
    }

    pub(crate) fn eval_text(&mut self, source: &str) -> Option<String> {
        let value = E::eval_from_call(self.cx, source).ok()?;
        self.cx.value_to_string(&value).ok()
    }

    pub(crate) fn intern(&mut self, origin: Rc<Origin>) -> ScriptOrigin {
        let mut agent = self.page.agent.borrow_mut();
        agent.modules.origins.intern(origin)
    }

    pub(super) fn create(&mut self, content: Content, origin: Origin) -> ScriptIndex {
        let url = origin.base_url.to_string();
        let origin = Rc::new(origin);
        let id = self.intern(origin.clone());
        let script = self.page.modules().add(origin);
        if let Err(error) = self.compile(script, content, &url, id) {
            self.page.modules().scripts[script].parse_error = Some(error);
        }
        script
    }

    pub(super) fn import_meta(&mut self, url: &str, origin: u64) -> Vec<(String, E::Value)> {
        let mut meta = Vec::new();
        if let Ok(url) = self.cx.make_string(url) {
            meta.push(("url".to_owned(), url));
        }
        if let Ok(resolve) = self.hook("__importMetaResolve", &[&origin.to_string()]) {
            meta.push(("resolve".to_owned(), resolve));
        }
        meta
    }

    pub(crate) fn load_external(
        &mut self,
        node: NodeId,
        url: url::Url,
        options: FetchOptions,
        integrity: String,
    ) {
        let goal = Goal::Script(Owner::Element(node));
        let load = self.page.modules().open(goal, None);
        let want = Want {
            key: (url, ModuleType::JavaScript),
            options,
            integrity,
            referrer: None,
            outside: None,
        };
        if let Some(script) = self.page.obtain(want, Waiter::Root(load)) {
            self.root_found(load, script);
        }
    }

    pub(crate) fn load_inline(&mut self, node: NodeId, text: &str, options: FetchOptions) {
        let origin = Origin {
            realm: self.page.realm,
            base_url: self.page.base_url(),
            options,
        };
        let script = self.create(Content::JavaScript(text.to_owned()), origin);
        let goal = Goal::Script(Owner::Element(node));
        let load = self.page.modules().open(goal, None);
        self.root_found(load, script);
    }

    fn settle(&mut self, fetch: ModuleFetch) {
        let key = fetch.key.clone();
        if fetch.starts_worker {
            worker::script::enter(&self.page, &fetch.exchange);
        }
        let result = fetch.accept().map(|accepted| {
            let Accepted {
                content,
                url,
                options,
            } = accepted;
            let origin = Origin {
                realm: self.page.realm,
                base_url: url,
                options,
            };
            self.create(content, origin)
        });
        let waiters = self
            .page
            .modules()
            .close_entry(key.clone(), result.as_ref().ok().copied());
        for waiter in waiters {
            match &result {
                Ok(script) => self.answer(waiter, *script),
                Err(reason) => self.answer_missing(waiter, &key, reason),
            }
        }
    }

    fn answer(&mut self, waiter: Waiter, script: ScriptIndex) {
        match waiter {
            Waiter::Root(load) => self.root_found(load, script),
            Waiter::Request {
                load,
                importer,
                index,
            } => {
                if matches!(self.connect(load, importer, index, script), Found::Known) {
                    let mut path = Vec::new();
                    self.page.modules().follow(load, importer, index, &mut path);
                    self.walk(load, path);
                }
            },
        }
    }

    fn answer_missing(&mut self, waiter: Waiter, key: &ModuleKey, reason: &str) {
        let load = waiter.load();
        if !self.page.modules().loads.contains_key(&load) {
            return;
        }
        let from = match waiter {
            Waiter::Root(_) => String::new(),
            Waiter::Request { importer, .. } => {
                let modules = self.page.modules();
                format!(" (from {})", modules.scripts[importer].origin.base_url)
            },
        };
        let message = format!("{}{from}: {reason}", key.0);
        let value = self.error(
            NativeErrorKind::TypeError,
            &format!("Failed to load the module {message}"),
        );
        self.fail(
            load,
            Failure {
                value: Held::new(value),
                rethrow: false,
                message,
            },
        );
    }

    pub(super) fn root_found(&mut self, load: LoadId, script: ScriptIndex) {
        let (parse_error, only_source) = {
            let mut modules = self.page.modules();
            let parse_error = modules.scripts[script].parse_error.clone();
            let Some(load) = modules.loads.get_mut(&load) else {
                return;
            };
            load.root = Some(script);
            let only_source = matches!(load.goal, Goal::Import(_, ImportPhase::Source));
            (parse_error, only_source)
        };
        if let Some(error) = parse_error {
            self.fail_with(load, error);
        } else if only_source {
            self.finish(load);
        } else {
            let mut path = Vec::new();
            self.page.modules().enter(load, script, &mut path);
            self.walk(load, path);
        }
    }

    fn walk(&mut self, load: LoadId, mut path: Vec<(ScriptIndex, usize)>) {
        loop {
            let next = self.page.modules().next_unknown(load, &mut path);
            let Some((importer, index)) = next else {
                break;
            };
            match self.obtain(load, importer, index) {
                Found::Known => self.page.modules().follow(load, importer, index, &mut path),
                Found::Later => {},
                Found::Failed => return,
            }
        }
        let done = self
            .page
            .modules()
            .loads
            .get(&load)
            .is_some_and(|load| load.pending == 0);
        if done {
            self.finish(load);
        }
    }

    fn obtain(&mut self, load: LoadId, importer: ScriptIndex, index: usize) -> Found {
        let resolved = self.page.modules().resolve_dependencies(importer);
        if let Err((kind, message)) = resolved {
            let error = self.bad_request(importer, kind, message);
            self.fail_with(load, error);
            return Found::Failed;
        }
        let want = {
            let modules = self.page.modules();
            let importer = &modules.scripts[importer];
            let key = importer.dependencies[index]
                .key
                .clone()
                .expect("dependencies were just resolved");
            Want {
                options: importer.origin.options.clone(),
                integrity: modules.integrity(&key.0).to_owned(),
                referrer: Some(importer.origin.base_url.clone()),
                outside: modules
                    .loads
                    .get(&load)
                    .and_then(|load| load.outside.clone()),
                key,
            }
        };
        let waiter = Waiter::Request {
            load,
            importer,
            index,
        };
        match self.page.obtain(want, waiter) {
            Some(script) => self.connect(load, importer, index, script),
            None => Found::Later,
        }
    }

    fn bad_request(
        &mut self,
        importer: ScriptIndex,
        kind: NativeErrorKind,
        message: String,
    ) -> Held {
        let known = self.page.modules().scripts[importer].bad_request.clone();
        if let Some((_, error)) = known.filter(|(known, _)| *known == message) {
            return error;
        }
        let error = Held::new(self.error(kind, &message));
        self.page.modules().scripts[importer].bad_request = Some((message, error.clone()));
        error
    }

    fn connect(
        &mut self,
        load: LoadId,
        importer: ScriptIndex,
        index: usize,
        script: ScriptIndex,
    ) -> Found {
        let (from, to, parse_error) = {
            let modules = self.page.modules();
            let target = &modules.scripts[script];
            (
                modules.scripts[importer].record,
                target.record,
                target.parse_error.clone(),
            )
        };
        let (Some(from), Some(to)) = (from, to) else {
            if let Some(error) = parse_error {
                self.fail_with(load, error);
            }
            return Found::Failed;
        };
        if let Err(error) = E::answer_module_request_from_call(self.cx, from, index, to) {
            let error = Held::new(self.thrown(error));
            self.fail_with(load, error);
            return Found::Failed;
        }
        self.page.modules().scripts[importer].dependencies[index].target = Some(script);
        Found::Known
    }

    fn fail_with(&mut self, load: LoadId, value: Held) {
        self.fail(
            load,
            Failure {
                value,
                rethrow: true,
                message: String::new(),
            },
        );
    }

    fn fail(&mut self, load: LoadId, failure: Failure) {
        let load = self.page.modules().loads.remove(&load);
        let Some(load) = load else {
            return;
        };
        match (load.goal, load.root) {
            (Goal::Import(token, _), _) => {
                self.finish_import(token, Err(failure.value));
            },
            (Goal::Script(owner), Some(root)) if failure.rethrow => {
                self.page.modules().scripts[root].rethrow = Some(failure.value);
                self.end_script(owner, ScriptEnd::Ready(root));
            },
            (Goal::Script(owner), _) => {
                self.end_script(owner, ScriptEnd::Missing(failure.message));
            },
        }
    }

    fn finish(&mut self, load: LoadId) {
        let load = {
            let mut modules = self.page.modules();
            let Some(load) = modules.loads.remove(&load) else {
                return;
            };
            for &script in &load.visited {
                modules.scripts[script].loaded = true;
            }
            load
        };
        let root = load.root.expect("a finished load has its first script");
        match load.goal {
            Goal::Import(token, _) => self.finish_import(token, Ok(root)),
            Goal::Script(owner) => self.end_script(owner, ScriptEnd::Link(root)),
        }
    }

    fn finish_import(&mut self, token: ImportToken, result: Result<ScriptIndex, Held>) {
        let result = match &result {
            Ok(root) => {
                let record = self.page.modules().record(*root);
                Ok(record.expect("a loaded script has a module"))
            },
            Err(error) => Err(error.value::<E::Value>()),
        };
        let _ = E::finish_import_from_call(self.cx, token, result);
    }

    fn end_script(&mut self, owner: Owner, end: ScriptEnd) {
        if !self.in_task {
            self.page.queue(Step::Ended(owner, end), STEP_AS_TASK);
            return;
        }
        let result = match end {
            ScriptEnd::Missing(message) => ScriptResult::Missing(message),
            ScriptEnd::Ready(root) => ScriptResult::Module(root),
            ScriptEnd::Link(root) => {
                let record = self.page.modules().record(root);
                let record = record.expect("a loaded script has a module");
                if let Err(error) = E::link_module_from_call(self.cx, record) {
                    let error = Held::new(self.thrown(error));
                    self.page.modules().scripts[root].rethrow = Some(error);
                }
                ScriptResult::Module(root)
            },
        };
        match owner {
            Owner::Element(node) => scripts::ready(self, node, result),
            Owner::Worker => worker::script::run(self, result),
            Owner::Host(run) => host::ready(self, run, result),
        }
    }
}

impl Page {
    pub(crate) fn load_worker(&self, url: url::Url, credentials: Credentials, outside: Client) {
        let outside = Some(Rc::new(outside));
        let goal = Goal::Script(Owner::Worker);
        let load = self.modules().open(goal, outside.clone());
        let options = FetchOptions {
            credentials,
            ..FetchOptions::default()
        };
        let want = Want {
            key: (url, ModuleType::JavaScript),
            options,
            integrity: String::new(),
            referrer: None,
            outside,
        };
        self.obtain(want, Waiter::Root(load));
    }
}
