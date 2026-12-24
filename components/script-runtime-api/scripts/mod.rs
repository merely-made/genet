use std::collections::{HashMap, VecDeque};

use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::modules::{Loader, Page, ScriptIndex};
use crate::{NodeId, Surface, SurfaceError};

mod execute;
mod prepare;

use prepare::prepare;

pub(crate) enum ScriptResult {
    Missing(String),
    Module(ScriptIndex),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    AfterParsing,
    InOrder,
    WhenReady,
}

struct Prepared {
    external: bool,
    slot: Slot,
    result: Option<ScriptResult>,
}

#[derive(Default)]
pub(crate) struct ScriptState {
    prepared: HashMap<NodeId, Prepared>,
    in_order: VecDeque<NodeId>,
    pub(crate) exceptions: usize,
}

impl ScriptState {
    fn add(&mut self, node: NodeId, external: bool, slot: Slot) {
        if slot == Slot::InOrder {
            self.in_order.push_back(node);
        }
        self.prepared.insert(
            node,
            Prepared {
                external,
                slot,
                result: None,
            },
        );
    }

    fn is_ready(&self, node: NodeId) -> bool {
        self.prepared
            .get(&node)
            .is_some_and(|prepared| prepared.result.is_some())
    }

    fn next_in_order(&mut self) -> Option<NodeId> {
        let first = *self.in_order.front()?;
        if !self.is_ready(first) {
            return None;
        }
        self.in_order.pop_front()
    }
}

pub(crate) fn ready<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
    result: ScriptResult,
) {
    let slot = {
        let mut host = loader.page.host.borrow_mut();
        let Some(prepared) = host.scripts.prepared.get_mut(&node) else {
            return;
        };
        prepared.result = Some(result);
        prepared.slot
    };
    match slot {
        Slot::AfterParsing => {},
        Slot::WhenReady => {
            execute::execute(loader, node);
        },
        Slot::InOrder => loop {
            let next = loader.page.host.borrow_mut().scripts.next_in_order();
            let Some(node) = next else {
                break;
            };
            execute::execute(loader, node);
        },
    }
}

pub(crate) fn prepare_inserted<E: ScriptEngine>(cx: &mut E::CallCx<'_>, node: NodeId) {
    if let Some(page) = Page::current(cx) {
        prepare(&mut Loader::<E>::new(cx, page), node, Slot::WhenReady);
    }
}

fn node_argument<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<Option<NodeId>, E::Error> {
    let raw = cx.arg(0);
    let raw = cx.value_to_string(&raw)?;
    Ok(raw.parse().ok().map(NodeId::from_raw))
}

struct PrepareParserScript;

impl<E: ScriptEngine> NativeFn<E> for PrepareParserScript {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let prepared = match (node_argument::<E>(cx)?, Page::current(cx)) {
            (Some(node), Some(page)) => {
                prepare(&mut Loader::<E>::new(cx, page), node, Slot::AfterParsing)
            },
            _ => false,
        };
        cx.make_string(if prepared { "1" } else { "" })
    }
}

struct ExecuteScript;

impl<E: ScriptEngine> NativeFn<E> for ExecuteScript {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let outcome = match (node_argument::<E>(cx)?, Page::current(cx)) {
            (Some(node), Some(page)) => execute::execute(&mut Loader::<E>::new(cx, page), node),
            _ => execute::Outcome::Nothing,
        };
        cx.make_string(outcome.as_str())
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
    engine.set_function::<PrepareParserScript>("__scriptPrepare", 1)?;
    engine.set_function::<ExecuteScript>("__scriptExecute", 1)
}
