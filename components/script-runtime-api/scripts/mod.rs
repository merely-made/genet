use std::collections::{HashMap, HashSet, VecDeque};

use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::dom::markup_insertion::{self, ParserScript, Pumped, pump, run_blocking, run_parser};
use crate::modules::{Loader, Page, ScriptIndex};
use crate::parse::ParseReport;
use crate::{NodeId, OwnerResolvedCx as _, Surface, SurfaceError, document_load};

pub(crate) mod classic;
mod execute;
pub(crate) mod facts;
mod prepare;

use classic::ClassicScript;
pub(crate) use execute::{
    evaluate_module, execute, report, run_module, start_classic, watch_module,
};
use prepare::prepare;

pub(crate) enum ScriptResult {
    Missing(String),
    Module(ScriptIndex),
    Classic(Box<ClassicScript>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Blocking,
    AfterParsing,
    InOrder,
    WhenReady,
}

struct Prepared {
    external: bool,
    by_parser: bool,
    slot: Slot,
    result: Option<ScriptResult>,
}

pub(crate) enum Deferred {
    Ready(NodeId),
    Awaited(NodeId),
}

#[derive(Default)]
pub(crate) struct ScriptState {
    prepared: HashMap<NodeId, Prepared>,
    after_parsing: VecDeque<NodeId>,
    in_order: VecDeque<NodeId>,
    when_ready: Vec<NodeId>,
    pub(crate) in_turn: HashSet<NodeId>,
    pub(crate) supplied: HashMap<NodeId, String>,
    pub(crate) ignored_writes: u32,
    pub(crate) report: ParseReport,
    exceptions: usize,
}

impl ScriptState {
    fn add(&mut self, node: NodeId, prepared: Prepared) {
        match prepared.slot {
            Slot::AfterParsing => self.after_parsing.push_back(node),
            Slot::InOrder => self.in_order.push_back(node),
            Slot::WhenReady => self.when_ready.push(node),
            Slot::Blocking => {},
        }
        self.prepared.insert(node, prepared);
    }

    fn take(&mut self, node: NodeId) -> Option<Prepared> {
        self.when_ready.retain(|&known| known != node);
        self.prepared.remove(&node)
    }

    fn is_ready(&self, node: NodeId) -> bool {
        self.prepared
            .get(&node)
            .is_some_and(|prepared| prepared.result.is_some())
    }

    pub(crate) fn awaits(&self, node: NodeId) -> bool {
        self.prepared
            .get(&node)
            .is_some_and(|prepared| prepared.result.is_none())
    }

    /// Whether the script waits for the style sheets that the parser has met before it.
    fn follows_sheets(&self, node: NodeId) -> bool {
        self.prepared.get(&node).is_some_and(|prepared| {
            prepared.by_parser && matches!(prepared.slot, Slot::Blocking | Slot::AfterParsing)
        })
    }

    pub(crate) fn give_up(&mut self, node: NodeId) {
        if let Some(prepared) = self.prepared.get_mut(&node) {
            prepared.result = Some(ScriptResult::Missing("it was never answered".to_owned()));
        }
    }

    fn next_in_order(&mut self) -> Option<NodeId> {
        let first = *self.in_order.front()?;
        self.is_ready(first)
            .then(|| self.in_order.pop_front())
            .flatten()
    }

    pub(crate) fn next_deferred(&mut self) -> Option<Deferred> {
        let first = *self.after_parsing.front()?;
        if !self.is_ready(first) {
            return Some(Deferred::Awaited(first));
        }
        self.after_parsing.pop_front();
        Some(Deferred::Ready(first))
    }

    pub(crate) fn any_awaited(&self) -> bool {
        !self.prepared.is_empty()
    }

    pub(crate) fn pending(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.prepared.keys().copied()
    }

    pub(crate) fn retain_nodes(&mut self, is_live: impl Fn(NodeId) -> bool) {
        self.in_turn.retain(|&node| is_live(node));
        self.supplied.retain(|&node, _| is_live(node));
    }

    pub(crate) fn forget(&mut self, node: NodeId) {
        self.take(node);
    }

