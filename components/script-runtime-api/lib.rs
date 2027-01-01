use std::cell::RefCell;
use std::collections::VecDeque;

use std::rc::Rc;

pub use genet_scripted_dom::document_format::{DocumentFormat, MarkupSyntax};
pub use genet_scripted_dom::html_encoding::{
    DecodedHtmlDocument, DocumentEncoding, EncodingConfidence, HtmlDecodeOptions,
};
use genet_events::focus::FocusScope;
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, PageFocus};
use script_engine_api::{
    CallCx, MAIN_REALM, NativeFn, RealmError, RealmId, ReflectorData, ScriptEngine,
    ScriptEngineSnapshot, WasmInstallError,
};

trait OwnerResolvedCx: script_engine_api::CallCx {
    fn owned_node(
        &mut self,
        value: &Self::Value,
    ) -> Result<Option<dom::adoption::OwnedNode>, Self::Error> {
        let data = match self.local_reflector_data(value) {
            Some(data) => data,
            None => match self.reflector_data(value) {
                Some(data) => data,
                None => return Ok(None),
            },
        };
        dom::adoption::resolve_owner(self, data).map(Some)
    }
}
impl<T: script_engine_api::CallCx + ?Sized> OwnerResolvedCx for T {}

mod agent_cluster;
mod autofocus;
mod checkpoint;
mod console;
mod source_capture;
mod crypto;
mod document_load;
mod dom;
mod events;
mod fetch;
mod file_reader;
mod forbidden;
pub mod form_encoding;
mod focus;
mod form_data;
mod form_submission;
pub use form_submission::FormKeyModifiers;
mod frames;
pub use frames::windows::reports::{Access as OpenerAccess, OpenerReport, OpenerReportBody, Relation as OpenerRelation, ReportDisposition};
pub use frames::windows::{WindowAnswer, WindowPlace, WindowRequest};
mod harness;
mod indexeddb;
pub use indexeddb::{FileStorage, StoragePartitioning};
mod messaging;
mod mime;
mod modules;
mod window_geometry;
mod window_members;
pub use window_geometry::{SharedWindowMetrics, WindowMetrics};
pub mod parse;
mod platform;
mod pointer_input;
mod policy;
mod request_client;
mod scripts;
mod scroll;
mod secure_context;
mod selector;
mod streams;
mod structured_clone;
mod style_events;
mod subtle;
mod text_bytes;
mod text_encoding;
mod timing;
mod webgl;
mod attachments;
mod blob_url;
mod canvas;
mod websocket;
mod web_storage;
mod webrtc;
pub use webrtc::{WebRtcError, WebRtcFactory, WebRtcOperation, WebRtcPeer};
mod worker;
#[cfg(not(target_arch = "wasm32"))]
mod worker_process;
#[cfg(not(target_arch = "wasm32"))]
mod worker_wire;

use modules::Delivery;

pub use crypto::RandomSource;
pub use dom::markup_insertion::{MarkupState, ReadyState};
pub use dom::{
    ComputedStyleHandler, CookieProvider, InlineStyleHandler, InlineStyleValueResult,
    ElementMetrics, GeometryHandler, IntersectionReport, IntersectionRequest, MediaQueryHandler,
    PointPlaces, ResizeBox, SelectionHandler, StyleSheetFacts, StyleSheetHandler, StyleSheetKey,
    StyleSheetOutcome,
};
pub use fetch::{DocumentAnswer, FetchHandler, FetchOutcome, FetchRequest};
pub use harness::{HarnessCompletion, TestResult};
pub use modules::ModuleRun;
pub use parse::{LoadedScript, NoScriptLoader, ParseReport, ParserScriptLoader};
pub use timing::{SharedClock, TimeResolution};
pub use pointer_input::{
    ContextMenu, PointerAction, PointerButton, PointerClick, PointerContact, PointerInput, PointerKind,
    PointerOutcome, PointerSettings, PointerSpot,
};
pub use policy::early_referrer_policy;
pub use request_client::frame_page;
pub use webgl::{WebGlFactory, WebGlHandler};
pub use webgl_api;
pub use genet_canvas2d::{CanvasBackendPolicy, CanvasSurface, SurfaceFactory};
pub use websocket::{WebSocketHandler, WebSocketRequest};
pub use worker::{ScriptResourceLoader, WorkerPolicy, WorkerShutdownReport};
#[cfg(not(target_arch = "wasm32"))]
pub use worker_process::{WorkerBackend, WorkerProcessLauncher, run_worker_process};

pub use genet_scripted_dom::{ValidationMessageCatalog, ValidationMessageKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationReport {
    pub realm: RealmId,
    pub node: NodeId,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingValidationReport {
    pub(crate) sequence: u64,
    pub(crate) node: NodeId,
    pub(crate) message: String,
}

#[derive(Debug)]
pub(crate) enum SurfaceError<T> {
    Engine(T),
    Realm(RealmError),
}
impl<T> SurfaceError<T> {
    fn main(self) -> T {
        match self {
            Self::Engine(e) => e,
            Self::Realm(_) => unreachable!("main surface never enters a child realm"),
        }
    }
}
pub(crate) enum Surface<'a, 'cx, E: ScriptEngine + 'cx> {
    Engine { engine: &'a mut E, realm: RealmId },
    Callback(&'a mut E::CallCx<'cx>),
}
impl<'cx, E: ScriptEngine + 'cx> Surface<'_, 'cx, E> {
    fn eval(&mut self, source: &str) -> Result<E::Value, SurfaceError<E::Error>> {
        match self {
            Self::Engine { engine, realm } if *realm == MAIN_REALM => {
                engine.eval(source).map_err(SurfaceError::Engine)
            },
            Self::Engine { engine, realm } => engine
                .eval_in_realm(*realm, source)
                .map_err(SurfaceError::Realm),
            Self::Callback(cx) => E::eval_from_call(cx, source).map_err(SurfaceError::Realm),
        }
    }
    fn set_function<F: NativeFn<E>>(
        &mut self,
        name: &str,
        length: usize,
    ) -> Result<(), SurfaceError<E::Error>> {
        let setup_only = name.starts_with("__webgl_")
            || name.starts_with("__rtc_")
            || name.starts_with("__canvas2d")
            || name.starts_with("__blobUrl")
            || matches!(
                name,
                "__formFileAllocate"
                    | "__hostFormEdit"
                    | "__formFilesReplace"
                    | "__formFilesSnapshot"
                    | "__formEntrySnapshot"
                    | "__formDataEncode"
                    | "__formControlInfo"
                    | "__formSubmitterCheck"
                    | "__formImplicitDecision"
                    | "__formMeta"
                    | "__formSubmissionPlan"
                    | "__formSubmissionUserValidity"
                    | "__domRegisterHooks"
                    | "__domMakeHtmlDdaProxy"
                    | "__domMakeNodeListLengthGetter"
            );
        if setup_only && !E::NATIVE_FUNCTIONS_USE_BUILTIN_DESCRIPTOR {
            self.eval(&format!(
                "Object.defineProperty(globalThis, {}, {{value:undefined,writable:true,enumerable:false,configurable:true}})",
                js_str(name)
            ))?;
        }
        match self {
            Self::Engine { engine, realm } if *realm == MAIN_REALM => engine
                .set_function::<F>(name, length)
                .map_err(SurfaceError::Engine),
            Self::Engine { engine, realm } => engine
                .set_function_in_realm::<F>(*realm, name, length)
                .map_err(SurfaceError::Realm),
            Self::Callback(cx) => {
                E::set_function_from_call::<F>(cx, name, length).map_err(SurfaceError::Realm)
            },
        }
    }
}

#[derive(Default)]
pub struct HostState {
    pub(crate) agent: std::rc::Weak<RefCell<AgentState>>,
    pub(crate) idb: crate::indexeddb::IdbHost,
    pub(crate) pending_validation_reports: VecDeque<PendingValidationReport>,
    pub console: Vec<String>,
    pub viewport_scroll: (f32, f32),
    pub viewport_size: (f32, f32),
    pub(crate) view_events: scroll::ViewEvents,
    pub window_metrics: Option<SharedWindowMetrics>,
    pub scroll_into_view: Option<NodeId>,
    pub dom: ScriptedDom,
    /// What the fragment of the page's address points to.
    pub target_node: Option<NodeId>,
    pub(crate) focused_node: Option<NodeId>,
    pub(crate) enters_frame: bool,
    pub(crate) focus_start: Option<NodeId>,
    pub(crate) focus_cue: genet_events::focus::FocusCue,
    pub pointer: Option<(f32, f32)>,
    /// What got the focus and has to be scrolled into view with the next layout.
    pub focus_to_show: Option<NodeId>,
    pub pins: genet_scripted_dom::Pins,
    pub tree_roots: std::collections::HashMap<NodeId, NodeId>,
    pub tree_root_epoch: u64,
    pub results: Vec<TestResult>,
    pub harness_completion: Option<HarnessCompletion>,
    pub fetch: Option<std::rc::Rc<dyn FetchHandler>>,
    pub(crate) held_fetches: VecDeque<(u64, FetchRequest)>,
    pub websocket: Option<std::rc::Rc<dyn WebSocketHandler>>,
    pub webrtc_factory: Option<Rc<dyn WebRtcFactory>>,
    pub(crate) webrtc_peers: std::collections::BTreeMap<u64, Rc<dyn WebRtcPeer>>,
    pub(crate) webrtc_next_id: u64,
    pub(crate) webrtc_poll_cursor: usize,
    pub computed_style: Option<std::rc::Rc<dyn ComputedStyleHandler>>,
    pub selection: Option<std::rc::Rc<dyn SelectionHandler>>,
    pub geometry: Option<std::rc::Rc<dyn GeometryHandler>>,
    pub(crate) inline_style: Option<std::rc::Rc<dyn InlineStyleHandler>>,
    pub(crate) shorthands: Rc<dom::style_block::Shorthands>,
    pub stylesheets: Option<std::rc::Rc<dyn StyleSheetHandler>>,
    pub media_query: Option<std::rc::Rc<dyn MediaQueryHandler>>,
    pub cookies: Option<std::rc::Rc<dyn CookieProvider>>,
    pub base_url: Option<String>,
    pub about_base_url: Option<String>,
    pub(crate) document_response_headers: Vec<(String, String)>,
    pub(crate) early_referrer_policy: String,
    pub(crate) document_referrer: String,
    pub(crate) about_asks_as: Option<String>,
    pub(crate) srcdoc_embedder: Option<String>,
    pub(crate) inherited_policy: policy::DocumentPolicy,
    document_base_cache: RefCell<DocumentBaseCache>,
    pub(crate) storage: web_storage::StorageHost,
    pub webgl_factory: Option<WebGlFactory>,
    pub(crate) webgl_contexts: Vec<Option<webgl::ContextSlot>>,
    pub webgl_suspended: bool,
    pub canvas_contexts: std::collections::HashSet<u64>,
    pub(crate) canvas: canvas::CanvasRegistry,
    pub(crate) attachments: attachments::AttachmentTable,
    pub(crate) blob_urls: blob_url::BlobUrlStore,
    pub random: Option<std::rc::Rc<dyn RandomSource>>,
    pub(crate) text_decoders: text_encoding::DecoderRegistry,
    pub(crate) crypto_keys: subtle::KeyRegistry,
    pub(crate) secure_context: secure_context::SecureContext,
    pub(crate) agent_cluster: Option<String>,
    pub script_loader: Option<std::rc::Rc<dyn ScriptResourceLoader>>,
    workers: Vec<worker::WorkerHandle>,
    worker_policy: WorkerPolicy,
    #[cfg(not(target_arch = "wasm32"))]
    worker_process_launcher: Option<std::sync::Arc<WorkerProcessLauncher>>,
    pub(crate) worker_wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    worker_events: std::collections::VecDeque<String>,
    port_routes: Vec<(String, usize)>,
    worker_spawn: Option<fn(worker::WorkerBoot)>,
    worker_link: Option<std::rc::Rc<RefCell<worker::WorkerLink>>>,
    pub markup: dom::markup_insertion::MarkupState,
    pub(crate) modules: modules::ModuleState,
    pub(crate) scripts: scripts::ScriptState,
    pub(crate) load: document_load::DocumentLoad,
    pub(crate) style_events: style_events::StyleEvents,
    pending_trace: Vec<PendingTraceEvent>,
}

#[derive(Default)]
struct DocumentBaseCache {
    arena: u32,
    initialized: bool,
    cursor: u64,
    structure_epoch: u64,
    first: Option<(NodeId, String)>,
    frozen: Option<String>,
}

fn is_html_base(dom: &ScriptedDom, node: NodeId) -> bool {
    dom.is_live(node)
        && dom.element_name(node).is_some_and(|name| {
            name.ns.as_str() == "http://www.w3.org/1999/xhtml" && name.local.as_str() == "base"
        })
}

fn first_document_base(dom: &ScriptedDom, root: NodeId) -> Option<(NodeId, &str)> {
    use layout_dom_api::{LocalName, Namespace};

    let null_namespace = Namespace::from("");
    let href_name = LocalName::from("href");
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if is_html_base(dom, node) {
            if let Some(href) = dom.attribute(node, &null_namespace, &href_name) {
                return Some((node, href));
            }
        }
        let children: Vec<_> = dom.dom_children(node).collect();
        stack.extend(children.into_iter().rev());
    }
    None
}

fn freeze_document_base(fallback: &str, href: &str) -> String {
    url::Url::options()
        .base_url(url::Url::parse(fallback).ok().as_ref())
        .parse(href)
        .ok()
        .filter(|url| !matches!(url.scheme(), "data" | "javascript"))
        .map(|url| url.to_string())
        .unwrap_or_else(|| fallback.to_owned())
}

impl HostState {
    pub fn set_inline_style(&mut self, handler: Rc<dyn InlineStyleHandler>) {
        self.shorthands = Rc::new(dom::style_block::Shorthands::new(handler.shorthands()));
        self.inline_style = Some(handler);
    }

    pub fn page_focus(&self) -> PageFocus<NodeId> {
        self.focused_node
            .filter(|&id| self.dom.is_live(id))
            .filter(|&id| {
                !self.dom.element_name(id).is_some_and(|name| &*name.local == "iframe")
                    && !self.agent.upgrade().is_some_and(|a| a.borrow().host_sleeps(self))
            })
            .filter(|&id| FocusScope::new(&self.dom, self.dom.document()).available(id))
            .map(|id| PageFocus::on(&self.dom, id, self.focus_cue.shows()))
            .unwrap_or_default()
    }

    pub(crate) fn asks_as(&self) -> Option<&str> {
        self.about_asks_as.as_deref().or(self.base_url.as_deref())
    }

    pub(crate) fn shown_address(&self) -> Option<&str> {
        self.srcdoc_embedder.as_deref().or(self.base_url.as_deref())
    }

    pub fn fallback_base_url(&self) -> Option<&str> {
        let is_about = self
            .base_url
            .as_deref()
            .filter(|url| url.trim_start().get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("about")))
            .and_then(|url| url::Url::parse(url).ok())
            .is_some_and(|url| url.scheme() == "about" && matches!(url.path(), "blank" | "srcdoc"));
        if is_about {
            self.about_base_url.as_deref().or(self.base_url.as_deref())
        } else {
            self.base_url.as_deref()
        }
    }

    pub fn document_base_url(&self) -> Option<String> {
        self.settle_document_base();
        self.document_base_cache
            .borrow()
            .frozen
            .clone()
            .or_else(|| self.fallback_base_url().map(str::to_owned))
    }

    pub(crate) fn has_live_frames(&self) -> bool {
        self.agent
            .upgrade()
            .is_some_and(|agent| agent.borrow().frames.has_frames())
    }

    pub(crate) fn settle_document_base(&self) {
        use layout_dom_api::DomMutation;
        let mut cache = self.document_base_cache.borrow_mut();
        if cache.arena != self.dom.arena_id() {
            *cache = DocumentBaseCache {
                arena: self.dom.arena_id(),
                ..DocumentBaseCache::default()
            };
        }
        let (start, pending) = self.dom.pending_mutations();
        let end = start + pending.len() as u64;
        let epoch = self.dom.structure_epoch();
        if cache.initialized && cache.cursor == end && cache.structure_epoch == epoch {
            return;
        }
        let is_base = |node| is_html_base(&self.dom, node);
        let subtree_has_base = |root| {
            let mut stack = vec![root];
            while let Some(node) = stack.pop() {
                if !self.dom.is_live(node) {
                    continue;
                }
                if is_base(node) {
                    return true;
                }
                stack.extend(self.dom.dom_children(node));
            }
            false
        };
        let missed = cache.cursor < start;
        let changes = pending
            .iter()
            .skip(cache.cursor.saturating_sub(start) as usize);
        let mut href_changed = false;
        let mut first_removed = false;
        let mut any_base_changed = false;
        let mut structure_affects_base = false;
        for change in changes {
            if let DomMutation::Removed { node, .. } = change {
                if let Some((first, _)) = cache.first.as_ref() {
                    let mut current = Some(*first);
                    while let Some(ancestor) = current {
                        if ancestor == *node {
                            first_removed = true;
                            break;
                        }
                        current = self.dom.parent(ancestor);
                    }
                }
            }
            match change {
                DomMutation::Inserted { node, .. }
                | DomMutation::Removed { node, .. }
                | DomMutation::Moved { node, .. }
                | DomMutation::SubtreeReplaced { node } => {
                    structure_affects_base |= subtree_has_base(*node);
                },
                _ => {},
            }
            if let DomMutation::AttributeChanged { node, name, .. } = change {
                if name.ns.as_str().is_empty() && name.local.as_str() == "href" && is_base(*node) {
                    any_base_changed = true;
                    href_changed |= cache.first.as_ref().is_some_and(|(first, _)| first == node);
                }
            }
        }
        structure_affects_base |= cache.first.as_ref().is_some_and(|(node, _)| {
            !self.dom.is_live(*node) || self.dom.tree_root(*node) != Some(self.dom.document())
        });
        if !cache.initialized || missed || structure_affects_base || any_base_changed {
            let first = first_document_base(&self.dom, self.dom.document())
                .map(|(node, href)| (node, href.to_owned()));
            if first != cache.first || href_changed || first_removed || !cache.initialized {
                cache.frozen = first.as_ref().map(|(_, href)| {
                    let fallback = self.fallback_base_url().unwrap_or("about:blank");
                    freeze_document_base(fallback, href)
                });
                cache.first = first;
            }
        }
        cache.initialized = true;
        cache.cursor = end;
        cache.structure_epoch = epoch;
    }

    fn secondary_document_base_url(&self, root: NodeId, fallback: &str) -> String {
        first_document_base(&self.dom, root).map_or_else(
            || fallback.to_owned(),
            |(_, href)| freeze_document_base(fallback, href),
        )
    }

    pub fn tree_root_of(&mut self, id: NodeId) -> Option<NodeId> {
        let epoch = self.dom.structure_epoch();
        if epoch != self.tree_root_epoch {
            self.tree_roots.clear();
            self.tree_root_epoch = epoch;
        }
        if let Some(&root) = self.tree_roots.get(&id) {
            return Some(root);
        }
        let root = self.dom.tree_root(id)?;
        self.tree_roots.insert(id, root);
        Some(root)
    }

    pub fn is_connected_node(&mut self, id: NodeId) -> bool {
        let doc = LayoutDom::document(&self.dom);
        self.tree_root_of(id) == Some(doc)
    }

    pub(crate) fn keeps_tree(&mut self, root: NodeId) -> bool {
        if root == LayoutDom::document(&self.dom) {
            return true;
        }
        let pending: Vec<_> = self.scripts.pending()
            .chain(self.dom.waiting_style_owners())
            .chain(self.style_events.waiting())
            .collect();
        pending
            .into_iter()
            .any(|node| self.tree_root_of(node) == Some(root))
    }

    pub(crate) fn collect_nodes(&mut self) -> usize {
        let Self {
            dom,
            pins,
            canvas,
            scripts,
            style_events,
            ..
        } = self;
        let waiting = scripts.pending().chain(style_events.waiting());
        let collected = dom.collect(pins.iter().chain(waiting));
        canvas.retain_nodes(|node| dom.is_live(node));
        scripts.retain_nodes(|node| dom.is_live(node));
        collected
    }

    fn port_route(&self, id: &str) -> Option<usize> {
        self.port_routes
            .iter()
            .find(|(p, _)| p == id)
            .map(|(_, w)| *w)
    }
}

