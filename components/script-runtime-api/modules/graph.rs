use std::rc::Rc;

use script_engine_api::{
    CallCx, ImportPhase, ImportToken, ModuleError, NativeErrorKind, ScriptEngine, ScriptSource,
};

use super::fetch::{Accepted, ModuleFetch, Want};
use super::{
    Dependency, ElementEnd, FetchOptions, Goal, Held, LoadId, ModuleKey, ModuleScript, Origin,
    Page, STEP_AS_TASK, ScriptIndex, Step, StepId, Waiter,
};
use crate::NodeId;
use crate::scripts::{self, ScriptResult};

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
            Some(Step::Fetch(fetch)) => self.settle(*fetch),
            Some(Step::Root(load, script)) => self.root_found(load, script),
            Some(Step::Element(node, end)) => self.end_element(node, end),
            None => {},
        }
        self.in_task = false;
    }

    pub(crate) fn thrown(&mut self, error: ModuleError<E::Value>) -> E::Value {
        match error {
            ModuleError::Thrown(value) => value,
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

    fn create(&mut self, text: &str, origin: Origin) -> ScriptIndex {
        let url = origin.base_url.to_string();
        let origin = Rc::new(origin);
        let id = self
            .page
            .agent
            .borrow_mut()
            .modules
            .origins
            .intern(origin.clone());
        let mut script = ModuleScript {
            record: None,
            parse_error: None,
            bad_request: None,
            rethrow: None,
            origin,
            dependencies: Vec::new(),
            loaded: false,
        };
        let source = ScriptSource {
            text,
            url: Some(&url),
            origin: Some(id),
        };
        match E::create_module_from_call(self.cx, source) {
            Ok(record) => {
                script.record = Some(record);
                script.dependencies = E::module_requests_from_call(self.cx, record)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|request| Dependency {
                        request,
                        key: None,
                        target: None,
                    })
                    .collect();
                let meta = self.import_meta(&url, id);
                let _ = E::set_import_meta_from_call(self.cx, record, meta);
            },
            Err(error) => script.parse_error = Some(Held::new(self.thrown(error))),
        }
        let mut modules = self.page.modules();
        modules.scripts.push(script);
        modules.scripts.len() - 1
    }

    fn import_meta(&mut self, url: &str, origin: u64) -> Vec<(String, E::Value)> {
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
        let load = self.page.modules().open(Goal::Element(node));
        let want = Want {
            key: (url, super::ModuleType::JavaScript),
            options,
            integrity,
            referrer: None,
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
        let script = self.create(text, origin);
        let load = self.page.modules().open(Goal::Element(node));
        self.root_found(load, script);
    }

    fn settle(&mut self, fetch: ModuleFetch) {
        let key = fetch.key.clone();
        let result = fetch.accept().map(|accepted| {
            let Accepted { text, url, options } = accepted;
            let origin = Origin {
                realm: self.page.realm,
                base_url: url,
                options,
            };
            self.create(&text, origin)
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

    fn root_found(&mut self, load: LoadId, script: ScriptIndex) {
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
            (Goal::Element(node), Some(root)) if failure.rethrow => {
                self.page.modules().scripts[root].rethrow = Some(failure.value);
                self.end_element(node, ElementEnd::Ready(root));
            },
            (Goal::Element(node), _) => {
                self.end_element(node, ElementEnd::Missing(failure.message));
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
            Goal::Element(node) => self.end_element(node, ElementEnd::Link(root)),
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

    fn end_element(&mut self, node: NodeId, end: ElementEnd) {
        if !self.in_task {
            self.page.queue(Step::Element(node, end), STEP_AS_TASK);
            return;
        }
        let result = match end {
            ElementEnd::Missing(message) => ScriptResult::Missing(message),
            ElementEnd::Ready(root) => ScriptResult::Module(root),
            ElementEnd::Link(root) => {
                let record = self.page.modules().record(root);
                let record = record.expect("a loaded script has a module");
                if let Err(error) = E::link_module_from_call(self.cx, record) {
                    let error = Held::new(self.thrown(error));
                    self.page.modules().scripts[root].rethrow = Some(error);
                }
                ScriptResult::Module(root)
            },
        };
        scripts::ready(self, node, result);
    }
}
