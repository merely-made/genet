use std::cell::RefCell;
use std::rc::Rc;

use genet_scripted_dom::ScriptedDom;
use genet_scripted_dom::parser::DomAccess;
use script_engine_api::ScriptEngine;

use crate::dom::markup_insertion;
use crate::fetch::{FetchOutcome, FetchRequest};
use crate::modules::{StepId, Unanswered};
use crate::scripts::facts;
use crate::{NodeId, Runtime};

pub enum LoadedScript {
    CheckedText(String),
    Response(FetchOutcome),
}

pub trait ParserScriptLoader {
    fn load(&self, _src: &str, _charset: Option<&str>, _integrity: Option<&str>) -> Option<String> {
        None
    }

    fn supplied(&self, _src: &str) -> Option<String> {
        None
    }

    fn answer(
        &self,
        request: &FetchRequest,
        src: &str,
        charset: Option<&str>,
    ) -> Option<LoadedScript> {
        let integrity = Some(request.integrity.as_str()).filter(|value| !value.is_empty());
        self.load(src, charset, integrity)
            .map(LoadedScript::CheckedText)
    }
}

pub struct NoScriptLoader;

impl ParserScriptLoader for NoScriptLoader {}

pub(crate) struct ParkedDom(pub(crate) Rc<RefCell<ScriptedDom>>);