pub type SharedHost = Rc<RefCell<HostState>>;

pub struct Runtime<E: ScriptEngine> {
    engine: E,
    host: SharedHost,
    pub(crate) agent: Rc<RefCell<AgentState>>,
    scheduler_trace: Vec<SchedulerTraceEvent>,
    next_trace_seq: u64,
    opaque_roots: OpaqueRootState,
    remote_pages: std::collections::BTreeMap<RealmId, Rc<RefCell<Runtime<E>>>>,
    surviving_agents: Vec<Rc<RefCell<Runtime<E>>>>,
}

const REALM_TASK_HOOKS: &[&str] = &[
    "__flushAutofocus",
    "__dispatchHostEvent",
    "__rebindEventListener",
    "__dispatchTransition",
    "__dispatchTouch",
    "__dispatchWheel",
    "__fireInput",
    "__dispatchAnimation",
    "__dispatchScriptLoadError",
    "__dispatchFrameLoad",
    "__reportListenerException",
    "__reportTaskException",
    "__reportScriptException",
    "__scriptErrorReporter",
    "__scriptPump",
    "__scriptPrepare",
    "__scriptExecute",
    "__queueScriptError",
    "__importMetaResolve",
    "__moduleMake",
    "__moduleMade",
    modules::STEP,
    modules::STEP_AS_TASK,
    "__fetchSettle",
    "__fetchFail",
    "__fetchStartStream",
    "__fetchPushChunk",
    "__fetchClose",
    "__fetchError",
    "__fetchPendingCount",
    "__fetchFailAll",
    "__moPump",
    "__cePump",
    "__ioUpdate",
    "__resizeStep",
    "__visibilityChanged",
    "__websocketOpen",
    "__websocketMessageText",
    "__websocketMessageBinary",
    "__websocketFlushed",
    "__websocketError",
    "__websocketClose",
    "__websocketPending",
    "__websocketFailAll",
    "__secureExposure",
    "__rtcDeliver",
    "__rtcDiscard",
    "__webglDeviceTransition",
    "__idbCleanup",
    "__idbPoll",
    "__storageNews",
    "__canvas2dLoss",
    "__imgBirths",
    "__detailsToggles",
    "__toFragment",
    "__queueFrameStep",
    "__runFrameTeardown",
    "__windowActivation",
    "__remoteEvent",
    "__remoteWire",
];
const AGENT_TASK_HOOKS: &[&str] = &[
    "__runTimers", "__nextTimerDelay", "__runOneAnimationFrameCallback",
    "__hasAnimationFrameCallbacks",
];

