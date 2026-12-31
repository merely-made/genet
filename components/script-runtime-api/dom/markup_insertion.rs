use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use genet_scripted_dom::ElementRegistry;
use genet_scripted_dom::parser::{DocumentParser, ParsePause, ParserPolicy};
use layout_dom_api::LayoutDom;

use super::*;
use crate::modules::{Loader, Page};
use crate::parse::ParkedDom;
use crate::scripts::facts::{document_of, is_script, scripts_in, start};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ReadyState {
    Loading,
    Interactive,
    #[default]
    Complete,
}

impl ReadyState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Interactive => "interactive",
            Self::Complete => "complete",
        }
    }
}

#[derive(Default)]
pub struct MarkupState {
    pub(crate) body_load_scripting_disabled: bool,
    pub(crate) body_load_inline_blocked: bool,
    pub ready_state: ReadyState,
    pub parser_active: bool,
    pub current_script: Option<NodeId>,
    pub open_stream: Option<OpenStream>,
    pub(crate) next_source_capture: Option<genet_scripted_dom::html_authoring::LiveHtmlSourceCapture>,
    pub writes_applied: usize,
    pub already_started: HashSet<NodeId>,
    pub detached_streams: HashMap<NodeId, String>,
    pub(crate) nesting: u32,
    pub(crate) paused: VecDeque<NodeId>,
    pub(crate) blocking: Option<NodeId>,
    pub(crate) writes_refused: u32,
    pub(crate) creating: Option<Rc<ParserPolicy>>,
}

impl MarkupState {
    pub(crate) fn can_end(&self) -> bool {
        self.nesting == 0
            && self
                .open_stream
                .as_ref()
                .is_some_and(|stream| stream.closing)
    }

    fn takes_writes(&self) -> bool {
        self.open_stream
            .as_ref()
            .is_some_and(|stream| self.nesting > 0 || !stream.loading)
    }
}

pub struct OpenStream {
    cell: Rc<RefCell<ScriptedDom>>,
    parser: DocumentParser<ParkedDom>,
    loading: bool,
    closing: bool,
}

mod pump;
mod source_capture;
pub(crate) use pump::{
    ParserScript, Pumped, load_source, pump, refresh_names, run_blocking, run_parser,
};
pub(crate) use source_capture::open_stream_begin;

pub(crate) fn stream_push_source(host: &mut HostState, source: &str) {
    if let Some(stream) = &host.markup.open_stream {
        stream.parser.push_source(source);
    }
}

fn stream_policy(host: &HostState) -> Option<Rc<ParserPolicy>> {
    host.markup
        .open_stream
        .as_ref()
        .map(|stream| Rc::clone(stream.parser.policy()))
}

fn stream_step(host: &mut HostState) -> Option<ParsePause> {
    let stream = host.markup.open_stream.take()?;
    let is_nested = host.markup.nesting > 0;
    let pause = with_parked(host, &stream, || {
        if is_nested {
            stream.parser.pump_written()
        } else {
            stream.parser.resume()
        }
    });
    host.markup.open_stream = Some(stream);
    Some(pause)
}

fn with_parked<R>(host: &mut HostState, stream: &OpenStream, f: impl FnOnce() -> R) -> R {
    *stream.cell.borrow_mut() = std::mem::replace(&mut host.dom, ScriptedDom::new());
    let out = f();
    host.dom = std::mem::replace(&mut *stream.cell.borrow_mut(), ScriptedDom::new());
    let (open, anchor, form) = stream.parser.parser_guard();
    host.dom.set_parser_guard(open, anchor, form);
    super::body_load::capture_policy(host);
    out
}

fn refresh_parser_guard(host: &mut HostState) {
    if let Some(stream) = &host.markup.open_stream {
        let (open, anchor, form) = stream.parser.parser_guard();
        host.dom.set_parser_guard(open, anchor, form);
    }
}