impl DomAccess for ParkedDom {
    fn with<R>(&self, f: impl FnOnce(&mut ScriptedDom) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ParseReport {
    pub scripts_run: usize,
    pub deferred_run: usize,
    pub scripts_skipped: usize,
    pub script_fetch_failures: usize,
    pub script_exceptions: usize,
    pub writes_applied: usize,
}

enum Next {
    Prepare(NodeId),
    AwaitScript(NodeId),
    Parsed,
    Nothing,
}

impl Next {
    fn of(answer: &str) -> Self {
        let node = |raw: &str| raw.parse().ok().map(NodeId::from_raw);
        let named = |mark: &str| answer.strip_prefix(mark).and_then(node);
        if let Some(node) = named("s") {
            Self::Prepare(node)
        } else if let Some(node) = named("w") {
            Self::AwaitScript(node)
        } else if answer == "e" {
            Self::Parsed
        } else {
            Self::Nothing
        }
    }
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn parse_document_interleaved(
        &mut self,
        html: &str,
        loader: &dyn ParserScriptLoader,
    ) -> ParseReport {
        {
            let mut host = self.host.borrow_mut();
            host.modules.parser_loads = host.fetch.is_none();
            host.scripts.report = ParseReport::default();
            host.markup.writes_applied = 0;
            markup_insertion::open_stream_begin(&mut host, true);
            markup_insertion::stream_push_source(&mut host, html);
            host.markup.parser_active = true;
        }
        let _ = self.eval_top("globalThis.__rebindDocument()");
        self.drive_parser(loader);
        self.host.borrow_mut().markup.parser_active = false;
        self.finish_parser_loads(loader);
        let host = self.host.borrow();
        ParseReport {
            writes_applied: host.markup.writes_applied,
            ..host.scripts.report
        }
    }

    fn drive_parser(&mut self, loader: &dyn ParserScriptLoader) {
        loop {
            let answer = self.script_hook("__scriptPump", &[]);
            match Next::of(&answer.unwrap_or_default()) {
                Next::Prepare(node) => {
                    self.supply_script(node, loader);
                    self.script_hook("__scriptPrepare", &[&node.raw().to_string(), "1"]);
                },
                Next::AwaitScript(node) => {
                    self.run_until_ready(node, loader, true);
                    self.script_hook("__scriptExecute", &[&node.raw().to_string()]);
                },
                Next::Parsed => {
                    let (nodes, may_wait) = {
                        let host = self.host.borrow();
                        (host.scripts.unhurried(), host.modules.parser_loads)
                    };
                    for node in nodes {
                        self.run_until_ready(node, loader, may_wait);
                    }
                },
                Next::Nothing => return,
            }
        }
    }

    fn supply_script(&mut self, node: NodeId, loader: &dyn ParserScriptLoader) {
        let mut host = self.host.borrow_mut();
        let text = facts::source_of(&host.dom, node).and_then(|src| loader.supplied(&src));
        if let Some(text) = text {
            host.scripts.supplied.insert(node, text);
        }
    }

    fn script_hook(&mut self, name: &'static str, args: &[&str]) -> Option<String> {
        let result = self.call_event_task_top(name, args);
        self.run_microtasks();
        result
            .and_then(|value| self.task_text(&value))
            .inspect_err(|error| {
                let message = self.engine.describe_error(error);
                self.host.borrow_mut().console.push(message);
            })
            .ok()
    }

    fn run_until_ready(&mut self, node: NodeId, loader: &dyn ParserScriptLoader, may_wait: bool) {
        let realm = self.top_realm();
        while self.host.borrow().scripts.awaits(node) {
            let step = {
                let host = self.host.borrow();
                let step = host.modules.step_for(node);
                step.map(|id| (id, host.modules.unanswered(id).is_none()))
            };
            let Some((id, is_answered)) = step else {
                self.host.borrow_mut().scripts.give_up(node);
                return;
            };
            if !is_answered {
                if !may_wait {
                    return;
                }
                self.answer_fetch(id, loader);
            }
            let _ = self.run_module_step(realm, id);
        }
    }

    fn answer_fetch(&mut self, id: StepId, loader: &dyn ParserScriptLoader) {
        let (unanswered, handler) = {
            let host = self.host.borrow();
            (host.modules.unanswered(id), host.fetch.clone())
        };
        let Some(unanswered) = unanswered else {
            return;
        };
        let Some(handler) = handler else {
            self.answer_from_loader(id, unanswered, loader);
            return;
        };
        let outcome = match unanswered {
            Unanswered::NotStarted(request) => handler.fetch_blocking(request),
            Unanswered::Started(request) => handler.wait(id).unwrap_or_else(|| {
                handler.cancel(id);
                handler.fetch_blocking(request)
            }),
            Unanswered::Receiving(request) => {
                handler.cancel(id);
                handler.fetch_blocking(request)
            },
        };
        self.agent.borrow_mut().fetch_realms.remove(&id);
        self.host.borrow_mut().modules.answer(id, outcome);
    }

    fn answer_from_loader(
        &mut self,
        id: StepId,
        unanswered: Unanswered,
        loader: &dyn ParserScriptLoader,
    ) {
        let (Unanswered::NotStarted(request)
        | Unanswered::Started(request)
        | Unanswered::Receiving(request)) = unanswered;
        let (src, charset) = {
            let host = self.host.borrow();
            let classic = host.modules.classic_fetch(id);
            classic
                .map(|fetch| (fetch.src.clone(), fetch.charset.clone()))
                .unwrap_or_else(|| (request.url.clone(), None))
        };
        let answer = loader.answer(&request, &src, charset.as_deref());
        let modules = &mut self.host.borrow_mut().modules;
        match answer {
            Some(LoadedScript::Response(outcome)) => modules.answer(id, outcome),
            Some(LoadedScript::CheckedText(text)) => modules.answer_with_checked_text(id, text),
            None => modules.answer(id, FetchOutcome::network_error()),
        }
    }

    fn finish_parser_loads(&mut self, loader: &dyn ParserScriptLoader) {
        let realm = self.top_realm();
        while self.host.borrow().modules.parser_loads {
            let waiting = self.host.borrow().modules.waiting();
            let Some(&id) = waiting.first() else {
                self.host.borrow_mut().modules.parser_loads = false;
                break;
            };
            self.answer_fetch(id, loader);
            let _ = self.run_module_step(realm, id);
        }
    }

    pub(crate) fn dispatch_user_agent_event(
        &mut self,
        target: &str,
        event_type: &str,
        bubbles: bool,
    ) -> Result<(), E::Error> {
        let realm = self.top_realm();
        let target = self.eval_top(target)?;
        crate::dom::adoption::dispatch_user_agent_event(
            &mut self.engine,
            &self.agent,
            realm,
            target,
            event_type,
            bubbles,
        )
        .map_err(|error| self.engine_error(&error.to_string()))
    }
}