fn capture_task_hooks<E: ScriptEngine>(
    engine: &mut E,
    realm: RealmId,
    names: &[&'static str],
) -> Result<std::collections::BTreeMap<(RealmId, &'static str), Rc<E::Value>>, RealmError> {
    let mut hooks = std::collections::BTreeMap::new();
    for &name in names {
        let source = format!("globalThis.{name}");
        let value = if realm == MAIN_REALM {
            engine.eval(&source).map_err(|e| RealmError::Engine(engine.describe_error(&e)))?
        } else {
            engine.eval_in_realm(realm, &source)?
        };
        hooks.insert((realm, name), Rc::new(value));
        let hide = if name == "__reportListenerException" { "" } else { "delete globalThis." };
        let remove = format!(
            "(function(){{var p=globalThis.__agentTimers.taskHooks||(globalThis.__agentTimers.taskHooks=Object.create(null));\
             var r=p[{realm}]||(p[{realm}]=Object.create(null));r[{key}]=globalThis.{name};\
             {hide}{name};}})()",
            key = js_str(name),
        );
        if realm == MAIN_REALM {
            engine.eval(&remove).map_err(|e| RealmError::Engine(engine.describe_error(&e)))?;
        } else {
            engine.eval_in_realm(realm, &remove)?;
        }
    }
    Ok(hooks)
}

pub(crate) const BOOTSTRAP_HANDOFFS: &str = concat!(
    "delete globalThis.__queueTask;",
    "delete globalThis.__cancelTask;",
    "delete globalThis.__agentTimers.eventTask;",
    "delete globalThis.__agentTimers.eventHasListeners;",
    "delete globalThis.__agentTimers.reportException;",
    "delete globalThis.__agentTimers.geometry;",
    "delete globalThis.__agentTimers.makeStringList;",
    "delete globalThis.__moduleAcceptWasm;",
    "delete globalThis.__moduleCluster;",
);

fn restored_task_hooks<E: ScriptEngine>(
    engine: &mut E,
    realm: RealmId,
    names: &[&'static str],
) -> Result<std::collections::BTreeMap<(RealmId, &'static str), Rc<E::Value>>, E::Error> {
    let mut hooks = std::collections::BTreeMap::new();
    for &name in names {
        let source = format!(
            "globalThis.__agentTimers.taskHooks[{realm}][{}]",
            js_str(name),
        );
        hooks.insert((realm, name), Rc::new(engine.eval(&source)?));
    }
    Ok(hooks)
}

pub(crate) fn capture_task_hooks_from_call<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<AgentState>>,
    realm: RealmId,
) -> Result<(), RealmError> {
    let mut hooks = std::collections::BTreeMap::new();
    for &name in REALM_TASK_HOOKS {
        let value = E::eval_from_call(cx, &format!("globalThis.{name}"))?;
        hooks.insert((realm, name), Rc::new(value) as Rc<dyn std::any::Any>);
        let hide = if name == "__reportListenerException" { "" } else { "delete globalThis." };
        let remove = format!(
            "(function(){{var p=globalThis.__agentTimers.taskHooks||(globalThis.__agentTimers.taskHooks=Object.create(null));\
             var r=p[{realm}]||(p[{realm}]=Object.create(null));r[{key}]=globalThis.{name};\
             {hide}{name};}})()",
            key = js_str(name),
        );
        E::eval_from_call(cx, &remove)?;
    }
    agent.borrow_mut().task_hooks.extend(hooks);
    Ok(())
}

#[derive(Default)]
pub(crate) struct AgentState {
    pub(crate) clock: timing::SharedClock,
    pub(crate) timer_time: timing::TimerTime,
    pub(crate) task_hooks: std::collections::BTreeMap<(RealmId, &'static str), Rc<dyn std::any::Any>>,
    pub(crate) dom_adoption: dom::adoption::AgentDomState,
    pub(crate) events: Rc<RefCell<genet_events::Registry>>,
    pub(crate) pointers: pointer_input::Pointers,
    pub(crate) window_blurred: bool,
    /// The windows that gave up focus to whatever surrounds their page, by their root.
    pub(crate) focus_outside: std::collections::HashSet<RealmId>,
    /// The control in which an input method is composing text.
    pub(crate) composing: Option<NodeId>,
    pub(crate) foreign_invoker: Option<Rc<RefCell<Box<dyn genet_events::Invoker>>>>,
    pub(crate) event_trace: Option<genet_events::DispatchTrace>,
    pub(crate) script_bindings: std::collections::HashMap<u64, genet_events::bindings::Bindings>,
    pub(crate) foreign_work: Option<Rc<RefCell<events::ForeignWork>>>,
    pub(crate) next_event_target: u64,
    pub(crate) listener_depth: std::cell::Cell<u32>,
    pub(crate) event_task_depth: std::cell::Cell<u32>,
    pub(crate) performing_microtask_checkpoint: std::cell::Cell<bool>,
    pub(crate) frames: crate::frames::FrameState,
    pub(crate) modules: modules::AgentModules,
    pub(crate) validation_message_catalog: ValidationMessageCatalog,
    pub(crate) next_validation_report_sequence: u64,
    pub(crate) child_host_initializer: Option<Rc<dyn Fn(RealmId, &SharedHost)>>,
    pub(crate) top_level_navigation_policy: Option<TopLevelNavigationPolicy>,
    pub(crate) timer_state: Option<Rc<dyn std::any::Any>>,
    pub(crate) cancel_realm_tasks: Option<Rc<dyn std::any::Any>>,
    pub(crate) hosts: std::collections::BTreeMap<RealmId, SharedHost>,
    pub(crate) retired_hosts: std::collections::BTreeMap<RealmId, dom::retained::RetiredStore>,
    host_lifetimes: Vec<std::rc::Weak<RefCell<HostState>>>,
    pub(crate) fetch_serial: Rc<std::cell::Cell<u64>>,
    pub(crate) fetch_realms: std::collections::HashMap<u64, RealmId>,
    pending_trace: Vec<PendingTraceEvent>,
    pub(crate) opaque_roots: std::collections::BTreeMap<RealmId, OpaqueRootState>,
    pub(crate) page_storage: genet_page_storage::PageStorage,
    pub(crate) window: genet_page_storage::WindowId,
    pub(crate) page_hidden: bool,
    pub(crate) storage_partitioning: crate::indexeddb::StoragePartitioning,
    pub(crate) file_storage: crate::indexeddb::FileStorage,
    pub(crate) partition_nonce: crate::indexeddb::PartitionNonce,
}

impl AgentState {
    pub(crate) fn register(&mut self, realm: RealmId, host: SharedHost) {
        self.host_lifetimes
            .retain(|known| known.strong_count() != 0);
        let weak = Rc::downgrade(&host);
        if !self.host_lifetimes.iter().any(|known| known.ptr_eq(&weak)) {
            self.host_lifetimes.push(weak);
        }
        self.dom_adoption
            .register_realm(realm, host.borrow().dom.arena_id());
        self.hosts.insert(realm, host);
        self.opaque_roots.entry(realm).or_default();
    }
}

#[derive(Default)]
pub(crate) struct OpaqueRootState {
    rooted: std::collections::HashSet<ReflectorData>,
    grouped: std::collections::HashMap<ReflectorData, ReflectorData>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingTraceEvent {
    boundary: String,
    phase: String,
    detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchedulerTraceEvent {
    pub seq: u64,
    pub boundary: String,
    pub phase: String,
    pub detail: Option<String>,
}

impl SchedulerTraceEvent {
    fn push_ndjson_line(&self, out: &mut String) {
        out.push_str("{\"seq\":");
        out.push_str(&self.seq.to_string());
        out.push_str(",\"boundary\":");
        out.push_str(&js_str(&self.boundary));
        out.push_str(",\"phase\":");
        out.push_str(&js_str(&self.phase));
        if let Some(detail) = &self.detail {
            out.push_str(",\"detail\":");
            out.push_str(&js_str(detail));
        }
        out.push('}');
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum GlobalScopeKind {
    Window,
    Worker,
}

pub(crate) type TopLevelNavigationPolicy = Rc<dyn Fn(&str) -> bool>;

pub(crate) const WINDOW_PROXY_BOOTSTRAP: &str = include_str!("window_proxy.js");

pub(crate) const WINDOW_PROXY_GLOBAL_SLOT: &str = "__windowProxyGlobal";

fn install_window_proxy_in_realm<E: ScriptEngine>(
    engine: &mut E,
    realm: RealmId,
) -> Result<Option<E::Value>, RealmError> {
    let proxy = match engine.new_window_proxy_in_realm(realm) {
        Ok(proxy) => proxy,
        Err(RealmError::Unsupported) => return Ok(None),
        Err(error) => return Err(error),
    };
    let global = engine.realm_global(realm)?;
    engine.set_global_in_realm(realm, WINDOW_PROXY_GLOBAL_SLOT, &global)?;
    engine.finish_global_this_in_realm(realm, &proxy)?;
    Ok(Some(engine.eval_in_realm(realm, WINDOW_PROXY_BOOTSTRAP)?))
}

fn install_date_source<E: ScriptEngine>(engine: &mut E, clock: &SharedClock) {
    let clock = clock.clone();
    engine.set_date_source(Rc::new(move || clock.epoch_now_ms()));
}

pub(crate) const WASM_PAGE_BOOTSTRAP: &str =
    concat!(include_str!("wasm_streaming.js"), include_str!("modules/wasm.js"));

fn install_webassembly<E: ScriptEngine>(engine: &mut E, realm: RealmId) -> Result<(), String> {
    match engine.install_webassembly(realm) {
        Ok(()) => {
            if realm == MAIN_REALM {
                engine.eval(WASM_PAGE_BOOTSTRAP).map(drop).map_err(|e| engine.describe_error(&e))
            } else {
                engine.eval_in_realm(realm, WASM_PAGE_BOOTSTRAP).map(drop).map_err(|e| e.to_string())
            }
        },
        Err(WasmInstallError::Unsupported) => Ok(()),
        Err(WasmInstallError::Engine(message)) => Err(message),
    }
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn new() -> Result<Self, E::Error> {
        Self::with_clock(SharedClock::process())
    }

    pub fn with_clock(clock: SharedClock) -> Result<Self, E::Error> {
        Self::with_scope(GlobalScopeKind::Window, clock)
    }

    pub fn clock(&self) -> SharedClock {
        self.agent.borrow().clock.clone()
    }

    pub fn clock_elapsed_ms(&self) -> f64 {
        let agent = self.agent.borrow();
        agent.timer_time.elapsed_ms(&agent.clock)
    }

    pub fn timer_time_ms(&self) -> f64 {
        let mut agent = self.agent.borrow_mut();
        let agent = &mut *agent;
        agent.timer_time.read(&agent.clock, 0.0)
    }

    pub fn hold_timers(&mut self) {
        self.agent.borrow_mut().timer_time.hold();
    }

    pub fn resume_timers(&mut self) {
        let mut agent = self.agent.borrow_mut();
        let agent = &mut *agent;
        agent.timer_time.resume(&agent.clock);
    }

    pub(crate) fn new_worker(clock: SharedClock) -> Result<Self, E::Error> {
        Self::with_scope(GlobalScopeKind::Worker, clock)
    }

    fn with_scope(
        scope: GlobalScopeKind,
        clock: SharedClock,
    ) -> Result<Self, E::Error> {
        let mut engine = E::new()?;
        install_date_source(&mut engine, &clock);
        let host: SharedHost = Rc::new(RefCell::new(HostState::default()));
        host.borrow_mut().viewport_size = (800.0, 600.0);
        let agent = Rc::new(RefCell::new(AgentState::default()));
        {
            let mut agent = agent.borrow_mut();
            agent.timer_time = timing::TimerTime::starting(&clock);
            agent.clock = clock;
        }
        modules::set_import_handler(&mut engine, &agent);
        host.borrow_mut().agent = Rc::downgrade(&agent);
        agent.borrow_mut().register(MAIN_REALM, host.clone());
        engine.set_host_data(host.clone());
        if scope == GlobalScopeKind::Window {
            agent
                .borrow_mut()
                .frames
                .bind_context(MAIN_REALM, MAIN_REALM);
            match install_window_proxy_in_realm(&mut engine, MAIN_REALM) {
                Ok(Some(control)) => {
                    agent
                        .borrow_mut()
                        .frames
                        .set_window_proxy(MAIN_REALM, Rc::new(control));
                    frames::bind_window_proxy_realm(&mut engine, &agent, MAIN_REALM, MAIN_REALM)
                        .expect("the bootstrap realm names itself to its window proxy");
                },
                Ok(None) => {},
                Err(error) => panic!("the bootstrap realm's window proxy: {error:?}"),
            }
        }
        install_host_surface(
            &mut Surface::Engine {
                engine: &mut engine,
                realm: MAIN_REALM,
            },
            scope,
        )
        .map_err(SurfaceError::main)?;
        if scope == GlobalScopeKind::Window {
            engine.eval("delete globalThis.__setWorkerErrorSink;")?;
            frames::bind_window_proxy_hooks_in_realm(&mut engine, &agent, MAIN_REALM, MAIN_REALM)
                .expect("the bootstrap realm accepts its window-proxy host hook");
        }
        let timer_state = engine.eval("globalThis.__agentTimers")?;
        let cancel_realm_tasks = engine.eval("globalThis.__agentTimers.cancelRealm")?;
        let mut task_hooks = capture_task_hooks(&mut engine, MAIN_REALM, REALM_TASK_HOOKS)
            .map_err(|e| engine.eval(&format!("throw new Error({})", js_str(&e.to_string()))).err().expect("error construction"))?;
        task_hooks.extend(
            capture_task_hooks(&mut engine, MAIN_REALM, AGENT_TASK_HOOKS)
                .map_err(|e| engine.eval(&format!("throw new Error({})", js_str(&e.to_string()))).err().expect("error construction"))?,
        );
        if scope == GlobalScopeKind::Worker {
            install_webassembly(&mut engine, MAIN_REALM)
                .map_err(|e| engine.eval(&format!("throw new Error({})", js_str(&e))).err().expect("error construction"))?;
        }
        engine.eval(&format!("{BOOTSTRAP_HANDOFFS} delete globalThis.__agentTimers"))?;
        {
            let mut agent = agent.borrow_mut();
            agent.timer_state = Some(Rc::new(timer_state));
            agent.cancel_realm_tasks = Some(Rc::new(cancel_realm_tasks));
            agent.task_hooks.extend(task_hooks.into_iter().map(|(key, value)| {
                (key, value as Rc<dyn std::any::Any>)
            }));
        }
        host.borrow_mut().worker_spawn = Some(worker::worker_main::<E> as fn(_));
        let mut runtime = Self {
            engine,
            host,
            agent,
            scheduler_trace: Vec::new(),
            next_trace_seq: 0,
            opaque_roots: OpaqueRootState::default(),
            remote_pages: Default::default(),
            surviving_agents: Vec::new(),
        };
        if scope == GlobalScopeKind::Window {
            runtime.open_top_realm()?;
        }
        Ok(runtime)
    }

    fn open_top_realm(&mut self) -> Result<RealmId, E::Error> {
        let viewport_size = self.host.borrow().viewport_size;
        let top = self
            .create_child_realm(HostState {
                viewport_size,
                ..HostState::default()
            })
            .map_err(|error| self.engine_error(&error.to_string()))?;
        self.agent.borrow_mut().frames.set_top_realm(top);
        let host = self
            .agent
            .borrow()
            .hosts
            .get(&top)
            .cloned()
            .expect("the realm just opened is registered");
        self.host = host;
        Ok(top)
    }

    pub fn top_realm(&self) -> RealmId {
        self.agent.borrow().frames.top_realm()
    }

    pub fn set_validation_message_catalog(&mut self, catalog: ValidationMessageCatalog) {
        self.agent.borrow_mut().validation_message_catalog = catalog;
    }

    pub fn take_validation_reports(&mut self) -> Vec<ValidationReport> {
        let top = self.top_realm();
        let mut hosts = self.child_hosts();
        if let Ok(host) = self.host_in_realm(top) {
            hosts.insert(top, host);
        }
        let mut reports = Vec::new();
        for (realm, host) in hosts {
            let pending = std::mem::take(&mut host.borrow_mut().pending_validation_reports);
            reports.extend(pending.into_iter().map(|report| {
                (
                    report.sequence,
                    ValidationReport {
                        realm,
                        node: report.node,
                        message: report.message,
                    },
                )
            }));
        }
        reports.sort_by_key(|(sequence, _)| *sequence);
        reports.into_iter().map(|(_, report)| report).collect()
    }

    pub(crate) fn eval_top(&mut self, source: &str) -> Result<E::Value, E::Error> {
        let top = self.top_realm();
        if top == MAIN_REALM {
            self.engine.eval(source)
        } else {
            match self.engine.eval_in_realm(top, source) {
                Ok(value) => Ok(value),
                Err(error) => Err(self.engine_error(&error.to_string())),
            }
        }
    }

    fn call_task(
        &mut self,
        realm: RealmId,
        name: &'static str,
        args: &[&str],
    ) -> Result<E::Value, RealmError> {
        self.host_in_realm(realm)?;
        let function = self
            .agent
            .borrow()
            .task_hooks
            .get(&(realm, name))
            .cloned()
            .ok_or(RealmError::Refused("private task hook is unavailable"))?;
        let function = function
            .downcast_ref::<E::Value>()
            .ok_or(RealmError::Refused("private task hook belongs to another engine"))?;
        let args = args
            .iter()
            .map(|value| self.engine.host_string(value))
            .collect::<Result<Vec<_>, _>>()?;
        let result = self.engine.call_function(&function, &function, &args);
        self.flush_host_trace_events();
        result
    }

    fn call_task_top(&mut self, name: &'static str, args: &[&str]) -> Result<E::Value, E::Error> {
        self.call_task(self.top_realm(), name, args)
            .map_err(|error| self.engine_error(&error.to_string()))
    }

    fn call_event_task(
        &mut self,
        realm: RealmId,
        name: &'static str,
        args: &[&str],
    ) -> Result<E::Value, RealmError> {
        self.publish_webgl_completions();
        let _task = checkpoint::EventTask::enter(&self.agent);
        self.call_task(realm, name, args)
    }

    fn call_event_task_top(&mut self, name: &'static str, args: &[&str]) -> Result<E::Value, E::Error> {
        self.call_event_task(self.top_realm(), name, args)
            .map_err(|error| self.engine_error(&error.to_string()))
    }

    fn task_text(&mut self, value: &E::Value) -> Result<String, E::Error> {
        self.engine.value_to_string(value)
    }

    fn task_count(&mut self, value: &E::Value) -> Result<usize, E::Error> {
        let text = self.task_text(value)?;
        text.parse().map_err(|_| self.engine_error("private task hook returned an invalid count"))
    }

    fn task_boolean(&mut self, value: &E::Value) -> Result<bool, E::Error> {
        match self.task_text(value)?.as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(self.engine_error("private task hook returned an invalid boolean")),
        }
    }

    pub fn report_script_exception(&mut self, message: &str, source: Option<&str>) {
        let _task = crate::checkpoint::EventTask::enter(&self.agent);
        if let Err(error) = self.call_task_top("__reportScriptException", &[message, source.unwrap_or("")]) {
            self.host.borrow_mut().log_line(format!(
                "Uncaught: {message} (error reporting failed: {})",
                self.engine.describe_error(&error)
            ));
        }
    }

    pub(crate) fn engine_error(&mut self, message: &str) -> E::Error {
        self.engine
            .eval(&format!(
                "(function(){{throw new Error({});}})()",
                js_str(message)
            ))
            .err()
            .expect("a throw in the bootstrap realm yields an engine error")
    }

    pub fn create_child_realm(&mut self, mut host: HostState) -> Result<RealmId, RealmError> {
        let realm = self.engine.create_realm()?;
        host.worker_spawn = Some(worker::worker_main::<E> as fn(_));
        {
            let parent = self.host.borrow();
            if host.fetch.is_none() {
                host.fetch = parent.fetch.clone();
            }
            if host.websocket.is_none() {
                host.websocket = parent.websocket.clone();
            }
            if host.webrtc_factory.is_none() {
                host.webrtc_factory = parent.webrtc_factory.clone();
            }
            if host.script_loader.is_none() {
                host.script_loader = parent.script_loader.clone();
            }
            host.worker_policy = parent.worker_policy;
            host.blob_urls = parent.blob_urls.clone();
            #[cfg(not(target_arch = "wasm32"))]
            { host.worker_process_launcher = parent.worker_process_launcher.clone(); }
            if host.worker_wake.is_none() {
                host.worker_wake = parent.worker_wake.clone();
            }
        }
        host.agent = Rc::downgrade(&self.agent);
        let shared = Rc::new(RefCell::new(host));
        self.agent.borrow_mut().register(realm, shared.clone());
        let result = (|| {
            self.engine.set_host_data_in_realm(realm, shared.clone())?;
            let timer_value = self
                .agent
                .borrow()
                .timer_state
                .clone()
                .ok_or(RealmError::Refused("agent timer state is unavailable"))?;
            let timers = timer_value
                .downcast_ref::<E::Value>()
                .ok_or(RealmError::Refused(
                    "agent timer state belongs to another engine",
                ))?;
            self.engine
                .set_global_in_realm(realm, "__agentTimers", timers)?;
            let realm_value = self
                .engine
                .eval(&realm.to_string())
                .map_err(|e| RealmError::Engine(self.engine.describe_error(&e)))?;
            self.engine
                .set_global_in_realm(realm, "__realmId", &realm_value)?;
            self.agent.borrow_mut().frames.bind_context(realm, realm);
            if let Some(control) = install_window_proxy_in_realm(&mut self.engine, realm)? {
                self.agent
                    .borrow_mut()
                    .frames
                    .set_window_proxy(realm, Rc::new(control));
                let agent = self.agent.clone();
                frames::bind_window_proxy_realm(&mut self.engine, &agent, realm, realm)?;
            }
            install_host_surface(
                &mut Surface::Engine {
                    engine: &mut self.engine,
                    realm,
                },
                GlobalScopeKind::Window,
            )
            .map_err(|e| match e {
                SurfaceError::Realm(e) => e,
                SurfaceError::Engine(e) => RealmError::Engine(self.engine.describe_error(&e)),
            })?;
            let hooks = capture_task_hooks(
                &mut self.engine,
                realm,
                REALM_TASK_HOOKS,
            )?;
            self.agent.borrow_mut().task_hooks.extend(hooks.into_iter().map(|(key, value)| {
                (key, value as Rc<dyn std::any::Any>)
            }));
            install_webassembly(&mut self.engine, realm).map_err(RealmError::Engine)?;
            self.engine.eval_in_realm(
                realm,
                &format!("{BOOTSTRAP_HANDOFFS} delete globalThis.__agentTimers; delete globalThis.__realmId"),
            )?;
            let agent = self.agent.clone();
            frames::bind_window_proxy_hooks_in_realm(&mut self.engine, &agent, realm, realm)?;
            Ok(())
        })();
        if let Err(error) = result {
            let cancel = self.agent.borrow().cancel_realm_tasks.clone();
            if let Some(cancel) = cancel.as_ref().and_then(|value| value.downcast_ref::<E::Value>()) {
                if let Ok(id) = self.engine.host_string(&realm.to_string()) {
                    let _ = self.engine.call_function(cancel, cancel, &[id]);
                }
            }
            self.agent.borrow_mut().task_hooks.retain(|(owner, _), _| *owner != realm);
            {
                let mut agent = self.agent.borrow_mut();
                agent.dom_adoption.remove_realm(realm);
                if let Some(host) = agent.hosts.remove(&realm) { webrtc::revoke(&host); }
                agent.opaque_roots.remove(&realm);
            }
            let _ = self.engine.discard_realm(realm);
            return Err(error);
        }
        Ok(realm)
    }

    fn child_hosts(&self) -> std::collections::BTreeMap<RealmId, SharedHost> {
        self.agent
            .borrow()
            .hosts
            .iter()
            .filter(|(id, _)| **id != self.top_realm() && **id != MAIN_REALM)
            .map(|(&id, host)| (id, host.clone()))
            .collect()
    }

    pub fn host_in_realm(&self, realm: RealmId) -> Result<SharedHost, RealmError> {
        if let Some(host) = self.agent.borrow().hosts.get(&realm) {
            return Ok(host.clone());
        }
        if realm == self.top_realm() {
            return Ok(self.host.clone());
        }
        Err(RealmError::NoSuchRealm(realm))
    }

    pub fn eval_in_realm(&mut self, realm: RealmId, source: &str) -> Result<E::Value, RealmError> {
        self.host_in_realm(realm)?;
        let result = self.engine.eval_in_realm(realm, source);
        self.flush_host_trace_events();
        result
    }

    pub fn load_dom_in_realm<D: LayoutDom>(
        &mut self,
        realm: RealmId,
        src: &D,
    ) -> Result<(), RealmError> {
        let host = self.host_in_realm(realm)?;
        {
            let mut host = host.borrow_mut();
            let root = host.dom.document();
            dom::clone_into(src, src.document(), &mut host.dom, root);
        }
        self.eval_in_realm(
            realm,
            "globalThis.__rebindDocument(); globalThis.__refreshFrameWindows()",
        )?;
        Ok(())
    }

    pub fn eval(&mut self, source: &str) -> Result<E::Value, E::Error> {
        self.trace_scheduler("eval", "start", None);
        let result = self.eval_top(source);
        self.flush_host_trace_events();
        self.trace_scheduler("eval", if result.is_ok() { "end" } else { "error" }, None);
        result
    }

    pub fn describe_error(&mut self, error: &E::Error) -> String {
        self.engine.describe_error(error)
    }

    pub fn value_to_string(&mut self, value: &E::Value) -> Result<String, E::Error> {
        self.engine.value_to_string(value)
    }

    pub fn load_dom<D: layout_dom_api::LayoutDom>(&mut self, src: &D) {
        {
            let mut host = self.host.borrow_mut();
            let root = host.dom.document();
            dom::clone_into(src, src.document(), &mut host.dom, root);
        }
        let _ =
            self.eval_top("globalThis.__rebindDocument(); globalThis.__refreshFrameWindows()");
    }

    pub fn run_microtasks(&mut self) {
        self.perform_microtask_checkpoint();
    }

    fn perform_microtask_checkpoint(&mut self) {
        self.trace_scheduler("pump_microtasks", "start", None);
        let agent = self.agent.clone();
        checkpoint::perform(&agent, &mut checkpoint::RuntimeSite(self));
        self.flush_host_trace_events();
        self.trace_scheduler("pump_microtasks", "end", None);
    }

    pub fn dispatch_event(&mut self, raw_node_id: u64, event_type: &str) -> Result<bool, E::Error> {
        self.trace_scheduler(
            "dispatch_event",
            "start",
            Some(format!("type={event_type};node={raw_node_id}")),
        );
        if event_type == "click" {
            let result = self.dispatch_form_activation(raw_node_id, None);
            self.flush_host_trace_events();
            match result {
                Ok(proceed) => self.trace_scheduler("dispatch_event", "end", Some(format!("proceed={proceed}"))),
                Err(_) => self.trace_scheduler("dispatch_event", "error", None),
            }
            return result;
        }
        let v = match self.call_event_task_top("__dispatchHostEvent", &[&raw_node_id.to_string(), event_type]) {
            Ok(value) => value,
            Err(error) => {
                self.flush_host_trace_events();
                self.trace_scheduler("dispatch_event", "error", None);
                return Err(error);
            },
        };
        self.flush_host_trace_events();
        let proceed = match self.task_boolean(&v) {
            Ok(proceed) => proceed,
            Err(error) => {
                self.trace_scheduler("dispatch_event", "error", None);
                return Err(error);
            },
        };
        self.perform_microtask_checkpoint();
        self.trace_scheduler("dispatch_event", "end", Some(format!("proceed={proceed}")));
        Ok(proceed)
    }

    pub fn dispatch_transition_event(
        &mut self,
        raw_node_id: u64,
        event_type: &str,
        property_name: &str,
        elapsed_time: f64,
    ) -> Result<(), E::Error> {
        self.call_event_task_top("__dispatchTransition", &[
            &raw_node_id.to_string(), event_type, property_name, &elapsed_time.to_string(),
        ])?;
        self.perform_microtask_checkpoint();
        Ok(())
    }

    pub fn set_viewport_size(&mut self, width: f32, height: f32) {
        self.host.borrow_mut().viewport_size = (width, height);
    }

    pub fn dispatch_touch_event(
        &mut self,
        raw_node_id: u64,
        event_type: &str,
        x: f64,
        y: f64,
        identifier: i32,
    ) -> Result<bool, E::Error> {
        let v = self.call_event_task_top("__dispatchTouch", &[
            &raw_node_id.to_string(), event_type, &x.to_string(), &y.to_string(),
            &identifier.to_string(),
        ])?;
        let proceed = self.task_boolean(&v)?;
        self.perform_microtask_checkpoint();
        Ok(proceed)
    }

    pub fn dispatch_wheel_event(
        &mut self,
        raw_node_id: u64,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        delta_mode: u32,
    ) -> Result<bool, E::Error> {
        let Some((realm, _)) = dom::adoption::owner_host(&self.host, NodeId::from_raw(raw_node_id)) else {
            return Ok(false);
        };
        let v = self.call_event_task(realm, "__dispatchWheel", &[
            &raw_node_id.to_string(), &x.to_string(), &y.to_string(),
            &delta_x.to_string(), &delta_y.to_string(), &delta_mode.to_string(),
        ]).map_err(|error| self.engine_error(&error.to_string()))?;
        let proceed = self.task_boolean(&v)?;
        self.perform_microtask_checkpoint();
        Ok(proceed)
    }

    pub fn dispatch_animation_event(
        &mut self,
        raw_node_id: u64,
        event_type: &str,
        animation_name: &str,
        elapsed_time: f64,
    ) -> Result<(), E::Error> {
        self.call_event_task_top("__dispatchAnimation", &[
            &raw_node_id.to_string(), event_type, animation_name, &elapsed_time.to_string(),
        ])?;
        self.perform_microtask_checkpoint();
        Ok(())
    }

    pub(crate) fn apply_opaque_root_policy(&mut self) {
        let realms: Vec<_> = std::iter::once(self.top_realm())
            .chain(self.child_hosts().keys().copied())
            .collect();
        let mut inventories = Vec::with_capacity(realms.len());
        for &realm in &realms {
            let minted = self
                .engine
                .minted_reflectors_in_realm(realm)
                .expect("registered realm reflector inventory");
            let temporary: Vec<_> = if realm == self.top_realm() {
                minted
                    .iter()
                    .copied()
                    .filter(|raw| !self.opaque_roots.rooted.contains(raw))
                    .collect()
            } else {
                let agent = self.agent.borrow();
                let previous = agent.opaque_roots.get(&realm);
                minted
                    .iter()
                    .copied()
                    .filter(|raw| !previous.is_some_and(|state| state.rooted.contains(raw)))
                    .collect()
            };
            if !temporary.is_empty() {
                self.engine
                    .root_reflectors_in_realm(realm, &temporary)
                    .expect("registered realm temporary policy roots");
            }
            inventories.push((realm, minted));
        }
        for (realm, minted) in &inventories {
            self.apply_opaque_root_policy_in_realm(*realm, minted);
        }
        for (realm, minted) in inventories {
            let detached: Vec<_> = if realm == self.top_realm() {
                minted
                    .into_iter()
                    .filter(|raw| !self.opaque_roots.rooted.contains(raw))
                    .collect()
            } else {
                let agent = self.agent.borrow();
                let connected = &agent
                    .opaque_roots
                    .get(&realm)
                    .expect("rebuilt realm root policy")
                    .rooted;
                minted
                    .into_iter()
                    .filter(|raw| !connected.contains(raw))
                    .collect()
            };
            if !detached.is_empty() {
                self.engine
                    .unroot_reflectors_in_realm(realm, &detached)
                    .expect("registered realm temporary policy roots");
            }
        }
    }

    fn apply_opaque_root_policy_in_realm(&mut self, realm: RealmId, minted: &[ReflectorData]) {
        let host_handle = self.host_in_realm(realm).expect("registered realm");
        let refreshed;
        let sole_realm = self.child_hosts().is_empty() && self.agent.borrow().retired_hosts.is_empty();
        let minted = if sole_realm {
            minted
        } else {
            refreshed = self
                .engine
                .minted_reflectors_in_realm(realm)
                .expect("live child realm reflector inventory");
            refreshed.as_slice()
        };
        let mut owned_roots = if realm == self.top_realm() {
            std::mem::take(&mut self.opaque_roots)
        } else {
            self.agent
                .borrow_mut()
                .opaque_roots
                .remove(&realm)
                .unwrap_or_default()
        };
        let opaque_roots = &mut owned_roots;

        let mut connected: Vec<ReflectorData> = Vec::new();
        let mut detached: Vec<(ReflectorData, ReflectorData)> = Vec::new();
        if sole_realm {
            let mut host = host_handle.borrow_mut();
            for &d in minted {
                match host.tree_root_of(NodeId::from_raw(d)) {
                    Some(root) if host.keeps_tree(root) => connected.push(d),
                    Some(root) => detached.push((d, root.raw() as ReflectorData)),
                    None => {},
                }
            }
        } else {
            use dom::retained::TreeClass;
            for &d in minted {
                match dom::retained::classify(&host_handle, NodeId::from_raw(d)) {
                    Some(TreeClass::Rooted) => connected.push(d),
                    Some(TreeClass::Detached(root)) => detached.push((d, root.raw() as ReflectorData)),
                    None => {},
                }
            }
        }

        let now_rooted: std::collections::HashSet<ReflectorData> =
            connected.iter().copied().collect();
        if !sole_realm {
            let to_root: Vec<_> = connected
                .iter()
                .copied()
                .filter(|raw| !opaque_roots.rooted.contains(raw))
                .collect();
            if !to_root.is_empty() {
                self.engine
                    .root_reflectors_in_realm(realm, &to_root)
                    .expect("live realm roots");
            }
        }

        let mut now_grouped: std::collections::HashMap<ReflectorData, ReflectorData> =
            std::collections::HashMap::with_capacity(detached.len());
        let mut dirty_roots: std::collections::HashSet<ReflectorData> =
            std::collections::HashSet::new();
        for &(d, root) in &detached {
            if opaque_roots.grouped.get(&d) != Some(&root) {
                dirty_roots.insert(root);
                if let Some(&old) = opaque_roots.grouped.get(&d) {
                    dirty_roots.insert(old);
                }
            }
            now_grouped.insert(d, root);
        }
        let mut clear: Vec<ReflectorData> = Vec::new();
        for (&d, &root) in &opaque_roots.grouped {
            if !now_grouped.contains_key(&d) {
                dirty_roots.insert(root);
                if now_rooted.contains(&d) {
                    clear.push(d);
                }
            }
        }
        opaque_roots.rooted = now_rooted;
        opaque_roots.grouped = now_grouped;
        if realm == self.top_realm() {
            self.opaque_roots = owned_roots;
        } else {
            self.agent
                .borrow_mut()
                .opaque_roots
                .insert(realm, owned_roots);
        }

        if sole_realm && dirty_roots.is_empty() && clear.is_empty() {
            return;
        }
        let mut by_root: std::collections::HashMap<ReflectorData, Vec<ReflectorData>> =
            std::collections::HashMap::new();
        for &(d, root) in &detached {
            if dirty_roots.contains(&root) {
                by_root.entry(root).or_default().push(d);
            }
        }
        if !sole_realm {
            by_root.clear();
            clear.clear();
            let mut all_minted = self.engine.minted_reflectors();
            for creation_realm in self.realms_beyond_bootstrap() {
                all_minted.extend(
                    self.engine
                        .minted_reflectors_in_realm(creation_realm)
                        .expect("live realm reflector inventory"),
                );
            }
            all_minted.sort_unstable();
            all_minted.dedup();
            for raw in all_minted {
                match dom::retained::classify(&host_handle, NodeId::from_raw(raw)) {
                    Some(dom::retained::TreeClass::Rooted) => clear.push(raw),
                    Some(dom::retained::TreeClass::Detached(root)) => {
                        by_root.entry(root.raw()).or_default().push(raw)
                    },
                    None => {},
                }
            }
        }
        let mut spec = String::new();
        for (root, members) in &by_root {
            if !spec.is_empty() {
                spec.push(';');
            }
            spec.push_str(&root.to_string());
            spec.push('=');
            for (i, m) in members.iter().enumerate() {
                if i > 0 {
                    spec.push(',');
                }
                spec.push_str(&m.to_string());
            }
        }
        let clear_arg = clear
            .iter()
            .map(ReflectorData::to_string)
            .collect::<Vec<_>>()
            .join(",");
        dom::adoption::apply_gc_policy::<E>(self, realm, &clear_arg, &spec)
            .expect("registered realm GC policy");
    }

    pub fn retained_document_count(&self) -> usize {
        self.agent.borrow().retired_hosts.len()
    }

    pub fn rooted_reflector_count(&mut self) -> usize {
        let mut count = self.engine.rooted_reflector_count();
        for realm in self.realms_beyond_bootstrap() {
            count += self
                .engine
                .rooted_reflector_count_in_realm(realm)
                .expect("live realm roots");
        }
        count
    }

    fn realms_beyond_bootstrap(&self) -> Vec<RealmId> {
        self.agent
            .borrow()
            .hosts
            .keys()
            .copied()
            .filter(|&id| id != MAIN_REALM)
            .collect()
    }

    pub fn collect_garbage(&mut self) -> (usize, usize) {
        self.apply_opaque_root_policy();
        self.engine.force_gc();
        let children = self.child_hosts();
        let mut dead = self.engine.drain_dead_reflectors();
        let top = self.top_realm();
        if top != MAIN_REALM {
            dead.extend(
                self.engine
                    .drain_dead_reflectors_in_realm(top)
                    .expect("the top realm is live"),
            );
        }
        for &realm in children.keys() {
            dead.extend(
                self.engine
                    .drain_dead_reflectors_in_realm(realm)
                    .expect("live realm dead reflectors"),
            );
        }
        let mut totals = (0, 0);
        for raw in dead {
            self.agent.borrow_mut().dom_adoption.retire_reflector(raw);
            let id = NodeId::from_raw(raw);
            if let Some((_, owner)) = dom::adoption::owner_host(&self.host, id) {
                totals.0 += owner.borrow_mut().pins.retire_dead(std::iter::once(id));
            }
        }
        for shared in std::iter::once(&self.host).chain(children.values()) {
            totals.1 += shared.borrow_mut().collect_nodes();
        }
        totals.1 += dom::retained::collect(&self.agent);
        let events = self.agent.borrow().events.clone();
        events
            .borrow_mut()
            .retain_nodes(|id| dom::adoption::owner_host(&self.host, id).is_some());
        if totals.1 > 0 {
            let events = events.borrow();
            for bindings in self.agent.borrow_mut().script_bindings.values_mut() {
                bindings.retain_script_slots(|slot| events.token_in_use(slot.target, slot.owner, slot.token));
            }
        }
        totals
    }

    pub fn run_event_loop(&mut self, budget: u32) -> Result<(), E::Error> {
        self.trace_scheduler("run_event_loop", "start", Some(format!("budget={budget}")));
        self.perform_microtask_checkpoint();
        let mut fired_total = 0;
        for _ in 0..budget {
            let fired = match self.run_one_timer_task(None) {
                Ok(fired) => fired,
                Err(error) => {
                    self.trace_scheduler("run_event_loop", "error", None);
                    return Err(error);
                },
            };
            if fired == 0 {
                break;
            }
            fired_total += fired;
            self.perform_microtask_checkpoint();
        }
        self.trace_scheduler(
            "run_event_loop",
            "end",
            Some(format!("fired={fired_total}")),
        );
        Ok(())
    }

    pub fn run_testharness(
        &mut self,
        harness_src: &str,
        test_src: &str,
    ) -> Result<Vec<TestResult>, E::Error> {
        self.load_testharness(harness_src)?;
        self.run_loaded_testharness(test_src)
    }

    pub fn load_testharness(&mut self, harness_src: &str) -> Result<(), E::Error> {
        self.reset_testharness_state();
        self.eval_top(harness_src)?;
        self.flush_host_trace_events();
        self.eval_top(harness::bridge_source()).map(|_| ())
    }

    pub fn run_loaded_testharness(&mut self, test_src: &str) -> Result<Vec<TestResult>, E::Error> {
        self.reset_testharness_state();
        self.eval_top(test_src)?;
        self.flush_host_trace_events();
        self.dispatch_user_agent_event("window", "load", false)?;
        self.flush_host_trace_events();
        self.run_event_loop(1000)?;
        Ok(self.host.borrow().results.clone())
    }

    pub fn begin_testharness(&mut self, harness_src: &str, test_src: &str) -> Result<(), E::Error> {
        self.load_testharness(harness_src)?;
        self.begin_loaded_testharness(test_src)
    }

    pub fn begin_loaded_testharness(&mut self, test_src: &str) -> Result<(), E::Error> {
        self.reset_testharness_state();
        self.eval_top(test_src)?;
        self.flush_host_trace_events();
        self.dispatch_user_agent_event("window", "load", false)?;
        self.flush_host_trace_events();
        Ok(())
    }

    pub fn begin_parsed_testharness(
        &mut self,
        html: &str,
        loader: &dyn parse::ParserScriptLoader,
    ) -> Result<parse::ParseReport, E::Error> {
        self.reset_testharness_state();
        let report = self.parse_document_interleaved(html, loader);
        self.flush_host_trace_events();
        Ok(report)
    }

    pub fn run_timers(&mut self, budget: u32, now_ms: f64) -> Result<usize, E::Error> {
        self.trace_scheduler(
            "run_timers",
            "start",
            Some(format!("budget={budget};now_ms={now_ms}")),
        );
        self.perform_microtask_checkpoint();
        if budget == 0 {
            let value = self.call_task(MAIN_REALM, "__runTimers", &["0", &now_ms.to_string()])
                .map_err(|error| self.engine_error(&error.to_string()))?;
            self.task_count(&value)?;
        }
        let mut fired = 0;
        if budget > 0 && !self.worker_closing() {
            fired += self.deliver_indexeddb_events();
            fired += self.deliver_storage_news();
            self.perform_microtask_checkpoint();
        }
        for _ in 0..budget {
            let n = match self.run_one_timer_task(Some(now_ms)) {
                Ok(n) => n,
                Err(error) => {
                    self.trace_scheduler("run_timers", "error", None);
                    return Err(error);
                },
            };
            if n == 0 {
                break;
            }
            fired += n;
            self.perform_microtask_checkpoint();
        }
        self.trace_scheduler("run_timers", "end", Some(format!("fired={fired}")));
        Ok(fired)
    }

    pub fn run_animation_frame_callbacks(&mut self, now_ms: f64) -> Result<usize, E::Error> {
        self.trace_scheduler(
            "run_animation_frame_callbacks",
            "start",
            Some(format!("now_ms={now_ms}")),
        );
        self.flush_autofocus()?;
        self.send_view_events()?;
        self.publish_webgl_completions();
        let mut ran = 0usize;
        for agent in self.site_agents() {
            ran += agent.borrow_mut().run_animation_frame_callbacks(now_ms)?;
        }
        loop {
            let v = match self.call_task(MAIN_REALM, "__runOneAnimationFrameCallback", &[&now_ms.to_string()]) {
                Ok(value) => value,
                Err(error) => {
                    self.flush_host_trace_events();
                    self.trace_scheduler("run_animation_frame_callbacks", "error", None);
                    return Err(self.engine_error(&error.to_string()));
                },
            };
            let n = self.task_count(&v)?;
            if n == 0 {
                break;
            }
            ran += n;
            self.perform_microtask_checkpoint();
        }
        self.trace_scheduler(
            "run_animation_frame_callbacks",
            "end",
            Some(format!("ran={ran}")),
        );
        Ok(ran)
    }

    fn document_realms(&self) -> Vec<RealmId> {
        let mut realms = vec![self.top_realm()];
        realms.extend(self.agent.borrow().frames.opened_roots());
        let mut next = 0;
        while next < realms.len() {
            let parent = realms[next];
            next += 1;
            for (_, realm) in self.frame_realms(parent) {
                realms.push(realm);
            }
        }
        realms
    }

    fn update_intersection_observations(&mut self) -> Result<usize, E::Error> {
        let mut queued = 0usize;
        for realm in self.document_realms() {
            let v = self
                .call_task(realm, "__ioUpdate", &[])
                .map_err(|error| self.engine_error(&error.to_string()))?;
            queued += self.task_count(&v)?;
        }
        Ok(queued)
    }

    pub fn has_animation_frame_callbacks(&mut self) -> Result<bool, E::Error> {
        if self.autofocus_pending() || self.view_events_pending() {
            return Ok(true);
        }
        for agent in self.site_agents() {
            if agent.borrow_mut().has_animation_frame_callbacks()? {
                return Ok(true);
            }
        }
        let value = self
            .call_task(MAIN_REALM, "__hasAnimationFrameCallbacks", &[])
            .map_err(|error| self.engine_error(&error.to_string()))?;
        self.task_boolean(&value)
    }

    fn run_one_timer_task(&mut self, now_ms: Option<f64>) -> Result<usize, E::Error> {
        let mut remote_work = 0;
        if !self.remote_pages.is_empty() || !self.surviving_agents.is_empty() || self.agent.borrow().frames.has_pending_pages() {
            remote_work = self.drive_pages(now_ms)?;
        }
        if self.worker_closing() {
            return Ok(0);
        }
        if now_ms.is_none() && self.pending_fetches() > 0 {
            return Ok(0);
        }
        self.publish_webgl_completions();
        let now_text = now_ms.map(|now| now.to_string());
        let args = match now_text.as_deref() {
            Some(now) => vec!["1", now],
            None => vec!["1"],
        };
        let v = match self.call_task(MAIN_REALM, "__runTimers", &args) {
            Ok(value) => value,
            Err(error) => {
                self.flush_host_trace_events();
                self.trace_scheduler("timer_task", "error", None);
                return Err(self.engine_error(&error.to_string()));
            },
        };
        let fired = self.task_count(&v)?;
        if fired > 0 {
            self.trace_scheduler("timer_task", "performed", Some(format!("fired={fired}")));
        }
        Ok(fired + remote_work)
    }

    pub fn next_timer_delay(&mut self) -> Result<Option<f64>, E::Error> {
        let value = self
            .call_task(MAIN_REALM, "__nextTimerDelay", &[])
            .map_err(|error| self.engine_error(&error.to_string()))?;
        let text = self.task_text(&value)?;
        let delay: f64 = text.parse().map_err(|_| self.engine_error("invalid timer delay"))?;
        if !delay.is_finite() {
            return Err(self.engine_error("invalid timer delay"));
        }
        if self.agent.borrow().frames.has_pending_pages() {
            return Ok(Some(0.0));
        }
        let mut next = (delay >= 0.0).then_some(delay);
        for agent in self.site_agents() {
            if let Some(delay) = agent.borrow_mut().next_timer_delay()? {
                next = Some(next.map_or(delay, |old| old.min(delay)));
            }
        }
        Ok(next)
    }

    pub fn results(&self) -> Vec<TestResult> {
        self.host.borrow().results.clone()
    }

    pub fn harness_completion(&self) -> Option<HarnessCompletion> {
        self.host.borrow().harness_completion.clone()
    }

    fn reset_testharness_state(&mut self) {
        let mut host = self.host.borrow_mut();
        host.results.clear();
        host.harness_completion = None;
    }

    pub fn set_fetch_handler(&mut self, handler: Box<dyn FetchHandler>) {
        self.host.borrow_mut().fetch = Some(std::rc::Rc::from(handler));
    }

    pub fn set_computed_style_handler(&mut self, handler: Box<dyn ComputedStyleHandler>) {
        self.host.borrow_mut().computed_style = Some(std::rc::Rc::from(handler));
    }

    pub fn set_selection_handler(&mut self, handler: Box<dyn SelectionHandler>) {
        self.host.borrow_mut().selection = Some(std::rc::Rc::from(handler));
    }

    pub fn set_geometry_handler(&mut self, handler: Box<dyn GeometryHandler>) {
        self.host.borrow_mut().geometry = Some(std::rc::Rc::from(handler));
    }

    pub fn set_inline_style_handler(&mut self, handler: Box<dyn InlineStyleHandler>) {
        self.host.borrow_mut().set_inline_style(Rc::from(handler));
    }

    pub fn set_stylesheet_handler(&mut self, handler: Box<dyn StyleSheetHandler>) {
        self.host.borrow_mut().stylesheets = Some(std::rc::Rc::from(handler));
    }

    pub fn set_media_query_handler(&mut self, handler: Box<dyn MediaQueryHandler>) {
        self.host.borrow_mut().media_query = Some(std::rc::Rc::from(handler));
    }

    /// # Errors
    ///
    /// When a script that runs meanwhile fails.
    pub fn go_to_fragment(&mut self, fragment: &str) -> Result<(), E::Error> {
        self.call_event_task_top("__toFragment", &[fragment])?;
        self.perform_microtask_checkpoint();
        Ok(())
    }

    pub fn notify_media_features_changed(&mut self) -> Result<(), E::Error> {
        self.eval_top(
            "globalThis.__reevaluateMediaQueries && globalThis.__reevaluateMediaQueries()",
        )?;
        self.flush_host_trace_events();
        self.perform_microtask_checkpoint();
        Ok(())
    }

    pub fn set_cookie_provider(&mut self, provider: Box<dyn CookieProvider>) {
        self.host.borrow_mut().cookies = Some(std::rc::Rc::from(provider));
    }

    pub fn set_random_source(&mut self, source: Box<dyn RandomSource>) {
        self.host.borrow_mut().random = Some(std::rc::Rc::from(source));
    }

    pub fn set_script_resource_loader(&mut self, loader: Box<dyn ScriptResourceLoader>) {
        self.host.borrow_mut().script_loader = Some(loader.into());
    }

    pub fn set_worker_policy(&mut self, policy: WorkerPolicy) {
        self.host.borrow_mut().worker_policy = policy;
        for host in self.child_hosts().values() {
            host.borrow_mut().worker_policy = policy;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_worker_process_launcher(&mut self, launcher: WorkerProcessLauncher) {
        let launcher = std::sync::Arc::new(launcher);
        self.host.borrow_mut().worker_process_launcher = Some(launcher.clone());
        for host in self.child_hosts().values() {
            host.borrow_mut().worker_process_launcher = Some(launcher.clone());
        }
    }

    pub fn shutdown_workers(&mut self) -> WorkerShutdownReport {
        let hosts: Vec<SharedHost> = self.agent.borrow().host_lifetimes.iter()
            .filter_map(|host| host.upgrade()).collect();
        let mut report = WorkerShutdownReport::default();
        for host in hosts {
            let one = worker::shutdown(&host);
            report.direct_joined += one.direct_joined;
            report.direct_detached += one.direct_detached;
            report.processes_joined += one.processes_joined;
            report.processes_killed += one.processes_killed;
            report.processes_crashed += one.processes_crashed;
            report.processes_failed += one.processes_failed;
            report.descendants_untracked |= one.descendants_untracked;
        }
        report
    }

    pub fn set_worker_wake(&mut self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.host.borrow_mut().worker_wake = Some(wake);
    }

    pub fn pump_workers(&mut self) -> usize {
        let mut work = worker::pump(self);
        for site in self.site_agents() { work += site.borrow_mut().pump_workers(); }
        for realm in self.child_hosts().keys().copied().collect::<Vec<_>>() {
            work += worker::pump_in_realm(self, realm);
        }
        if work > 0 {
            self.perform_microtask_checkpoint();
        }
        work
    }

    pub fn has_worker_work(&self) -> bool {
        worker::has_work(&self.host) || self.child_hosts().values().any(worker::has_work)
            || self.site_agents().any(|site| site.borrow().has_worker_work())
    }

    pub fn set_webgl_factory(&mut self, factory: WebGlFactory) {
        self.host.borrow_mut().webgl_factory = Some(factory);
    }

    fn deliver_fetch_completion(
        &mut self,
        id: u64,
        hook: &'static str,
        payload: Option<&str>,
        terminal: bool,
    ) -> Result<(), RealmError> {
        let realm = self
            .agent
            .borrow()
            .fetch_realms
            .get(&id)
            .copied()
            .unwrap_or_else(|| self.agent.borrow().frames.top_realm());
        let id_text = id.to_string();
        let result = match payload {
            Some(payload) => self.call_event_task(realm, hook, &[&id_text, payload]),
            None => self.call_event_task(realm, hook, &[&id_text]),
        };
        self.perform_microtask_checkpoint();
        result?;
        if terminal {
            self.agent.borrow_mut().fetch_realms.remove(&id);
        }
        Ok(())
    }

    pub fn settle_fetch(&mut self, id: u64, outcome: FetchOutcome) -> Result<(), RealmError> {
        if let Some(site) = self.fetch_site(id) {
            return site.borrow_mut().settle_fetch(id, outcome);
        }
        if modules::owns_fetch(id) {
            return self.deliver_to_module(id, Delivery::Outcome(outcome));
        }
        let json = fetch::encode_outcome(&outcome);
        self.deliver_fetch_completion(id, "__fetchSettle", Some(&json), true)
    }

    pub fn fail_fetch(&mut self, id: u64, message: &str) -> Result<(), RealmError> {
        if let Some(site) = self.fetch_site(id) {
            return site.borrow_mut().fail_fetch(id, message);
        }
        if modules::owns_fetch(id) {
            return self.deliver_to_module(id, Delivery::Outcome(FetchOutcome::network_error()));
        }
        self.deliver_fetch_completion(id, "__fetchFail", Some(message), true)
    }

    pub fn start_stream(&mut self, id: u64, meta: FetchOutcome) -> Result<(), RealmError> {
        if let Some(site) = self.fetch_site(id) {
            return site.borrow_mut().start_stream(id, meta);
        }
        if modules::owns_fetch(id) {
            return self.deliver_to_module(id, Delivery::Head(meta));
        }
        let json = fetch::encode_outcome(&meta);
        self.deliver_fetch_completion(id, "__fetchStartStream", Some(&json), false)
    }

    pub fn push_chunk(&mut self, id: u64, bytes: &[u8]) -> Result<(), RealmError> {
        if let Some(site) = self.fetch_site(id) {
            return site.borrow_mut().push_chunk(id, bytes);
        }
        if modules::owns_fetch(id) {
            return self.deliver_to_module(id, Delivery::Bytes(bytes));
        }
        let binary: String = bytes.iter().map(|byte| char::from(*byte)).collect();
        self.deliver_fetch_completion(id, "__fetchPushChunk", Some(&binary), false)
    }

    pub fn close_stream(&mut self, id: u64) -> Result<(), RealmError> {
        if let Some(site) = self.fetch_site(id) {
            return site.borrow_mut().close_stream(id);
        }
        if modules::owns_fetch(id) {
            return self.deliver_to_module(id, Delivery::End);
        }
        self.deliver_fetch_completion(id, "__fetchClose", None, true)
    }

    pub fn error_stream(&mut self, id: u64) -> Result<(), RealmError> {
        if let Some(site) = self.fetch_site(id) {
            return site.borrow_mut().error_stream(id);
        }
        if modules::owns_fetch(id) {
            return self.deliver_to_module(id, Delivery::Outcome(FetchOutcome::network_error()));
        }
        self.deliver_fetch_completion(id, "__fetchError", None, true)
    }

    pub fn fail_all_pending(&mut self, message: &str) {
        for agent in self.site_agents() {
            agent.borrow_mut().fail_all_pending(message);
        }
        let realms = std::iter::once(self.top_realm())
            .chain(self.child_hosts().keys().copied())
            .collect::<Vec<_>>();
        for realm in realms {
            self.fail_module_fetches(realm);
            match self.call_event_task(realm, "__fetchFailAll", &[message]) {
                Ok(_) => self.agent.borrow_mut().fetch_realms.retain(|_, owner| *owner != realm),
                Err(error) => {
                    self.report_script_exception(&format!("fetch failure delivery: {error}"), None);
                }
            }
        }
        self.perform_microtask_checkpoint();
    }

    pub fn pending_fetches(&mut self) -> usize {
        let realms = std::iter::once(self.top_realm())
            .chain(self.child_hosts().keys().copied())
            .collect::<Vec<_>>();
        let mut total: usize = self.site_agents().map(|site| site.borrow_mut().pending_fetches()).sum();
        for realm in realms {
            match self.pending_fetches_in_realm(realm) {
                Ok(count) => total += count,
                Err(error) => {
                    self.report_script_exception(&format!("fetch pending count: {error}"), None);
                    total += 1;
                }
            }
        }
        total
    }

    pub fn pending_fetches_in_realm(&mut self, realm: RealmId) -> Result<usize, RealmError> {
        let value = self.call_task(realm, "__fetchPendingCount", &[])?;
        self.engine.value_to_string(&value)
            .map_err(|e| RealmError::Engine(self.engine.describe_error(&e)))?
            .parse::<usize>()
            .map(|count| count + self.pending_module_fetches(realm))
            .map_err(|_| RealmError::Refused("private fetch pending hook returned an invalid count"))
    }

    pub fn settle_fetch_in_realm(
        &mut self,
        realm: RealmId,
        id: u64,
        outcome: FetchOutcome,
    ) -> Result<(), RealmError> {
        if self
            .agent
            .borrow()
            .fetch_realms
            .get(&id)
            .is_some_and(|owner| *owner != realm)
        {
            return Err(RealmError::Refused("fetch belongs to another realm"));
        }
        if modules::owns_fetch(id) {
            return self.deliver_to_module(id, Delivery::Outcome(outcome));
        }
        let json = fetch::encode_outcome(&outcome);
        let result = self.call_event_task(realm, "__fetchSettle", &[&id.to_string(), &json]);
        self.perform_microtask_checkpoint();
        result?;
        self.agent.borrow_mut().fetch_realms.remove(&id);
        Ok(())
    }

    pub fn fail_fetch_in_realm(
        &mut self,
        realm: RealmId,
        id: u64,
        message: &str,
    ) -> Result<(), RealmError> {
        if self
            .agent
            .borrow()
            .fetch_realms
            .get(&id)
            .is_some_and(|owner| *owner != realm)
        {
            return Err(RealmError::Refused("fetch belongs to another realm"));
        }
        if modules::owns_fetch(id) {
            return self.deliver_to_module(id, Delivery::Outcome(FetchOutcome::network_error()));
        }
        let result = self.call_event_task(realm, "__fetchFail", &[&id.to_string(), message]);
        self.perform_microtask_checkpoint();
        result?;
        self.agent.borrow_mut().fetch_realms.remove(&id);
        Ok(())
    }

    pub fn set_base_url(&mut self, url: &str) -> Result<(), E::Error> {
        let script_visible_url = platform::script_visible_document_url(url);
        let Ok(u) = url::Url::parse(&script_visible_url) else {
            return Ok(());
        };
        self.host.borrow().document_base_url();
        self.host.borrow_mut().base_url = Some(u.to_string());
        let current = self.host.borrow().secure_context;
        let derived = secure_context::for_document(url, None, current);
        if derived != current {
            self.set_secure_context(derived.0)?;
        }
        Ok(())
    }

    pub fn set_secure_context(&mut self, secure: bool) -> Result<(), E::Error> {
        self.host.borrow_mut().secure_context = secure_context::SecureContext(secure);
        self.call_task_top("__secureExposure", &[if secure { "1" } else { "0" }])?;
        Ok(())
    }

    pub fn set_document_response_headers(&mut self, headers: Vec<(String, String)>) {
        self.host.borrow_mut().document_response_headers = headers;
    }

    pub fn set_document_encoding(&mut self, encoding: DocumentEncoding) {
        let mut host = self.host.borrow_mut();
        let document = host.dom.document();
        host.dom.set_document_encoding(document, encoding);
    }

    pub fn set_document_format(&mut self, format: DocumentFormat) {
        let mut host = self.host.borrow_mut();
        let document = host.dom.document();
        host.dom.set_document_format(document, format);
    }

    pub fn set_html_decode_options(&mut self, options: HtmlDecodeOptions) {
        self.host.borrow_mut().dom.set_html_decode_options(options);
    }

    pub fn host(&self) -> &SharedHost {
        &self.host
    }

    pub fn engine_mut(&mut self) -> &mut E {
        &mut self.engine
    }

    pub fn scheduler_trace(&mut self) -> &[SchedulerTraceEvent] {
        self.flush_host_trace_events();
        &self.scheduler_trace
    }

    pub fn scheduler_trace_ndjson(&mut self) -> String {
        self.flush_host_trace_events();
        let mut out = String::new();
        for event in &self.scheduler_trace {
            event.push_ndjson_line(&mut out);
            out.push('\n');
        }
        out
    }

    pub fn clear_scheduler_trace(&mut self) {
        self.scheduler_trace.clear();
        self.next_trace_seq = 0;
        self.host.borrow_mut().pending_trace.clear();
    }

    fn trace_scheduler(&mut self, boundary: &str, phase: &str, detail: Option<String>) {
        self.next_trace_seq += 1;
        self.scheduler_trace.push(SchedulerTraceEvent {
            seq: self.next_trace_seq,
            boundary: boundary.to_string(),
            phase: phase.to_string(),
            detail,
        });
    }

    fn flush_host_trace_events(&mut self) {
        let mut pending = std::mem::take(&mut self.agent.borrow_mut().pending_trace);
        pending.extend(std::mem::take(&mut self.host.borrow_mut().pending_trace));
        for host in self.child_hosts().values() {
            pending.extend(std::mem::take(&mut host.borrow_mut().pending_trace));
        }
        for event in pending {
            self.trace_scheduler(&event.boundary, &event.phase, event.detail);
        }
    }
}

impl<E: ScriptEngine> Drop for Runtime<E> {
    fn drop(&mut self) {
        let hosts: Vec<SharedHost> = self
            .agent
            .borrow()
            .host_lifetimes
            .iter()
            .filter_map(|host| host.upgrade())
            .collect();
        for host in &hosts { let _ = worker::shutdown(host); }
        for host in hosts {
            if let Ok(mut host) = host.try_borrow_mut() {
                *host = HostState::default();
            }
        }
    }
}

impl<E: ScriptEngineSnapshot> Runtime<E> {
    pub fn snapshot_clone(&mut self) -> Result<Self, E::Error> {
        if self.pending_webrtc() != 0 {
            return Err(self.engine_error("Cannot snapshot a document with live RTC peers"));
        }
        if let Some(timer_state) = self
            .agent
            .borrow()
            .timer_state
            .as_ref()
            .and_then(|value| value.downcast_ref::<E::Value>())
        {
            self.engine.set_global("__agentTimers", timer_state)?;
        }
        let snapshot = self.engine.snapshot_clone();
        let _ = self.engine.eval("delete globalThis.__agentTimers");
        let mut engine = snapshot?;
        let top = self.top_realm();
        let worker_policy = self.host.borrow().worker_policy;
        #[cfg(not(target_arch = "wasm32"))]
        let worker_process_launcher = self.host.borrow().worker_process_launcher.clone();
        let boot_host: SharedHost = Rc::new(RefCell::new(HostState::default()));
        let agent = Rc::new(RefCell::new(AgentState::default()));
        {
            let donor = self.agent.borrow();
            let mut fresh = agent.borrow_mut();
            fresh.clock = donor.clock.clone();
            fresh.timer_time = donor.timer_time.continued(&donor.clock);
            install_date_source(&mut engine, &donor.clock);
        }
        modules::set_import_handler(&mut engine, &agent);
        {
            let donor = self.agent.borrow();
            let mut fresh = agent.borrow_mut();
            fresh.events = Rc::new(RefCell::new(donor.events.borrow().without_nodes()));
            fresh.next_event_target = donor.next_event_target;
        }
        {
            let mut boot = boot_host.borrow_mut();
            boot.agent = Rc::downgrade(&agent);
            boot.worker_policy = worker_policy;
            #[cfg(not(target_arch = "wasm32"))]
            { boot.worker_process_launcher = worker_process_launcher.clone(); }
            boot.worker_spawn = Some(worker::worker_main::<E> as fn(_));
        }
        agent.borrow_mut().register(MAIN_REALM, boot_host.clone());
        agent
            .borrow_mut()
            .frames
            .bind_context(MAIN_REALM, MAIN_REALM);
        engine.set_host_data(boot_host.clone());
        let host: SharedHost = if top == MAIN_REALM {
            boot_host.clone()
        } else {
            let host: SharedHost = Rc::new(RefCell::new(HostState {
                viewport_size: self.host.borrow().viewport_size,
                worker_policy,
                #[cfg(not(target_arch = "wasm32"))]
                worker_process_launcher,
                worker_spawn: Some(worker::worker_main::<E> as fn(_)),
                agent: Rc::downgrade(&agent),
                ..HostState::default()
            }));
            if let Err(error) = engine.set_host_data_in_realm(top, host.clone()) {
                let message = error.to_string();
                return Err(self.engine_error(&message));
            }
            {
                let mut a = agent.borrow_mut();
                a.register(top, host.clone());
                a.frames.bind_context(top, top);
                a.frames.set_top_realm(top);
            }
            host
        };
        let timer_state = engine.eval("globalThis.__agentTimers")?;
        let cancel_realm_tasks = engine.eval("globalThis.__agentTimers.cancelRealm")?;
        let mut task_hooks = restored_task_hooks(&mut engine, MAIN_REALM, REALM_TASK_HOOKS)?;
        task_hooks.extend(restored_task_hooks(&mut engine, MAIN_REALM, AGENT_TASK_HOOKS)?);
        if top != MAIN_REALM {
            task_hooks.extend(restored_task_hooks(&mut engine, top, REALM_TASK_HOOKS)?);
        }
        engine.eval(&format!("(function(){{var lives=globalThis.__agentTimers.webglRealmLifetimes;if(!lives)return;for(var id in lives)lives[id].current.live=false;if(lives[{MAIN_REALM}])lives[{MAIN_REALM}].current={{live:true}};if(lives[{top}])lives[{top}].current={{live:true}};}})()"))?;
        engine.eval("delete globalThis.__agentTimers")?;
        agent.borrow_mut().timer_state = Some(Rc::new(timer_state));
        agent.borrow_mut().cancel_realm_tasks = Some(Rc::new(cancel_realm_tasks));
        agent.borrow_mut().task_hooks.extend(task_hooks.into_iter().map(|(key, value)| {
            (key, value as Rc<dyn std::any::Any>)
        }));
        let mut clone = Self {
            engine,
            host,
            agent,
            scheduler_trace: Vec::new(),
            next_trace_seq: 0,
            opaque_roots: OpaqueRootState::default(),
            remote_pages: Default::default(),
            surviving_agents: Vec::new(),
        };
        clone.eval_top("globalThis.__rebindDocument()")?;
        Ok(clone)
    }
}

const SELF_WINDOW_BOOTSTRAP: &str = include_str!("self_window.js");

const SELF_WORKER_BOOTSTRAP: &str = r#"
(function() {
  var g = globalThis;
  Object.defineProperty(g, 'self', {
    enumerable: true,
    configurable: true,
    get: function() { return g; }
  });
})();
"#;

pub(crate) fn install_host_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
    scope: GlobalScopeKind,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.eval(match scope {
        GlobalScopeKind::Window => SELF_WINDOW_BOOTSTRAP,
        GlobalScopeKind::Worker => SELF_WORKER_BOOTSTRAP,
    })?;

    console::install(engine)?;

    engine.set_function::<ScrollTo>("__scrollTo", 2)?;
    engine.set_function::<ScrollBy>("__scrollBy", 2)?;
    engine.set_function::<ScrollX>("__scrollX", 0)?;
    engine.set_function::<ScrollY>("__scrollY", 0)?;
    engine.set_function::<dom::geometry::ScrollIntoView>("__scrollIntoView", 3)?;
    engine.eval(SCROLL_BOOTSTRAP)?;

    engine.set_function::<InnerWidth>("__innerWidth", 0)?;
    engine.set_function::<InnerHeight>("__innerHeight", 0)?;
    window_geometry::install(engine)?;
    engine.eval(VIEWPORT_BOOTSTRAP)?;

    engine.eval(EVENT_LOOP_BOOTSTRAP)?;
    engine.eval(include_str!("dom_exception.js"))?;
    engine.eval(include_str!("web_idl.js"))?;
    secure_context::install(engine)?;
    timing::install_clock(engine)?;
    engine.eval(include_str!("timers.js"))?;
    events::install(engine)?;
    scripts::install(engine)?;
    engine.eval(include_str!("event_types.js"))?;
    engine.eval(EVENT_TARGET_BOOTSTRAP)?;
    engine.eval(include_str!("event_classes.js"))?;

    engine.set_function::<TraceProtocol>("__traceProtocol", 3)?;
    window_members::install_navigator(engine, scope)?;
    engine.eval(SHELL_GLOBALS_BOOTSTRAP)?;

    dom::install_dom_surface(engine)?;
    if scope == GlobalScopeKind::Window {
        pointer_input::install(engine)?;
    }
    streams::install_streams_surface(engine)?;
    fetch::install_fetch_surface(engine)?;
    file_reader::install(engine)?;
    websocket::install_websocket_surface(engine)?;
    if scope == GlobalScopeKind::Window { webrtc::install(engine)?; }
    webgl::install_webgl_surface(engine)?;

    structured_clone::install_structured_clone_surface(engine)?;
    engine.eval(concat!(include_str!("geometry/geometry.js"), include_str!("geometry/matrix.js")))?;
    canvas::install(engine)?;
    engine.eval(concat!(
        include_str!("canvas/canvas2d.js"),
        include_str!("canvas/canvas2d_paint.js"),
        include_str!("canvas/canvas2d_filters.js"),
        include_str!("canvas/canvas2d_svg.js"),
        include_str!("canvas/canvas2d_resources.js"),
        include_str!("canvas/canvas2d_context.js"),
    ))?;
    engine.eval(include_str!("canvas/image_element.js"))?;
    engine.eval(include_str!("canvas/offscreen.js"))?;
    engine.eval(include_str!("webgl/texture-sources.js"))?;
    engine.eval(include_str!("canvas/clone.js"))?;
    blob_url::install(engine)?;
    engine.eval("delete globalThis.__formsPrivate")?;
    timing::install_timing_surface(engine, scope == GlobalScopeKind::Window)?;
    if scope == GlobalScopeKind::Window {
        engine.eval(include_str!("intersection_observer.js"))?;
        engine.eval(include_str!("font_loading.js"))?;
        engine.eval(include_str!("media_query_list.js"))?;
    }
    window_members::install(engine, scope)?;
    messaging::install_messaging_surface(engine)?;
    crypto::install_crypto_surface(engine)?;
    worker::install_worker_surface(engine)?;

    platform::install_platform_surface(engine)?;
    modules::install(engine)?;
    indexeddb::install_indexeddb_surface(engine)?;
    streams::finish_streams_install(engine)?;
    if scope == GlobalScopeKind::Window {
        web_storage::install(engine)?;
        frames::install_frame_surface(engine)?;
    }
    engine.eval("delete globalThis.__webIdl;")?;
    if scope == GlobalScopeKind::Window {
        engine.eval("delete globalThis.__eventCore;")?;
    }

    harness::install_report_sink(engine)?;
    Ok(())
}

const EVENT_LOOP_BOOTSTRAP: &str = r#"
(function() {
  'use strict';
  var state = globalThis.__agentTimers;
  if (!state) {
    var queue = Object.create(null);
    queue.length = 0;
    state = globalThis.__agentTimers = {
      timers: queue, nextId: 1, timerLevel: 0, domNodes: new WeakSet(),
      domWrappers: new WeakMap(), domWrapperGroups: new WeakMap(), domOwners: new WeakMap(),
      domDocumentMetadata: new WeakMap(),
      domXPathResults: new WeakMap(),
      domTemplateContents: new WeakMap(), eventRecords: new WeakMap(),
      domNodeDispatch: new WeakMap(), domFormRefs: new WeakMap(),
      domValidityObjects: new WeakMap(), domValidityOwners: new WeakMap(),
      domValidityCreators: new WeakMap(), domInvalidEventCreators: new WeakMap()
    };
  }
  var realm = globalThis.__realmId || 0;
  (function() {
    var OP = Object.prototype, define = Object.defineProperty;
    var getDesc = Object.getOwnPropertyDescriptor, getProto = Object.getPrototypeOf;
    function key(p) { return typeof p === 'symbol' ? p : String(p); }
    function method(name, fn) {
      if (typeof OP[name] !== 'function') define(OP, name, { value: fn, writable: true, enumerable: false, configurable: true });
    }
    function definer(slot) {
      return function(p, fn) {
        if (this === null || this === undefined) throw new TypeError('Cannot convert undefined or null to object');
        var o = Object(this);
        if (typeof fn !== 'function') throw new TypeError('Accessor must be a function');
        var desc = { enumerable: true, configurable: true };
        desc[slot] = fn;
        define(o, key(p), desc);
      };
    }
    function lookup(slot) {
      return function(p) {
        if (this === null || this === undefined) throw new TypeError('Cannot convert undefined or null to object');
        var k = key(p);
        for (var o = Object(this); o !== null; o = getProto(o)) {
          var d = getDesc(o, k);
          if (d) return d[slot];
        }
        return undefined;
      };
    }
    method('__defineGetter__', definer('get'));
    method('__defineSetter__', definer('set'));
    method('__lookupGetter__', lookup('get'));
    method('__lookupSetter__', lookup('set'));
  })();
  if (typeof globalThis.escape !== 'function') {
    var ESCAPE_OK = /[A-Za-z0-9@*_+\-.\/]/;
    globalThis.escape = function(s) {
      s = String(s); var out = '';
      for (var i = 0; i < s.length; i++) {
        var ch = s.charAt(i), c = s.charCodeAt(i);
        if (ESCAPE_OK.test(ch)) out += ch;
        else if (c < 256) out += '%' + ('0' + c.toString(16).toUpperCase()).slice(-2);
        else out += '%u' + ('000' + c.toString(16).toUpperCase()).slice(-4);
      }
      return out;
    };
  }
  if (typeof globalThis.unescape !== 'function') {
    globalThis.unescape = function(s) {
      s = String(s); var out = '';
      for (var i = 0; i < s.length; i++) {
        var ch = s.charAt(i);
        if (ch === '%' && s.charAt(i + 1) === 'u') { out += String.fromCharCode(parseInt(s.substr(i + 2, 4), 16)); i += 5; }
        else if (ch === '%') { out += String.fromCharCode(parseInt(s.substr(i + 1, 2), 16)); i += 2; }
        else out += ch;
      }
      return out;
    };
  }
  globalThis.queueMicrotask = function(callback) {
    if (typeof callback !== 'function') {
      throw new TypeError('queueMicrotask: callback is not callable');
    }
    var reportMicrotaskException = state.taskHooks[realm].__reportListenerException;
    Promise.resolve().then(function() {
      try { callback(); } catch (ex) { reportMicrotaskException(ex); }
    });
  };
})();
"#;

const EVENT_TARGET_BOOTSTRAP: &str = concat!(
    include_str!("event_target.js"),
    include_str!("event_exceptions.js"),
);

fn js_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn trace_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<String, E::Error> {
    let value = cx.arg(i);
    cx.value_to_string(&value)
}

struct TraceProtocol;
impl<E: ScriptEngine> NativeFn<E> for TraceProtocol {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let boundary = trace_arg::<E>(cx, 0)?;
        let phase = trace_arg::<E>(cx, 1)?;
        let detail = trace_arg::<E>(cx, 2)?;
        if let Some(data) = cx.host_data() {
            if let Some(host) = data.downcast_ref::<RefCell<HostState>>() {
                let event = PendingTraceEvent {
                    boundary,
                    phase,
                    detail: if detail == "undefined" {
                        None
                    } else {
                        Some(detail)
                    },
                };
                let agent = host.borrow().agent.upgrade();
                if let Some(agent) = agent {
                    agent.borrow_mut().pending_trace.push(event);
                } else {
                    host.borrow_mut().pending_trace.push(event);
                }
            }
        }
        Ok(cx.undefined())
    }
}

fn scroll_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<f64, E::Error> {
    let v = cx.arg(i);
    let s = cx.value_to_string(&v)?;
    Ok(s.trim().parse::<f64>().unwrap_or(0.0))
}

fn read_scroll<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> (f32, f32) {
    cx.host_data()
        .and_then(|d| {
            d.downcast_ref::<RefCell<HostState>>().map(|h| {
                let (geometry, deferred) = {
                    let h = h.borrow();
                    (h.geometry.clone(), h.viewport_scroll)
                };
                geometry.map_or(deferred, |g| g.viewport_scroll())
            })
        })
        .unwrap_or((0.0, 0.0))
}

fn write_scroll<E: ScriptEngine>(cx: &mut E::CallCx<'_>, scroll: (f32, f32)) {
    if let Some(data) = cx.host_data() {
        if let Some(host) = data.downcast_ref::<RefCell<HostState>>() {
            let geometry = host.borrow().geometry.clone();
            let scroll = geometry.map_or(scroll, |g| g.set_viewport_scroll(scroll.0, scroll.1));
            let mut host = host.borrow_mut();
            host.viewport_scroll = scroll;
            host.scroll_into_view = None;
            host.focus_to_show = None;
        }
    }
}

struct ScrollTo;
impl<E: ScriptEngine> NativeFn<E> for ScrollTo {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let x = scroll_arg::<E>(cx, 0)? as f32;
        let y = scroll_arg::<E>(cx, 1)? as f32;
        write_scroll::<E>(cx, (x, y));
        Ok(cx.undefined())
    }
}

struct ScrollBy;
impl<E: ScriptEngine> NativeFn<E> for ScrollBy {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let dx = scroll_arg::<E>(cx, 0)? as f32;
        let dy = scroll_arg::<E>(cx, 1)? as f32;
        let (x, y) = read_scroll::<E>(cx);
        write_scroll::<E>(cx, (x + dx, y + dy));
        Ok(cx.undefined())
    }
}

struct ScrollX;
impl<E: ScriptEngine> NativeFn<E> for ScrollX {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let x = read_scroll::<E>(cx).0;
        cx.make_string(&x.to_string())
    }
}

struct ScrollY;
impl<E: ScriptEngine> NativeFn<E> for ScrollY {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let y = read_scroll::<E>(cx).1;
        cx.make_string(&y.to_string())
    }
}

fn read_viewport_size<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> (f32, f32) {
    cx.host_data()
        .and_then(|d| {
            d.downcast_ref::<RefCell<HostState>>()
                .map(|h| h.borrow().viewport_size)
        })
        .unwrap_or((0.0, 0.0))
}

struct InnerWidth;
impl<E: ScriptEngine> NativeFn<E> for InnerWidth {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let w = read_viewport_size::<E>(cx).0;
        cx.make_string(&w.to_string())
    }
}