struct FinishParsed;
impl<E: ScriptEngine> NativeFn<E> for FinishParsed {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let made = cx.arg(0);
        let made = cx.owned_node(&made)?.map(|node| node.id());
        let placed = with_host::<E, _>(cx, |host| {
            let policy = host.markup.creating.clone()?;
            let placed = match made {
                Some(made) => {
                    policy.settle_creation(&mut host.dom, made);
                    None
                },
                None => policy.insert_creation(&mut host.dom),
            };
            refresh_parser_guard(host);
            placed
        });
        if let Some(node) = placed.flatten() {
            root_connected_subtree::<E>(cx, node);
        }
        Ok(cx.undefined())
    }
}

fn open_stream_close(host: &mut HostState) {
    let Some(OpenStream { cell, parser, .. }) = host.markup.open_stream.take() else {
        return;
    };
    *cell.borrow_mut() = std::mem::replace(&mut host.dom, ScriptedDom::new());
    parser.end();
    host.dom = std::mem::replace(&mut *cell.borrow_mut(), ScriptedDom::new());
    host.dom.set_parsing(false);
    super::body_load::capture_policy(host);
}

pub(crate) fn open_stream_abort(host: &mut HostState) {
    forget_waiting_scripts(host);
    host.load.abandon();
    let Some(OpenStream { cell, parser, .. }) = host.markup.open_stream.take() else {
        return;
    };
    *cell.borrow_mut() = std::mem::replace(&mut host.dom, ScriptedDom::new());
    drop(parser);
    host.dom = std::mem::replace(&mut *cell.borrow_mut(), ScriptedDom::new());
    host.dom.set_parsing(false);
}

fn forget_waiting_scripts(host: &mut HostState) {
    host.markup.paused.clear();
    if let Some(node) = host.markup.blocking.take() {
        host.scripts.forget(node);
    }
}

pub(crate) fn script_is_parser_inserted(host: &HostState, node: NodeId) -> bool {
    stream_policy(host).is_some_and(|policy| policy.is_parser_created_script(node))
}

pub(crate) fn clear_parser_inserted(host: &HostState, node: NodeId) {
    if let Some(policy) = stream_policy(host) {
        policy.clear_parser_created_script(node);
    }
}

pub(crate) fn script_started(host: &HostState, node: NodeId) -> bool {
    let markup = &host.markup;
    markup.already_started.contains(&node)
        || markup
            .open_stream
            .as_ref()
            .is_some_and(|stream| stream.parser.script_already_started(node))
}

pub(super) fn mark_fragment_scripts(host: &mut HostState, root: NodeId, runnable: bool) {
    for node in scripts_in(&host.dom, root, true) {
        if !runnable {
            host.markup.already_started.insert(node);
        }
        host.scripts.in_turn.insert(node);
    }
}

pub(crate) fn start_inert_scripts(host: &mut HostState, document: NodeId) {
    for node in scripts_in(&host.dom, document, false) {
        start(host, node, true);
    }
}

pub(crate) fn scripts_to_prepare(
    host: &HostState,
    root: NodeId,
    with_descendants: bool,
) -> Vec<NodeId> {
    if !host.dom.is_live(root) || document_of(host, root).is_none() {
        return Vec::new();
    }
    let mut found = if with_descendants {
        scripts_in(&host.dom, root, false)
    } else {
        vec![root]
    };
    found.retain(|&node| {
        is_script(&host.dom, node)
            && !script_started(host, node)
            && !script_is_parser_inserted(host, node)
    });
    found
}

fn remove_children(host: &mut HostState, document: NodeId) {
    let children: Vec<NodeId> = host.dom.dom_children(document).collect();
    for child in children {
        host.dom.remove_child(child);
    }
}

fn detached_write(host: &mut HostState, document: NodeId, text: &str) {
    let source = {
        let buffer = host.markup.detached_streams.entry(document).or_default();
        buffer.push_str(text);
        buffer.clone()
    };
    remove_children(host, document);
    let parsed = genet_static_dom::StaticDocument::parse(&source);
    clone_into(&parsed, parsed.document(), &mut host.dom, document);
    start_inert_scripts(host, document);
}

