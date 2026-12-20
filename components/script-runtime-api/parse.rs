use std::cell::RefCell;
use std::rc::Rc;

use genet_scripted_dom::ScriptedDom;
use genet_scripted_dom::parser::{DomAccess, ParsePause, ParserPolicy};
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use script_engine_api::ScriptEngine;

use crate::dom::markup_insertion;
use crate::dom::markup_insertion::ReadyState;
use crate::{NodeId, Runtime};

pub trait ParserScriptLoader {
    fn load(&self, src: &str, charset: Option<&str>, integrity: Option<&str>) -> Option<String>;

    fn resolve(&self, src: &str) -> String {
        src.to_owned()
    }

    fn load_module(
        &self,
        specifier: &str,
        referrer: &str,
        charset: Option<&str>,
        integrity: Option<&str>,
    ) -> Option<(String, String)> {
        let url = url::Url::parse(referrer)
            .and_then(|base| base.join(specifier))
            .map(|url| url.to_string())
            .unwrap_or_else(|_| self.resolve(specifier));
        self.load(&url, charset, integrity)
            .map(|source| (url, source))
    }
}

pub struct NoScriptLoader;

impl ParserScriptLoader for NoScriptLoader {
    fn load(&self, _src: &str, _charset: Option<&str>, _integrity: Option<&str>) -> Option<String> {
        None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScriptTiming {
    Blocking,
    Async,
    Deferred,
    Skipped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ScriptKind {
    Classic,
    Module,
}

struct ScriptFacts {
    kind: ScriptKind,
    timing: ScriptTiming,
    src: Option<String>,
    charset: Option<String>,
    integrity: Option<String>,
    text: String,
    module_base: String,
}

pub(crate) fn classify(ty: Option<&str>, language: Option<&str>) -> Option<ScriptKind> {
    const CLASSIC: &[&str] = &[
        "application/ecmascript",
        "application/javascript",
        "application/x-ecmascript",
        "application/x-javascript",
        "text/ecmascript",
        "text/javascript",
        "text/javascript1.0",
        "text/javascript1.1",
        "text/javascript1.2",
        "text/javascript1.3",
        "text/javascript1.4",
        "text/javascript1.5",
        "text/jscript",
        "text/livescript",
        "text/x-ecmascript",
        "text/x-javascript",
    ];
    match ty.map(str::trim) {
        Some("") => Some(ScriptKind::Classic),
        None => match language {
            Some(lang) if !lang.is_empty() => {
                let mime = format!("text/{}", lang.to_ascii_lowercase());
                CLASSIC
                    .contains(&mime.as_str())
                    .then_some(ScriptKind::Classic)
            },
            _ => Some(ScriptKind::Classic),
        },
        Some(ty) if ty.eq_ignore_ascii_case("module") => Some(ScriptKind::Module),
        Some(ty) => {
            let mime = ty
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            CLASSIC
                .contains(&mime.as_str())
                .then_some(ScriptKind::Classic)
        },
    }
}

pub(crate) struct ParkedDom(pub(crate) Rc<RefCell<ScriptedDom>>);

impl DomAccess for ParkedDom {
    fn with<R>(&self, f: impl FnOnce(&mut ScriptedDom) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ScriptOutcome {
    Skipped,
    FetchFailed,
    UnsupportedModule,
    Threw,
    Executed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ParseReport {
    pub scripts_run: usize,
    pub deferred_run: usize,
    pub scripts_skipped: usize,
    pub script_fetch_failures: usize,
    pub unsupported_modules: usize,
    pub script_exceptions: usize,
    pub writes_applied: usize,
}

impl ParseReport {
    fn record(&mut self, outcome: ScriptOutcome, deferred: bool) {
        match outcome {
            ScriptOutcome::Skipped => self.scripts_skipped += 1,
            ScriptOutcome::FetchFailed => self.script_fetch_failures += 1,
            ScriptOutcome::UnsupportedModule => self.unsupported_modules += 1,
            ScriptOutcome::Threw => self.script_exceptions += 1,
            ScriptOutcome::Executed if deferred => self.deferred_run += 1,
            ScriptOutcome::Executed => self.scripts_run += 1,
        }
    }
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn parse_document_interleaved(
        &mut self,
        html: &str,
        loader: &dyn ParserScriptLoader,
    ) -> ParseReport {
        self.parse_document_interleaved_with(html, loader, true)
    }

    pub fn parse_document_interleaved_with(
        &mut self,
        html: &str,
        loader: &dyn ParserScriptLoader,
        dispatch_load: bool,
    ) -> ParseReport {
        let mut report = ParseReport::default();
        let policy = {
            let mut host = self.host.borrow_mut();
            markup_insertion::open_stream_begin(&mut host);
            markup_insertion::stream_push_source(&mut host, html);
            host.markup.parser_active = true;
            host.markup.writes_applied = 0;
            host.markup.ready_state = ReadyState::Loading;
            markup_insertion::stream_policy(&host).expect("stream just opened")
        };
        let _ =
            self.eval_top("globalThis.__rebindDocument(); globalThis.__refreshNamedProperties()");

        let mut deferred: Vec<(NodeId, ScriptFacts)> = Vec::new();
        let mut async_pending: Vec<(NodeId, ScriptFacts)> = Vec::new();
        loop {
            let pause = markup_insertion::stream_resume(&mut self.host.borrow_mut());
            let node = match pause {
                ParsePause::Done => break,
                ParsePause::Created => {
                    self.upgrade_parser_created(&policy);
                    continue;
                },
                ParsePause::Script(node) => node,
            };
            self.upgrade_parser_created(&policy);
            self.run_foreign_scripts(
                &policy,
                loader,
                &mut deferred,
                &mut async_pending,
                &mut report,
            );
            let already_started = markup_insertion::script_started(&self.host.borrow(), node);
            let inert = already_started || self.host.borrow().dom.is_in_template_contents(node);
            let facts = self.script_facts(node, inert);
            markup_insertion::clear_parser_inserted(&self.host.borrow(), node);
            if !inert {
                markup_insertion::mark_script_started(&mut self.host.borrow_mut(), node);
            }
            match facts.timing {
                ScriptTiming::Skipped => report.record(ScriptOutcome::Skipped, false),
                ScriptTiming::Deferred => deferred.push((node, facts)),
                ScriptTiming::Async => async_pending.push((node, facts)),
                ScriptTiming::Blocking => {
                    let outcome = self.run_parser_script(node, &facts, loader);
                    report.record(outcome, false);
                },
            }
            self.refresh_parser_policy(&policy);
        }
        {
            let mut host = self.host.borrow_mut();
            markup_insertion::open_stream_close(&mut host);
            host.markup.parser_active = false;
            report.writes_applied = host.markup.writes_applied;
        }
        self.refresh_parser_policy(&policy);
        self.upgrade_parser_created(&policy);
        self.run_foreign_scripts(
            &policy,
            loader,
            &mut deferred,
            &mut async_pending,
            &mut report,
        );

        let _ = self.eval_top("globalThis.__refreshNamedProperties && __refreshNamedProperties()");
        self.pump_image_births();

        self.set_ready_state(ReadyState::Interactive);
        for (node, facts) in &async_pending {
            if !self.host.borrow().dom.is_live(*node) {
                report.record(ScriptOutcome::Skipped, false);
                continue;
            }
            let outcome = self.run_parser_script(*node, facts, loader);
            report.record(outcome, false);
        }
        for (node, facts) in &deferred {
            if !self.host.borrow().dom.is_live(*node) {
                report.record(ScriptOutcome::Skipped, true);
                continue;
            }
            let outcome = self.run_parser_script_deferred(*node, facts, loader);
            report.record(outcome, true);
        }
        let _ = self.dispatch_user_agent_event("document", "DOMContentLoaded", true);
        self.run_microtasks();
        if dispatch_load {
            let images = self.host.borrow_mut().canvas.defer_load_for_images();
            let frames = self.agent.borrow_mut().frames.defer_main_load();
            if images || frames {
                return report;
            }
        }
        self.set_ready_state(ReadyState::Complete);
        if dispatch_load {
            let _ = self.dispatch_user_agent_event("window", "load", false);
            self.run_microtasks();
        }
        report
    }

    fn refresh_parser_policy(&mut self, policy: &Rc<ParserPolicy>) {
        let names = self
            .eval_top("globalThis.__ceShadowDisabledNames ? __ceShadowDisabledNames() : ''")
            .ok()
            .and_then(|v| self.engine.value_to_string(&v).ok())
            .unwrap_or_default();
        policy.set_shadow_disabled(
            names
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        );
        let defined = self
            .eval_top("globalThis.__ceDefinedCount ? __ceDefinedCount() : 0")
            .ok()
            .and_then(|v| self.engine.value_to_string(&v).ok())
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(0);
        policy.set_upgrade_at_creation(defined > 0);
    }

    fn upgrade_parser_created(&mut self, policy: &Rc<ParserPolicy>) {
        let created = policy.take_custom_candidates();
        if created.is_empty() {
            return;
        }
        let live: Vec<String> = {
            let host = self.host.borrow();
            created
                .into_iter()
                .filter(|&id| host.dom.is_live(id))
                .map(|id| id.raw().to_string())
                .collect()
        };
        if live.is_empty() {
            return;
        }
        let _ = self.eval_top(&format!(
            "globalThis.__ceUpgradeParsed && __ceUpgradeParsed('{}')",
            live.join(",")
        ));
    }

    fn run_foreign_scripts(
        &mut self,
        policy: &Rc<ParserPolicy>,
        loader: &dyn ParserScriptLoader,
        deferred: &mut Vec<(NodeId, ScriptFacts)>,
        async_pending: &mut Vec<(NodeId, ScriptFacts)>,
        report: &mut ParseReport,
    ) {
        let nodes = policy.take_foreign_scripts();
        for node in nodes {
            let skip = {
                let host = self.host.borrow();
                !host.dom.is_live(node) || host.dom.is_in_template_contents(node)
            };
            if skip {
                report.record(ScriptOutcome::Skipped, false);
                continue;
            }
            let started = markup_insertion::script_started(&self.host.borrow(), node);
            let facts = self.script_facts(node, started);
            markup_insertion::clear_parser_inserted(&self.host.borrow(), node);
            markup_insertion::mark_script_started(&mut self.host.borrow_mut(), node);
            match facts.timing {
                ScriptTiming::Skipped => report.record(ScriptOutcome::Skipped, false),
                ScriptTiming::Deferred => deferred.push((node, facts)),
                ScriptTiming::Async => async_pending.push((node, facts)),
                ScriptTiming::Blocking => {
                    let outcome = self.run_parser_script(node, &facts, loader);
                    report.record(outcome, false);
                },
            }
        }
    }

    fn set_ready_state(&mut self, state: ReadyState) {
        self.host.borrow_mut().markup.ready_state = state;
        let _ = self.dispatch_user_agent_event("document", "readystatechange", false);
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

    fn script_facts(&mut self, node: NodeId, already_started: bool) -> ScriptFacts {
        let host = self.host.borrow();
        let dom = &host.dom;
        let html = Namespace::from("");
        let attr = |name: &str| {
            dom.attribute(node, &html, &LocalName::from(name))
                .map(str::to_owned)
        };
        let text = dom
            .dom_children(node)
            .filter_map(|c| dom.text(c))
            .collect::<String>();
        let src = attr("src").filter(|s| !s.is_empty());
        let kind = classify(attr("type").as_deref(), attr("language").as_deref());
        let timing = match (kind, already_started) {
            (None, _) | (_, true) => ScriptTiming::Skipped,
            (Some(ScriptKind::Module), _) => ScriptTiming::Deferred,
            (Some(ScriptKind::Classic), _) => match &src {
                None => ScriptTiming::Blocking,
                Some(_) if attr("async").is_some() => ScriptTiming::Async,
                Some(_) if attr("defer").is_some() => ScriptTiming::Deferred,
                Some(_) => ScriptTiming::Blocking,
            },
        };
        ScriptFacts {
            kind: kind.unwrap_or(ScriptKind::Classic),
            timing,
            src,
            charset: attr("charset"),
            integrity: attr("integrity"),
            text,
            module_base: if kind == Some(ScriptKind::Module) {
                host.document_base_url().unwrap_or_default()
            } else {
                String::new()
            },
        }
    }

    fn run_parser_script(
        &mut self,
        node: NodeId,
        facts: &ScriptFacts,
        loader: &dyn ParserScriptLoader,
    ) -> ScriptOutcome {
        let source = match &facts.src {
            None => Some(facts.text.clone()),
            Some(src) => loader.load(src, facts.charset.as_deref(), facts.integrity.as_deref()),
        };
        let Some(source) = source else {
            self.report_script_load_failure(node, facts.src.as_deref().unwrap_or_default());
            self.run_microtasks();
            return ScriptOutcome::FetchFailed;
        };
        let _ = self.eval_top("globalThis.__refreshNamedProperties && __refreshNamedProperties()");
        self.pump_image_births();
        let previous = self.host.borrow_mut().markup.current_script.replace(node);
        let result = self.eval_top(&source);
        self.flush_host_trace_events();
        self.host.borrow_mut().markup.current_script = previous;
        let outcome = match result {
            Ok(_) => ScriptOutcome::Executed,
            Err(error) => {
                let message = self.describe_error(&error);
                self.report_script_exception(&message, facts.src.as_deref());
                ScriptOutcome::Threw
            },
        };
        self.run_microtasks();
        let _ = self.eval_top("globalThis.__refreshNamedProperties && __refreshNamedProperties()");
        outcome
    }

    fn run_parser_script_deferred(
        &mut self,
        node: NodeId,
        facts: &ScriptFacts,
        loader: &dyn ParserScriptLoader,
    ) -> ScriptOutcome {
        let outcome = match facts.kind {
            ScriptKind::Classic => {
                let source = match &facts.src {
                    None => Some(facts.text.clone()),
                    Some(src) => {
                        loader.load(src, facts.charset.as_deref(), facts.integrity.as_deref())
                    },
                };
                match source {
                    None => {
                        self.report_script_load_failure(
                            node,
                            facts.src.as_deref().unwrap_or_default(),
                        );
                        ScriptOutcome::FetchFailed
                    },
                    Some(source) => {
                        let previous = self.host.borrow_mut().markup.current_script.replace(node);
                        let result = self.eval_top(&source);
                        self.flush_host_trace_events();
                        self.host.borrow_mut().markup.current_script = previous;
                        match result {
                            Ok(_) => ScriptOutcome::Executed,
                            Err(error) => {
                                let message = self.describe_error(&error);
                                self.report_script_exception(&message, facts.src.as_deref());
                                ScriptOutcome::Threw
                            },
                        }
                    },
                }
            },
            ScriptKind::Module => {
                let entry = match &facts.src {
                    None => Some((facts.module_base.clone(), facts.text.clone())),
                    Some(src) => loader.load_module(
                        src,
                        &facts.module_base,
                        facts.charset.as_deref(),
                        facts.integrity.as_deref(),
                    ),
                };
                match entry {
                    None => {
                        self.report_script_load_failure(
                            node,
                            facts.src.as_deref().unwrap_or_default(),
                        );
                        ScriptOutcome::FetchFailed
                    },
                    Some((base, source)) => {
                        let mut missing_import = None;
                        let mut resolve = |specifier: &str, referrer: &str| {
                            let loaded = loader.load_module(specifier, referrer, None, None);
                            if loaded.is_none() && missing_import.is_none() {
                                missing_import = Some(format!("{specifier} (from {referrer})"));
                            }
                            loaded
                        };
                        let top = self.top_realm();
                        let result = self.engine.eval_module_in_realm(
                            top,
                            &source,
                            &base,
                            facts.src.as_ref().map(|_| base.as_str()),
                            &mut resolve,
                        );
                        self.flush_host_trace_events();
                        match result {
                            Ok(Some(_)) => ScriptOutcome::Executed,
                            Ok(None) | Err(script_engine_api::RealmError::Unsupported) => {
                                self.report_script_exception(
                                    "Module scripts are unsupported by this engine",
                                    Some(&base),
                                );
                                ScriptOutcome::UnsupportedModule
                            },
                            Err(error) => {
                                if let Some(missing) = missing_import {
                                    self.report_script_load_failure(node, &missing);
                                    ScriptOutcome::FetchFailed
                                } else {
                                    self.report_script_exception(&error.to_string(), Some(&base));
                                    ScriptOutcome::Threw
                                }
                            },
                        }
                    },
                }
            },
        };
        self.run_microtasks();
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_module_loader_resolves_against_importer() {
        struct Loader(RefCell<Vec<String>>);
        impl ParserScriptLoader for Loader {
            fn load(
                &self,
                src: &str,
                _charset: Option<&str>,
                _integrity: Option<&str>,
            ) -> Option<String> {
                self.0.borrow_mut().push(src.into());
                Some("export const value = 1;".into())
            }
        }
        let loader = Loader(RefCell::new(Vec::new()));
        let module = loader.load_module(
            "../shared/dep.js",
            "https://modules.test/a/branch/entry.js",
            None,
            None,
        );
        assert_eq!(
            module,
            Some((
                "https://modules.test/a/shared/dep.js".into(),
                "export const value = 1;".into(),
            ))
        );
        assert_eq!(
            &*loader.0.borrow(),
            &["https://modules.test/a/shared/dep.js"]
        );
    }

    #[test]
    fn classifies_script_types() {
        assert_eq!(classify(None, None), Some(ScriptKind::Classic));
        assert_eq!(classify(Some(""), None), Some(ScriptKind::Classic));
        assert_eq!(classify(Some("module"), None), Some(ScriptKind::Module));
        assert_eq!(classify(Some("MODULE"), None), Some(ScriptKind::Module));
        assert_eq!(classify(Some("Module"), None), Some(ScriptKind::Module));
        assert_eq!(
            classify(Some(""), Some("vbscript")),
            Some(ScriptKind::Classic)
        );
        assert_eq!(
            classify(Some("text/javascript; charset=utf-8"), None),
            Some(ScriptKind::Classic)
        );
        assert_eq!(classify(Some("text/plain"), None), None);
        assert_eq!(classify(Some("application/json"), None), None);
        assert_eq!(
            classify(None, Some("javascript")),
            Some(ScriptKind::Classic)
        );
        assert_eq!(classify(None, Some("vbscript")), None);
    }
}