struct InnerHeight;
impl<E: ScriptEngine> NativeFn<E> for InnerHeight {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let h = read_viewport_size::<E>(cx).1;
        cx.make_string(&h.to_string())
    }
}

const VIEWPORT_BOOTSTRAP: &str = r#"
(function() {
  function def(name, fn) {
    Object.defineProperty(globalThis, name, { configurable: true, get: fn });
  }
  def('innerWidth', function() { return Number(__innerWidth()); });
  def('innerHeight', function() { return Number(__innerHeight()); });
  def('outerWidth', function() { return Number(__outerWidth()); });
  def('outerHeight', function() { return Number(__outerHeight()); });
  def('devicePixelRatio', function() { return Number(__devicePixelRatio()); });
  function Screen() { throw new TypeError('Illegal constructor'); }
  var screen = Object.create(Screen.prototype);
  function measure(names, read) {
    names.forEach(function(name) {
      Object.defineProperty(Screen.prototype, name, { configurable: true, enumerable: true, get: function() {
        if (this !== screen) throw new TypeError('Illegal invocation');
        return read();
      } });
    });
  }
  measure(['width', 'availWidth'], function() { return Number(__screenWidth()); });
  measure(['height', 'availHeight'], function() { return Number(__screenHeight()); });
  measure(['colorDepth', 'pixelDepth'], function() { return 24; });
  Object.defineProperty(Screen.prototype, Symbol.toStringTag, { value: 'Screen', configurable: true });
  Object.defineProperty(globalThis, 'Screen', { value: Screen, configurable: true, writable: true });
  Object.defineProperty(globalThis, 'screen', {
    configurable: true, enumerable: true,
    get: function() { return screen; },
    set: function(value) {
      Object.defineProperty(globalThis, 'screen', { value: value, configurable: true, enumerable: true, writable: true });
    }
  });
})();
"#;