fn write_target(host: &HostState, node: Option<NodeId>) -> (NodeId, bool) {
    let active = host.dom.document();
    match node {
        Some(node) if node != active && host.dom.is_live(node) => (node, false),
        _ => (active, true),
    }
}

fn forget_encoding_source(host: &mut HostState, document: NodeId) {
    if let Some(mut encoding) = host.dom.document_encoding(document) {
        encoding.confidence = crate::EncodingConfidence::Irrelevant;
        host.dom.set_document_encoding(document, encoding);
    }
}

fn with_host<E: ScriptEngine, R>(
    cx: &mut E::CallCx<'_>,
    f: impl FnOnce(&mut HostState) -> R,
) -> Option<R> {
    let data = cx.host_data()?;
    let cell = data.downcast_ref::<RefCell<HostState>>()?;
    let mut host = cell.borrow_mut();
    Some(f(&mut host))
}

fn stream_target<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    index: usize,
) -> Result<Option<NodeId>, E::Error> {
    let value = cx.arg(index);
    let owned = cx.owned_node(&value)?;
    let target = owned.as_ref().map(super::adoption::OwnedNode::id);
    if let Some(node) = target {
        let local = with_host::<E, _>(cx, |host| host.dom.is_live(node)).unwrap_or(false);
        if !local {
            return Err(cx.error("document stream requires its owning document realm"));
        }
    }
    Ok(target)
}

pub(crate) struct ReadyStateOf;
impl<E: ScriptEngine> NativeFn<E> for ReadyStateOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let state =
            with_host::<E, _>(cx, |host| host.markup.ready_state).unwrap_or(ReadyState::Complete);
        cx.make_string(state.as_str())
    }
}

pub(crate) struct CurrentScript;
impl<E: ScriptEngine> NativeFn<E> for CurrentScript {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let current = with_host::<E, _>(cx, |host| host.markup.current_script).flatten();
        match current {
            Some(id) => reflect_pinned::<E>(cx, id.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

struct DocMayOpen;
impl<E: ScriptEngine> NativeFn<E> for DocMayOpen {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target = stream_target::<E>(cx, 0)?;
        let answer = with_host::<E, _>(cx, |host| match write_target(host, target) {
            _ if host.markup.writes_refused > 0 => "refused",
            (_, true) if host.markup.nesting > 0 => "",
            _ => "1",
        });
        cx.make_string(answer.unwrap_or_default())
    }
}

struct DocMayWrite;
impl<E: ScriptEngine> NativeFn<E> for DocMayWrite {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target = stream_target::<E>(cx, 0)?;
        let answer = with_host::<E, _>(cx, |host| match write_target(host, target) {
            _ if host.markup.writes_refused > 0 => "refused",
            (document, false) if host.markup.detached_streams.contains_key(&document) => "1",
            (_, true) if host.markup.takes_writes() => "1",
            _ if host.scripts.ignored_writes > 0 => "",
            _ => "open",
        });
        cx.make_string(answer.unwrap_or_default())
    }
}

struct DocOpen;
impl<E: ScriptEngine> NativeFn<E> for DocOpen {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target = stream_target::<E>(cx, 0)?;
        with_host::<E, _>(cx, |host| {
            let (document, is_active) = write_target(host, target);
            forget_encoding_source(host, document);
            if is_active {
                open_stream_begin(host, false);
            } else {
                host.markup.detached_streams.insert(document, String::new());
                remove_children(host, document);
            }
        });
        Ok(cx.undefined())
    }
}

