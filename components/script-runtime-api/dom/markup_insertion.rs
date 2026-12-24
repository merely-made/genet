use crate::OwnerResolvedCx as _;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use genet_scripted_dom::parser::{DocumentParser, ParsePause, ParserPolicy};
use layout_dom_api::{LayoutDom, LocalName, Namespace};

use super::*;
use crate::parse::ParkedDom;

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
    pub pending_prepare: VecDeque<NodeId>,
}

pub struct OpenStream {
    cell: Rc<RefCell<ScriptedDom>>,
    parser: DocumentParser<ParkedDom>,
}

mod source_capture;
pub(crate) use source_capture::open_stream_begin;

pub(crate) fn stream_push_source(host: &mut HostState, source: &str) {
    if let Some(stream) = &host.markup.open_stream {
        stream.parser.push_source(source);
    }
}

pub(crate) fn stream_policy(host: &HostState) -> Option<Rc<ParserPolicy>> {
    host.markup
        .open_stream
        .as_ref()
        .map(|stream| Rc::clone(stream.parser.policy()))
}

pub(crate) fn stream_resume(host: &mut HostState) -> ParsePause {
    let Some(stream) = host.markup.open_stream.take() else {
        return ParsePause::Done;
    };
    let pause = with_parked(host, &stream, || stream.parser.resume());
    host.markup.open_stream = Some(stream);
    pause
}

pub(crate) fn stream_script_already_started(host: &HostState, node: NodeId) -> bool {
    host.markup
        .open_stream
        .as_ref()
        .is_some_and(|stream| stream.parser.script_already_started(node))
}