const SCROLL_BOOTSTRAP: &str = r#"
(function() {
  function coords(a, b) {
    if (a && typeof a === 'object') { return [a.left || 0, a.top || 0]; }
    return [a || 0, b || 0];
  }
  globalThis.scroll = function(a, b) { var c = coords(a, b); __scrollTo(c[0], c[1]); };
  globalThis.scrollTo = function(a, b) { var c = coords(a, b); __scrollTo(c[0], c[1]); };
  globalThis.scrollBy = function(a, b) { var c = coords(a, b); __scrollBy(c[0], c[1]); };
  function getter(name, fn) {
    Object.defineProperty(globalThis, name, { configurable: true, get: fn });
  }
  getter('scrollX', function() { return Number(__scrollX()); });
  getter('scrollY', function() { return Number(__scrollY()); });
  getter('pageXOffset', function() { return Number(__scrollX()); });
  getter('pageYOffset', function() { return Number(__scrollY()); });
})();
"#;

const SHELL_GLOBALS_BOOTSTRAP: &str = r#"
(function() {
  globalThis.parent = globalThis;
  globalThis.top = globalThis;
  globalThis.opener = null;
  var rectSlots = new WeakMap();
  if (globalThis.__agentTimers) globalThis.__agentTimers.rectSlots = rectSlots;
  function rectSlot(object) {
    var slot = rectSlots.get(object);
    if (!slot) throw new TypeError('Illegal invocation');
    return slot;
  }
  function rectNumber(value) { return value === undefined ? 0 : Number(value); }
  function DOMRectReadOnly(x, y, width, height) {
    if (!(this instanceof DOMRectReadOnly)) {
      throw new TypeError("Failed to construct 'DOMRectReadOnly': Please use the 'new' operator");
    }
    rectSlots.set(this, [rectNumber(x), rectNumber(y), rectNumber(width), rectNumber(height)]);
  }
  function DOMRect(x, y, width, height) {
    if (!(this instanceof DOMRect)) {
      throw new TypeError("Failed to construct 'DOMRect': Please use the 'new' operator");
    }
    rectSlots.set(this, [rectNumber(x), rectNumber(y), rectNumber(width), rectNumber(height)]);
  }
  DOMRect.prototype = Object.create(DOMRectReadOnly.prototype);
  Object.defineProperty(DOMRect.prototype, 'constructor', { configurable: true, writable: true, value: DOMRect });
  Object.setPrototypeOf(DOMRect, DOMRectReadOnly);
  ['x', 'y', 'width', 'height'].forEach(function(name, index) {
    Object.defineProperty(DOMRectReadOnly.prototype, name, {
      configurable: true, enumerable: true,
      get: function() { return rectSlot(this)[index]; }
    });
    Object.defineProperty(DOMRect.prototype, name, {
      configurable: true, enumerable: true,
      get: function() { return rectSlot(this)[index]; },
      set: function(value) { rectSlot(this)[index] = Number(value); }
    });
  });
  var rectEdges = {
    top: function(s) { return Math.min(s[1], s[1] + s[3]); },
    right: function(s) { return Math.max(s[0], s[0] + s[2]); },
    bottom: function(s) { return Math.max(s[1], s[1] + s[3]); },
    left: function(s) { return Math.min(s[0], s[0] + s[2]); }
  };
  Object.keys(rectEdges).forEach(function(name) {
    Object.defineProperty(DOMRectReadOnly.prototype, name, {
      configurable: true, enumerable: true,
      get: function() { return rectEdges[name](rectSlot(this)); }
    });
  });
  Object.defineProperty(DOMRectReadOnly.prototype, 'toJSON', {
    configurable: true, writable: true, enumerable: true,
    value: function toJSON() {
      var s = rectSlot(this);
      return { x: s[0], y: s[1], width: s[2], height: s[3], top: rectEdges.top(s),
               right: rectEdges.right(s), bottom: rectEdges.bottom(s), left: rectEdges.left(s) };
    }
  });
  function rectFrom(Ctor) {
    return function fromRect(other) {
      other = other === undefined || other === null ? {} : other;
      return new Ctor(other.x, other.y, other.width, other.height);
    };
  }
  Object.defineProperty(DOMRectReadOnly, 'fromRect', { configurable: true, writable: true, enumerable: true, value: rectFrom(DOMRectReadOnly) });
  Object.defineProperty(DOMRect, 'fromRect', { configurable: true, writable: true, enumerable: true, value: rectFrom(DOMRect) });
  Object.defineProperty(DOMRectReadOnly.prototype, Symbol.toStringTag, { configurable: true, value: 'DOMRectReadOnly' });
  Object.defineProperty(DOMRect.prototype, Symbol.toStringTag, { configurable: true, value: 'DOMRect' });
  globalThis.DOMRectReadOnly = DOMRectReadOnly;
  globalThis.DOMRect = DOMRect;

  function WindowControlsOverlay() {
    EventTarget.call(this);
  }
  WindowControlsOverlay.prototype = Object.create(EventTarget.prototype);
  WindowControlsOverlay.prototype.constructor = WindowControlsOverlay;
  WindowControlsOverlay.prototype.ongeometrychange = null;
  Object.defineProperty(WindowControlsOverlay.prototype, 'visible', {
    configurable: true,
    enumerable: true,
    get: function() { return false; }
  });
  WindowControlsOverlay.prototype.getTitlebarAreaRect = function() {
    return new DOMRect(0, 0, 0, 0);
  };
  globalThis.WindowControlsOverlay = WindowControlsOverlay;
  var windowControlsOverlay = new WindowControlsOverlay();
  if (globalThis.Navigator) {
    Object.defineProperty(Navigator.prototype, 'windowControlsOverlay', {
      configurable: true,
      enumerable: true,
      get: function() { return windowControlsOverlay; }
    });
  }

  var rafCreate = Object.create;
  var rafApply = Reflect.apply;
  var rafNumber = Number;
  var rafTrace = globalThis.__traceProtocol;
  var rafState = globalThis.__agentTimers;
  if (!rafState.animationContexts) {
    rafState.animationContexts = rafCreate(null);
    rafState.animationContexts.length = 0;
  }
  var rafContext = rafCreate(null);
  rafContext.callbacks = rafCreate(null);
  rafContext.id = 0;
  rafContext.realm = globalThis.__realmId || 0;
  rafContext.global = globalThis;
  rafContext.time = globalThis.__realmClock.at;
  rafState.animationContexts[rafState.animationContexts.length++] = rafContext;
  if (rafState.animationPass === undefined) rafState.animationPass = null;
  if (rafState.cancelRealm === undefined) {
    var cancelTimers = rafState.timers;
    var cancelSplice = Array.prototype.splice;
    rafState.cancelRealm = function(id) {
      var target = rafNumber(id);
      var webglLives = rafState.webglRealmLifetimes;
      if (webglLives && webglLives[target]) {
        webglLives[target].current.live = false;
        webglLives[target].closed = true;
        delete webglLives[target];
      }
      for (var t = cancelTimers.length - 1; t >= 0; t--) {
        if (cancelTimers[t].realm === target) rafApply(cancelSplice, cancelTimers, [t, 1]);
      }
      if (rafState.taskHooks) delete rafState.taskHooks[target];
      delete rafState.eventTask; delete rafState.eventHasListeners; delete rafState.reportException;
      delete rafState.geometry; delete rafState.makeStringList;
      var contexts = rafState.animationContexts;
      for (var c = contexts.length - 1; c >= 0; c--) {
        if (contexts[c].realm !== target) continue;
        for (var m = c; m < contexts.length - 1; m++) contexts[m] = contexts[m + 1];
        delete contexts[contexts.length - 1];
        contexts.length--;
      }
      rafState.animationPass = null;
    };
  }
  globalThis.requestAnimationFrame = function(callback) {
    if (typeof callback !== 'function') {
      throw new TypeError('requestAnimationFrame: callback is not callable');
    }
    var handle = ++rafContext.id;
    rafContext.callbacks[handle] = callback;
    return handle;
  };
  globalThis.cancelAnimationFrame = function(handle) {
    delete rafContext.callbacks[handle];
  };
  globalThis.__runOneAnimationFrameCallback = function(now) {
    now = rafNumber(now);
    if (rafState.animationPass === null) {
      var pass = rafCreate(null);
      pass.length = rafState.animationContexts.length;
      pass.index = 0;
      for (var i = 0; i < pass.length; i++) {
        var next = rafCreate(null);
        next.context = rafState.animationContexts[i];
        next.handles = null;
        pass[i] = next;
      }
      rafState.animationPass = pass;
    }
    var pass = rafState.animationPass;
    while (pass.index < pass.length) {
      var entry = pass[pass.index];
      var context = entry.context;
      if (entry.handles === null) {
        entry.handles = rafCreate(null);
        entry.handles.length = 0;
        entry.handles.index = 0;
        for (var key in context.callbacks) entry.handles[entry.handles.length++] = key;
      }
      while (entry.handles.index < entry.handles.length) {
        var handle = entry.handles[entry.handles.index++];
        if (!(handle in context.callbacks)) continue;
        var callback = context.callbacks[handle];
        delete context.callbacks[handle];
        rafTrace('animation_frame_realm', 'performed', 'realm=' + context.realm + ';handle=' + handle);
        var reportFrameException = rafState.taskHooks[context.realm].__reportTaskException;
        try { rafApply(callback, context.global, [context.time(now)]); }
        catch (ex) { reportFrameException(ex); }
        return 1;
      }
      pass.index++;
    }
    rafState.animationPass = null;
    return 0;
  };
  globalThis.__hasAnimationFrameCallbacks = function() {
    for (var i = 0; i < rafState.animationContexts.length; i++) {
      for (var handle in rafState.animationContexts[i].callbacks) return true;
    }
    return false;
  };
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boa_installs_private_sinks_without_evaluating_a_descriptor() {
        use script_engine_boa::BoaEngine;

        const PREPARE: &str = r#"
            Object.defineProperty(globalThis, '__domRegisterHooks', {
                value: 0, enumerable: true, configurable: true
            });
            Object.defineProperty(globalThis, '__formFileAllocate', {value: 1});
            Object.defineProperty = function() { throw new Error('unexpected descriptor script'); };
        "#;
        const CHECK: &str = r#"
            (function() {
                var d = Object.getOwnPropertyDescriptor(globalThis, '__domRegisterHooks');
                return d.value === __domRegisterHooks && d.value.length === 1 &&
                    d.value() === 'sink' && d.writable && !d.enumerable && d.configurable &&
                    __formFileAllocate === 1 && delete globalThis.__domRegisterHooks &&
                    !Object.hasOwn(globalThis, '__domRegisterHooks');
            })()
        "#;

        struct Sink;
        impl<E: ScriptEngine> NativeFn<E> for Sink {
            fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
                cx.make_string("sink")
            }
        }

        fn install<E: ScriptEngine>(surface: &mut Surface<'_, '_, E>) {
            surface
                .set_function::<Sink>("__domRegisterHooks", 1)
                .expect("private sink should bypass the descriptor script");
            assert!(
                surface
                    .set_function::<Sink>("__formFileAllocate", 1)
                    .is_err()
            );
        }

        struct InstallFromCall;
        impl<E: ScriptEngine> NativeFn<E> for InstallFromCall {
            fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
                install(&mut Surface::<E>::Callback(cx));
                Ok(cx.undefined())
            }
        }

        let mut engine = BoaEngine::new().unwrap();
        let child = engine.create_realm().unwrap();
        for realm in [MAIN_REALM, child] {
            let mut surface = Surface::Engine {
                engine: &mut engine,
                realm,
            };
            surface.eval(PREPARE).unwrap();
            install(&mut surface);
            assert_eq!(surface.eval(CHECK).unwrap().as_boolean(), Some(true));
        }

        let callback_realm = engine.create_realm().unwrap();
        engine
            .set_function_in_realm::<InstallFromCall>(callback_realm, "setup", 0)
            .unwrap();
        engine.eval_in_realm(callback_realm, PREPARE).unwrap();
        engine.eval_in_realm(callback_realm, "setup()").unwrap();
        assert_eq!(
            engine
                .eval_in_realm(callback_realm, CHECK)
                .unwrap()
                .as_boolean(),
            Some(true)
        );
    }

    fn malformed_task_boolean_is_error<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        let malformed = rt.eval("({toString(){throw new Error('bad conversion')}})")
            .expect("object");
        assert!(rt.task_boolean(&malformed).is_err());
        let unexpected = rt.eval("'unexpected'").expect("string");
        assert!(rt.task_boolean(&unexpected).is_err());
    }

    #[test]
    fn malformed_task_boolean_on_boa() {
        malformed_task_boolean_is_error::<script_engine_boa::BoaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn malformed_task_boolean_on_nova() {
        malformed_task_boolean_is_error::<script_engine_nova::NovaEngine>();
    }

    fn host_surface_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.eval("if (self !== globalThis || window !== globalThis) throw new Error('alias')")
            .expect("aliases");

        rt.eval("console.log('one'); console.log('two'); console.error('three');")
            .expect("console");

        assert_eq!(rt.host().borrow().console, vec!["one", "two", "three"]);
    }

    fn window_controls_overlay_hidden_context_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            "var wco = navigator.windowControlsOverlay; \
             var rect = wco.getTitlebarAreaRect(); \
             console.log(String(wco === navigator.windowControlsOverlay)); \
             console.log(String(wco.visible)); \
             console.log(String(rect instanceof DOMRect)); \
             console.log([rect.x, rect.y, rect.width, rect.height].join(',')); \
             console.log(String('ongeometrychange' in wco));",
        )
        .expect("window controls overlay");
        assert_eq!(
            rt.host().borrow().console,
            vec!["true", "false", "true", "0,0,0,0", "true"]
        );
    }

    fn event_loop_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.eval(
            "setTimeout(function(){ console.log('a'); }, 10);\
             setTimeout(function(){ console.log('b'); }, 0);\
             setTimeout(function(){ console.log('c'); }, 0);\
             var id = setTimeout(function(){ console.log('canceled'); }, 0);\
             clearTimeout(id);",
        )
        .expect("schedule");

        assert!(rt.host().borrow().console.is_empty());

        rt.run_event_loop(100).expect("drain");
        assert_eq!(rt.host().borrow().console, vec!["b", "c", "a"]);

        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval("var n = 0; setInterval(function(){ n++; console.log('tick'); }, 0);")
            .expect("interval");
        rt.run_event_loop(3).expect("drain capped");
        assert_eq!(rt.host().borrow().console, vec!["tick", "tick", "tick"]);
    }

    fn event_target_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.eval(
            "function onX(e){ console.log('x:' + e.type); }\
             self.addEventListener('x', onX);\
             self.addEventListener('x', function(){ console.log('x2'); });\
             window.dispatchEvent(new Event('x'));\
             self.removeEventListener('x', onX);\
             self.dispatchEvent(new Event('x'));",
        )
        .expect("events");

        assert_eq!(rt.host().borrow().console, vec!["x:x", "x2", "x2"]);

        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            "self.addEventListener('y', function(e){ e.preventDefault(); });\
             var e = new Event('y', { cancelable: true });\
             console.log(String(self.dispatchEvent(e)));\
             console.log(String(self.dispatchEvent(new Event('z'))));",
        )
        .expect("cancel");
        assert_eq!(rt.host().borrow().console, vec!["false", "true"]);
    }

    fn microtasks_work<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.eval(
            "Promise.resolve('v').then(function(v){ console.log('then:' + v); });\
             Promise.resolve().then(function(){ console.log('a'); }).then(function(){ console.log('b'); });",
        )
        .expect("promise script");

        assert!(rt.host().borrow().console.is_empty());

        rt.run_microtasks();
        assert_eq!(rt.host().borrow().console, vec!["then:v", "a", "b"]);

        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval("setTimeout(function(){ Promise.resolve().then(function(){ console.log('timer-microtask'); }); }, 0);")
            .expect("timer script");
        rt.run_event_loop(10).expect("loop");
        assert_eq!(rt.host().borrow().console, vec!["timer-microtask"]);
    }

    fn per_timer_microtask_checkpoint_works<E: ScriptEngine>() {
        let script = "setTimeout(function(){ \
                          console.log('first'); \
                          Promise.resolve().then(function(){ console.log('micro'); }); \
                      }, 0); \
                      setTimeout(function(){ console.log('second'); }, 0);";

        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(script).expect("schedule");
        rt.run_event_loop(10).expect("loop");
        assert_eq!(rt.host().borrow().console, vec!["first", "micro", "second"]);

        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(script).expect("schedule");
        assert_eq!(rt.run_timers(10, 0.0).unwrap(), 2);
        assert_eq!(rt.host().borrow().console, vec!["first", "micro", "second"]);
    }

    fn match_media_change_events_work<E: ScriptEngine>() {
        use std::cell::Cell;
        use std::rc::Rc;

        struct FlipHandler {
            on: Rc<Cell<bool>>,
        }
        impl MediaQueryHandler for FlipHandler {
            fn evaluate(&self, query: &str) -> (String, bool) {
                (query.to_string(), self.on.get())
            }
        }

        let flag = Rc::new(Cell::new(false));
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_media_query_handler(Box::new(FlipHandler { on: flag.clone() }));
        rt.eval(
            "globalThis.__seen = []; \
             var mql = matchMedia('(min-width: 500px)'); \
             mql.addEventListener('change', function(e){ __seen.push('c:' + e.matches); }); \
             console.log('init:' + mql.matches);",
        )
        .expect("setup");
        let last = |rt: &Runtime<E>| {
            rt.host()
                .borrow()
                .console
                .last()
                .cloned()
                .unwrap_or_default()
        };
        assert_eq!(last(&rt), "init:false");

        flag.set(true);
        rt.notify_media_features_changed().expect("notify");
        rt.eval("console.log('after:' + mql.matches + '|' + __seen.join(','));")
            .expect("read");
        assert_eq!(last(&rt), "after:true|c:true");

        rt.notify_media_features_changed().expect("notify2");
        rt.eval("console.log('again:' + __seen.join(','));")
            .expect("read2");
        assert_eq!(last(&rt), "again:c:true");

        flag.set(false);
        rt.notify_media_features_changed().expect("notify3");
        rt.eval("console.log('final:' + mql.matches + '|' + __seen.join(','));")
            .expect("read3");
        assert_eq!(last(&rt), "final:false|c:true,c:false");
    }

    fn animation_frame_callbacks_work<E: ScriptEngine>() {
        let script = "var c3; \
                      requestAnimationFrame(function(now){ \
                          console.log('one@' + now); \
                          Promise.resolve().then(function(){ console.log('micro'); }); \
                          cancelAnimationFrame(c3); \
                          requestAnimationFrame(function(){ console.log('next'); }); \
                      }); \
                      requestAnimationFrame(function(){ console.log('two'); }); \
                      c3 = requestAnimationFrame(function(){ console.log('canceled'); });";

        let clock = SharedClock::from_reader(0.0, || 0.0);
        let mut rt = Runtime::<E>::with_clock(clock).expect("runtime");
        rt.eval(script).expect("schedule");
        assert!(rt.has_animation_frame_callbacks().unwrap());

        assert_eq!(rt.run_animation_frame_callbacks(16.0).expect("frame 1"), 2);
        assert_eq!(rt.host().borrow().console, vec!["one@16", "micro", "two"]);
        assert!(rt.has_animation_frame_callbacks().unwrap());

        assert_eq!(rt.run_animation_frame_callbacks(32.0).expect("frame 2"), 1);
        assert_eq!(
            rt.host().borrow().console,
            vec!["one@16", "micro", "two", "next"]
        );

        assert!(!rt.has_animation_frame_callbacks().unwrap());
        assert_eq!(rt.run_animation_frame_callbacks(48.0).expect("frame 3"), 0);
    }

    fn scheduler_trace_ndjson_works<E: ScriptEngine>() {
        let script = "setTimeout(function(){ \
                          Promise.resolve().then(function(){ console.log('micro'); }); \
                      }, 0);";
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.eval(script).expect("schedule");
        rt.run_event_loop(10).expect("loop");
        let document = rt.host().borrow().dom.document().raw();
        let _ = rt.dispatch_event(document, "click").expect("dispatch");

        rt.eval(script).expect("reschedule");
        assert_eq!(rt.run_timers(10, 0.0).unwrap(), 1);

        let trace = rt.scheduler_trace();
        assert!(
            trace.windows(2).all(|w| w[0].seq + 1 == w[1].seq),
            "trace seqs must be contiguous: {trace:?}"
        );
        for (boundary, phase) in [
            ("eval", "start"),
            ("eval", "end"),
            ("dispatch_event", "start"),
            ("dispatch_event", "end"),
            ("run_event_loop", "start"),
            ("run_event_loop", "end"),
            ("run_timers", "start"),
            ("run_timers", "end"),
            ("timer_task", "performed"),
            ("pump_microtasks", "start"),
            ("pump_microtasks", "end"),
        ] {
            assert!(
                trace
                    .iter()
                    .any(|event| event.boundary == boundary && event.phase == phase),
                "missing {boundary}/{phase} in {trace:?}"
            );
        }

        let ndjson = rt.scheduler_trace_ndjson();
        assert!(
            ndjson
                .lines()
                .any(|line| line.contains(r#""boundary":"run_timers""#)),
            "run_timers boundary missing from NDJSON: {ndjson}"
        );
        assert!(
            ndjson.lines().all(|line| line.starts_with("{\"seq\":")),
            "each line is one trace object: {ndjson}"
        );
    }

    fn post_message_trace_ndjson_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.eval(
            "self.addEventListener('message', function(e){ console.log('msg:' + e.data); });\
             self.postMessage('hi');",
        )
        .expect("postMessage script");

        assert!(rt.host().borrow().console.is_empty(), "delivery is async");
        rt.run_event_loop(10).expect("loop");
        assert_eq!(rt.host().borrow().console, vec!["msg:hi"]);

        let trace = rt.scheduler_trace();
        let enqueue_idx = trace
            .iter()
            .position(|event| event.boundary == "post_message" && event.phase == "enqueue")
            .expect("postMessage enqueue trace");
        let deliver_idx = trace
            .iter()
            .position(|event| event.boundary == "post_message" && event.phase == "deliver")
            .expect("postMessage deliver trace");
        let loop_start_idx = trace
            .iter()
            .position(|event| event.boundary == "run_event_loop" && event.phase == "start")
            .expect("run_event_loop start");
        let loop_end_idx = trace
            .iter()
            .position(|event| event.boundary == "run_event_loop" && event.phase == "end")
            .expect("run_event_loop end");
        let timer_idx = trace
            .iter()
            .position(|event| event.boundary == "timer_task" && event.phase == "performed")
            .expect("timer task");

        assert!(
            enqueue_idx < deliver_idx,
            "delivery must follow enqueue: {trace:?}"
        );
        assert!(
            loop_start_idx < deliver_idx && deliver_idx < timer_idx && timer_idx < loop_end_idx,
            "delivery must happen during the later event-loop task: {trace:?}"
        );

        let enqueue = &trace[enqueue_idx];
        let deliver = &trace[deliver_idx];
        assert_eq!(
            enqueue.detail, deliver.detail,
            "enqueue and deliver must carry the same message id: {trace:?}"
        );

        let ndjson = rt.scheduler_trace_ndjson();
        assert!(
            ndjson
                .lines()
                .any(|line| line.contains(r#""boundary":"post_message""#)
                    && line.contains(r#""phase":"deliver""#)),
            "postMessage delivery missing from NDJSON: {ndjson}"
        );
    }

    #[test]
    fn host_surface_on_boa() {
        host_surface_works::<script_engine_boa::BoaEngine>();
    }

    fn window_scroll_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.host().borrow_mut().viewport_scroll = (0.0, 120.0);
        rt.eval("console.log((window.scrollX === 0) + ',' + (window.scrollY === 120));")
            .expect("read scroll");
        assert_eq!(rt.host().borrow().console, vec!["true,true"]);

        rt.eval("window.scrollTo(0, 500); window.scrollBy(0, 50);")
            .expect("set scroll");
        assert_eq!(rt.host().borrow().viewport_scroll, (0.0, 550.0));

        rt.eval("window.scrollTo({ left: 10, top: 700 });")
            .expect("scroll options");
        assert_eq!(rt.host().borrow().viewport_scroll, (10.0, 700.0));
    }

    #[test]
    fn window_scroll_on_boa() {
        window_scroll_works::<script_engine_boa::BoaEngine>();
    }

    fn scroll_into_view_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        let src = genet_static_dom::StaticDocument::parse(
            "<html><body><div id=\"a\"></div><div id=\"b\"></div></body></html>",
        );
        rt.load_dom(&src);

        assert!(rt.host().borrow().scroll_into_view.is_none());

        rt.eval("document.getElementById('a').scrollIntoView();")
            .expect("scrollIntoView a");
        let a = rt.host().borrow().scroll_into_view.expect("a recorded");

        rt.eval("document.getElementById('b').scrollIntoView();")
            .expect("scrollIntoView b");
        let b = rt.host().borrow().scroll_into_view.expect("b recorded");
        assert_ne!(a, b, "scrollIntoView records the specific element");

        rt.eval("window.scrollTo(0, 0);").expect("scrollTo");
        assert!(
            rt.host().borrow().scroll_into_view.is_none(),
            "scrollTo clears the pending target"
        );
    }

    #[test]
    fn scroll_into_view_on_boa() {
        scroll_into_view_works::<script_engine_boa::BoaEngine>();
    }

    fn post_message_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.eval(
            "self.addEventListener('message', function(e){ console.log('msg:' + e.data); });\
             self.postMessage('hi');",
        )
        .expect("postMessage script");

        assert!(rt.host().borrow().console.is_empty(), "delivery is async");
        rt.run_event_loop(10).expect("loop");
        assert_eq!(rt.host().borrow().console, vec!["msg:hi"]);
    }

    #[test]
    fn microtasks_on_boa() {
        microtasks_work::<script_engine_boa::BoaEngine>();
    }

    fn event_handler_idl_attributes_work<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            r#"
            var h = document.createElement('html');
            var b = document.createElement('body');
            var d = document.createElement('div');
            b.appendChild(d); h.appendChild(b); document.appendChild(h);
            globalThis.__d = d;
            d.onclick = function(){ console.log('onclick'); };
            d.addEventListener('click', function(){ console.log('listener'); });
            document.body.onload = function(){ console.log('body.onload'); };
            console.log('has:' + ('onclick' in d) + ',' + (typeof window.onload));
            "#,
        )
        .expect("setup");

        rt.eval("window.dispatchEvent(new Event('load'));")
            .expect("dispatch load");
        rt.eval("__d.dispatchEvent(new Event('click', { bubbles: true }));")
            .expect("dispatch click");
        rt.eval(
            "__d.onclick = null;\
             __d.dispatchEvent(new Event('click', { bubbles: true }));",
        )
        .expect("null-out");

        assert_eq!(
            rt.host().borrow().console,
            vec![
                "has:true,function".to_string(),
                "body.onload".to_string(),
                "onclick".to_string(),
                "listener".to_string(),
                "listener".to_string(),
            ],
        );
    }

    #[test]
    fn event_handler_idl_attributes_on_boa() {
        event_handler_idl_attributes_work::<script_engine_boa::BoaEngine>();
    }

    fn typed_event_interfaces_work<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            r#"
            function chain(e, names) {
              return names.map(function(n){ return e instanceof globalThis[n]; }).join(',');
            }
            var t = new TouchEvent('touchstart', {
              cancelable: true, bubbles: true,
              changedTouches: [ new Touch({ identifier: 7, target: document, clientX: 30, clientY: 30 }) ],
            });
            console.log('touch:' + t.type + ',' + t.cancelable + ',' + t.bubbles
              + ',' + t.changedTouches.length + ',' + t.changedTouches[0].clientX
              + ',' + chain(t, ['TouchEvent','UIEvent','Event']));
            var w = new WheelEvent('wheel', { deltaX: 1, deltaY: -3, deltaMode: 1 });
            console.log('wheel:' + w.deltaX + ',' + w.deltaY + ',' + w.deltaMode
              + ',' + WheelEvent.DOM_DELTA_LINE
              + ',' + chain(w, ['WheelEvent','MouseEvent','UIEvent','Event']));
            var p = new PointerEvent('pointerdown', { pointerType: 'touch', pointerId: 5, isPrimary: true });
            console.log('pointer:' + p.pointerType + ',' + p.pointerId + ',' + p.isPrimary
              + ',' + chain(p, ['PointerEvent','MouseEvent','Event']));
            var k = new KeyboardEvent('keydown', { key: 'a', code: 'KeyA', ctrlKey: true });
            console.log('key:' + k.key + ',' + k.code + ',' + k.getModifierState('Control')
              + ',' + chain(k, ['KeyboardEvent','UIEvent','Event']));
            "#,
        )
        .expect("event interfaces");

        assert_eq!(
            rt.host().borrow().console,
            vec![
                "touch:touchstart,true,true,1,30,true,true,true".to_string(),
                "wheel:1,-3,1,1,true,true,true,true".to_string(),
                "pointer:touch,5,true,true,true,true".to_string(),
                "key:a,KeyA,true,true,true,true".to_string(),
            ],
        );
    }

    #[test]
    fn typed_event_interfaces_on_boa() {
        typed_event_interfaces_work::<script_engine_boa::BoaEngine>();
    }

    fn listener_exceptions_are_reported_not_propagated<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            r#"
            var h = document.createElement('html');
            var b = document.createElement('body');
            b.appendChild(document.createElement('div'));
            h.appendChild(b); document.appendChild(h);
            addEventListener('error', function(e){ console.log('reported:' + e.message); });
            var d = b.firstChild;
            d.addEventListener('click', function(){ throw new Error('boom'); });
            d.addEventListener('click', function(){ console.log('second listener still ran'); });
            "#,
        )
        .expect("setup");

        rt.eval("document.body.firstChild.dispatchEvent(new Event('click', { bubbles: true }));")
            .expect("dispatch must not propagate the listener's exception");

        let console = rt.host().borrow().console.clone();
        assert!(
            console.iter().any(|l| l == "second listener still ran"),
            "dispatch continues past a throwing listener: {console:?}"
        );
        assert!(
            console.iter().any(|l| l == "reported:boom"),
            "the exception is reported as an `error` event at the global: {console:?}"
        );
    }

    #[test]
    fn listener_exceptions_reported_on_boa() {
        listener_exceptions_are_reported_not_propagated::<script_engine_boa::BoaEngine>();
    }

    fn window_listeners_receive_bubbled_events<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            r#"
            var h = document.createElement('html');
            var b = document.createElement('body');
            var d = document.createElement('div');
            b.appendChild(d); h.appendChild(b); document.appendChild(h);
            window.addEventListener('click', function(e){
              console.log('window saw click, phase=' + e.eventPhase);
            });
            window.addEventListener('click', function(){ console.log('window capture'); }, { capture: true });
            window.addEventListener('ping', function(){ console.log('once'); }, { once: true });
            d.addEventListener('click', function(){ console.log('div'); });
            globalThis.__d = d;
            "#,
        )
        .expect("setup");

        rt.eval("__d.dispatchEvent(new Event('click', { bubbles: true }));")
            .expect("dispatch");
        rt.eval("__d.dispatchEvent(new Event('ping', { bubbles: true }));")
            .expect("ping 1");
        rt.eval("__d.dispatchEvent(new Event('ping', { bubbles: true }));")
            .expect("ping 2");

        assert_eq!(
            rt.host().borrow().console,
            vec![
                "window capture".to_string(),
                "div".to_string(),
                "window saw click, phase=3".to_string(),
                "once".to_string(),
            ],
        );
    }

    #[test]
    fn window_listeners_receive_bubbled_events_on_boa() {
        window_listeners_receive_bubbled_events::<script_engine_boa::BoaEngine>();
    }

    fn gc_tick_collects_unpinned_nodes<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        let base = rt.host().borrow().dom.live_node_count();

        rt.eval("globalThis.d = document.createElement('div');")
            .expect("create");
        rt.run_microtasks();
        assert_eq!(rt.host().borrow().dom.live_node_count(), base + 1);

        let (_, collected) = rt.collect_garbage();
        assert_eq!(collected, 0, "a pinned detached node is spared");
        assert_eq!(rt.host().borrow().dom.live_node_count(), base + 1);

        rt.host().borrow_mut().pins.clear();
        let (_, collected) = rt.collect_garbage();
        assert_eq!(collected, 1, "an unpinned detached node is reaped");
        assert_eq!(rt.host().borrow().dom.live_node_count(), base);
    }

    #[test]
    fn gc_tick_on_boa() {
        gc_tick_collects_unpinned_nodes::<script_engine_boa::BoaEngine>();
    }

    const TESTHARNESS_JS: &str =
        include_str!("../../tests/fixtures/wpt/tests/resources/testharness.js");

    fn testharness_loads<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(TESTHARNESS_JS).expect("testharness.js evaluates");
        rt.eval(
            "if (typeof test !== 'function') throw new Error('test missing');\
             if (typeof async_test !== 'function') throw new Error('async_test missing');\
             if (typeof promise_test !== 'function') throw new Error('promise_test missing');\
             if (typeof done !== 'function') throw new Error('done missing');",
        )
        .expect("testharness API present after load");
    }

    #[test]
    fn post_message_on_boa() {
        post_message_works::<script_engine_boa::BoaEngine>();
    }

    fn testharness_results<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        let results = rt
            .run_testharness(
                TESTHARNESS_JS,
                "test(function(){ assert_true(true); }, 'pass-test');\
                 test(function(){ assert_true(false, 'boom'); }, 'fail-test');",
            )
            .expect("run_testharness");

        assert_eq!(results.len(), 2, "two subtests reported: {results:?}");
        let pass = results
            .iter()
            .find(|r| r.name == "pass-test")
            .expect("pass-test present");
        let fail = results
            .iter()
            .find(|r| r.name == "fail-test")
            .expect("fail-test present");
        assert!(pass.passed(), "pass-test should PASS: {pass:?}");
        assert_eq!(fail.status, 1, "fail-test should FAIL: {fail:?}");
    }

    #[test]
    fn testharness_loads_on_boa() {
        testharness_loads::<script_engine_boa::BoaEngine>();
    }

    #[test]
    fn testharness_results_on_boa() {
        testharness_results::<script_engine_boa::BoaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn testharness_results_on_nova() {
        testharness_results::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn event_handler_idl_attributes_on_nova() {
        event_handler_idl_attributes_work::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn typed_event_interfaces_on_nova() {
        typed_event_interfaces_work::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn runtime_snapshot_clone_on_nova_preserves_js_and_resets_host_state() {
        let mut template = Runtime::<script_engine_nova::NovaEngine>::new().expect("runtime");
        template
            .eval(
                "var counter = 1; \
                 function bump() { counter += 1; return counter; } \
                 console.log('template');",
            )
            .expect("template script");

        let mut clone = template.snapshot_clone().expect("snapshot clone");
        clone
            .eval("console.log(String(bump()));")
            .expect("clone run");
        template
            .eval("console.log(String(counter));")
            .expect("template run");

        assert_eq!(clone.host().borrow().console, vec!["2"]);
        assert_eq!(template.host().borrow().console, vec!["template", "1"]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn runtime_snapshot_clone_preserves_explicit_worker_policy() {
        let mut template = Runtime::<script_engine_nova::NovaEngine>::new().expect("runtime");
        let policy = WorkerPolicy::TrustedCooperative {
            resource_timeout: std::time::Duration::from_millis(100),
            shutdown_grace: std::time::Duration::from_secs(2),
        };
        template.set_worker_policy(policy);
        let mut clone = template.snapshot_clone().expect("snapshot clone");
        assert_eq!(clone.host().borrow().worker_policy, policy);
        let value = clone.eval("(function() { try { new Worker('missing.js'); return 'started'; } catch (e) { return e.name; } })()")
            .expect("worker construction check");
        assert_eq!(clone.value_to_string(&value).unwrap(), "started");
        let _ = clone.shutdown_workers();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn runtime_snapshot_clone_on_nova_restores_private_dom_hooks() {
        let mut template = Runtime::<script_engine_nova::NovaEngine>::new().expect("runtime");
        template.eval("var templateMarker = 41;").unwrap();
        let mut clone = template.snapshot_clone().expect("snapshot clone");
        drop(template);
        clone
            .eval(
                r#"
            if (templateMarker !== 41) throw new Error('snapshot reset JS state');
            var node = document.createElement('div'); node.marker='retained';
            node.textContent='abcd';
            var text=node.firstChild, range=document.createRange(), records=[];
            range.setStart(text,1); range.setEnd(text,3);
            var observer=new MutationObserver(function(batch){records.push(batch[0]);});
            observer.observe(text,{characterData:true,characterDataOldValue:true});
            text.insertData(0,'X');
            if (range.startOffset !== 2 || range.endOffset !== 4 || range.toString() !== 'bc')
                throw new Error('restored range hooks inactive');
        "#,
            )
            .unwrap();
        clone.run_microtasks();
        clone.eval(r#"
            if (records.length !== 1 || records[0].target !== text || records[0].oldValue !== 'abcd')
                throw new Error('restored observer hooks inactive');
            observer.disconnect(); observer=null; records=[]; range=null;
            var held=text; text=null;
            var rootId=__nodeRawId(node.__ref); node=null;
        "#).unwrap();
        let id = {
            let value = clone.eval("rootId").unwrap();
            NodeId::from_raw(
                clone
                    .value_to_string(&value)
                    .unwrap()
                    .parse::<u64>()
                    .unwrap(),
            )
        };
        for _ in 0..3 {
            clone.collect_garbage();
        }
        clone.eval("if (held.parentNode.marker !== 'retained') throw new Error('restored GC groups inactive'); held=null;").unwrap();
        for _ in 0..8 {
            clone.collect_garbage();
            if !clone.host().borrow().dom.is_live(id) {
                break;
            }
        }
        assert!(
            !clone.host().borrow().dom.is_live(id),
            "snapshot clone leaked detached group"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn testharness_loads_on_nova() {
        testharness_loads::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn post_message_on_nova() {
        post_message_works::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn microtasks_on_nova() {
        microtasks_work::<script_engine_nova::NovaEngine>();
    }

    #[test]
    fn per_timer_microtask_checkpoint_on_boa() {
        per_timer_microtask_checkpoint_works::<script_engine_boa::BoaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn per_timer_microtask_checkpoint_on_nova() {
        per_timer_microtask_checkpoint_works::<script_engine_nova::NovaEngine>();
    }

    #[test]
    fn animation_frame_callbacks_on_boa() {
        animation_frame_callbacks_work::<script_engine_boa::BoaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn animation_frame_callbacks_on_nova() {
        animation_frame_callbacks_work::<script_engine_nova::NovaEngine>();
    }

    #[test]
    fn match_media_change_events_on_boa() {
        match_media_change_events_work::<script_engine_boa::BoaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn match_media_change_events_on_nova() {
        match_media_change_events_work::<script_engine_nova::NovaEngine>();
    }

    #[test]
    fn scheduler_trace_ndjson_on_boa() {
        scheduler_trace_ndjson_works::<script_engine_boa::BoaEngine>();
    }

    #[test]
    fn post_message_trace_ndjson_on_boa() {
        post_message_trace_ndjson_works::<script_engine_boa::BoaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scheduler_trace_ndjson_on_nova() {
        scheduler_trace_ndjson_works::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn post_message_trace_ndjson_on_nova() {
        post_message_trace_ndjson_works::<script_engine_nova::NovaEngine>();
    }

    #[test]
    fn event_loop_on_boa() {
        event_loop_works::<script_engine_boa::BoaEngine>();
    }

    #[test]
    fn event_target_on_boa() {
        event_target_works::<script_engine_boa::BoaEngine>();
    }

    #[test]
    fn window_controls_overlay_hidden_context_on_boa() {
        window_controls_overlay_hidden_context_works::<script_engine_boa::BoaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn host_surface_on_nova() {
        host_surface_works::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn event_loop_on_nova() {
        event_loop_works::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn event_target_on_nova() {
        event_target_works::<script_engine_nova::NovaEngine>();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn window_controls_overlay_hidden_context_on_nova() {
        window_controls_overlay_hidden_context_works::<script_engine_nova::NovaEngine>();
    }
}
