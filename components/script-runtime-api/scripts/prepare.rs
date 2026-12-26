use script_engine_api::ScriptEngine;
use url::Url;

use super::classic::{ClassicFetch, ClassicScript};
use super::execute::{execute, run_map};
use super::facts::{Facts, ScriptKind, start};
use super::{Prepared, ScriptResult, Slot};
use crate::NodeId;
use crate::modules::{Loader, Page};

fn slot_of(facts: &Facts, by_parser: bool) -> Slot {
    if facts.src.is_none() && facts.kind != ScriptKind::Module {
        Slot::Blocking
    } else if facts.is_async {
        Slot::WhenReady
    } else if !by_parser {
        Slot::InOrder
    } else if facts.is_deferred || facts.kind == ScriptKind::Module {
        Slot::AfterParsing
    } else {
        Slot::Blocking
    }
}

fn resolve(page: &Page, src: &str) -> Option<Url> {
    page.base_url().join(src).ok().filter(|_| !src.is_empty())
}

fn address(page: &Page, src: &str) -> Option<String> {
    let loads_by_name = page.host.borrow().fetch.is_none() && !src.is_empty();
    resolve(page, src)
        .map(String::from)
        .or_else(|| loads_by_name.then(|| src.to_owned()))
}

fn add<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
    prepared: Prepared,
) {
    let mut host = loader.page.host.borrow_mut();
    if prepared.result.is_none() && prepared.slot == Slot::Blocking {
        host.markup.blocking = Some(node);
    }
    host.scripts.add(node, prepared);
}

fn fail<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>, node: NodeId) {
    let _ = loader.hook("__queueScriptError", &[&node.raw().to_string()]);
}

pub(super) fn prepare<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
    by_parser: bool,
) {
    let (facts, supplied) = {
        let mut host = loader.page.host.borrow_mut();
        let supplied = host.scripts.supplied.remove(&node);
        let facts = start(&mut host, node, by_parser);
        if facts.is_none() && by_parser {
            host.scripts.report.scripts_skipped += 1;
        }
        (facts, supplied)
    };
    let Some(facts) = facts else {
        return;
    };
    let prepared = Prepared {
        external: facts.src.is_some(),
        by_parser,
        slot: slot_of(&facts, by_parser),
        result: None,
    };
    match (facts.kind, facts.src.as_deref()) {
        (ScriptKind::ImportMap, None) => run_map(loader, &facts.text, by_parser),
        (ScriptKind::ImportMap, Some(_)) => fail(loader, node),
        (ScriptKind::Module, None) => {
            add(loader, node, prepared);
            loader.load_inline(node, &facts.text, facts.options());
        },
        (ScriptKind::Module, Some(src)) => {
            let Some(url) = resolve(&loader.page, src) else {
                return fail(loader, node);
            };
            add(loader, node, prepared);
            let options = facts.options();
            let integrity = match facts.integrity {
                Some(integrity) => integrity,
                None => loader.page.modules().integrity(&url).to_owned(),
            };
            loader.load_external(node, url, options, integrity);
        },
        (ScriptKind::Classic, None) => {
            let script = ClassicScript::inline(&loader.page, facts);
            let result = Some(ScriptResult::Classic(Box::new(script)));
            add(loader, node, Prepared { result, ..prepared });
            execute(loader, node);
        },
        (ScriptKind::Classic, Some(src)) => {
            let Some(url) = address(&loader.page, src) else {
                return fail(loader, node);
            };
            add(loader, node, prepared);
            ClassicFetch::begin(&loader.page, node, &url, facts, supplied);
        },
    }
}