fn write_pump(host: &mut HostState) -> bool {
    let Some(stream) = host.markup.open_stream.take() else {
        return false;
    };
    let created = with_parked(host, &stream, || stream.parser.pump_written());
    host.markup.open_stream = Some(stream);
    created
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

fn open_stream_pump(host: &mut HostState) -> Option<String> {
    match stream_resume(host) {
        ParsePause::Script(node) => {
            let inert = script_started(host, node);
            clear_parser_inserted(host, node);
            let source = if inert {
                String::new()
            } else {
                prepare_script(host, node).unwrap_or_default()
            };
            host.markup.current_script = Some(node);
            Some(source)
        },
        ParsePause::Created | ParsePause::Done => {
            host.markup.current_script = None;
            None
        },
    }
}

pub(crate) fn open_stream_close(host: &mut HostState) {
    let Some(stream) = host.markup.open_stream.take() else {
        return;
    };
    let OpenStream { cell, parser } = stream;
    *cell.borrow_mut() = std::mem::replace(&mut host.dom, ScriptedDom::new());
    parser.end();
    host.dom = std::mem::replace(&mut *cell.borrow_mut(), ScriptedDom::new());
    host.dom.set_parsing(false);
    host.markup.current_script = None;
    super::body_load::capture_policy(host);
}

pub(crate) fn open_stream_abort(host: &mut HostState) {
    let Some(OpenStream { cell, parser }) = host.markup.open_stream.take() else {
        return;
    };
    *cell.borrow_mut() = std::mem::replace(&mut host.dom, ScriptedDom::new());
    drop(parser);
    host.dom = std::mem::replace(&mut *cell.borrow_mut(), ScriptedDom::new());
    host.dom.set_parsing(false);
    host.markup.current_script = None;
}

pub(crate) fn script_source(dom: &ScriptedDom, node: NodeId) -> Option<String> {
    let read = |namespace: &str, name: &str| {
        dom.attribute(node, &Namespace::from(namespace), &LocalName::from(name))
    };
    let svg = dom
        .element_name(node)
        .is_some_and(|name| name.ns.as_str() == "http://www.w3.org/2000/svg");
    let value = if svg {
        read("", "href").or_else(|| read("http://www.w3.org/1999/xlink", "href"))
    } else {
        read("", "src")
    };
    value.filter(|value| !value.is_empty()).map(str::to_owned)
}

fn script_prepare_gate(
    dom: &ScriptedDom,
    node: NodeId,
) -> Option<(crate::parse::ScriptKind, Option<String>, String)> {
    if dom.element_name(node)?.local.as_str() != "script" {
        return None;
    }
    let html = Namespace::from("");
    let attr = |name: &str| {
        dom.attribute(node, &html, &LocalName::from(name))
            .map(str::to_owned)
    };
    let text = dom.child_text_content(node);
    let src = script_source(dom, node);
    if src.is_none() && text.is_empty() {
        return None;
    }
    let kind = crate::parse::classify(attr("type").as_deref(), attr("language").as_deref())?;
    Some((kind, src, text))
}

pub(crate) fn script_is_parser_inserted(host: &HostState, node: NodeId) -> bool {
    host.markup
        .open_stream
        .as_ref()
        .is_some_and(|stream| stream.parser.policy().is_parser_created_script(node))
}

pub(crate) fn clear_parser_inserted(host: &HostState, node: NodeId) {
    if let Some(stream) = host.markup.open_stream.as_ref() {
        stream.parser.policy().clear_parser_created_script(node);
    }
}

pub(crate) fn script_started(host: &HostState, node: NodeId) -> bool {
    host.markup.already_started.contains(&node) || stream_script_already_started(host, node)
}

pub(crate) fn mark_script_started(host: &mut HostState, node: NodeId) {
    if script_prepare_gate(&host.dom, node).is_some() {
        host.markup.already_started.insert(node);
    }
}

pub(crate) fn mark_subtree_scripts_started(host: &mut HostState, root: NodeId) {
    let scripts = collect_scripts(&host.dom, root);
    for node in scripts {
        mark_script_started(host, node);
    }
}

fn collect_scripts(dom: &ScriptedDom, root: NodeId) -> Vec<NodeId> {
    fn walk(dom: &ScriptedDom, node: NodeId, out: &mut Vec<NodeId>) {
        if dom
            .element_name(node)
            .is_some_and(|name| name.local.as_str() == "script")
        {
            out.push(node);
        }
        for child in dom.dom_children(node).collect::<Vec<_>>() {
            walk(dom, child, out);
        }
    }
    let mut out = Vec::new();
    if dom.is_live(root) {
        walk(dom, root, &mut out);
    }
    out
}

fn in_active_document(dom: &ScriptedDom, node: NodeId) -> bool {
    dom.tree_root(node) == Some(dom.document())
}

pub(crate) fn prepare_script(host: &mut HostState, node: NodeId) -> Option<String> {
    if script_started(host, node) {
        return None;
    }
    let (kind, src, text) = script_prepare_gate(&host.dom, node)?;
    host.markup.already_started.insert(node);
    if !in_active_document(&host.dom, node) {
        return None;
    }
    match kind {
        crate::parse::ScriptKind::Module | crate::parse::ScriptKind::ImportMap => None,
        crate::parse::ScriptKind::Classic => match src {
            None => Some(text),
            Some(src) => {
                let url = crate::fetch::resolve_against(host.document_base_url().as_deref(), &src);
                let loader = host.script_loader.clone()?;
                let namespace = Namespace::from("");
                let charset = host
                    .dom
                    .attribute(node, &namespace, &LocalName::from("charset"));
                let integrity = host
                    .dom
                    .attribute(node, &namespace, &LocalName::from("integrity"));
                loader.load_classic_script(&url, charset, integrity)
            },
        },
    }
}

fn detached_write(host: &mut HostState, document: NodeId, text: &str) {
    let source = {
        let buffer = host.markup.detached_streams.entry(document).or_default();
        buffer.push_str(text);
        buffer.clone()
    };
    let children: Vec<NodeId> = host.dom.dom_children(document).collect();
    for child in children {
        host.dom.remove_child(child);
    }
    let parsed = genet_static_dom::StaticDocument::parse(&source);
    let parsed_document = parsed.document();
    clone_into(&parsed, parsed_document, &mut host.dom, document);
    mark_subtree_scripts_started(host, document);
}

fn write_target(host: &HostState, node: Option<NodeId>) -> (NodeId, bool) {
    let active = host.dom.document();
    match node {
        Some(node) if node != active && host.dom.is_live(node) => (node, false),
        _ => (active, true),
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
    value: &E::Value,
) -> Result<Option<NodeId>, E::Error> {
    let owned = cx.owned_node(value)?;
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

pub(crate) struct DocOpen;
impl<E: ScriptEngine> NativeFn<E> for DocOpen {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let target = stream_target::<E>(cx, &a0)?;
        with_host::<E, _>(cx, |host| {
            let document = write_target(host, target).0;
            if let Some(mut encoding) = host.dom.document_encoding(document) {
                encoding.confidence = crate::EncodingConfidence::Irrelevant;
                host.dom.set_document_encoding(document, encoding);
            }
            match write_target(host, target) {
                (_, true) => open_stream_begin(host),
                (document, false) => {
                    host.markup.detached_streams.insert(document, String::new());
                    let children: Vec<NodeId> = host.dom.dom_children(document).collect();
                    for child in children {
                        host.dom.remove_child(child);
                    }
                },
            }
        });
        cx.make_string("")
    }
}

pub(crate) struct DocWrite;
impl<E: ScriptEngine> NativeFn<E> for DocWrite {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let text_v = cx.arg(0);
        let text = cx.value_to_string(&text_v)?;
        let a1 = cx.arg(1);
        let target = stream_target::<E>(cx, &a1)?;
        let progress = with_host::<E, _>(cx, |host| {
            if let (document, false) = write_target(host, target) {
                if let Some(mut encoding) = host.dom.document_encoding(document) {
                    encoding.confidence = crate::EncodingConfidence::Irrelevant;
                    host.dom.set_document_encoding(document, encoding);
                }
                detached_write(host, document, &text);
                return "";
            }
            let opened = host.markup.open_stream.is_none();
            if opened {
                let document = host.dom.document();
                if let Some(mut encoding) = host.dom.document_encoding(document) {
                    encoding.confidence = crate::EncodingConfidence::Irrelevant;
                    host.dom.set_document_encoding(document, encoding);
                }
                open_stream_begin(host);
            }
            if let Some(stream) = &host.markup.open_stream {
                if host.markup.parser_active && host.dom.is_recording_reactions() {
                    stream.parser.policy().set_upgrade_at_creation(true);
                }
                stream.parser.write_at_insertion_point(&text);
            }
            host.markup.writes_applied += 1;
            if host.markup.parser_active && write_pump(host) {
                "c"
            } else if opened {
                "o"
            } else {
                ""
            }
        });
        cx.make_string(progress.unwrap_or_default())
    }
}

pub(crate) struct DocWriteCreated;
impl<E: ScriptEngine> NativeFn<E> for DocWriteCreated {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let ids = with_host::<E, _>(cx, |host| {
            let Some(stream) = &host.markup.open_stream else {
                return String::new();
            };
            stream
                .parser
                .policy()
                .take_custom_candidates()
                .into_iter()
                .filter(|&id| host.dom.is_live(id))
                .map(|id| id.raw().to_string())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
        cx.make_string(&ids)
    }
}

pub(crate) struct DocWriteContinue;
impl<E: ScriptEngine> NativeFn<E> for DocWriteContinue {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let created = with_host::<E, _>(cx, |host| host.markup.parser_active && write_pump(host));
        cx.make_string(if created == Some(true) { "c" } else { "" })
    }
}

pub(crate) struct DocPumpStream;
impl<E: ScriptEngine> NativeFn<E> for DocPumpStream {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let target = stream_target::<E>(cx, &a0)?;
        let realm = cx.current_realm();
        let pumped = with_host::<E, _>(cx, |host| {
            if host.markup.parser_active || !write_target(host, target).1 {
                return None;
            }
            let detached = host
                .agent
                .upgrade()
                .is_some_and(|agent| agent.borrow().frames.document_is_detached(realm));
            if detached {
                open_stream_abort(host);
                return None;
            }
            open_stream_pump(host)
        })
        .flatten();
        match pumped {
            Some(source) => cx.make_string(&source),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct DocClose;
impl<E: ScriptEngine> NativeFn<E> for DocClose {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let target = stream_target::<E>(cx, &a0)?;
        with_host::<E, _>(cx, |host| {
            if host.markup.parser_active || !write_target(host, target).1 {
                return;
            }
            open_stream_close(host);
            host.markup.ready_state = ReadyState::Complete;
        });
        cx.make_string("")
    }
}

pub(crate) struct StageScripts;
impl<E: ScriptEngine> NativeFn<E> for StageScripts {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let Some(id) = cx.owned_node(&a0)? else {
            return cx.make_string("0");
        };
        let a1 = cx.arg(1);
        let self_only = cx.value_to_string(&a1).unwrap_or_default() == "1";
        let node = id.id();
        let staged = with_host::<E, _>(cx, |host| {
            if !host.dom.is_live(node) || !in_active_document(&host.dom, node) {
                return 0;
            }
            if script_is_parser_inserted(host, node) {
                return 0;
            }
            let is_script = host
                .dom
                .element_name(node)
                .is_some_and(|name| name.local.as_str() == "script");
            let candidates = match (self_only, is_script) {
                (true, true) => vec![node],
                (true, false) => Vec::new(),
                (false, _) => collect_scripts(&host.dom, node),
            };
            let mut staged = 0;
            for found in candidates {
                if script_started(host, found) {
                    continue;
                }
                host.markup.pending_prepare.push_back(found);
                staged += 1;
            }
            staged
        })
        .unwrap_or(0);
        cx.make_string(&staged.to_string())
    }
}

pub(crate) struct NextPreparedScript;
impl<E: ScriptEngine> NativeFn<E> for NextPreparedScript {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let next = with_host::<E, _>(cx, |host| {
            let node = host.markup.pending_prepare.pop_front()?;
            if !host.dom.is_live(node) {
                return Some((None, String::new()));
            }
            let was_started = script_started(host, node);
            let source = prepare_script(host, node);
            let starts = !was_started && script_started(host, node);
            let loads = starts && source.is_none() && in_active_document(&host.dom, node);
            host.markup.current_script = Some(node);
            Some((loads.then_some(node), source.unwrap_or_default()))
        })
        .flatten();
        match next {
            Some((loads, source)) => {
                if let Some(node) = loads {
                    crate::scripts::prepare_inserted::<E>(cx, node);
                }
                cx.make_string(&source)
            },
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct CopyScriptStarted;
impl<E: ScriptEngine> NativeFn<E> for CopyScriptStarted {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let a1 = cx.arg(1);
        let from = cx.owned_node(&a0)?;
        let to = cx.owned_node(&a1)?;
        if let (Some(from), Some(to)) = (from, to) {
            let from = from.id();
            let to = to.id();
            with_host::<E, _>(cx, |host| {
                if script_started(host, from) {
                    host.markup.already_started.insert(to);
                }
            });
        }
        cx.make_string("")
    }
}

pub(crate) struct PrepareScriptEnd;
impl<E: ScriptEngine> NativeFn<E> for PrepareScriptEnd {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let previous = cx.arg(0);
        let previous = cx.owned_node(&previous)?.map(|node| node.id());
        with_host::<E, _>(cx, |host| host.markup.current_script = previous);
        cx.make_string("")
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<ReadyStateOf>("__readyState", 0)?;
    engine.set_function::<CurrentScript>("__currentScript", 0)?;
    engine.set_function::<DocOpen>("__docOpen", 1)?;
    engine.set_function::<DocWrite>("__docWrite", 2)?;
    engine.set_function::<DocWriteCreated>("__docWriteCreated", 0)?;
    engine.set_function::<DocWriteContinue>("__docWriteContinue", 0)?;
    engine.set_function::<DocPumpStream>("__docPumpStream", 1)?;
    engine.set_function::<DocClose>("__docClose", 1)?;
    engine.set_function::<StageScripts>("__stageScripts", 2)?;
    engine.set_function::<NextPreparedScript>("__nextPreparedScript", 0)?;
    engine.set_function::<PrepareScriptEnd>("__prepareScriptEnd", 1)?;
    engine.set_function::<CopyScriptStarted>("__copyScriptStarted", 2)?;
    engine.set_function::<ParseOuterHtmlFragment>("__parseOuterHtmlFragment", 5)?;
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
        let fragment = context.with_host(|host| {
            let parsed = host.dom.parse_dom_fragment(
                context.id(),
                &source,
                quirks_mode,
                mode != "xml",
                mode == "html-scripting",
            )?;
            if !runnable {
                mark_subtree_scripts_started(host, parsed.root);
            }
            host.markup.already_started.extend(parsed.open_script);
            Some(parsed.root)
        });
        match fragment {
            Some(fragment) => reflect_pinned::<E>(cx, fragment.raw()),
            None => Ok(cx.undefined()),
        }
    }
}