struct DocWrite;
impl<E: ScriptEngine> NativeFn<E> for DocWrite {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let text = cx.arg(0);
        let text = cx.value_to_string(&text)?;
        let target = stream_target::<E>(cx, 1)?;
        let is_active = with_host::<E, _>(cx, |host| {
            let (document, is_active) = write_target(host, target);
            if !is_active {
                detached_write(host, document, &text);
                return false;
            }
            if let Some(stream) = &host.markup.open_stream {
                stream.parser.write(&text);
            }
            host.markup.writes_applied += 1;
            true
        });
        if let (Some(true), Some(page)) = (is_active, Page::current(cx)) {
            run_parser(&mut Loader::<E>::new(cx, page));
        }
        Ok(cx.undefined())
    }
}

struct DocClose;
impl<E: ScriptEngine> NativeFn<E> for DocClose {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target = stream_target::<E>(cx, 0)?;
        let closes = with_host::<E, _>(cx, |host| {
            let is_active = write_target(host, target).1;
            let stream = host.markup.open_stream.as_mut();
            stream
                .filter(|stream| is_active && !stream.loading)
                .map(|stream| stream.closing = true)
                .is_some()
        });
        if let (Some(true), Some(page)) = (closes, Page::current(cx)) {
            run_parser(&mut Loader::<E>::new(cx, page));
        }
        Ok(cx.undefined())
    }
}

struct CopyScriptStarted;
impl<E: ScriptEngine> NativeFn<E> for CopyScriptStarted {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let a1 = cx.arg(1);
        let from = cx.owned_node(&a0)?;
        let to = cx.owned_node(&a1)?;
        if let (Some(from), Some(to)) = (from, to) {
            if from.with_host(|host| script_started(host, from.id())) {
                to.with_host(|host| host.markup.already_started.insert(to.id()));
            }
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<ReadyStateOf>("__readyState", 0)?;
    engine.set_function::<CurrentScript>("__currentScript", 0)?;
    engine.set_function::<FinishParsed>("__ceFinishParsed", 1)?;
    engine.set_function::<DocMayOpen>("__docMayOpen", 1)?;
    engine.set_function::<DocMayWrite>("__docMayWrite", 1)?;
    engine.set_function::<DocOpen>("__docOpen", 1)?;
    engine.set_function::<DocWrite>("__docWrite", 2)?;
    engine.set_function::<DocClose>("__docClose", 1)?;
    engine.set_function::<CopyScriptStarted>("__copyScriptStarted", 2)?;
    engine.set_function::<ParseOuterHtmlFragment>("__parseOuterHtmlFragment", 6)?;
    Ok(())
}

struct ParseOuterHtmlFragment;

impl<E: ScriptEngine> NativeFn<E> for ParseOuterHtmlFragment {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let context = cx.arg(0);
        let document = cx.arg(1);
        let Some(context) = cx.owned_node(&context)? else {
            return Ok(cx.undefined());
        };
        let Some(document) = cx.owned_node(&document)? else {
            return Ok(cx.undefined());
        };
        let source_value = cx.arg(2);
        let source = cx.value_to_dom_string(&source_value)?;
        let mode_value = cx.arg(3);
        let mode = cx.value_to_string(&mode_value)?;
        let scripts = cx.arg(4);
        let runnable = cx.value_to_string(&scripts)? == "runnable";
        let quirks_mode = document.with_dom(|dom| dom.quirks_mode_of(document.id()));
        let target = cx.arg(5);
        let registry = match cx.owned_node(&target)? {
            Some(target) => target.with_dom(|dom| dom.registry_for_children(target.id())),
            None => ElementRegistry::Global,
        };
        let fragment = context.with_host(|host| {
            let parsed = host.dom.parse_dom_fragment(
                context.id(),
                &source,
                quirks_mode,
                mode != "xml",
                mode == "html-scripting",
            )?;
            host.dom.inherit_registries(parsed.root, registry);
            mark_fragment_scripts(host, parsed.root, runnable);
            host.markup.already_started.extend(parsed.open_script);
            Some(parsed.root)
        });
        match fragment {
            Some(fragment) => reflect_pinned::<E>(cx, fragment.raw()),
            None => Ok(cx.undefined()),
        }
    }
}