    pub(crate) fn unhurried(&self) -> Vec<NodeId> {
        self.when_ready
            .iter()
            .chain(&self.in_order)
            .copied()
            .collect()
    }
}

pub(crate) fn ready<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
    result: ScriptResult,
) {
    let (slot, driven) = {
        let mut host = loader.page.host.borrow_mut();
        let driven = host.markup.parser_active;
        let Some(prepared) = host.scripts.prepared.get_mut(&node) else {
            return;
        };
        prepared.result = Some(result);
        (prepared.slot, driven)
    };
    match slot {
        Slot::Blocking if driven => {},
        Slot::Blocking => {
            run_blocking(loader, node);
            run_parser(loader);
        },
        Slot::AfterParsing => {},
        Slot::WhenReady => execute(loader, node),
        Slot::InOrder => loop {
            let next = loader.page.host.borrow_mut().scripts.next_in_order();
            let Some(node) = next else {
                break;
            };
            execute(loader, node);
        },
    }
}

pub(crate) fn prepare_parsed<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
) {
    let host = loader.page.host.clone();
    let _nested = ParserScript::enter(&host);
    prepare(loader, node, true);
}

fn text_argument<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    index: usize,
) -> Result<String, E::Error> {
    let value = cx.arg(index);
    cx.value_to_string(&value)
}

fn node_argument<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<Option<NodeId>, E::Error> {
    let raw = text_argument::<E>(cx, 0)?;
    Ok(raw.parse().ok().map(NodeId::from_raw))
}

struct PrepareScript;

impl<E: ScriptEngine> NativeFn<E> for PrepareScript {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = node_argument::<E>(cx)?;
        let by_parser = text_argument::<E>(cx, 1)? == "1";
        if let (Some(node), Some(page)) = (node, Page::current(cx)) {
            let mut loader = Loader::<E>::new(cx, page);
            if by_parser {
                prepare_parsed(&mut loader, node);
            } else {
                prepare(&mut loader, node, false);
            }
        }
        Ok(cx.undefined())
    }
}

struct ExecuteScript;

impl<E: ScriptEngine> NativeFn<E> for ExecuteScript {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let (Some(node), Some(page)) = (node_argument::<E>(cx)?, Page::current(cx)) {
            run_blocking(&mut Loader::<E>::new(cx, page), node);
        }
        Ok(cx.undefined())
    }
}

struct PumpParser;

impl<E: ScriptEngine> NativeFn<E> for PumpParser {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(page) = Page::current(cx) else {
            return cx.make_string("");
        };
        let mut loader = Loader::<E>::new(cx, page);
        let next = match pump(&mut loader) {
            Pumped::Script(node) => format!("s{}", node.raw()),
            Pumped::Waits(node) => format!("w{}", node.raw()),
            Pumped::Parsed => {
                document_load::end_parsing(&mut loader);
                "e".to_owned()
            },
            Pumped::Dry => document_load::advance(&mut loader)
                .map(|node| format!("w{}", node.raw()))
                .unwrap_or_default(),
        };
        cx.make_string(&next)
    }
}

struct ScriptsToPrepare;

impl<E: ScriptEngine> NativeFn<E> for ScriptsToPrepare {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let root = cx.arg(0);
        let root = cx.owned_node(&root)?;
        let with_descendants = text_argument::<E>(cx, 1)? == "1";
        let found = root.map(|root| {
            root.with_host(|host| {
                markup_insertion::scripts_to_prepare(host, root.id(), with_descendants)
                    .iter()
                    .map(|node| node.raw().to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            })
        });
        cx.make_string(&found.unwrap_or_default())
    }
}

struct ForcesAsync;

impl<E: ScriptEngine> NativeFn<E> for ForcesAsync {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let node = cx.owned_node(&node)?;
        let ends = text_argument::<E>(cx, 1)? == "end";
        let forced = node.is_some_and(|node| {
            node.with_host(|host| {
                if ends && facts::is_script(&host.dom, node.id()) {
                    host.scripts.in_turn.insert(node.id());
                }
                !host.scripts.in_turn.contains(&node.id())
                    && !markup_insertion::script_is_parser_inserted(host, node.id())
            })
        });
        cx.make_string(if forced { "1" } else { "" })
    }
}

struct ScriptThrew;

impl<E: ScriptEngine> NativeFn<E> for ScriptThrew {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let Some(page) = Page::current(cx) {
            page.host.borrow_mut().scripts.exceptions += 1;
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut Surface<'_, '_, E>,
) -> Result<(), SurfaceError<E::Error>> {
    engine.set_function::<ScriptThrew>("__scriptThrew", 0)?;
    engine.set_function::<PumpParser>("__scriptPump", 0)?;
    engine.set_function::<PrepareScript>("__scriptPrepare", 2)?;
    engine.set_function::<ExecuteScript>("__scriptExecute", 1)?;
    engine.set_function::<ScriptsToPrepare>("__scriptsToPrepare", 2)?;
    engine.set_function::<ForcesAsync>("__scriptForcesAsync", 2)
}
