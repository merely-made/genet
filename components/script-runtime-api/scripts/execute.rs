use layout_dom_api::LayoutDom;
use script_engine_api::{CallCx, NativeErrorKind, ScriptEngine};

use super::ScriptResult;
use crate::NodeId;
use crate::checkpoint;
use crate::modules::import_map::{ImportMap, MapError, Warnings};
use crate::modules::{Held, Loader, ScriptIndex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Nothing,
    Missing,
    Ran,
}

impl Outcome {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Nothing => "",
            Self::Missing => "missing",
            Self::Ran => "ran",
        }
    }
}

pub(super) fn execute<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
) -> Outcome {
    let (prepared, moved_away) = {
        let mut host = loader.page.host.borrow_mut();
        let prepared = host.scripts.prepared.remove(&node);
        (prepared, !host.dom.is_live(node))
    };
    let Some((external, result)) = prepared
        .filter(|_| !moved_away)
        .and_then(|prepared| Some((prepared.external, prepared.result?)))
    else {
        return Outcome::Nothing;
    };
    let raw = node.raw().to_string();
    match result {
        ScriptResult::Missing(message) => {
            let _ = loader.hook("__dispatchScriptLoadError", &[&raw]);
            let mut host = loader.page.host.borrow_mut();
            host.console.push(format!("Script load failed: {message}"));
            Outcome::Missing
        },
        ScriptResult::Module(script) => {
            run_module(loader, script);
            checkpoint::perform_from_call::<E>(loader.cx, &loader.page.agent);
            if external {
                let _ = loader.hook("__dispatchFrameLoad", &[&raw]);
            }
            Outcome::Ran
        },
    }
}

fn run_module<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>, script: ScriptIndex) {
    let (url, record, error) = {
        let modules = loader.page.modules();
        (
            modules.base_url(script).to_string(),
            modules.record(script),
            modules.error_to_rethrow(script),
        )
    };
    let error = match (error, record) {
        (Some(error), _) => error,
        (None, None) => return,
        (None, Some(record)) => {
            let previous = {
                let mut host = loader.page.host.borrow_mut();
                host.markup.current_script.take()
            };
            let promise = E::evaluate_module_from_call(loader.cx, record);
            loader.page.host.borrow_mut().markup.current_script = previous;
            match promise {
                Ok(promise) => {
                    if let Ok(reporter) = loader.hook("__scriptErrorReporter", &[&url]) {
                        let undefined = loader.cx.undefined();
                        let _ = loader
                            .cx
                            .perform_promise_then(&promise, &undefined, &reporter);
                    }
                    return;
                },
                Err(error) => Held::new(loader.thrown(error)),
            }
        },
    };
    report(loader, &url, &error);
}

fn report<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>, url: &str, error: &Held) {
    if let Ok(reporter) = loader.hook("__scriptErrorReporter", &[url]) {
        let error = std::slice::from_ref(error.value::<E::Value>());
        let _ = E::call_from_call(loader.cx, &reporter, &reporter, error);
    }
}

pub(super) fn run_map<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>, text: &str) {
    let base = loader.page.base_url();
    let mut warnings = Vec::new();
    match ImportMap::parse(text, &base, &mut Warnings(&mut warnings)) {
        Ok(map) => {
            let ignored = loader.page.modules().register(map);
            warnings.extend(ignored);
        },
        Err(error) => {
            let (kind, message) = match error {
                MapError::Syntax(message) => (NativeErrorKind::SyntaxError, message),
                MapError::Type(message) => (NativeErrorKind::TypeError, message),
            };
            let error = Held::new(loader.error(kind, &message));
            report(loader, base.as_str(), &error);
        },
    }
    loader.page.host.borrow_mut().console.extend(warnings);
}
