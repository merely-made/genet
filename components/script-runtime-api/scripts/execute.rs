use std::rc::Rc;

use layout_dom_api::LayoutDom;
use script_engine_api::{CallCx, ModuleError, NativeErrorKind, ScriptEngine, ScriptSource};

use super::classic::ClassicScript;
use super::facts::document_of;
use super::{Prepared, ScriptResult, Slot};
use crate::NodeId;
use crate::checkpoint::{self, RunningScript};
use crate::dom::markup_insertion::refresh_names;
use crate::modules::import_map::{ImportMap, MapError, Warnings};
use crate::modules::{Held, Loader, Origin, ScriptIndex};
use crate::style_events;

pub(crate) fn execute<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>, node: NodeId) {
    let page = loader.page.clone();
    if page.host.borrow().scripts.follows_sheets(node) {
        style_events::send_before_script(loader);
    }
    let (prepared, stays) = {
        let mut host = page.host.borrow_mut();
        let prepared = host.scripts.take(node);
        let document = host.dom.document();
        let stays = host.dom.is_live(node)
            && document_of(&host, node).is_none_or(|known| known == document);
        (prepared, stays)
    };
    let Some(Prepared {
        external,
        by_parser,
        slot,
        result: Some(result),
    }) = prepared
    else {
        return;
    };
    let before = page.host.borrow().scripts.exceptions;
    let missing = matches!(result, ScriptResult::Missing(_));
    if stays {
        run_result(loader, node, result, external);
    }
    if !by_parser {
        return;
    }
    let mut host = page.host.borrow_mut();
    let threw = host.scripts.exceptions > before;
    let report = &mut host.scripts.report;
    let count = match slot {
        _ if !stays => &mut report.scripts_skipped,
        _ if missing => &mut report.script_fetch_failures,
        _ if threw => &mut report.script_exceptions,
        Slot::AfterParsing => &mut report.deferred_run,
        _ => &mut report.scripts_run,
    };
    *count += 1;
}

fn run_result<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
    result: ScriptResult,
    external: bool,
) {
    let raw = node.raw().to_string();
    if let ScriptResult::Missing(message) = result {
        let _ = loader.hook("__dispatchScriptLoadError", &[&raw]);
        let mut host = loader.page.host.borrow_mut();
        host.console.push(format!("Script load failed: {message}"));
        return;
    }
    let page = loader.page.clone();
    let is_module = matches!(result, ScriptResult::Module(_));
    let keeps_document = u32::from(external || is_module);
    refresh_names(loader);
    checkpoint::image_births_from_call::<E>(loader.cx, &page.agent);
    let previous = {
        let mut host = page.host.borrow_mut();
        host.scripts.ignored_writes += keeps_document;
        let is_current = !is_module && host.dom.containing_shadow_root_of(node).is_none();
        std::mem::replace(&mut host.markup.current_script, is_current.then_some(node))
    };
    {
        let _running = RunningScript::enter(&page.agent);
        match result {
            ScriptResult::Classic(script) => run_classic(loader, &script),
            ScriptResult::Module(script) => run_module(loader, script),
            ScriptResult::Missing(_) => {},
        }
    }
    {
        let mut host = page.host.borrow_mut();
        host.markup.current_script = previous;
        let ignored = &mut host.scripts.ignored_writes;
        *ignored = ignored.saturating_sub(keeps_document);
    }
    checkpoint::clean_up_after_script::<E>(loader.cx, &page.agent);
    refresh_names(loader);
    if external {
        let _ = loader.hook("__dispatchFrameLoad", &[&raw]);
    }
}

pub(crate) fn start_classic<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    script: &ClassicScript,
) -> Result<(), ModuleError<E::Value>> {
    let origin = loader.intern(Rc::new(Origin {
        realm: loader.page.realm,
        base_url: script.base_url.clone(),
        options: script.options.clone(),
    }));
    let source = ScriptSource {
        text: &script.text,
        url: Some(&script.url),
        origin: Some(origin),
    };
    E::run_script_from_call(loader.cx, source).map(drop)
}

fn run_classic<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    script: &ClassicScript,
) {
    if let Err(error) = start_classic(loader, script) {
        let error = Held::new(loader.thrown(error));
        report(loader, &script.url, script.muted, &error);
    }
}

pub(crate) fn evaluate_module<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    script: ScriptIndex,
) -> Result<E::Value, Held> {
    let (record, error) = {
        let modules = loader.page.modules();
        (modules.record(script), modules.error_to_rethrow(script))
    };
    if let Some(error) = error {
        return Err(error);
    }
    let record = record.expect("a script without an error has a module");
    E::evaluate_module_from_call(loader.cx, record).map_err(|error| Held::new(loader.thrown(error)))
}

pub(crate) fn watch_module<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    script: ScriptIndex,
    promise: &E::Value,
) {
    let url = loader.page.modules().base_url(script).to_string();
    if let Ok(reporter) = loader.hook("__scriptErrorReporter", &[&url]) {
        let undefined = loader.cx.undefined();
        let _ = loader
            .cx
            .perform_promise_then(promise, &undefined, &reporter);
    }
}

pub(crate) fn run_module<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    script: ScriptIndex,
) {
    match evaluate_module(loader, script) {
        Ok(promise) => watch_module(loader, script, &promise),
        Err(error) => {
            let url = loader.page.modules().base_url(script).to_string();
            report(loader, &url, false, &error);
        },
    }
}

pub(crate) fn report<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    url: &str,
    muted: bool,
    error: &Held,
) {
    let muted = if muted { "muted" } else { "" };
    if let Ok(reporter) = loader.hook("__scriptErrorReporter", &[url, muted]) {
        let error = std::slice::from_ref(error.value::<E::Value>());
        let _ = E::call_from_call(loader.cx, &reporter, &reporter, error);
    }
}

pub(super) fn run_map<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    text: &str,
    by_parser: bool,
) {
    let base = loader.page.base_url();
    let mut warnings = Vec::new();
    let parsed = ImportMap::parse(text, &base, &mut Warnings(&mut warnings));
    if by_parser {
        let report = &mut loader.page.host.borrow_mut().scripts.report;
        match parsed {
            Ok(_) => report.scripts_run += 1,
            Err(_) => report.script_exceptions += 1,
        }
    }
    match parsed {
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
            report(loader, base.as_str(), false, &error);
        },
    }
    loader.page.host.borrow_mut().console.extend(warnings);
}
