// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Browser host surface for genet's scripted tier (the plan's Layer 1).
//!
//! Built ON the engine-neutral [`script_engine_api`] VM primitives
//! (`set_global` / `set_function` / host data), generic over the backend. The
//! "browser-ish" concepts — global scope (`self` / `window`), `console`, and
//! later the event loop, `EventTarget`, and `document` — are assembled here, not
//! in `script-engine-api`. If `document` or a timer ever appears in the VM trait,
//! the layering has failed.
//!
//! Present: aggregated [`HostState`] (the engine's single host-data slot) for
//! native sinks; global aliases (`self` / `window`); `console`; a cooperative
//! **event loop** (`setTimeout` / `setInterval` / `clear*`, drained by
//! [`Runtime::run_event_loop`]); **EventTarget** / `Event` (`addEventListener` /
//! `removeEventListener` / `dispatchEvent`); and the **`document` / `Node`
//! construction surface** (the `dom` module) — `createElement`, `createTextNode`,
//! `appendChild`, `setAttribute`, `textContent` (setter), `getElementById` —
//! bound to a [`genet_scripted_dom::ScriptedDom`] in host state. The event loop,
//! EventTarget, and DOM wrappers are JS bootstraps composed on the engine
//! primitives (the rakers lesson); the DOM mutators are native sinks reached the
//! same way as `console`. The only VM-trait growth needed was
//! `CallCx::make_reflector` (mint an outgoing node), added alongside the existing
//! `reflector_data` (recover an incoming one).
//!
//! Present: global scope (`self` / `window`), `console`, the event loop
//! (`setTimeout` / `setInterval`, drained by `run_event_loop` with microtask
//! checkpoints), global + node-level `EventTarget` with tree propagation,
//! `postMessage`, the `document` / `Node` surface, and a `testharness.js` results
//! bridge ([`Runtime::run_testharness`]). See
//! `design_docs/archive_docs/2026-12-07/2026-05-26_pluggable_engines_testharness_plan.md`.

use std::cell::RefCell;
use std::collections::VecDeque;

use std::rc::Rc;

pub use genet_scripted_dom::html_encoding::{
    DocumentEncoding, EncodingConfidence, HtmlDecodeOptions,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDom;
use script_engine_api::{
    CallCx, MAIN_REALM, NativeFn, RealmError, RealmId, ReflectorData, ScriptEngine,
    ScriptEngineSnapshot, WasmInstallError,
};

/// The owner-resolved accessor every native sink reads nodes through.
///
/// A reflector names a node agent-wide; it does not name an arena. This
/// resolves the two together and hands back an [`OwnedNode`], which is the only
/// way to dereference the id — so "decode now, remember to check the arena
/// later" is not expressible. `Ok(None)` means the value was not a reflector at
/// all; a dead node or a cross-origin owner throws, as it did before.
///
/// The arena-local case is answered by the engine contract's
/// [`CallCx::local_reflector_data`], which returns nothing for another realm's
/// reflector. A same-origin reflector from another realm is a deliberate
/// cross-arena read, so it falls through to the agent-wide `reflector_data` and
/// is resolved to *its* owner rather than silently read in this one.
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

mod checkpoint;
mod crypto;
mod dom;
mod events;
mod fetch;
pub mod form_encoding;
mod form_data;
mod form_submission;
pub use form_submission::FormKeyModifiers;
mod frames;
mod harness;
mod indexeddb;
pub use indexeddb::{FileStorage, StoragePartitioning};
mod messaging;
mod window_geometry;
pub use window_geometry::{SharedWindowMetrics, WindowMetrics};
pub mod parse;
mod platform;
mod policy;
mod secure_context;
mod selector;
mod streams;
mod structured_clone;
mod subtle;
mod text_encoding;
mod timing;
mod webgl;
mod attachments;
mod blob_url;
mod canvas;
mod websocket;
mod webrtc;
pub use webrtc::{WebRtcError, WebRtcFactory, WebRtcOperation, WebRtcPeer};
mod worker;
#[cfg(not(target_arch = "wasm32"))]
mod worker_process;
#[cfg(not(target_arch = "wasm32"))]
mod worker_wire;

pub use crypto::RandomSource;
pub use dom::markup_insertion::{MarkupState, ReadyState};
pub use dom::{
    ComputedStyleHandler, CookieProvider, InlineStyleHandler, InlineStyleValueResult,
    ElementMetrics, GeometryHandler, IntersectionReport, IntersectionRequest, MediaQueryHandler, SelectionHandler, StyleSheetHandler, StyleSheetImportOwner,
    StyleSheetImportRule, StyleSheetMutationError, StyleSheetRule, StyleSheetRuleKind,
};
pub use fetch::{FetchHandler, FetchOutcome, FetchRequest};
pub use harness::{HarnessCompletion, TestResult};
pub use parse::{NoScriptLoader, ParseReport, ParserScriptLoader};
pub use timing::{SharedClock, TimeResolution};
pub use platform::StorageProvider;
pub use webgl::{WebGlFactory, WebGlHandler};
pub use webgl_api;
pub use genet_canvas2d::{CanvasBackendPolicy, CanvasSurface, SurfaceFactory};
pub use websocket::{WebSocketHandler, WebSocketRequest};
pub use worker::{ScriptResourceLoader, WorkerPolicy, WorkerShutdownReport};
#[cfg(not(target_arch = "wasm32"))]
pub use worker_process::{WorkerBackend, WorkerProcessLauncher, run_worker_process};

pub use genet_scripted_dom::{ValidationMessageCatalog, ValidationMessageKind};

/// A host-native request to show validation feedback for a control. It is not
/// inserted into the authored DOM or exposed to page script.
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

/// Installation errors preserve the existing main-realm engine error.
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
/// The installer only needs evaluation and native-function registration.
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
        // The bootstrap captures and deletes these aliases. A value-only native
        // installer needs a configurable property to be in place first.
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

/// State the runtime's native callbacks share, stored as the engine's single
/// host-data slot (`Rc<dyn Any>`). One aggregate so every host object reaches the
/// same place; grows as host objects are added (the event-loop task queue
/// graduates here from its JS bootstrap; `EventTarget` listeners already live in
/// the agent's `genet-events` registry).
#[derive(Default)]
pub struct HostState {
    pub(crate) agent: std::rc::Weak<RefCell<AgentState>>,
    /// This global's IndexedDB agent id and checkpoint flag.
    pub(crate) idb: crate::indexeddb::IdbHost,
    /// Native `reportValidity()` feedback, drained by the owning user agent.
    pub(crate) pending_validation_reports: VecDeque<PendingValidationReport>,
    /// `console.log` / `console.error` output, in call order.
    pub console: Vec<String>,
    /// The document (viewport) scroll offset in CSS px, the script side of
    /// `window.scrollX|Y` / `scrollTo` / `scrollBy`. The host owns the real
    /// viewport (it lays out and knows the scroll range): each frame it syncs the
    /// current clamped scroll *in* before running script, and after the run reads
    /// back the value script set, clamps it against its scroll range, and applies
    /// it (`IncrementalLayout::set_viewport_scroll`). The runtime never clamps (it
    /// does not lay out), so a `scrollX` read within the same run that set an
    /// out-of-range value sees the unclamped value until the host reconciles — the
    /// script/layout split's one fidelity gap.
    pub viewport_scroll: (f32, f32),
    /// The viewport's CSS-pixel size, the script side of `window.innerWidth` /
    /// `innerHeight`. The host owns it (it lays out); set it with
    /// [`Runtime::set_viewport_size`] whenever the surface resizes. Defaults to
    /// the 800x600 the runtime's media-query evaluator already assumes, so a host
    /// that never sets it is at least self-consistent.
    pub viewport_size: (f32, f32),
    /// Native outer CSS size and scale. Embedded documents can omit the window.
    pub window_metrics: Option<SharedWindowMetrics>,
    /// A pending `Element.scrollIntoView()` target, or `None`. The runtime cannot
    /// compute the element's laid-out position (it does not lay out), so it records
    /// the node; after the run the host resolves it (`IncrementalLayout::scroll_to_element`,
    /// block-start), updating the viewport scroll, and clears this. Set by the latest
    /// `scrollIntoView` in a run and cleared by any `scrollTo` / `scrollBy` (so the
    /// last scroll command wins); the host applies this when set, else
    /// [`viewport_scroll`](Self::viewport_scroll).
    pub scroll_into_view: Option<NodeId>,
    /// The live document the `document`/`Node` surface mutates. Native DOM
    /// callbacks reach it through `CallCx::host_data` (a `RefCell<HostState>`).
    pub dom: ScriptedDom,
    /// Nodes pinned by a live reflector (G1/G3). The DOM surface pins a node
    /// when it hands script a reflector (pin-on-mint); [`Runtime::collect_garbage`]
    /// retires the ids the engine reports dead and passes the survivors to
    /// [`ScriptedDom::collect`] as extra roots, so an orphan script can no longer
    /// reach is reaped.
    pub pins: genet_scripted_dom::Pins,
    /// Per-node tree-root cache for the reflector-identity (opaque-root) policy,
    /// valid only while [`tree_root_epoch`](Self::tree_root_epoch) matches the
    /// arena's `structure_epoch`. Reached through
    /// [`tree_root_of`](Self::tree_root_of), which rebuilds on a mismatch, so a
    /// frame with no structural mutation walks no parent links at all.
    pub tree_roots: std::collections::HashMap<NodeId, NodeId>,
    /// The arena `structure_epoch` [`tree_roots`](Self::tree_roots) was built at.
    pub tree_root_epoch: u64,
    /// Per-subtest results collected from `testharness.js` via the completion
    /// callback (the results bridge). Populated by [`Runtime::run_testharness`].
    pub results: Vec<TestResult>,
    /// The completion callback's overall status, separate from subtest results.
    pub harness_completion: Option<HarnessCompletion>,
    /// The host's network seam for `fetch()`. `None` = no network (every fetch is
    /// a network error). Installed by [`Runtime::set_fetch_handler`]; an `Rc` so the
    /// native `__fetch_start` sink clones it out from under the `HostState` borrow
    /// before calling it (the handler must not run with a live borrow). No `Send`
    /// bound, so this crate links no network stack and stays `!Send`.
    pub fetch: Option<std::rc::Rc<dyn FetchHandler>>,
    /// The host's network seam for `WebSocket`. `None` = no network, so every
    /// connection fails as the spec's `error` then `close` pair. Installed by
    /// [`Runtime::set_websocket_handler`]; an `Rc` for the same reason
    /// [`fetch`](Self::fetch) is one — the native sink clones it out from under
    /// the `HostState` borrow before calling it.
    pub websocket: Option<std::rc::Rc<dyn WebSocketHandler>>,
    /// Per-document RTC transport capability. No socket implementation enters this crate.
    pub webrtc_factory: Option<Rc<dyn WebRtcFactory>>,
    pub(crate) webrtc_peers: std::collections::BTreeMap<u64, Rc<dyn WebRtcPeer>>,
    pub(crate) webrtc_next_id: u64,
    pub(crate) webrtc_poll_cursor: usize,
    /// The host's computed-style seam for `getComputedStyle` (e.g. pelt's
    /// `ScriptedDocument` over `IncrementalLayout`). `None` = no layout bound, so
    /// `getComputedStyle(...).<prop>` yields "". Installed by
    /// [`Runtime::set_computed_style_handler`]; an `Rc` so the native sink clones
    /// it out before calling (no live `HostState` borrow during the call).
    pub computed_style: Option<std::rc::Rc<dyn ComputedStyleHandler>>,
    /// The host's layout seam for `Range.getClientRects` and for projecting the
    /// script-owned selection onto the visual one. `None` = no layout bound, so
    /// range geometry is empty and the projection goes nowhere. Script remains
    /// the only owner of the selection either way.
    pub selection: Option<std::rc::Rc<dyn SelectionHandler>>,
    /// The host's layout seam for element geometry (`getBoundingClientRect`,
    /// `client*` / `offset*` / `scroll*`) and for scrolling the viewport and
    /// elements. `None` = no layout bound: boxes are empty, metrics are zero and
    /// the viewport scroll falls back to the deferred
    /// [`viewport_scroll`](Self::viewport_scroll) field.
    pub geometry: Option<std::rc::Rc<dyn GeometryHandler>>,
    /// The selected CSS engine's specified-value normalizer for
    /// `element.style`. `None` preserves authored values verbatim.
    pub inline_style: Option<std::rc::Rc<dyn InlineStyleHandler>>,
    /// The selected CSS engine's retained author stylesheets. The DOM bootstrap
    /// exposes these as `document.styleSheets`; mutation stays in the engine
    /// that parsed the rules. `None` presents an empty list.
    pub stylesheets: Option<std::rc::Rc<dyn StyleSheetHandler>>,
    /// The host's media-query seam for `window.matchMedia` (e.g. a
    /// `ScriptedDocument` over `IncrementalLayout`). `None` = no layout bound, so
    /// `matchMedia(q).matches` is `false` and `.media` is the raw query. Installed
    /// by [`Runtime::set_media_query_handler`]; an `Rc` so the native sink clones
    /// it out before calling (no live `HostState` borrow during the call).
    pub media_query: Option<std::rc::Rc<dyn MediaQueryHandler>>,
    /// The host's cookie store for `document.cookie` (e.g. meerkat's view over the
    /// netfetcher session jar). `None` = no store, so `document.cookie` reads `""` and
    /// a write is a no-op. Installed by [`Runtime::set_cookie_provider`]; an `Rc` so
    /// the native sink clones it out before calling (no live `HostState` borrow during
    /// the call).
    pub cookies: Option<std::rc::Rc<dyn CookieProvider>>,
    /// The visible document URL. Resource consumers use `document_base_url()`
    /// so about documents keep their inherited resolution base. Set by
    /// [`Runtime::set_base_url`] for server-mode WPT runs.
    pub base_url: Option<String>,
    /// Creation-time inherited fallback for about:blank / iframe srcdoc.
    /// `base_url` remains the visible document URL.
    pub about_base_url: Option<String>,
    /// The initial document's response headers, as the host that loaded it saw
    /// them (`Runtime::set_document_response_headers`). They seed the document
    /// policy container; see `policy`.
    pub(crate) document_response_headers: Vec<(String, String)>,
    document_base_cache: RefCell<DocumentBaseCache>,
    /// `window.localStorage` backing: an ordered key→value store (insertion
    /// order, for `key(n)` / `Object.keys`). The in-memory default (tests / WPT /
    /// no-host runs); a host that sets [`local_storage`](Self::local_storage) backs
    /// localStorage durably instead. Read/written by the `platform` surface's
    /// `__storage*` sinks.
    pub storage: Vec<(String, String)>,
    /// The host's durable backing for `localStorage`. `None` = use the in-memory
    /// [`storage`](Self::storage); `Some` routes the `__storage*` sinks through the
    /// host store (e.g. eidetic, persona + origin-partitioned). Installed by
    /// [`Runtime::set_local_storage_provider`]; an `Rc` so the native sink clones it
    /// out before calling (no live `HostState` borrow during the call).
    pub local_storage: Option<std::rc::Rc<dyn StorageProvider>>,
    /// The host's WebGL context factory. With no factory, or when the factory
    /// returns `None`, canvas `getContext('webgl')` returns null. Installed by
    /// [`Runtime::set_webgl_factory`]; invoked with the canvas drawing-buffer
    /// size. Only successful results enter [`Self::webgl_contexts`].
    pub webgl_factory: Option<WebGlFactory>,
    /// Live WebGL contexts, indexed by the id in the JS bootstrap's private
    /// context brand. Each captured `__webgl_*` sink routes by its leading
    /// context-id argument. Grows by one per `getContext('webgl')`.
    pub(crate) webgl_contexts: Vec<Option<webgl::ContextSlot>>,
    /// While the host device is detached, creation is refused in this realm.
    pub webgl_suspended: bool,
    /// Canvas elements that have minted a live drawing context, by raw node id.
    /// A context's registry index means something only in *this* host, and the
    /// handler behind it owns a texture producer with no ownership transaction,
    /// so such a canvas cannot cross into another arena. A canvas that never
    /// asked for a context carries nothing and adopts like any other element.
    pub canvas_contexts: std::collections::HashSet<u64>,
    pub(crate) canvas: canvas::CanvasRegistry,
    /// Binary payloads staged for, or held from, the worker wire.
    pub(crate) attachments: attachments::AttachmentTable,
    /// `blob:` URLs, shared with same-agent frames and thread workers.
    pub(crate) blob_urls: blob_url::BlobUrlStore,
    /// The host's cryptographically secure random source for `crypto`. `None` =
    /// the operating system's CSPRNG through `getrandom` on native targets, and
    /// no source at all on wasm. Installed by
    /// [`Runtime::set_random_source`]; an `Rc` so the native sink clones it out
    /// before calling (no live `HostState` borrow during the call).
    pub random: Option<std::rc::Rc<dyn RandomSource>>,
    /// Native decoder state keyed by monotonically allocated wrapper ids.
    /// Entries hold no script references. Flush releases active buffers;
    /// finalization or runtime teardown removes the remaining metadata.
    pub(crate) text_decoders: text_encoding::DecoderRegistry,
    /// `CryptoKey` material keyed by wrapper id; the authority on each key's
    /// extractability and usages. Bytes are zeroised when an entry goes.
    pub(crate) crypto_keys: subtle::KeyRegistry,
    /// Whether this realm's environment is a secure context, which decides
    /// whether its `[SecureContext]` members exist (secure_context.rs).
    pub(crate) secure_context: secure_context::SecureContext,
    /// The page's resource route for worker scripts, `importScripts` and a
    /// worker `fetch()`. `None` = fall through to [`Self::fetch`]. Installed by
    /// [`Runtime::set_script_resource_loader`]; disk-mode WPT uses it, a hosted
    /// page leaves it unset.
    pub script_loader: Option<std::rc::Rc<dyn ScriptResourceLoader>>,
    /// Live dedicated workers this agent owns, indexed by the id script holds.
    workers: Vec<worker::WorkerHandle>,
    /// Required cancellation is the default. Hosts that trust their worker
    /// scripts must opt into cooperative shutdown explicitly.
    worker_policy: WorkerPolicy,
    #[cfg(not(target_arch = "wasm32"))]
    worker_process_launcher: Option<std::sync::Arc<WorkerProcessLauncher>>,
    /// Host wake sink copied into each worker so an idle/message transition
    /// wakes a sleeping UI event loop.
    pub(crate) worker_wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    /// Optional worker resource wake sink retaining the completed resource URL.
    pub(crate) worker_resource_wake: Option<std::sync::Arc<dyn Fn(String) + Send + Sync>>,
    /// Envelopes drained off the worker links, waiting for `__worker_take`.
    worker_events: std::collections::VecDeque<String>,
    /// Cross-agent message ports: `(port id, owning worker index)`.
    port_routes: Vec<(String, usize)>,
    /// The monomorphized worker entry point for this runtime's engine, as a
    /// plain `fn` pointer — the reason spawning a worker needs no engine bound
    /// and no engine value crosses the thread boundary.
    worker_spawn: Option<fn(worker::WorkerBoot)>,
    /// Set only on a worker runtime: its end of the link to the owning agent.
    worker_link: Option<std::rc::Rc<RefCell<worker::WorkerLink>>>,
    /// Dynamic markup insertion (`document.open` / `write` / `close`), the
    /// document's readiness, and `document.currentScript`. Default is a
    /// `complete` document with no parser, which is what every entry point that
    /// does not drive [`parse`] has always implied.
    pub markup: dom::markup_insertion::MarkupState,
    /// Protocol trace marks emitted through native sinks while JS is still
    /// running. [`Runtime`] drains these after each engine boundary so they land
    /// in the deterministic NDJSON stream with stable sequence numbers.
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
    /// The document URL, or its captured about-document fallback base.
    pub fn fallback_base_url(&self) -> Option<&str> {
        let is_about = self
            .base_url
            .as_deref()
            .and_then(|url| url::Url::parse(url).ok())
            .is_some_and(|url| url.scheme() == "about" && matches!(url.path(), "blank" | "srcdoc"));
        if is_about {
            self.about_base_url.as_deref().or(self.base_url.as_deref())
        } else {
            self.base_url.as_deref()
        }
    }

    /// The document's effective base, including its first connected HTML base.
    /// A base element freezes against the fallback when it becomes first or its
    /// href changes; changing the document URL alone does not re-resolve it.
    pub fn document_base_url(&self) -> Option<String> {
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
            return cache
                .frozen
                .clone()
                .or_else(|| self.fallback_base_url().map(str::to_owned));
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
        cache
            .frozen
            .clone()
            .or_else(|| self.fallback_base_url().map(str::to_owned))
    }

    /// Secondary documents have an immutable URL and no browsing context, so
    /// their current first base can be resolved against the same fallback on each read.
    fn secondary_document_base_url(&self, root: NodeId, fallback: &str) -> String {
        first_document_base(&self.dom, root).map_or_else(
            || fallback.to_owned(),
            |(_, href)| freeze_document_base(fallback, href),
        )
    }

    /// The tree root (opaque root) of `id`, memoised against the arena's
    /// structural-mutation epoch. A hit is a hash lookup; a miss walks the parent
    /// links once. The whole cache is dropped when the epoch moves, because a
    /// single re-parent can change the answer for an unbounded number of nodes and
    /// a per-entry invalidation would have to walk to find out which.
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

    /// Whether `id` is connected: its tree root is the primary document node.
    pub fn is_connected_node(&mut self, id: NodeId) -> bool {
        let doc = LayoutDom::document(&self.dom);
        self.tree_root_of(id) == Some(doc)
    }

    /// The worker a cross-agent port id belongs to.
    fn port_route(&self, id: &str) -> Option<usize> {
        self.port_routes
            .iter()
            .find(|(p, _)| p == id)
            .map(|(_, w)| *w)
    }
}

/// Shared handle to the runtime's [`HostState`]. The host reads it after running
/// script; native callbacks reach it through [`CallCx::host_data`].
pub type SharedHost = Rc<RefCell<HostState>>;

/// A scripting runtime: an engine plus the browser host surface bootstrapped onto
/// it. Generic over the backend ([`ScriptEngine`]); the WPT runner's per-backend
/// A/B uses the dispatch enum from the engine plan, not this type.
pub struct Runtime<E: ScriptEngine> {
    engine: E,
    host: SharedHost,
    pub(crate) agent: Rc<RefCell<AgentState>>,
    scheduler_trace: Vec<SchedulerTraceEvent>,
    next_trace_seq: u64,
    /// The opaque-root policy's memory of the last GC tick's classification, so a
    /// tick only tells the engine and the bootstrap what *changed*.
    opaque_roots: OpaqueRootState,
}

const REALM_TASK_HOOKS: &[&str] = &[
    "__dispatchHostEvent",
    "__dispatchTransition",
    "__dispatchTouch",
    "__dispatchWheel",
    "__dispatchAnimation",
    "__dispatchScriptLoadError",
    "__dispatchFrameLoad",
    "__reportListenerException",
    "__reportScriptException",
    "__fetchSettle",
    "__fetchFail",
    "__fetchStartStream",
    "__fetchPushChunk",
    "__fetchClose",
    "__fetchError",
    "__fetchPendingCount",
    "__fetchFailAll",
    "__moPump",
    "__ioUpdate",
    "__websocketOpen",
    "__websocketMessageText",
    "__websocketMessageBinary",
    "__websocketFlushed",
    "__websocketError",
    "__websocketClose",
    "__websocketPending",
    "__websocketFailAll",
    "__subtleExposure",
    "__rtcDeliver",
    "__rtcDiscard",
    "__webglDeviceTransition",
    "__idbCleanup",
    "__idbPoll",
    "__canvas2dLoss",
    "__imgBirths",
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
        // The agent's already-retained private state carries the same handles
        // through ScriptEngineSnapshot. It is absent from authored globals.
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

/// Slots a realm's bootstrap writes on the shared agent state only so later
/// scripts of the same bootstrap can read them. Each holds a function of that
/// realm, so realm setup deletes them: left there, the last realm installed
/// would stay reachable after its browsing context is discarded.
pub(crate) const BOOTSTRAP_HANDOFFS: &str = concat!(
    "delete globalThis.__agentTimers.eventTask;",
    "delete globalThis.__agentTimers.eventHasListeners;",
    "delete globalThis.__agentTimers.reportException;",
    "delete globalThis.__agentTimers.geometry;",
    "delete globalThis.__agentTimers.makeStringList;",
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

/// The frame loader installs a realm while the VM is already inside a native
/// callback. Capture its private entry points before removing setup globals.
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

/// Realm-owned state shared with native frame creation. Hosts point back weakly.
#[derive(Default)]
pub(crate) struct AgentState {
    /// The process's shared clock, and its reading when this agent's timer
    /// queue started (the zero of `run_timers`' `now_ms`).
    pub(crate) clock: timing::SharedClock,
    pub(crate) clock_base: f64,
    /// Type-erased rooted callables, keyed by their creation realm. Frame
    /// teardown can release them without needing the concrete backend type.
    pub(crate) task_hooks: std::collections::BTreeMap<(RealmId, &'static str), Rc<dyn std::any::Any>>,
    pub(crate) dom_adoption: dom::adoption::AgentDomState,
    /// The one listener registry every realm of the agent dispatches through.
    pub(crate) events: Rc<RefCell<genet_events::Registry>>,
    /// Runs the listeners other owners registered in `events`, in the same walk
    /// as script's own.
    pub(crate) foreign_invoker: Option<Rc<RefCell<Box<dyn genet_events::Invoker>>>>,
    /// Allocator for the ids of windows and plain `EventTarget` objects.
    pub(crate) next_event_target: u64,
    /// Script listeners running now, across the agent's realms. One that
    /// returns to depth 0 leaves only the host's frames on the stack.
    pub(crate) listener_depth: std::cell::Cell<u32>,
    /// Host tasks that fire events, open now: a dispatch inside one is
    /// dispatched from a task (see [`checkpoint::EventTask`]).
    pub(crate) event_task_depth: std::cell::Cell<u32>,
    /// HTML's "performing a microtask checkpoint" flag.
    pub(crate) performing_microtask_checkpoint: std::cell::Cell<bool>,
    pub(crate) frames: crate::frames::FrameState,
    pub(crate) validation_message_catalog: ValidationMessageCatalog,
    pub(crate) next_validation_report_sequence: u64,
    pub(crate) child_host_initializer: Option<Rc<dyn Fn(RealmId, &SharedHost)>>,
    /// Whether a host lets a *top-level* navigation proceed. HTML gives the
    /// user agent the last word on where the top-level browsing context may go,
    /// and a scripted document is the one caller that has to be able to be told
    /// no. Absent means allow, which is what a plain scripted runtime wants; a
    /// host that shows chrome installs its own with
    /// [`Runtime::set_top_level_navigation_policy`].
    pub(crate) top_level_navigation_policy: Option<TopLevelNavigationPolicy>,
    /// Engine value retained outside script reach; queued cross-origin callbacks
    /// must not expose their realm's Function constructor through a global.
    pub(crate) timer_state: Option<Rc<dyn std::any::Any>>,
    /// The agent's task-cancelling closure, retained the same way and for the
    /// same reason as `timer_state`: browsing-context teardown must drop a
    /// discarded realm's timers and animation callbacks, and the queue holding
    /// them is deliberately not reachable from any global.
    pub(crate) cancel_realm_tasks: Option<Rc<dyn std::any::Any>>,
    pub(crate) hosts: std::collections::BTreeMap<RealmId, SharedHost>,
    /// Stores of discarded documents that script still reaches, keyed by the
    /// discarded realm (see `dom::retained`).
    pub(crate) retired_hosts: std::collections::BTreeMap<RealmId, dom::retained::RetiredStore>,
    /// Hosts can outlive their execution registration through retained JS or
    /// host references. Track them weakly so Runtime::drop can release their
    /// resources before engine heap/TLS destruction without extending their life.
    host_lifetimes: Vec<std::rc::Weak<RefCell<HostState>>>,
    pub(crate) fetch_realms: std::collections::HashMap<u64, RealmId>,
    pending_trace: Vec<PendingTraceEvent>,
    pub(crate) opaque_roots: std::collections::BTreeMap<RealmId, OpaqueRootState>,
    /// The IndexedDB service every global of this agent talks to.
    pub(crate) idb: Option<genet_idb::IdbService>,
    /// Whether a framed global's databases are keyed by its top-level site.
    pub(crate) storage_partitioning: crate::indexeddb::StoragePartitioning,
    /// Whether `file:` pages get storage, and how many keys they share.
    pub(crate) file_storage: crate::indexeddb::FileStorage,
    /// Names this runtime's partitions under opaque top-level pages.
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

/// The reflector-identity policy's per-tick bookkeeping.
///
/// The rule is that wrapper liveness follows **node reachability**, not wrapper
/// state: every wrapper has an opaque root, the root of its node's tree, and it
/// is alive while that root is. A document is always alive, so a connected node's
/// wrapper lives as long as its document; a detached subtree's wrappers live as
/// long as script holds any one of them; a node script never touched has no
/// wrapper and costs nothing.
///
/// The two halves are enforced differently because only one of them is a
/// liveness question. "Connected" is decided by the arena, so the host takes a
/// strong engine root and is done. "Some member of this detached tree is still
/// held" cannot be decided by the host at all - a strong root would make the
/// answer permanently yes - so it is delegated to the collector through the
/// bootstrap's ephemeron groups (`__gcPolicy`).
#[derive(Default)]
pub(crate) struct OpaqueRootState {
    /// Reflectors currently held by a strong engine root (connected last tick).
    rooted: std::collections::HashSet<ReflectorData>,
    /// Detached reflectors and the tree root they were grouped under last tick.
    grouped: std::collections::HashMap<ReflectorData, ReflectorData>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingTraceEvent {
    boundary: String,
    phase: String,
    detail: Option<String>,
}

/// One deterministic scheduler trace event, exportable as NDJSON for E4 trace
/// validation.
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

/// Which global a runtime installs. The two scopes differ in the shape of
/// `self` and in whether `window` exists at all: on a `Window` both `window`
/// and `document` are `[LegacyUnforgeable]` (non-configurable accessors) and
/// `self` is `[Replaceable]`, while a `DedicatedWorkerGlobalScope` has an
/// ordinary read-only `self` and no `window`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum GlobalScopeKind {
    Window,
    Worker,
}

/// A host's answer to "may the top-level browsing context go here?", as
/// [`Runtime::set_top_level_navigation_policy`] installs it.
pub(crate) type TopLevelNavigationPolicy = Rc<dyn Fn(&str) -> bool>;

/// HTML's `WindowProxy`, in the language its semantics are written in. Runs in
/// every `Window` realm before the host surface, because the proxy has to be
/// the realm's global `this` from the realm's first instruction.
pub(crate) const WINDOW_PROXY_BOOTSTRAP: &str = include_str!("window_proxy.js");

/// Where the runtime hands a realm's own global object to
/// [`WINDOW_PROXY_BOOTSTRAP`], which is running as the only code that can see
/// the `WindowProxy` before it has a handler and so cannot reach the global any
/// other way. The bootstrap deletes it.
pub(crate) const WINDOW_PROXY_GLOBAL_SLOT: &str = "__windowProxyGlobal";

/// Build the browsing context keyed `key` a `WindowProxy` over a fresh shadow
/// object, make it `realm`'s global `this`, and give it the handler that
/// carries WindowProxy's semantics - all before a line of the host surface
/// runs. From outside any callback: the engine-level twin of
/// `frames::install_window_proxy_from_call`, used by the two realms nobody
/// creates from a callback, the top-level one and a bare
/// [`Runtime::open_realm`] realm.
///
/// Returns the proxy's control function, or `None` on a backend that has no
/// global-`this` entry, which runs with the global object as its own `this`.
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

/// Point the engine's `Date` at the shared clock, so `Date.now()` and
/// `performance` never drift apart (a harness skip moves both).
fn install_date_source<E: ScriptEngine>(engine: &mut E, clock: &SharedClock) {
    let clock = clock.clone();
    engine.set_date_source(Rc::new(move || clock.epoch_now_ms()));
}

/// `WebAssembly.compileStreaming` and `instantiateStreaming`, which need the
/// realm's `Response`, so they live here rather than in the wasm bootstrap.
pub(crate) const WASM_STREAMING: &str = include_str!("wasm_streaming.js");

/// Give `realm` a `WebAssembly` object; fuel stays as the embedder set it
/// (unbounded by default). An engine without it keeps its realms as they are.
fn install_webassembly<E: ScriptEngine>(engine: &mut E, realm: RealmId) -> Result<(), String> {
    match engine.install_webassembly(realm) {
        Ok(()) => {
            if realm == MAIN_REALM {
                engine.eval(WASM_STREAMING).map(drop).map_err(|e| engine.describe_error(&e))
            } else {
                engine.eval_in_realm(realm, WASM_STREAMING).map(drop).map_err(|e| e.to_string())
            }
        },
        Err(WasmInstallError::Unsupported) => Ok(()),
        Err(WasmInstallError::Engine(message)) => Err(message),
    }
}

impl<E: ScriptEngine> Runtime<E> {
    /// Construct an engine and install the `Window` host surface on it.
    pub fn new() -> Result<Self, E::Error> {
        Self::with_clock(SharedClock::process())
    }

    /// Construct a window runtime over an explicit shared clock: a harness's
    /// skipping clock, or an embedder's controlled one.
    pub fn with_clock(clock: SharedClock) -> Result<Self, E::Error> {
        Self::with_scope(GlobalScopeKind::Window, clock)
    }

    /// The same surface with a worker global: no `window`, and a read-only
    /// `self`. Used by [`worker::worker_main`] on the worker thread.
    /// The shared clock this runtime reads.
    pub fn clock(&self) -> SharedClock {
        self.agent.borrow().clock.clone()
    }

    /// Milliseconds on the shared clock since this runtime's timer queue
    /// started: the `now_ms` a host passes to [`run_timers`](Self::run_timers)
    /// when its timers should follow the shared clock.
    pub fn clock_elapsed_ms(&self) -> f64 {
        let agent = self.agent.borrow();
        agent.clock.now_ms() - agent.clock_base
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
        // The default viewport: the same 800x600 the media-query evaluator
        // already assumes, so a host that never calls `set_viewport_size` still
        // has `innerWidth`/`innerHeight` agree with `matchMedia`.
        host.borrow_mut().viewport_size = (800.0, 600.0);
        let agent = Rc::new(RefCell::new(AgentState::default()));
        {
            let mut agent = agent.borrow_mut();
            agent.clock_base = clock.now_ms();
            agent.clock = clock;
        }
        host.borrow_mut().agent = Rc::downgrade(&agent);
        agent.borrow_mut().register(MAIN_REALM, host.clone());
        engine.set_host_data(host.clone());
        // The bootstrap realm's own WindowProxy, before a line of script has run
        // in it. This realm is not a browsing context - the top document's is
        // opened below - but it is where the agent-wide machinery lives (the
        // timer queue, the navigation drive, `__moPump`), and that machinery is
        // written against `window`, so it is given the same global `this` a
        // document realm gets, keyed to itself. It is transparent until the
        // bootstrap below installs its handler, so the surface the bootstrap
        // defines lands on the global object as it always did.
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
                // A backend without realms or without the global-`this` entry
                // runs with the global object as its own `this`; one browsing
                // context, no navigation, and every identity test still holds.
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
            // Only a worker scope installs the sink for its unhandled errors.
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
        };
        if scope == GlobalScopeKind::Window {
            runtime.open_top_realm()?;
        } else if let Err(message) = install_webassembly(&mut runtime.engine, MAIN_REALM) {
            return Err(runtime.engine_error(&message));
        }
        Ok(runtime)
    }

    /// Open the top-level browsing context's own realm and make it the one
    /// [`top_realm`](Self::top_realm) answers.
    ///
    /// The top document gets exactly what a child frame's document gets: a
    /// realm from the realm API, its browsing context's `WindowProxy` as the
    /// realm's global `this` from the first instruction, and a `HostState` of
    /// its own. What it does *not* get is a container element or a parent
    /// realm, so it carries no [`FrameRecord`] - the absence of one is how
    /// `navigate` tells a top-level context from a child.
    ///
    /// [`FrameRecord`]: frames
    fn open_top_realm(&mut self) -> Result<RealmId, E::Error> {
        let viewport_size = self.host.borrow().viewport_size;
        let top = self
            .create_child_realm(HostState {
                viewport_size,
                ..HostState::default()
            })
            .map_err(|error| self.engine_error(&error.to_string()))?;
        self.agent.borrow_mut().frames.set_top_realm(top);
        // From here on `self.host` is the top *document's* host, which is what
        // every `Runtime` entry point and every embedder means by `host()`. The
        // bootstrap realm keeps its own, reached only as `hosts[&MAIN_REALM]`.
        //
        // This cell is reused - not replaced - by a top-level navigation, which
        // is what lets `host()` keep returning a borrow of a field.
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

    /// The realm the **top-level browsing context** is showing right now.
    ///
    /// Every top-document entry point on this type - [`eval`](Self::eval),
    /// [`host`](Self::host), [`parse_document_interleaved`] and the rest -
    /// resolves through this one accessor rather than through
    /// [`MAIN_REALM`](script_engine_api::MAIN_REALM), which is the agent's
    /// bootstrap realm: the realm that owns the timer queue, the navigation
    /// drive and the `WindowProxy` factory, and the one the engine refuses to
    /// discard. Separating the two is what lets a top-level navigation replace
    /// its realm the way a child's does.
    ///
    /// [`parse_document_interleaved`]: Self::parse_document_interleaved
    pub fn top_realm(&self) -> RealmId {
        self.agent.borrow().frames.top_realm()
    }

    /// Replace the built-in wording used by `validationMessage` and native
    /// validation feedback. The catalog is agent-wide, so child realms created
    /// later observe the same replacement.
    pub fn set_validation_message_catalog(&mut self, catalog: ValidationMessageCatalog) {
        self.agent.borrow_mut().validation_message_catalog = catalog;
    }

    /// Drain pending native validation feedback from every live document realm.
    /// Reports retain the physical owner realm even when a borrowed method was
    /// invoked through a wrapper created in another realm.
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

    /// Evaluate in the top-level context's current realm. The engine's plain
    /// `eval` is the bootstrap realm's, which is deliberately not the document's
    /// any more; every internal top-document evaluation goes through here.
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

    /// Invoke an installation-time rooted bridge. Arguments are minted as JS
    /// strings, never parsed as source; bridge code converts numeric fields.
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

    /// [`call_task`](Self::call_task) for a hook that fires events as a task.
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

    /// Report a parsed script failure through the same guarded window error
    /// path used for listener exceptions. Parsing continues after this report.
    pub fn report_script_exception(&mut self, message: &str, source: Option<&str>) {
        if let Err(error) = self.call_task_top(
            "__reportScriptException",
            &[message, source.unwrap_or("")],
        ) {
            self.host.borrow_mut().console.push(format!(
                "Uncaught: {message} (error reporting failed: {})",
                self.engine.describe_error(&error)
            ));
        }
    }

    /// The external `<script>` owns a nonbubbling resource `error` event.
    pub(crate) fn report_script_load_failure(&mut self, node: NodeId, source: &str) {
        let result = self.call_event_task_top("__dispatchScriptLoadError", &[&node.raw().to_string()]);
        if let Err(error) = result {
            self.host.borrow_mut().console.push(format!(
                "Script load failed ({source}); error dispatch failed: {}",
                self.engine.describe_error(&error)
            ));
        } else {
            self.host.borrow_mut().console.push(format!("Script load failed: {source}"));
        }
    }

    /// Turn a [`RealmError`] into the engine's own error type. The engine trait
    /// has no error constructor - only a call context does - so the error is
    /// minted the one way an embedder always can: by throwing in the bootstrap
    /// realm, which never succeeds.
    pub(crate) fn engine_error(&mut self, message: &str) -> E::Error {
        self.engine
            .eval(&format!(
                "(function(){{throw new Error({});}})()",
                js_str(message)
            ))
            .err()
            .expect("a throw in the bootstrap realm yields an engine error")
    }

    /// Install a window realm over the supplied document state in this agent.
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
            if host.worker_resource_wake.is_none() {
                host.worker_resource_wake = parent.worker_resource_wake.clone();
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
            // As for the top realm: this realm is its own browsing context, so
            // its key is its own id, and its WindowProxy is the realm's global
            // `this` before a line of the host surface runs.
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
            "globalThis.__rebindDocument(); globalThis.__refreshNamedProperties()",
        )?;
        Ok(())
    }

    /// Evaluate `source` in the runtime's global scope.
    pub fn eval(&mut self, source: &str) -> Result<E::Value, E::Error> {
        // Host boundary: evaluating a top-level script is driven by the embedder;
        // callers choose when to perform the next microtask checkpoint.
        self.trace_scheduler("eval", "start", None);
        let result = self.eval_top(source);
        self.flush_host_trace_events();
        self.trace_scheduler("eval", if result.is_ok() { "end" } else { "error" }, None);
        result
    }

    /// Render an engine error to a diagnostic string (the thrown value's `toString`).
    /// Used by the test262 runner to match a `negative:` test's expected error type.
    pub fn describe_error(&mut self, error: &E::Error) -> String {
        self.engine.describe_error(error)
    }

    /// Stringify a value through the engine (`String(value)` semantics). Used by
    /// callers that read a result back out of script — e.g. the test262 async harness,
    /// which reports completion through a captured `print` buffer.
    pub fn value_to_string(&mut self, value: &E::Value) -> Result<String, E::Error> {
        self.engine.value_to_string(value)
    }

    /// Evaluate `source` as an ECMAScript module (`<script type=module>`), resolving
    /// `import`s against `base_url` through the host `resolve` callback (which fetches
    /// dependency source). Returns `Ok(None)` when the backend does not support
    /// modules, so the host can log and skip rather than fail. See
    /// [`ScriptEngine::eval_module`].
    #[allow(clippy::type_complexity)]
    pub fn eval_module(
        &mut self,
        source: &str,
        base_url: &str,
        resolve: &mut dyn FnMut(&str, &str) -> Option<(String, String)>,
    ) -> Result<Option<E::Value>, E::Error> {
        self.engine.eval_module(source, base_url, resolve)
    }

    /// Populate the live document from a parsed source document (any
    /// [`LayoutDom`] — e.g. a `StaticDocument` of a test's HTML), so script can
    /// query it (`document.body`, `getElementById`, `querySelector`). Clones the
    /// element/text tree under the scripted document root. Call before running
    /// script.
    pub fn load_dom<D: layout_dom_api::LayoutDom>(&mut self, src: &D) {
        {
            let mut host = self.host.borrow_mut();
            let root = host.dom.document();
            dom::clone_into(src, src.document(), &mut host.dom, root);
        }
        // The rebind is a no-op unless the host was swapped under a retained
        // JS heap (snapshot_clone); it must run before any JS DOM access.
        let _ =
            self.eval_top("globalThis.__rebindDocument(); globalThis.__refreshNamedProperties()");
    }

    /// Drain pending microtasks (Promise reaction jobs) to quiescence — a microtask
    /// checkpoint. Run it after evaluating script so Promise continuations resolve.
    pub fn run_microtasks(&mut self) {
        self.perform_microtask_checkpoint();
    }

    /// https://html.spec.whatwg.org/multipage/webappapis.html#perform-a-microtask-checkpoint
    fn perform_microtask_checkpoint(&mut self) {
        self.trace_scheduler("pump_microtasks", "start", None);
        let agent = self.agent.clone();
        checkpoint::perform(&agent, &mut checkpoint::RuntimeSite(self));
        self.flush_host_trace_events();
        self.trace_scheduler("pump_microtasks", "end", None);
    }

    /// The **input → event bridge**: dispatch a synthetic DOM event of `event_type`
    /// (`"click"`, `"keydown"`, …) at the node with raw id `raw_node_id`, running its
    /// registered listeners with full capture→target→bubble propagation. The host
    /// supplies the target (e.g. from retained Livery hit testing); the runtime owns
    /// no layout, so it cannot hit-test itself.
    ///
    /// Returns `true` if the default action should proceed, `false` if a listener
    /// called `preventDefault` (so the host can suppress link-follow, form submit,
    /// etc.). A microtask checkpoint runs after dispatch so listener-scheduled
    /// continuations settle. Bubbling and cancelable by default; an unknown id is a
    /// no-op that returns `false`.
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
        // The tagged raw id crosses as a decimal string, preserving all 64 bits.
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

    /// Dispatch a CSS transition lifecycle event (`transitionrun` /
    /// `transitionstart` / `transitionend` / `transitioncancel`) at `raw_node_id`,
    /// carrying `property_name` and `elapsed_time` (seconds). The host drives this
    /// from the layout tick's harvested events, off the cascade. Bubbles, not
    /// cancelable; a microtask checkpoint runs after so listener-scheduled
    /// continuations settle. An unknown id is a no-op.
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

    /// Set the viewport's CSS-px size, backing `window.innerWidth` /
    /// `innerHeight`. The host owns the viewport, so it calls this on resize (and
    /// once at startup); the runtime never computes it.
    pub fn set_viewport_size(&mut self, width: f32, height: f32) {
        self.host.borrow_mut().viewport_size = (width, height);
    }

    /// Dispatch a UA-generated **touch** event (`touchstart` / `touchmove` /
    /// `touchend` / `touchcancel`) at `raw_node_id`, carrying one touch point at
    /// page coordinates `(x, y)` with `identifier`.
    ///
    /// `cancelable` is **not** a parameter: per the passive-listener optimization
    /// (and WPT's `dom/events/non-cancelable-when-passive`), a touch event is
    /// cancelable only if some **non-passive** listener for its type exists on the
    /// propagation path. Only the DOM knows that, so `__dispatchTouch` computes it.
    /// Script-constructed events are unaffected — they keep the `cancelable` their
    /// constructor was given.
    ///
    /// Returns `false` if a listener called `preventDefault` (so the host can
    /// suppress the default gesture). An unknown id is a no-op.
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

    /// Dispatch a UA-generated **wheel** event at `raw_node_id`: both the standard
    /// `wheel` and the legacy `mousewheel` (WPT tests both), at page coordinates
    /// `(x, y)` with the given deltas. `delta_mode` is 0 pixel / 1 line / 2 page.
    ///
    /// `cancelable` is computed per type by the same non-passive-listener rule as
    /// [`dispatch_touch_event`]. Returns `false` if either event was canceled.
    pub fn dispatch_wheel_event(
        &mut self,
        raw_node_id: u64,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        delta_mode: u32,
    ) -> Result<bool, E::Error> {
        let v = self.call_event_task_top("__dispatchWheel", &[
            &raw_node_id.to_string(), &x.to_string(), &y.to_string(),
            &delta_x.to_string(), &delta_y.to_string(), &delta_mode.to_string(),
        ])?;
        let proceed = self.task_boolean(&v)?;
        self.perform_microtask_checkpoint();
        Ok(proceed)
    }

    /// Dispatch a CSS animation lifecycle event (`animationstart` /
    /// `animationiteration` / `animationend` / `animationcancel`) at
    /// `raw_node_id`, carrying `animation_name` (the `@keyframes` rule's name) and
    /// `elapsed_time` (seconds). The `@keyframes` twin of
    /// [`dispatch_transition_event`](Self::dispatch_transition_event): the host
    /// drives it from the layout tick's harvested events, off the cascade. Bubbles,
    /// not cancelable; a microtask checkpoint runs after so listener-scheduled
    /// continuations settle. An unknown id is a no-op.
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

    /// Re-derive the opaque root of every minted reflector and apply it.
    ///
    /// For each reflector the engine has a cache entry for, the node's tree root
    /// is read from the arena (memoised against its structural-mutation epoch, so
    /// a frame that re-parents nothing walks no parent links). A reflector whose
    /// tree root is the document is **rooted** in the engine; every other one is
    /// unrooted and joined instead to its detached tree's ephemeron group in the
    /// bootstrap, where the collector decides the group's fate as a whole.
    ///
    /// Single-realm detached groups send only changed metadata. Multiple realms
    /// rebuild complete physical components so any creation realm can retain the
    /// canonical wrappers. Temporary roots protect both paths while hooks allocate.
    pub(crate) fn apply_opaque_root_policy(&mut self) {
        let realms: Vec<_> = std::iter::once(self.top_realm())
            .chain(self.child_hosts().keys().copied())
            .collect();
        // Policy hooks allocate and execute JS. Keep every existing reflector
        // alive until all creation realms have installed their complete detached
        // component edges; unrooting one realm first leaves a collection window
        // before another realm's sole reachable descendant can anchor its group.
        let mut inventories = Vec::with_capacity(realms.len());
        for &realm in &realms {
            let minted = self
                .engine
                .minted_reflectors_in_realm(realm)
                .expect("registered realm reflector inventory");
            // Prior connected roots remain installed throughout this
            // transaction, even if those nodes have since been detached.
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
        // Release transaction roots only after every hook has returned, before
        // force_gc. Detached components now rely solely on their ephemerons and
        // authored references, so dropping the final wrapper still collects them.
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
        // Earlier participant hooks may mint reflectors. Keep the established
        // refreshed inventory semantics for multi-realm agents; only the sole
        // realm uses the transaction inventory directly.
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

        // Classify. `None` = the node is gone from the arena; such a reflector is
        // left alone (it is about to be reported dead and unpinned).
        let mut connected: Vec<ReflectorData> = Vec::new();
        let mut detached: Vec<(ReflectorData, ReflectorData)> = Vec::new();
        if sole_realm {
            // A sole realm has one physical store. Borrow it once instead of
            // scanning and cloning the agent host registry for every node.
            let mut host = host_handle.borrow_mut();
            let doc = LayoutDom::document(&host.dom);
            for &d in minted {
                match host.tree_root_of(NodeId::from_raw(d)) {
                    Some(root) if root == doc => connected.push(d),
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

        // Engine roots: take the newly connected, release everything else.
        let now_rooted: std::collections::HashSet<ReflectorData> =
            connected.iter().copied().collect();
        // The sole realm's captured reflectors are already transaction-rooted.
        // Multi-realm hooks can mint new entries, so preserve the established
        // rooting pass for that refreshed inventory.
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
        // Detached roots are released only after every realm's groups are ready.

        // Bootstrap groups: a detached tree is re-linked only when its membership
        // changed. A reflector that became connected must also be dropped from its
        // old group, or the now-immortal connected wrapper would hold the group
        // array and keep a removed subtree alive for the document's life.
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
            // A detached component can contain wrappers created in several
            // realms. Every ephemeron group must contain its complete canonical
            // wrapper set; a child-realm descendant can be the sole live key
            // retaining an ancestor and siblings created in the main realm.
            // Rebuild complete groups for multi-realm agents. The single-realm
            // hot path above retains its membership-delta optimization.
            by_root.clear();
            clear.clear();
            // Every realm's inventory, the top document's included: it is a
            // realm of its own now, so an agent that listed only the bootstrap
            // realm and the child frames would leave the top document's
            // wrappers out of every group - and a detached component whose only
            // live key is one of them would be collected out from under script.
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
        // Invoke the captured private hook: authored globals must not obtain
        // arbitrary foreign wrappers by substituting a raw-id group spec.
        dom::adoption::apply_gc_policy::<E>(self, realm, &clear_arg, &spec)
            .expect("registered realm GC policy");
    }

    /// How many discarded documents' DOM stores script still reaches. Each is
    /// freed by [`collect_garbage`](Self::collect_garbage) once its last
    /// reflector dies.
    pub fn retained_document_count(&self) -> usize {
        self.agent.borrow().retired_hosts.len()
    }

    /// How many reflectors the opaque-root policy currently holds an engine root
    /// on - the count of touched, connected nodes. The soak's bound.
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

    /// Every registered realm except the bootstrap one, which the engine's
    /// realm-less methods already mean.
    ///
    /// The top document's realm is one of these: it is an ordinary realm from
    /// the realm API, so a per-realm sweep that visits only `MAIN_REALM` and the
    /// child frames would skip the document the embedder is actually showing.
    fn realms_beyond_bootstrap(&self) -> Vec<RealmId> {
        self.agent
            .borrow()
            .hosts
            .keys()
            .copied()
            .filter(|&id| id != MAIN_REALM)
            .collect()
    }

    /// The scripted-tier GC tick (G3): retire the reflectors the engine reports
    /// dead (unpinning their nodes), then mark-sweep the live document with the
    /// surviving pins as extra roots. An orphan script can no longer reach is
    /// reaped; a pinned one (and its whole component) is spared. Returns
    /// `(reflectors_unpinned, nodes_collected)`.
    ///
    /// **Not** auto-fired by [`run_microtasks`](Self::run_microtasks) yet — the
    /// embedder calls it at a GC cadence (a frame/idle tick). Auto-firing at the
    /// microtask checkpoint is a one-line flip, safe because pin-on-mint is
    /// complete: every node handoff in the `document`/`Node` surface goes through
    /// `dom::reflect_pinned`, and there is no `make_reflector` (unpinned) path.
    pub fn collect_garbage(&mut self) -> (usize, usize) {
        // Re-derive the opaque roots first: which minted reflectors are connected
        // (host-rooted) and which detached tree each of the rest belongs to. This
        // runs *before* the collection, because it is what decides which wrappers
        // the collection is allowed to take.
        self.apply_opaque_root_policy();
        // Force the engine GC, so reflector wrappers script has dropped are
        // observed dead this tick (the epoch-pin default no-ops, losing nothing).
        self.engine.force_gc();
        let children = self.child_hosts();
        // The bootstrap realm, which `drain_dead_reflectors` means by default,
        // then the top document's realm - a realm of its own now, and neither
        // the bootstrap one nor a child - then every child.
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
        // A reflector dies in its creation realm, but adoption moves its pin
        // into the current owning store. Retire every death before collecting
        // any store, independent of realm iteration order.
        let mut totals = (0, 0);
        for raw in dead {
            self.agent.borrow_mut().dom_adoption.retire_reflector(raw);
            let id = NodeId::from_raw(raw);
            if let Some((_, owner)) = dom::adoption::owner_host(&self.host, id) {
                totals.0 += owner.borrow_mut().pins.retire_dead(std::iter::once(id));
            }
        }
        for shared in std::iter::once(&self.host).chain(children.values()) {
            let mut host = shared.borrow_mut();
            let HostState { dom, pins, canvas, .. } = &mut *host;
            totals.1 += dom.collect(pins.iter());
            canvas.retain_nodes(|node| dom.is_live(node));
        }
        totals.1 += dom::retained::collect(&self.agent);
        // Listeners go with their node: drop the targets no store holds any more.
        let events = self.agent.borrow().events.clone();
        events
            .borrow_mut()
            .retain_nodes(|id| dom::adoption::owner_host(&self.host, id).is_some());
        totals
    }

    /// Drive the event loop: fire pending timers in `(delay, insertion-order)`
    /// order, up to `budget` firings (the cap bounds `setInterval`, which
    /// re-enqueues itself). Cooperative: delays order tasks, they do not wait. A
    /// microtask checkpoint runs before the loop and after each fired timer task.
    /// Returns when the queue drains or the budget is spent.
    pub fn run_event_loop(&mut self, budget: u32) -> Result<(), E::Error> {
        self.trace_scheduler("run_event_loop", "start", Some(format!("budget={budget}")));
        self.perform_microtask_checkpoint();
        let mut fired_total = 0;
        for _ in 0..budget {
            // Step 2.6: "Perform oldestTask's steps."
            // Genet currently has one runnable task source here: timers.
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
            // Step 2.8: "Perform a microtask checkpoint."
            self.perform_microtask_checkpoint();
        }
        self.trace_scheduler(
            "run_event_loop",
            "end",
            Some(format!("fired={fired_total}")),
        );
        Ok(())
    }

    /// Load `harness_src` (`testharness.js`), run `test_src` against it, and return
    /// the per-subtest results. Completion is triggered by dispatching the window
    /// `load` event (when the `WindowTestEnvironment` reports) and draining the
    /// event loop + microtasks. Results also remain in [`HostState::results`].
    pub fn run_testharness(
        &mut self,
        harness_src: &str,
        test_src: &str,
    ) -> Result<Vec<TestResult>, E::Error> {
        self.load_testharness(harness_src)?;
        self.run_loaded_testharness(test_src)
    }

    /// Load `testharness.js` and install the result bridge, but do not run a
    /// test yet. A snapshot-capable engine can clone after this point so each
    /// test gets a fresh harness heap without re-evaluating the harness source.
    pub fn load_testharness(&mut self, harness_src: &str) -> Result<(), E::Error> {
        self.reset_testharness_state();
        self.eval_top(harness_src)?;
        self.flush_host_trace_events();
        self.eval_top(harness::bridge_source()).map(|_| ())
    }

    /// Run `test_src` against an already-loaded `testharness.js`, dispatch
    /// `load`, drain the event loop, and return the reported subtests.
    pub fn run_loaded_testharness(&mut self, test_src: &str) -> Result<Vec<TestResult>, E::Error> {
        self.reset_testharness_state();
        self.eval_top(test_src)?;
        self.flush_host_trace_events();
        self.dispatch_user_agent_event("window", "load", false)?;
        self.flush_host_trace_events();
        self.run_event_loop(1000)?;
        Ok(self.host.borrow().results.clone())
    }

    /// Set up a testharness run (load the harness + bridge, run the test, dispatch
    /// `load`) WITHOUT draining to completion. The caller then drives the event loop
    /// and a deferred-fetch completion source itself ([`run_timers`](Self::run_timers),
    /// [`settle_fetch`](Self::settle_fetch), [`pending_fetches`](Self::pending_fetches)),
    /// which the synchronous [`run_testharness`](Self::run_testharness) cannot do
    /// because deferred replies arrive out of band. Read results with
    /// [`results`](Self::results).
    pub fn begin_testharness(&mut self, harness_src: &str, test_src: &str) -> Result<(), E::Error> {
        self.load_testharness(harness_src)?;
        self.begin_loaded_testharness(test_src)
    }

    /// Begin a testharness run against an already-loaded harness without
    /// draining to completion. The caller drives timers/fetch completions and
    /// reads [`results`](Self::results).
    pub fn begin_loaded_testharness(&mut self, test_src: &str) -> Result<(), E::Error> {
        self.reset_testharness_state();
        self.eval_top(test_src)?;
        self.flush_host_trace_events();
        self.dispatch_user_agent_event("window", "load", false)?;
        self.flush_host_trace_events();
        Ok(())
    }

    /// Begin a testharness run over a document parsed **with scripts
    /// interleaved**, against an already-loaded harness.
    ///
    /// This unties the two knots a runner meets when it stops parsing the whole
    /// document first:
    ///
    /// - `testharness.js` and the results bridge are a **prelude**. They are
    ///   loaded before this call, so they are installed before the document's
    ///   first script runs, rather than collected as one of its scripts.
    /// - **Exactly one** of the parse and the runner may dispatch `load`. The
    ///   parse does not; this does, once, after the parse's own readiness
    ///   sequence has finished, so the completion handshake stays where the
    ///   runner already owns it.
    pub fn begin_parsed_testharness(
        &mut self,
        html: &str,
        loader: &dyn parse::ParserScriptLoader,
    ) -> Result<parse::ParseReport, E::Error> {
        self.reset_testharness_state();
        let report = self.parse_document_interleaved_with(html, loader, false);
        self.dispatch_user_agent_event("window", "load", false)?;
        self.flush_host_trace_events();
        Ok(report)
    }

    /// Fire up to `budget` due timers (with a microtask checkpoint after each task)
    /// against the virtual clock at `now_ms` (the real elapsed time of the run), and
    /// return how many fired. Real-time gating lets a short abort timer fire at its
    /// delay while the far-future testharness timeout stays pending.
    pub fn run_timers(&mut self, budget: u32, now_ms: f64) -> Result<usize, E::Error> {
        self.trace_scheduler(
            "run_timers",
            "start",
            Some(format!("budget={budget};now_ms={now_ms}")),
        );
        self.perform_microtask_checkpoint();
        if budget == 0 {
            // Advancing the scheduler clock is useful even when this turn does
            // not admit a timer task (worker deadline anchoring).
            let value = self.call_task(MAIN_REALM, "__runTimers", &["0", &now_ms.to_string()])
                .map_err(|error| self.engine_error(&error.to_string()))?;
            self.task_count(&value)?;
        }
        let mut fired = 0;
        if budget > 0 && !self.worker_closing() {
            // Database tasks another agent queued for a global here.
            fired += self.deliver_indexeddb_events();
            self.perform_microtask_checkpoint();
        }
        for _ in 0..budget {
            // Step 2.6: "Perform oldestTask's steps."
            // The host drive loop supplies `now_ms`; the JS timer queue chooses one due task.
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
            // Step 2.8: "Perform a microtask checkpoint."
            self.perform_microtask_checkpoint();
        }
        self.trace_scheduler("run_timers", "end", Some(format!("fired={fired}")));
        Ok(fired)
    }

    /// Run the window's animation frame callbacks against the frame timestamp
    /// `now_ms` — the "run the animation frame callbacks" step of the rendering
    /// update; the host tick owns the clock and calls this once per frame.
    /// One callback per engine call, with a microtask checkpoint after each, so
    /// a Promise reaction queued by callback N settles before callback N+1
    /// (the same granularity [`run_timers`](Self::run_timers) has per task).
    /// Callbacks registered during the run land in the next frame; canceled
    /// handles are skipped. Returns how many callbacks ran.
    ///
    /// https://html.spec.whatwg.org/multipage/imagebitmap-and-animations.html#animation-frames
    pub fn run_animation_frame_callbacks(&mut self, now_ms: f64) -> Result<usize, E::Error> {
        self.trace_scheduler(
            "run_animation_frame_callbacks",
            "start",
            Some(format!("now_ms={now_ms}")),
        );
        // All callbacks in this rendering update share the same publication
        // boundary, despite the microtask checkpoints between callbacks.
        self.publish_webgl_completions();
        let mut ran = 0usize;
        loop {
            // Step 3: "For each handle in callbackHandles, if handle exists in
            // callbacks: ... Invoke callback with « now » and "report"."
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
            // The JS stack is empty between callbacks: perform a microtask
            // checkpoint, matching the between-callbacks checkpoint browsers
            // exhibit ("clean up after running script" on an empty stack).
            self.perform_microtask_checkpoint();
        }
        self.trace_scheduler(
            "run_animation_frame_callbacks",
            "end",
            Some(format!("ran={ran}")),
        );
        Ok(ran)
    }

    /// Run the "update intersection observations" steps in every realm that has
    /// observers: the host calls this once per rendering turn, after the
    /// animation frame callbacks and the relayout they caused. Entries are
    /// queued, and delivered later as a task. Returns how many were queued.
    pub fn update_intersection_observations(&mut self) -> Result<usize, E::Error> {
        let mut queued = 0usize;
        let mut realms = vec![self.top_realm()];
        let mut next = 0;
        while next < realms.len() {
            let parent = realms[next];
            next += 1;
            for (_, realm) in self.frame_realms(parent) {
                realms.push(realm);
            }
        }
        for realm in realms {
            let v = self
                .call_task(realm, "__ioUpdate", &[])
                .map_err(|error| self.engine_error(&error.to_string()))?;
            queued += self.task_count(&v)?;
        }
        Ok(queued)
    }

    /// Whether any animation frame callbacks are registered. The host uses this
    /// (alongside its own animation state) to keep requesting frames only while
    /// script is animating, so idle surfaces stop ticking.
    pub fn has_animation_frame_callbacks(&mut self) -> Result<bool, E::Error> {
        let value = self
            .call_task(MAIN_REALM, "__hasAnimationFrameCallbacks", &[])
            .map_err(|error| self.engine_error(&error.to_string()))?;
        self.task_boolean(&value)
    }

    fn run_one_timer_task(&mut self, now_ms: Option<f64>) -> Result<usize, E::Error> {
        // A closing worker discards its queued tasks (`close()`).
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
        Ok(fired)
    }

    /// Milliseconds until the next timer is due (relative to the last `run_timers`
    /// virtual clock), or `None` if no timer is scheduled. The drive loop sleeps at
    /// most this long so a timer fires near its real deadline.
    pub fn next_timer_delay(&mut self) -> Result<Option<f64>, E::Error> {
        let value = self
            .call_task(MAIN_REALM, "__nextTimerDelay", &[])
            .map_err(|error| self.engine_error(&error.to_string()))?;
        let text = self.task_text(&value)?;
        let delay: f64 = text.parse().map_err(|_| self.engine_error("invalid timer delay"))?;
        if !delay.is_finite() {
            return Err(self.engine_error("invalid timer delay"));
        }
        Ok(if delay < 0.0 { None } else { Some(delay) })
    }

    /// The per-subtest results collected so far (the driver reads this after the run
    /// quiesces or its deadline elapses).
    pub fn results(&self) -> Vec<TestResult> {
        self.host.borrow().results.clone()
    }

    /// Whether testharness fired its completion callback, and its overall status.
    /// This must be checked separately from passing individual assertions.
    pub fn harness_completion(&self) -> Option<HarnessCompletion> {
        self.host.borrow().harness_completion.clone()
    }

    fn reset_testharness_state(&mut self) {
        let mut host = self.host.borrow_mut();
        host.results.clear();
        host.harness_completion = None;
    }

    /// Install the host's `fetch()` network seam (e.g. a netfetcher-backed
    /// handler). Until set, `fetch()` yields a network error. A synchronous handler
    /// (implementing only `fetch`) settles each request in-tick; a deferred handler
    /// (overriding `start`) settles later via [`settle_fetch`](Self::settle_fetch).
    pub fn set_fetch_handler(&mut self, handler: Box<dyn FetchHandler>) {
        self.host.borrow_mut().fetch = Some(std::rc::Rc::from(handler));
    }

    /// Install the host's computed-style seam for `getComputedStyle` (e.g. a
    /// handler over the host's `IncrementalLayout`). Until set, computed-style
    /// reads yield "". The runtime itself links no layout engine — this is the
    /// boundary, mirroring [`set_fetch_handler`](Self::set_fetch_handler).
    pub fn set_computed_style_handler(&mut self, handler: Box<dyn ComputedStyleHandler>) {
        self.host.borrow_mut().computed_style = Some(std::rc::Rc::from(handler));
    }

    /// Install the host's selection seam: range geometry for
    /// `Range.getClientRects` / `getBoundingClientRect`, and the sink the
    /// script-owned selection projects onto. Until set, range geometry is empty
    /// and the projection is dropped.
    pub fn set_selection_handler(&mut self, handler: Box<dyn SelectionHandler>) {
        self.host.borrow_mut().selection = Some(std::rc::Rc::from(handler));
    }

    /// Install the host's geometry seam; see [`GeometryHandler`].
    pub fn set_geometry_handler(&mut self, handler: Box<dyn GeometryHandler>) {
        self.host.borrow_mut().geometry = Some(std::rc::Rc::from(handler));
    }

    /// Install specified-value parsing and canonical serialization for the
    /// inline `CSSStyleDeclaration` surface.
    pub fn set_inline_style_handler(&mut self, handler: Box<dyn InlineStyleHandler>) {
        self.host.borrow_mut().inline_style = Some(std::rc::Rc::from(handler));
    }

    /// Install the retained author-stylesheet seam for `document.styleSheets`,
    /// `CSSStyleSheet.insertRule`, and `CSSStyleSheet.deleteRule`.
    pub fn set_stylesheet_handler(&mut self, handler: Box<dyn StyleSheetHandler>) {
        self.host.borrow_mut().stylesheets = Some(std::rc::Rc::from(handler));
    }

    /// Install the host's media-query seam for `window.matchMedia` (e.g. a
    /// handler evaluating a query string against the host's `IncrementalLayout`
    /// device). Until set, `matchMedia(q).matches` is `false`. The runtime links
    /// no layout engine — this is the boundary, mirroring
    /// [`set_computed_style_handler`](Self::set_computed_style_handler).
    pub fn set_media_query_handler(&mut self, handler: Box<dyn MediaQueryHandler>) {
        self.host.borrow_mut().media_query = Some(std::rc::Rc::from(handler));
    }

    /// Notify script that the media environment changed (viewport resize,
    /// preference flip, …). Re-evaluates every live `MediaQueryList` and fires a
    /// `change` event on those whose match state flipped. The host calls this
    /// after mutating the device its [`MediaQueryHandler`] evaluates against. A
    /// microtask checkpoint runs after so listener-scheduled work settles.
    pub fn notify_media_features_changed(&mut self) -> Result<(), E::Error> {
        // A `MediaQueryList` belongs to its document, so the re-evaluation is the
        // top document's realm's, not the bootstrap realm's.
        self.eval_top(
            "globalThis.__reevaluateMediaQueries && globalThis.__reevaluateMediaQueries()",
        )?;
        self.flush_host_trace_events();
        self.perform_microtask_checkpoint();
        Ok(())
    }

    /// Install the host's cookie store for `document.cookie` (e.g. meerkat's view over
    /// the netfetcher session jar). Until set, `document.cookie` reads "" and writes
    /// no-op. The runtime owns no networking — this is the boundary, mirroring
    /// [`set_fetch_handler`](Self::set_fetch_handler).
    pub fn set_cookie_provider(&mut self, provider: Box<dyn CookieProvider>) {
        self.host.borrow_mut().cookies = Some(std::rc::Rc::from(provider));
    }

    /// Install the host's durable backing for `localStorage` (e.g. an eidetic store,
    /// persona + origin-partitioned). Until set, localStorage is the in-memory
    /// [`HostState::storage`] default. The runtime owns no persistence — this is the
    /// boundary, mirroring [`set_cookie_provider`](Self::set_cookie_provider).
    pub fn set_local_storage_provider(&mut self, provider: Box<dyn StorageProvider>) {
        self.host.borrow_mut().local_storage = Some(std::rc::Rc::from(provider));
    }

    /// Install the host's random source for `crypto.getRandomValues` /
    /// `crypto.randomUUID` (e.g. one over the platform CSPRNG). Until set, the
    /// built-in ChaCha20 default runs, so `crypto` works without host wiring.
    pub fn set_random_source(&mut self, source: Box<dyn RandomSource>) {
        self.host.borrow_mut().random = Some(std::rc::Rc::from(source));
    }

    /// Install the page's loader for worker scripts and worker fetches.
    pub fn set_script_resource_loader(&mut self, loader: Box<dyn ScriptResourceLoader>) {
        self.host.borrow_mut().script_loader = Some(loader.into());
    }

    /// Choose the native worker lifetime contract before creating workers.
    /// `RequireCancellation` admits a native worker only when a matching
    /// helper process is configured. `TrustedCooperative` permits workers that
    /// may detach after `shutdown_grace` if script does not yield.
    pub fn set_worker_policy(&mut self, policy: WorkerPolicy) {
        self.host.borrow_mut().worker_policy = policy;
        for host in self.child_hosts().values() {
            host.borrow_mut().worker_policy = policy;
        }
    }

    /// Install the native helper chosen by the host before authored scripts
    /// create Workers. Without it, required cancellation refuses creation.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_worker_process_launcher(&mut self, launcher: WorkerProcessLauncher) {
        let launcher = std::sync::Arc::new(launcher);
        self.host.borrow_mut().worker_process_launcher = Some(launcher.clone());
        for host in self.child_hosts().values() {
            host.borrow_mut().worker_process_launcher = Some(launcher.clone());
        }
    }

    /// Stop directly owned workers and report thread and process outcomes.
    /// Descendants inside a helper process are reclaimed with that process;
    /// descendants of trusted worker threads remain untracked.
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

    /// Install the host wake sink copied into dedicated workers. Workers are
    /// separate threads, so they cannot request a redraw through the page's
    /// runtime directly; this callback is the event-loop notification seam.
    pub fn set_worker_wake(&mut self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.host.borrow_mut().worker_wake = Some(wake);
    }

    pub fn set_worker_resource_wake(&mut self, wake: std::sync::Arc<dyn Fn(String) + Send + Sync>) {
        self.host.borrow_mut().worker_resource_wake = Some(wake);
    }

    /// One turn of dedicated-worker service: drain the worker links, answer the
    /// resource requests they made, and dispatch the queued events as tasks.
    /// Returns how much work happened, which the host's drive loop counts.
    pub fn pump_workers(&mut self) -> usize {
        let mut work = worker::pump(self);
        for realm in self.child_hosts().keys().copied().collect::<Vec<_>>() {
            work += worker::pump_in_realm(self, realm);
        }
        // Each delivery is a task: its reactions run now, at this turn's time,
        // before the drive loop can judge the agent quiescent and jump a clock.
        if work > 0 {
            self.perform_microtask_checkpoint();
        }
        work
    }

    /// Whether a worker could still produce work. The drive loop must not treat
    /// the agent as quiescent while this is true: a worker that has not reported
    /// idle can still post a message, and the page cannot see it until it pumps.
    pub fn has_worker_work(&self) -> bool {
        worker::has_work(&self.host) || self.child_hosts().values().any(worker::has_work)
    }

    /// Install the host's WebGL context factory (e.g. one that mints a
    /// webgl-wgpu context over a real `wgpu::Device` at the requested size).
    /// Until set, canvas `getContext('webgl')` returns null. A factory can
    /// also return `None` to refuse an individual creation. Each successful
    /// canvas request gets its own independent context.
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
        // A task gets its checkpoint even if its body threw after scheduling jobs.
        self.perform_microtask_checkpoint();
        result?;
        if terminal {
            self.agent.borrow_mut().fetch_realms.remove(&id);
        }
        Ok(())
    }

    /// Resolve the pending `fetch()` Promise `id` with `outcome` (a deferred host
    /// calls this when the reply arrives). The private retained hook runs in
    /// the requesting document's realm and gets a task checkpoint.
    pub fn settle_fetch(&mut self, id: u64, outcome: FetchOutcome) -> Result<(), RealmError> {
        let json = fetch::encode_outcome(&outcome);
        self.deliver_fetch_completion(id, "__fetchSettle", Some(&json), true)
    }

    /// Reject the pending `fetch()` Promise `id` as a network error with `message`
    /// (a `TypeError`, per Fetch). For a deferred host's failed request.
    pub fn fail_fetch(&mut self, id: u64, message: &str) -> Result<(), RealmError> {
        self.deliver_fetch_completion(id, "__fetchFail", Some(message), true)
    }

    /// Early-settle the pending `fetch()` Promise `id` with a streaming response:
    /// status + headers from `meta` (its body is ignored), body delivered
    /// incrementally via [`push_chunk`](Self::push_chunk) then
    /// [`close_stream`](Self::close_stream). For a host that streams a response body
    /// as it arrives rather than buffering the whole thing.
    pub fn start_stream(&mut self, id: u64, meta: FetchOutcome) -> Result<(), RealmError> {
        let json = fetch::encode_outcome(&meta);
        self.deliver_fetch_completion(id, "__fetchStartStream", Some(&json), false)
    }

    /// Push a body chunk to a streaming response started with
    /// [`start_stream`](Self::start_stream). Bytes cross as a JS array literal (no
    /// string-escape hazard), feeding the response's `ReadableStream` controller.
    pub fn push_chunk(&mut self, id: u64, bytes: &[u8]) -> Result<(), RealmError> {
        let binary: String = bytes.iter().map(|byte| char::from(*byte)).collect();
        self.deliver_fetch_completion(id, "__fetchPushChunk", Some(&binary), false)
    }

    /// Close a streaming response started with [`start_stream`](Self::start_stream):
    /// the body's `ReadableStream` ends and pending reads resolve `done`.
    pub fn close_stream(&mut self, id: u64) -> Result<(), RealmError> {
        self.deliver_fetch_completion(id, "__fetchClose", None, true)
    }

    /// Error a streaming response started with [`start_stream`](Self::start_stream):
    /// the body's `ReadableStream` errors so pending/future reads reject with a
    /// `TypeError`. The response itself stays resolved (the failure is mid-body,
    /// e.g. a `Content-Encoding` decode error), so only body consumption rejects.
    pub fn error_stream(&mut self, id: u64) -> Result<(), RealmError> {
        self.deliver_fetch_completion(id, "__fetchError", None, true)
    }

    /// Reject every still-pending `fetch()` Promise with `message` (a `TypeError`).
    /// The host drive loop calls this at its wall-clock deadline so a test that
    /// awaits a never-settling fetch records a failure rather than hanging.
    pub fn fail_all_pending(&mut self, message: &str) {
        let realms = std::iter::once(self.top_realm())
            .chain(self.child_hosts().keys().copied())
            .collect::<Vec<_>>();
        for realm in realms {
            match self.call_event_task(realm, "__fetchFailAll", &[message]) {
                Ok(_) => self.agent.borrow_mut().fetch_realms.retain(|_, owner| *owner != realm),
                Err(error) => {
                    self.report_script_exception(&format!("fetch failure delivery: {error}"), None);
                }
            }
        }
        // Failed realms keep their routing so a later delivery can retry them.
        self.perform_microtask_checkpoint();
    }

    /// How many `fetch()` Promises are still pending. The host drive loop reads this
    /// to know when script has quiesced (no in-flight fetches left to settle).
    pub fn pending_fetches(&mut self) -> usize {
        let realms = std::iter::once(self.top_realm())
            .chain(self.child_hosts().keys().copied())
            .collect::<Vec<_>>();
        let mut total = 0;
        for realm in realms {
            match self.pending_fetches_in_realm(realm) {
                Ok(count) => total += count,
                Err(error) => {
                    self.report_script_exception(&format!("fetch pending count: {error}"), None);
                    total += 1; // Uncertain state must keep the host drive loop alive.
                }
            }
        }
        total
    }

    pub fn pending_fetches_in_realm(&mut self, realm: RealmId) -> Result<usize, RealmError> {
        let value = self.call_task(realm, "__fetchPendingCount", &[])?;
        self.engine.value_to_string(&value)
            .map_err(|e| RealmError::Engine(self.engine.describe_error(&e)))?
            .parse()
            .map_err(|_| RealmError::Refused("private fetch pending hook returned an invalid count"))
    }

    /// Complete a deferred resource in its requesting realm, then checkpoint the agent.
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
        let result = self.call_event_task(realm, "__fetchFail", &[&id.to_string(), message]);
        self.perform_microtask_checkpoint();
        result?;
        self.agent.borrow_mut().fetch_realms.remove(&id);
        Ok(())
    }

    /// Set the document base URL: relative `fetch()` / `Request` URLs resolve
    /// against it (via the `__resolve_url` sink), and `window.location` is
    /// populated from its components so `get-host-info` / `make_absolute_url` read
    /// the real origin. For server-mode WPT runs; disk mode leaves the default
    /// `about:blank` location. A non-absolute `url` is ignored.
    pub fn set_base_url(&mut self, url: &str) -> Result<(), E::Error> {
        let script_visible_url = platform::script_visible_document_url(url);
        let Ok(u) = url::Url::parse(&script_visible_url) else {
            return Ok(());
        };
        self.host.borrow().document_base_url();
        self.host.borrow_mut().base_url = Some(u.to_string());
        // `globalThis.location` is a live view of `base_url` (the `platform`
        // surface's getters re-read it), so updating the host base URL is enough;
        // no need to rebuild a location snapshot here.
        let current = self.host.borrow().secure_context;
        let derived = secure_context::for_document(url, None, current);
        if derived != current {
            self.set_secure_context(derived.0)?;
        }
        Ok(())
    }

    /// Whether the top document (or this worker) is a secure context, adding or
    /// removing its `[SecureContext]` members (today Web Crypto's). The URL
    /// decides by default ([`Self::set_base_url`]); a host that knows better
    /// calls this before author script runs - WPT's runner, for one, mirrors
    /// the rule that only `.https.` tests are served over HTTPS.
    pub fn set_secure_context(&mut self, secure: bool) -> Result<(), E::Error> {
        self.host.borrow_mut().secure_context = secure_context::SecureContext(secure);
        self.call_task_top("__subtleExposure", &[if secure { "1" } else { "0" }])?;
        Ok(())
    }

    /// Hand the runtime the initial document's response headers. The runtime
    /// reads `Referrer-Policy` for the policy container and `Last-Modified` for
    /// `document.lastModified`. Call before the document's scripts run. A later
    /// call replaces the earlier headers.
    pub fn set_document_response_headers(&mut self, headers: Vec<(String, String)>) {
        self.host.borrow_mut().document_response_headers = headers;
    }

    /// Install byte-input metadata before parsing authored source.
    pub fn set_document_encoding(&mut self, encoding: DocumentEncoding) {
        let mut host = self.host.borrow_mut();
        let document = host.dom.document();
        host.dom.set_document_encoding(document, encoding);
    }
    /// Configure HTML decoding for subsequent frame loads and navigation.
    pub fn set_html_decode_options(&mut self, options: HtmlDecodeOptions) {
        self.host.borrow_mut().dom.set_html_decode_options(options);
    }

    /// The agent's listener registry, shared with every realm. A host registers
    /// its own listeners here (under an owner other than `Owner::SCRIPT`) so
    /// they interleave with script's on one node.
    pub fn events(&self) -> Rc<RefCell<genet_events::Registry>> {
        self.agent.borrow().events.clone()
    }

    /// Install the invoker that runs listeners of owners other than script when
    /// a script-driven dispatch reaches them, at their place in registration
    /// order. Without one such a listener is skipped.
    pub fn set_foreign_invoker(&mut self, invoker: Option<Box<dyn genet_events::Invoker>>) {
        self.agent.borrow_mut().foreign_invoker = invoker.map(|i| Rc::new(RefCell::new(i)));
    }

    /// The shared host state (e.g. to read `console` output after a run).
    pub fn host(&self) -> &SharedHost {
        &self.host
    }

    /// The underlying engine, for callers needing reflectors or raw globals.
    pub fn engine_mut(&mut self) -> &mut E {
        &mut self.engine
    }

    /// Deterministic scheduler trace events captured since runtime creation or the
    /// last clear.
    pub fn scheduler_trace(&mut self) -> &[SchedulerTraceEvent] {
        self.flush_host_trace_events();
        &self.scheduler_trace
    }

    /// Export the scheduler trace as newline-delimited JSON for E4 trace-data
    /// generation.
    pub fn scheduler_trace_ndjson(&mut self) -> String {
        self.flush_host_trace_events();
        let mut out = String::new();
        for event in &self.scheduler_trace {
            event.push_ndjson_line(&mut out);
            out.push('\n');
        }
        out
    }

    /// Clear the scheduler trace without touching JS or host state.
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
    /// Native helper processes are reaped. Trusted workers that do not yield
    /// can detach; callers needing counts can use `shutdown_workers`.
    fn drop(&mut self) {
        let hosts: Vec<SharedHost> = self
            .agent
            .borrow()
            .host_lifetimes
            .iter()
            .filter_map(|host| host.upgrade())
            .collect();
        for host in &hosts { let _ = worker::shutdown(host); }
        // Then empty them. See the note on the `Runtime` type: a realm's
        // `HostState` is reachable from that realm's `[[HostDefined]]` slot,
        // which lives in the engine's heap - and Boa's heap is a thread-local,
        // so anything the collector still holds at thread exit is dropped from
        // a TLS destructor, by which time other thread-locals may be gone. A
        // `HostState` can own a GPU context whose `Drop` reads one of those.
        //
        // This never mattered while the top document *was* the bootstrap realm,
        // whose host the `Runtime` owned outright; it matters from the moment
        // the top document has a realm of its own, and it has been latent for
        // child frames all along. So the teardown is per-realm and treats every
        // realm alike, leaving the engine nothing but empty cells to collect.
        for host in hosts {
            if let Ok(mut host) = host.try_borrow_mut() {
                *host = HostState::default();
            }
        }
    }
}

impl<E: ScriptEngineSnapshot> Runtime<E> {
    /// Clone this runtime's idle engine heap while replacing host-owned state.
    ///
    /// The JS global/bootstrap state is preserved by the engine snapshot. The Rust
    /// host state (`HostState`, DOM arena, pins, fetch/computed-style handlers, etc.)
    /// is fresh, because it is owned outside the VM heap and must not leak between
    /// tests/documents.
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
        // The donor's realms arrived with the heap; what did not is any of the
        // Rust state outside it. Rebuild the two realms a clonable runtime has -
        // the bootstrap realm and the top document's - each with a `HostState`
        // of its own, and leave the donor's frame tree behind: a clone is a
        // fresh top-level browsing context, not a copy of the donor's.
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
            fresh.clock_base = donor.clock_base;
            install_date_source(&mut engine, &donor.clock);
        }
        {
            // The heap keeps its windows' and plain targets' listeners and
            // callbacks, and the ids they were keyed by.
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
        // The cloned heap's global `this` is the donor's WindowProxy, which
        // resolves its `[[Window]]` through *this* agent. Bind each context
        // before anything reads through `globalThis`, or every such read is
        // undefined.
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
        };
        // The cloned heap's `document` wrapper still holds the donor host's root
        // reflector; point it at this fresh host before any script runs. In the
        // top realm, which is the one the document is in.
        clone.eval_top("globalThis.__rebindDocument()")?;
        Ok(clone)
    }
}

/// A `Window`'s `self` and `window`.
///
/// `window` is `[LegacyUnforgeable]`: a getter with no setter, **non-configurable**
/// and non-deletable. `self` is `[Replaceable]`: an accessor whose setter redefines
/// it as an ordinary writable data property, so `self = 1` sticks. Neither is a
/// global `var` (which would be non-configurable *and* a data property) and neither
/// is a plain assignment (which would be writable, configurable and deletable).
const SELF_WINDOW_BOOTSTRAP: &str = r#"
(function() {
  // `globalThis` here is already the browsing context's WindowProxy: the host
  // installs it as the realm's global `this` before this bootstrap runs, so
  // every reference an author can reach - `window`, `self`, `frames`, `parent`,
  // `top`, `contentWindow`, `globalThis` and the global `this` - is that one
  // object, and the identity survives a navigation that replaces the realm. The
  // proxy is transparent while this runs, so what it defines lands on the
  // global object behind it.
  var g = globalThis;
  // HTML's [LegacyUnforgeable] attributes are defined on the *Window*, not
  // through the browsing context's WindowProxy: a non-configurable property
  // defined through a Proxy pins its descriptor on the proxy's target for good,
  // and these have to outlive the navigations that replace the Window. The
  // value they answer with is still the proxy.
  var w = typeof __windowProxyGlobal === 'object' && __windowProxyGlobal
    ? __windowProxyGlobal : g;
  Object.defineProperty(g, 'self', {
    enumerable: true,
    configurable: true,
    get: function() { return g; },
    set: function(v) {
      Object.defineProperty(g, 'self', {
        value: v, writable: true, enumerable: true, configurable: true
      });
    }
  });
  Object.defineProperty(w, 'window', {
    enumerable: true,
    configurable: false,
    get: function() { return g; }
  });
})();
"#;

/// A worker global's `self`: an ordinary read-only attribute — an accessor with a
/// getter, no setter and `configurable: true` — and no `window` at all.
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

/// Install the global host objects from VM primitives.
pub(crate) fn install_host_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
    scope: GlobalScopeKind,
) -> Result<(), crate::SurfaceError<E::Error>> {
    // `self` and `window` alias the global; `globalThis` is provided by the engine
    // (ES2020), so both backends bootstrap them the same way. Their *shapes* are
    // the standard's, not aliases: see `SELF_WINDOW_BOOTSTRAP`. The DOM bootstrap
    // reads `globalThis.window === globalThis` to decide whether `document` is
    // unforgeable too, so this runs before it.
    engine.eval(match scope {
        GlobalScopeKind::Window => SELF_WINDOW_BOOTSTRAP,
        GlobalScopeKind::Worker => SELF_WORKER_BOOTSTRAP,
    })?;

    // console.log / console.error: native sinks, exposed as methods on a `console`
    // object. (A future slice formats multiple arguments; this records the first.)
    engine.set_function::<ConsoleLog>("__console_log", 1)?;
    engine.set_function::<ConsoleError>("__console_error", 1)?;
    engine.eval("globalThis.console = { log: __console_log, error: __console_error };")?;

    // window.scrollTo / scrollBy / scrollX|Y over the host's document scroll
    // (V4 of the viewport standards). Numbers cross the native boundary as strings
    // (the CallCx surface has no number marshalling); the JS getters `Number()`
    // them back. The host clamps + applies the value script sets (see
    // `HostState::viewport_scroll`).
    engine.set_function::<ScrollTo>("__scrollTo", 2)?;
    engine.set_function::<ScrollBy>("__scrollBy", 2)?;
    engine.set_function::<ScrollX>("__scrollX", 0)?;
    engine.set_function::<ScrollY>("__scrollY", 0)?;
    // Element.scrollIntoView records a pending target the host resolves; the JS glue
    // lives in the DOM bootstrap (Element.prototype), which runs below.
    engine.set_function::<ScrollIntoView>("__scrollIntoView", 1)?;
    engine.eval(SCROLL_BOOTSTRAP)?;

    // window.innerWidth / innerHeight over the host's viewport size. Tests that
    // compute a hit point from the viewport (WPT's wheel/scroll cluster does:
    // `Math.floor(window.innerWidth / 2)`) get NaN without these.
    engine.set_function::<InnerWidth>("__innerWidth", 0)?;
    engine.set_function::<InnerHeight>("__innerHeight", 0)?;
    window_geometry::install(engine)?;
    engine.eval(VIEWPORT_BOOTSTRAP)?;

    // Event loop and EventTarget are pure-JS bootstraps over the global. Callbacks
    // live JS-side; the only Rust entry is `run_event_loop` (evals `__runTimers`).
    // ES5-style (function constructors, no arrows/classes) for the widest backend
    // coverage.
    engine.eval(EVENT_LOOP_BOOTSTRAP)?;
    timing::install_clock(engine)?;
    events::install(engine)?;
    engine.eval(EVENT_TARGET_BOOTSTRAP)?;

    // postMessage (async 'message' delivery to the global) + minimal location /
    // navigator stubs the harness reads at load. Depends on the event loop +
    // EventTarget above.
    engine.set_function::<TraceProtocol>("__traceProtocol", 3)?;
    engine.eval(SHELL_GLOBALS_BOOTSTRAP)?;

    // `document` + the Node/Element construction surface, bound to the `ScriptedDom`
    // in host state. Native sinks mutate the arena; a JS bootstrap wraps reflectors
    // into ergonomic node objects.
    dom::install_dom_surface(engine)?;
    streams::install_streams_surface(engine)?;
    // The `fetch()` / `Response` / `Headers` surface over the host fetch seam.
    fetch::install_fetch_surface(engine)?;

    // `WebSocket` + `CloseEvent` over their own host seam. After the fetch
    // surface, which installs the `__resolve_url` / `__url_parse` / `__url_with`
    // sinks the constructor validates its URL on, and the `Blob` a binary
    // message is delivered as.
    websocket::install_websocket_surface(engine)?;
    if scope == GlobalScopeKind::Window { webrtc::install(engine)?; }
    // `WebGLRenderingContext` (Triangle-class subset) over the host webgl seam.
    // Canvas `getContext('webgl')` and the bare `__createWebGLContext()` helper
    // return null when the host has no context to provide.
    webgl::install_webgl_surface(engine)?;

    // `structuredClone` + the serialize/deserialize algorithm. After `fetch` so
    // `Blob` / `File` exist for the platform-object cases.
    structured_clone::install_structured_clone_surface(engine)?;
    // Geometry interfaces, then Canvas 2D (window and worker): natives and the
    // shared script layer. After structured clone, whose registries they join,
    // and before the forms private surface (Blob) is withdrawn.
    engine.eval(concat!(include_str!("geometry/geometry.js"), include_str!("geometry/matrix.js")))?;
    canvas::install(engine)?;
    engine.eval(concat!(
        include_str!("canvas/canvas2d.js"),
        include_str!("canvas/canvas2d_paint.js"),
        include_str!("canvas/canvas2d_context.js"),
    ))?;
    engine.eval(include_str!("canvas/image_element.js"))?;
    engine.eval(include_str!("canvas/offscreen.js"))?;
    engine.eval(include_str!("webgl/texture-sources.js"))?;
    engine.eval(include_str!("canvas/clone.js"))?;
    blob_url::install(engine)?;
    engine.eval("delete globalThis.__formsPrivate")?;
    streams::finish_streams_install(engine)?;
    // `performance` (hr-time, user timing) + `PerformanceObserver`.
    timing::install_timing_surface(engine, scope == GlobalScopeKind::Window)?;
    // `IntersectionObserver`: after `dom` (Element, Document, the geometry
    // natives) and after timing (the clock its entries are stamped from).
    if scope == GlobalScopeKind::Window {
        engine.eval(include_str!("intersection_observer.js"))?;
    }
    // `MessageChannel` / `MessagePort` / `BroadcastChannel` / `MessageEvent`.
    // After `structured_clone` so `postMessage` can clone its argument.
    messaging::install_messaging_surface(engine)?;
    // `crypto.getRandomValues` / `crypto.randomUUID` over the host random source.
    crypto::install_crypto_surface(engine)?;
    // `Worker`: a second agent of the same engine on its own thread. After
    // `messaging` so the transfer-list helpers and `MessageEvent` exist.
    worker::install_worker_surface(engine)?;

    // Window platform services: `location` (reflecting the document URL), plus
    // `localStorage` / `history` as they land. After `dom` so `document` exists.
    platform::install_platform_surface(engine)?;
    // IndexedDB, in window and worker scopes. After `structured_clone`, which
    // stores values, and `platform`, whose `DOMStringList` it returns.
    indexeddb::install_indexeddb_surface(engine)?;
    // The private dispatch core, read by the surfaces above at install.
    engine.eval("delete globalThis.__eventCore")?;

    if scope == GlobalScopeKind::Window {
        frames::install_frame_surface(engine)?;
    }

    // The `__reportResult` sink for the testharness results bridge. The completion
    // callback that calls it is registered later (after testharness loads).
    harness::install_report_sink(engine)?;
    Ok(())
}

/// `setTimeout` / `setInterval` / `clearTimeout` / `clearInterval` over a private
/// queue, drained by `__runTimers(budget)` in `(delay, insertion)` order.
const EVENT_LOOP_BOOTSTRAP: &str = r#"
(function() {
  'use strict';
  var apply = Reflect.apply;
  var timerNumber = Number;
  var push = Array.prototype.push;
  var splice = Array.prototype.splice;
  // The `this` a timer callback is invoked with is HTML's "relevant global
  // object": the browsing context's WindowProxy, which `globalThis` already is.
  var ownerGlobal = globalThis;
  // HTML timers task source: pending timer tasks wait here until the Rust host
  // asks `__runTimers` to perform one task boundary.
  var state = globalThis.__agentTimers;
  if (!state) {
    var queue = Object.create(null);
    queue.length = 0;
    state = globalThis.__agentTimers = {
      timers: queue, nextId: 1, now: 0, domNodes: new WeakSet(),
      domWrappers: new WeakMap(), domWrapperGroups: new WeakMap(), domOwners: new WeakMap(),
      domDocumentMetadata: new WeakMap(),
      domXPathResults: new WeakMap(),
      domTemplateContents: new WeakMap(), domEventTrust: new WeakMap(),
      eventTimestamps: new WeakMap(),
      domMouseEvents: new WeakMap(), domNodeDispatch: new WeakMap(), domFormRefs: new WeakMap(),
      domValidityObjects: new WeakMap(), domValidityOwners: new WeakMap(),
      domValidityCreators: new WeakMap(), domInvalidEventCreators: new WeakMap()
    };
  }
  var timers = state.timers;
  var realm = globalThis.__realmId || 0;
  function schedule(cb, delay, repeat) {
    var d = +delay || 0; if (d < 0) d = 0;
    var id = state.nextId++;
    apply(push, timers, [{ id: id, cb: cb, global: ownerGlobal, delay: d, at: state.now + d, seq: id, realm: realm, repeat: !!repeat }]);
    return id;
  }
  globalThis.setTimeout = function(cb, delay) { return schedule(cb, delay, false); };
  globalThis.setInterval = function(cb, delay) { return schedule(cb, delay, true); };
  globalThis.clearTimeout = function(id) {
    for (var i = 0; i < timers.length; i++) {
      if (timers[i].id === id && timers[i].realm === realm) { apply(splice, timers, [i, 1]); return; }
    }
  };
  globalThis.clearInterval = globalThis.clearTimeout;
  // A host task on the timer queue that no page id names, so clearTimeout
  // cannot drop it (IndexedDB's deliveries; the bootstrap that takes it
  // deletes it).
  var hostTaskId = {};
  globalThis.__hostTask = function(cb) {
    var seq = state.nextId++;
    apply(push, timers, [{ id: hostTaskId, cb: cb, global: ownerGlobal, delay: 0, at: state.now, seq: seq, realm: realm, repeat: false }]);
  };
  // Legacy accessor methods (ECMAScript Annex B.2.2.2 to B.2.2.5), for an
  // engine without them. WPT's IndexedDB support.js uses __defineSetter__.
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
  // A user-agent task: queued with the timers, but under an id no page
  // clearTimeout can name. The first private consumer captures and deletes it.
  Object.defineProperty(globalThis, '__queueTask', { configurable: true, value: function(cb) {
    var seq = state.nextId++;
    apply(push, timers, [{ id: {}, cb: cb, global: ownerGlobal, delay: 0, at: state.now, seq: seq, realm: realm, repeat: false }]);
  } });
  // Legacy escape() / unescape() (ECMAScript Annex B): percent-escape bytes
  // (%XX) and code units > 255 (%uXXXX). Some WPT tests build byte sequences
  // with escape(); provide them if the engine doesn't.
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
  // btoa() / atob() (base64 of a binary string). Each char is one byte (0-255);
  // btoa throws on a code unit > 255. Provided if the engine lacks them.
  if (typeof globalThis.btoa !== 'function') {
    var B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    globalThis.btoa = function(s) {
      s = String(s); var out = '';
      for (var i = 0; i < s.length; i += 3) {
        var c0 = s.charCodeAt(i);
        var c1 = i + 1 < s.length ? s.charCodeAt(i + 1) : 0;
        var c2 = i + 2 < s.length ? s.charCodeAt(i + 2) : 0;
        if (c0 > 255 || c1 > 255 || c2 > 255) throw new RangeError("btoa: code unit out of range");
        var n = (c0 << 16) | (c1 << 8) | c2;
        out += B64.charAt((n >> 18) & 63) + B64.charAt((n >> 12) & 63);
        out += (i + 1 < s.length) ? B64.charAt((n >> 6) & 63) : '=';
        out += (i + 2 < s.length) ? B64.charAt(n & 63) : '=';
      }
      return out;
    };
    globalThis.atob = function(s) {
      s = String(s).replace(/[ \t\n\f\r]/g, '');
      if (s.length % 4 === 1) throw new RangeError("atob: invalid length");
      s = s.replace(/=+$/, '');
      var out = '', buf = 0, bits = 0;
      for (var i = 0; i < s.length; i++) {
        var idx = B64.indexOf(s.charAt(i));
        if (idx < 0) throw new RangeError("atob: invalid character");
        buf = (buf << 6) | idx; bits += 6;
        if (bits >= 8) { bits -= 8; out += String.fromCharCode((buf >> bits) & 0xFF); }
      }
      return out;
    };
  }
  // Fire due timers. `nowMs` undefined => cooperative (disk path): fire everything
  // in (delay, seq) order, ignoring real time. `nowMs` given => real-time gate
  // (deferred drive loop): advance the virtual clock and fire only timers whose
  // `at` has elapsed, in (at, seq) order — so a short abort timer fires at its real
  // delay while the far-future testharness timeout stays pending.
  globalThis.__runTimers = function(budget, nowMs) {
    budget = timerNumber(budget);
    var realtime = (nowMs !== undefined);
    if (realtime) nowMs = timerNumber(nowMs);
    if (realtime && nowMs > state.now) state.now = nowMs;
    var fired = 0;
    while (fired < budget) {
      // Cooperative mode fires by delay order, ignoring real time, so an
      // in-flight fetch must hold the queue or the far-future harness timeout
      // runs first. Real-time mode has the `at > state.now` gate for that, and a due
      // timer must still fire while a fetch is outstanding — an XHR `timeout`
      // and `AbortSignal.timeout` exist precisely to interrupt one.
      var pending = globalThis.__pending;
      if (!realtime && ((pending && Object.keys(pending).length > 0) || state.rawInFlight > 0)) break;
      var idx = -1, bestKey = 0, bestSeq = 0;
      for (var i = 0; i < timers.length; i++) {
        var t = timers[i];
        if (realtime && t.at > state.now) continue; // not due yet
        var key = realtime ? t.at : t.delay;
        if (idx < 0 || key < bestKey || (key === bestKey && t.seq < bestSeq)) { idx = i; bestKey = key; bestSeq = t.seq; }
      }
      if (idx < 0) break; // nothing eligible
      var due = apply(splice, timers, [idx, 1])[0];
      // Advance the virtual clock to the fired task's due time in both modes, so
      // performance.now() reports elapsed time in cooperative (disk) runs too.
      if (due.at > state.now) state.now = due.at;
      fired++;
      if (due.repeat) { due.at = state.now + due.delay; due.seq = state.nextId++; apply(push, timers, [due]); }
      if (typeof globalThis.__traceProtocol === 'function') globalThis.__traceProtocol('timer_realm', 'performed', 'realm=' + due.realm + ';sequence=' + due.seq);
      var reportTimerException = state.taskHooks[due.realm].__reportListenerException;
      try { apply(due.cb, due.global, []); }
      catch (ex) { reportTimerException(ex); }
      // If a timer callback issued a deferred fetch (left a pending entry), stop so
      // the host drive loop can settle it before later timers (e.g. the harness
      // timeout) fire. No-op when nothing is pending (the disk path).
      var p = globalThis.__pending;
      if ((p && Object.keys(p).length > 0) || state.rawInFlight > 0) break;
    }
    return fired;
  };
  // The timers' monotonic clock, in ms since the runtime started. `performance`
  // reads this so a virtual-clock harness run stays deterministic.
  globalThis.__virtualNow = function() { return state.now; };
  // queueMicrotask: the HTML entry point onto the VM's own microtask queue, so it
  // interleaves with promise reactions and drains at the existing checkpoint.
  globalThis.queueMicrotask = function(callback) {
    if (typeof callback !== 'function') {
      throw new TypeError('queueMicrotask: callback is not callable');
    }
    var reportMicrotaskException = state.taskHooks[realm].__reportListenerException;
    Promise.resolve().then(function() {
      // "Report the exception" rather than rejecting an invisible promise.
      try { callback(); } catch (ex) { reportMicrotaskException(ex); }
    });
  };
  // Milliseconds until the next timer is due (real-time), or -1 if none. The drive
  // loop sleeps at most this long so a timer fires near its real deadline.
  globalThis.__nextTimerDelay = function() {
    var best = -1;
    for (var i = 0; i < timers.length; i++) {
      var d = timers[i].at - state.now; if (d < 0) d = 0;
      if (best < 0 || d < best) best = d;
    }
    return best;
  };
})();
"#;

/// `EventTarget` (with the global as one) + a minimal `Event`. Listeners are kept
/// per target keyed by type; `dispatchEvent` calls them synchronously over a copy.
const EVENT_TARGET_BOOTSTRAP: &str = r#"
(function() {
  // Shared across the agent's realms, then hidden with __agentTimers. Public
  // redispatch must clear trust even when a UA event came from another realm.
  var uaEventTrust = globalThis.__agentTimers.domEventTrust;
  var trustGet = WeakMap.prototype.get, trustSet = WeakMap.prototype.set;
  var trustApply = Reflect.apply;
  var eventNow = globalThis.__realmClock.now;
  var eventTimestamps = globalThis.__agentTimers.eventTimestamps;
  var defineEventProperty = Object.defineProperty;
  function getEventTrust() {
    var trusted = trustApply(trustGet, uaEventTrust, [this]);
    if (trusted === undefined) throw new evTypeError('Illegal invocation');
    return trusted;
  }
  function initializeEventState(event, trusted) {
    if (trustApply(trustGet, eventTimestamps, [event]) !== undefined)
      throw new evTypeError('Event is already initialized');
    trustApply(trustSet, eventTimestamps, [event, eventNow()]);
    trustApply(trustSet, uaEventTrust, [event, trusted]);
    defineEventProperty(event, 'isTrusted', { __proto__: null, enumerable: true, get: getEventTrust });
  }
  var nodeDispatch = globalThis.__agentTimers.domNodeDispatch;
  var mouseEvents = globalThis.__agentTimers.domMouseEvents;
  function clearUAEventTrust(event) {
    if (trustApply(trustGet, uaEventTrust, [event]) !== undefined) {
      trustApply(trustSet, uaEventTrust, [event, false]);
    }
  }
  // Shared EventTarget over the Rust listener registry (genet-events). The
  // registry owns listener order, phases, once/passive and the dispatch walk; a
  // callback itself stays here, on its target (a WeakMap entry keyed by the
  // wrapper), so a detached node and its listeners are collected together. The
  // realm's `evHook`, handed to every native dispatch, is how Rust runs one.
  function eventOpts(arg) {
    if (arg && typeof arg === 'object') {
      return { capture: !!arg.capture, once: !!arg.once, passive: !!arg.passive };
    }
    return { capture: !!arg, once: false, passive: false };
  }
  var evAdd = globalThis.__evAdd, evRemove = globalThis.__evRemove, evDispatch = globalThis.__evDispatch;
  var evComposed = globalThis.__evComposedPath, evNonPassive = globalThis.__evHasNonPassive;
  var evHasListeners = globalThis.__evHasListeners, evNewId = globalThis.__evNewId, evDrop = globalThis.__evDropObject;
  // A task the bootstrap queues itself runs its body through this, so the
  // events it fires are dispatched from a task (see `BOOTSTRAP_HANDOFFS`).
  globalThis.__agentTimers.eventTask = globalThis.__evTask;
  delete globalThis.__evAdd; delete globalThis.__evRemove; delete globalThis.__evDispatch;
  delete globalThis.__evComposedPath; delete globalThis.__evHasNonPassive;
  delete globalThis.__evHasListeners; delete globalThis.__evNewId; delete globalThis.__evDropObject;
  delete globalThis.__evTask;
  var evApply = Reflect.apply, evString = String, evCreate = Object.create, evSplit = String.prototype.split;
  var evTypeError = TypeError;
  var evGet = WeakMap.prototype.get, evSet = WeakMap.prototype.set;
  // Agent-wide, so every realm names one window or EventTarget object by one key.
  var targetKeys = globalThis.__agentTimers.eventTargetKeys;
  if (!targetKeys) targetKeys = globalThis.__agentTimers.eventTargetKeys = new WeakMap();
  var windows = globalThis.__agentTimers.eventWindows;
  if (!windows) {
    // Windows are held weakly: a strong entry would keep a discarded browsing
    // context's realm alive for the agent's life. The first realm's WeakRef
    // makes every entry, so an entry does not hold its own window's realm.
    windows = globalThis.__agentTimers.eventWindows = evCreate(null);
    windows.make = function(target) { return new WeakRef(target); };
    windows.deref = WeakRef.prototype.deref;
    windows.live = evCreate(null);
  }
  // Agent-wide too: a node keeps its listeners when it is adopted into another
  // realm or its creation realm is discarded, and any realm's hook can run them.
  var callbackState = globalThis.__agentTimers.eventCallbacks;
  if (!callbackState) {
    callbackState = globalThis.__agentTimers.eventCallbacks =
      { stores: new WeakMap(), ids: new WeakMap(), next: 1 };   // target -> {id: cb}; cb -> id
  }
  var callbackStores = callbackState.stores, callbackIds = callbackState.ids;
  var dropRegistry = typeof FinalizationRegistry === 'function'
    ? new FinalizationRegistry(function(id) { evDrop(id); }) : null;
  // A window is named per realm, not per object: the WindowProxy outlives a
  // navigation, but its listeners belong to the page, so they must not.
  var ownWindowKey = null;
  function windowKey() {
    if (ownWindowKey === null) {
      var id = evNewId();
      for (var old in windows.live) {
        if (evApply(windows.deref, windows.live[old], []) === undefined) delete windows.live[old];
      }
      ownWindowKey = 'w' + id; windows.live[id] = windows.make(globalThis);
    }
    return ownWindowKey;
  }
  function keyOf(target) {
    if (target === globalThis) return windowKey();
    var key = evApply(evGet, targetKeys, [target]);
    if (key !== undefined) return key;
    var id = evNewId();
    key = 'o' + id;
    if (dropRegistry) dropRegistry.register(target, id);
    evApply(evSet, targetKeys, [target, key]);
    return key;
  }
  function callbackId(callback) {
    var id = evApply(evGet, callbackIds, [callback]);
    if (id === undefined) { id = callbackState.next++; evApply(evSet, callbackIds, [callback, id]); }
    return id;
  }
  // `ref` is a node wrapper's reflector (the registry keys nodes by it); other
  // targets are keyed through `keyOf`.
  function addListener(target, ref, type, callback, options) {
    type = evString(type);
    if (callback === null || callback === undefined) return;
    if (typeof callback !== 'function' && typeof callback !== 'object') {
      throw new evTypeError("Failed to execute 'addEventListener': parameter 2 is not of type 'EventListener'.");
    }
    var o = eventOpts(options);
    var id = callbackId(callback);
    var flags = (o.capture ? 'c' : '') + (o.once ? 'o' : '') + (o.passive ? 'p' : '');
    if (evAdd(ref !== undefined ? ref : keyOf(target), type, evString(id), flags) === '1') {
      var store = evApply(evGet, callbackStores, [target]);
      if (!store) { store = evCreate(null); evApply(evSet, callbackStores, [target, store]); }
      store[id] = callback;
    }
  }
  function removeListener(target, ref, type, callback, options) {
    type = evString(type);
    if (callback === null || callback === undefined) return;
    var id = evApply(evGet, callbackIds, [callback]);
    if (id === undefined) return;
    var o = eventOpts(options);
    var removed = evRemove(ref !== undefined ? ref : keyOf(target), type, evString(id), o.capture ? '1' : '0');
    if (removed === '2') {
      var store = evApply(evGet, callbackStores, [target]);
      if (store) delete store[id];
    }
  }
  // The DOM bootstrap supplies what only it can: wrapping a node key and the
  // form activation behaviours.
  var nodeOps = null;
  // Platform objects on the current dispatch's path past its target (an
  // IndexedDB request's transaction and database), by key.
  var pathObjects = null;
  function resolveKey(key, objectTarget) {
    var kind = key.charAt(0), rest = key.slice(1);
    if (kind === 'n') return nodeOps ? nodeOps.resolve(rest) : null;
    if (kind === 'w') {
      var ref = windows.live[rest];
      return (ref && evApply(windows.deref, ref, [])) || null;
    }
    if (pathObjects && pathObjects[key]) return pathObjects[key];
    return objectTarget;
  }
  // Rust-initiated callbacks. `invoke` runs one listener and reports the event's
  // flags back as a bitmask (1 stop, 2 stop-immediate, 4 canceled, 8 threw).
  // A `k` flag means Rust checkpoints after the listener: what it threw waits
  // here and the passive flag stays set until `finish`, which reports, clears
  // and returns the flags again. Passed to every native dispatch: Rust calls
  // back through the realm's own code.
  var thrown = evCreate(null), thrownCount = 0;
  function eventBits(c) {
    return (c.__stop ? 1 : 0) + (c.__stopImmediate ? 2 : 0) + (c.__canceled ? 4 : 0);
  }
  function evHook(op, a, b, c, d, e, f, g) {
    if (op === 'invoke') {
      var current = resolveKey(a, g);
      var store = current && evApply(evGet, callbackStores, [current]);
      var callback = store && store[b];
            if (callback === undefined || callback === null) return '0';
      var target = d ? resolveKey(d, g) : null;
      c.target = target; c.srcElement = target; c.currentTarget = current;
      var keep = e.indexOf('k') > 0;
      c.eventPhase = +e.charAt(0); c.__inPassive = e.indexOf('p') > 0; c.__eid = +f;
      var threw = 0;
      try {
        if (typeof callback === 'function') {
          evApply(callback, current, [c]);
        } else {
          var handler = callback.handleEvent;
          if (typeof handler !== 'function') throw new evTypeError('EventListener.handleEvent is not callable');
          evApply(handler, callback, [c]);
        }
      } catch (ex) {
        // IndexedDB aborts a transaction whose request listener threw.
        c.__listenerThrew = true;
        if (keep) { thrown[thrownCount++] = ex; threw = 8; }
        else reportException(ex, '', 'Uncaught (in listener): ');
      }
      if (!keep) c.__inPassive = false;
      return evString(eventBits(c) + threw);
    }
    if (op === 'finish') {
      if (a) {
        var ex = thrown[--thrownCount];
        delete thrown[thrownCount];
        reportException(ex, '', 'Uncaught (in listener): ');
      }
      b.__inPassive = false;
      return evString(eventBits(b));
    }
    if (op === 'activationTarget') return nodeOps && nodeOps.activationTarget(resolveKey(a)) ? '1' : '0';
    if (op === 'activate') { if (nodeOps) nodeOps.activate(resolveKey(a), b); return ''; }
    return '';
  }
  // `parents`: for a non-node target, the objects its event propagates to,
  // nearest first ("get the parent" of an IDBRequest is its transaction).
  function dispatchTo(target, ref, event, windowKey, activation, parents) {
    event.__dispatch = true;
    var flags = (event.bubbles ? 'b' : '') + (event.composed ? 'c' : '') + (event.__stop ? 's' : '') +
      (event.__stopImmediate ? 'i' : '') + (event.__canceled ? 'x' : '') + (activation ? 'a' : '');
    var out = '00', savedPath = pathObjects, parentKeys = '';
    if (parents && parents.length) {
      pathObjects = evCreate(null);
      for (var p = 0; p < parents.length; p++) {
        var parentKey = keyOf(parents[p]);
        pathObjects[parentKey] = parents[p];
        parentKeys += (p ? ',' : '') + parentKey;
      }
    }
    try {
      out = evDispatch(ref !== undefined ? ref : keyOf(target), event, target, windowKey || '', evString(event.type), flags, evHook, parentKeys);
    } finally {
      pathObjects = savedPath;
      // DOM clears the transient state after dispatch; `clearTargets` also
      // nulls the target of an event that ended inside a shadow tree.
      event.__dispatch = false; event.currentTarget = null; event.eventPhase = 0;
      event.__stop = false; event.__stopImmediate = false; event.__eid = 0;
      event.target = out.charAt(1) === '1' ? null : target;
      event.srcElement = event.target;
    }
    return out.charAt(0) !== '1';
  }
  function composedPathOf(event) {
    var id = event.__eid;
    if (!id) return [];
    var list = evComposed(evString(id));
    if (!list) return [];
    var keys = evApply(evSplit, list, [',']), out = [];
    for (var i = 0; i < keys.length; i++) {
      var entry = resolveKey(keys[i], event.currentTarget);
      if (entry) out[out.length] = entry;
    }
    return out;
  }
  globalThis.__agentTimers.eventHasListeners = function(target) {
    return evHasListeners(keyOf(target)) === '1';
  };
  Object.defineProperty(globalThis, '__eventCore', { configurable: true, writable: true, value: {
    add: addListener, remove: removeListener, dispatch: dispatchTo, composedPath: composedPathOf,
    initializeEventState: initializeEventState,
    windowKey: function() { return windowKey().slice(1); },
    hasNonPassive: function(ref, type, windowKey) { return evNonPassive(ref, evString(type), windowKey || '') === '1'; },
    setNodeOps: function(ops) { nodeOps = ops; }
  } });
  function EventTarget() {}
  EventTarget.prototype.addEventListener = function(type, cb, opts) {
    addListener(this, undefined, type, cb, opts);
  };
  EventTarget.prototype.removeEventListener = function(type, cb, opts) {
    removeListener(this, undefined, type, cb, opts);
  };
  EventTarget.prototype.dispatchEvent = function(event) {
    if (event.__initialized === false || event.__dispatch) {
      throw new DOMException("The event is not initialized or is being dispatched.", "InvalidStateError");
    }
    clearUAEventTrust(event);
    var dispatcher = trustApply(trustGet, nodeDispatch, [this]);
    if (dispatcher) return trustApply(dispatcher, this, [event]);
    return dispatchTo(this, undefined, event, '', false);
  };
  globalThis.EventTarget = EventTarget;

  function Event(type, init) {
    initializeEventState(this, false);
    this.type = type;
    init = init || {};
    this.bubbles = !!init.bubbles;
    this.cancelable = !!init.cancelable;
    // `composed` decides whether this event escapes a shadow boundary. Read at
    // dispatch time to build the propagation path; false by default, which is
    // why a `click` script constructs without it stops at the shadow root.
    this.composed = !!init.composed;
    this.defaultPrevented = false;
    this.__canceled = false;
    this.__eid = 0;
    this.eventPhase = 0; // NONE until dispatch sets the phase
    this.target = null;
    this.currentTarget = null;
    // Initialized flag (DOM §dom-event-initevent). A constructed Event is
    // initialized; an event from document.createEvent() is NOT until initEvent()
    // runs — dispatchEvent throws InvalidStateError before then.
    this.__initialized = true;
  }
  defineEventProperty(Event.prototype, 'timeStamp', { configurable: true, enumerable: true,
    get: function() {
      var stamp = trustApply(trustGet, eventTimestamps, [this]);
      if (stamp === undefined) throw new evTypeError('Illegal invocation');
      return stamp;
    }
  });
  Event.prototype.preventDefault = function() {
    // A passive listener (addEventListener {passive:true}) cannot cancel the
    // default action — preventDefault is a no-op while one is firing (DOM;
    // __inPassive is set around the listener call in dom.rs's `fire`).
    if (this.cancelable && !this.__inPassive) {
      this.__canceled = true;
      this.defaultPrevented = true;
    }
  };
  // Legacy alias: `event.returnValue = false` is preventDefault(); reading it
  // reflects whether the default is still allowed (DOM, Window event handlers).
  Object.defineProperty(Event.prototype, 'returnValue', {
    configurable: true,
    get: function() { return !this.__canceled; },
    set: function(v) { if (!v) { this.preventDefault(); } },
  });
  globalThis.Event = Event;

  function UIEvent(type, init) {
    Event.call(this, type, init);
    init = init || {};
    this.view = init.view || null;
    this.detail = Number(init.detail || 0);
  }
  UIEvent.prototype = Object.create(Event.prototype);
  UIEvent.prototype.constructor = UIEvent;
  globalThis.UIEvent = UIEvent;

  function initializeMouseEvent(type, init) {
    UIEvent.call(this, type, init);
    init = init || {};
    this.screenX = Number(init.screenX || 0);
    this.screenY = Number(init.screenY || 0);
    this.clientX = Number(init.clientX || 0);
    this.clientY = Number(init.clientY || 0);
    this.ctrlKey = !!init.ctrlKey;
    this.shiftKey = !!init.shiftKey;
    this.altKey = !!init.altKey;
    this.metaKey = !!init.metaKey;
    this.button = Number(init.button || 0);
    this.buttons = Number(init.buttons || 0);
    this.relatedTarget = init.relatedTarget || null;
  }
  function MouseEvent(type, init) {
    if (!new.target) throw new TypeError('MouseEvent requires new');
    trustApply(initializeMouseEvent, this, [type, init]);
    trustApply(trustSet, mouseEvents, [this, true]);
  }
  MouseEvent.prototype = Object.create(UIEvent.prototype);
  MouseEvent.prototype.constructor = MouseEvent;
  globalThis.MouseEvent = MouseEvent;

  // PointerEvent extends MouseEvent (Pointer Events): pointer identity + geometry.
  function PointerEvent(type, init) {
    if (!new.target) throw new TypeError("PointerEvent requires new");
    trustApply(initializeMouseEvent, this, [type, init]);
    trustApply(trustSet, mouseEvents, [this, true]);
    init = init || {};
    this.pointerId = Number(init.pointerId || 0);
    this.width = Number(init.width || 1);
    this.height = Number(init.height || 1);
    this.pressure = Number(init.pressure || 0);
    this.tangentialPressure = Number(init.tangentialPressure || 0);
    this.tiltX = Number(init.tiltX || 0);
    this.tiltY = Number(init.tiltY || 0);
    this.twist = Number(init.twist || 0);
    this.pointerType = init.pointerType !== undefined ? String(init.pointerType) : '';
    this.isPrimary = !!init.isPrimary;
  }
  PointerEvent.prototype = Object.create(MouseEvent.prototype);
  PointerEvent.prototype.constructor = PointerEvent;
  globalThis.PointerEvent = PointerEvent;

  // WheelEvent extends MouseEvent (CSSOM View / UI Events): scroll deltas.
  var WHEEL_MODE = { PIXEL: 0, LINE: 1, PAGE: 2 };
  function WheelEvent(type, init) {
    if (!new.target) throw new TypeError("WheelEvent requires new");
    trustApply(initializeMouseEvent, this, [type, init]);
    trustApply(trustSet, mouseEvents, [this, true]);
    init = init || {};
    this.deltaX = Number(init.deltaX || 0);
    this.deltaY = Number(init.deltaY || 0);
    this.deltaZ = Number(init.deltaZ || 0);
    this.deltaMode = Number(init.deltaMode || 0);
  }
  WheelEvent.prototype = Object.create(MouseEvent.prototype);
  WheelEvent.prototype.constructor = WheelEvent;
  WheelEvent.DOM_DELTA_PIXEL = WHEEL_MODE.PIXEL;
  WheelEvent.DOM_DELTA_LINE = WHEEL_MODE.LINE;
  WheelEvent.DOM_DELTA_PAGE = WHEEL_MODE.PAGE;
  globalThis.WheelEvent = WheelEvent;

  // KeyboardEvent extends UIEvent (UI Events): key identity + modifiers.
  function KeyboardEvent(type, init) {
    UIEvent.call(this, type, init);
    init = init || {};
    this.key = init.key !== undefined ? String(init.key) : '';
    this.code = init.code !== undefined ? String(init.code) : '';
    this.location = Number(init.location || 0);
    this.ctrlKey = !!init.ctrlKey;
    this.shiftKey = !!init.shiftKey;
    this.altKey = !!init.altKey;
    this.metaKey = !!init.metaKey;
    this.repeat = !!init.repeat;
    this.isComposing = !!init.isComposing;
  }
  KeyboardEvent.prototype = Object.create(UIEvent.prototype);
  KeyboardEvent.prototype.constructor = KeyboardEvent;
  KeyboardEvent.prototype.getModifierState = function(k) {
    switch (String(k)) {
      case 'Control': return this.ctrlKey;
      case 'Shift': return this.shiftKey;
      case 'Alt': return this.altKey;
      case 'Meta': return this.metaKey;
      default: return false;
    }
  };
  globalThis.KeyboardEvent = KeyboardEvent;

  // Touch + TouchList + TouchEvent (Touch Events). A Touch is a plain data
  // object (not an Event); TouchList is array-like; TouchEvent extends UIEvent
  // and carries the three touch lists plus the modifier flags.
  function Touch(init) {
    init = init || {};
    this.identifier = Number(init.identifier || 0);
    this.target = init.target || null;
    this.screenX = Number(init.screenX || 0);
    this.screenY = Number(init.screenY || 0);
    this.clientX = Number(init.clientX || 0);
    this.clientY = Number(init.clientY || 0);
    this.pageX = Number(init.pageX || 0);
    this.pageY = Number(init.pageY || 0);
    this.radiusX = Number(init.radiusX || 0);
    this.radiusY = Number(init.radiusY || 0);
    this.rotationAngle = Number(init.rotationAngle || 0);
    this.force = Number(init.force || 0);
  }
  globalThis.Touch = Touch;
  function makeTouchList(touches) {
    var list = { length: touches.length };
    for (var i = 0; i < touches.length; i++) { list[i] = touches[i]; }
    list.item = function(i) { return this[i] || null; };
    return list;
  }
  globalThis.TouchList = function() { return makeTouchList([]); };
  function TouchEvent(type, init) {
    UIEvent.call(this, type, init);
    init = init || {};
    this.touches = makeTouchList(init.touches || []);
    this.targetTouches = makeTouchList(init.targetTouches || []);
    this.changedTouches = makeTouchList(init.changedTouches || []);
    this.ctrlKey = !!init.ctrlKey;
    this.shiftKey = !!init.shiftKey;
    this.altKey = !!init.altKey;
    this.metaKey = !!init.metaKey;
  }
  TouchEvent.prototype = Object.create(UIEvent.prototype);
  TouchEvent.prototype.constructor = TouchEvent;
  globalThis.TouchEvent = TouchEvent;

  // The Window's listeners are registered against `globalThis` **itself**, not a
  // private EventTarget instance, so the window the registry puts at the top of
  // a connected node's path is the object `window.addEventListener` registers.
  //
  // The options argument is forwarded, so `{capture, once, passive}` reaches the
  // window too (dropping it silently made every window listener non-passive).
  globalThis.addEventListener = function(type, cb, opts) {
    EventTarget.prototype.addEventListener.call(globalThis, type, cb, opts);
  };
  globalThis.removeEventListener = function(type, cb, opts) {
    EventTarget.prototype.removeEventListener.call(globalThis, type, cb, opts);
  };
  globalThis.dispatchEvent = function(event) {
    return EventTarget.prototype.dispatchEvent.call(globalThis, event);
  };
  // "Report the exception" (HTML): fire an ErrorEvent-shaped `error` event at
  // the global, then fall back to the console. This is what a listener's
  // exception does instead of propagating out of dispatchEvent — and it is how
  // testharness.js notices: it does `addEventListener("error", …)` and reads
  // `message` / `error` / `filename` / `lineno` / `colno` to fail the running
  // test. Guard against recursion: a throwing error-listener must not re-enter.
  var reporting = false;
  var reportString = String, reportError = Error;
  var reportConsole = globalThis.console && globalThis.console.error;
  var workerErrorSink = null;
  Object.defineProperty(globalThis, '__setWorkerErrorSink', {
    configurable: true, writable: true, enumerable: false,
    value: function(sink) {
      workerErrorSink = sink;
      delete globalThis.__setWorkerErrorSink;
    }
  });
  function reportException(ex, filename, label) {
    var msg = (ex && ex.message !== undefined) ? reportString(ex.message) : reportString(ex);
    if (!reporting) {
      reporting = true;
      try {
        var ev = new Event('error', { cancelable: true });
        ev.message = msg;
        ev.error = ex;
        ev.filename = filename || '';
        ev.lineno = 0;
        ev.colno = 0;
        var notCanceled = trustApply(EventTarget.prototype.dispatchEvent, globalThis, [ev]);
        // A dedicated worker's unhandled error is also reported to its owner:
        // the sink is installed only by the worker scope.
        if (notCanceled && workerErrorSink) {
          workerErrorSink(msg, ev.filename, ev.lineno, ev.colno);
        }
      } catch (ignored) {
        // An error handler that itself threw: fall through to the console.
      }
      reporting = false;
    }
    if (reportConsole) {
      trustApply(reportConsole, undefined, [label + msg]);
    }
  }
  globalThis.__reportListenerException = function(ex) {
    reportException(ex, '', 'Uncaught (in listener): ');
  };
  globalThis.__reportScriptException = function(message, filename) {
    reportException(new reportError(reportString(message)), reportString(filename || ''), 'Uncaught: ');
  };
  // The agent queue can report callback exceptions without consulting a public
  // global that an authored page may replace.
  globalThis.__agentTimers.reportException = globalThis.__reportListenerException;
})();
"#;

/// A JS string literal (quotes + minimal escaping) for embedding a Rust string in
/// evaluated source. Used to build the `location` object from URL components and to
/// carry a fetch outcome's JSON into `__fetchSettle`. U+2028 / U+2029 are escaped
/// because, unescaped, they are JS line terminators that would break the eval'd
/// source (a header value or URL can contain them).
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

/// Push the stringified first argument into `HostState::console`.
fn record_console<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
    let arg = cx.arg(0);
    let line = cx.value_to_string(&arg)?;
    if let Some(data) = cx.host_data() {
        if let Some(host) = data.downcast_ref::<RefCell<HostState>>() {
            host.borrow_mut().console.push(line);
        }
    }
    Ok(cx.undefined())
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

struct ConsoleLog;
impl<E: ScriptEngine> NativeFn<E> for ConsoleLog {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        record_console::<E>(cx)
    }
}

struct ConsoleError;
impl<E: ScriptEngine> NativeFn<E> for ConsoleError {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        record_console::<E>(cx)
    }
}

/// Read argument `i` as an `f64`. JS numbers cross the native boundary as strings
/// (the `CallCx` surface marshals no numbers), so this stringifies then parses;
/// a non-numeric or absent argument is `0.0`.
fn scroll_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<f64, E::Error> {
    let v = cx.arg(i);
    let s = cx.value_to_string(&v)?;
    Ok(s.trim().parse::<f64>().unwrap_or(0.0))
}

/// The document scroll the host last synced into [`HostState`] (`(0, 0)` if host
/// data is unavailable).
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

/// Store the document scroll script set, for the host to clamp + apply. Clears any
/// pending `scrollIntoView` (an absolute scroll command supersedes it — last wins).
fn write_scroll<E: ScriptEngine>(cx: &mut E::CallCx<'_>, scroll: (f32, f32)) {
    if let Some(data) = cx.host_data() {
        if let Some(host) = data.downcast_ref::<RefCell<HostState>>() {
            // A host with geometry scrolls now and answers with the clamped offset.
            let geometry = host.borrow().geometry.clone();
            let scroll = geometry.map_or(scroll, |g| g.set_viewport_scroll(scroll.0, scroll.1));
            let mut host = host.borrow_mut();
            host.viewport_scroll = scroll;
            host.scroll_into_view = None;
        }
    }
}

/// `__scrollIntoView(elementRef)` → record the element as the host's pending
/// scroll-into-view target (`Element.scrollIntoView`); the host resolves it after
/// the run.
struct ScrollIntoView;
impl<E: ScriptEngine> NativeFn<E> for ScrollIntoView {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        if let Some(node) = cx.owned_node(&el)? {
            node.with_host(|host| host.scroll_into_view = Some(node.id()));
        }
        Ok(cx.undefined())
    }
}

/// `__scrollTo(x, y)` → set the document scroll absolutely (`window.scrollTo`).
struct ScrollTo;
impl<E: ScriptEngine> NativeFn<E> for ScrollTo {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let x = scroll_arg::<E>(cx, 0)? as f32;
        let y = scroll_arg::<E>(cx, 1)? as f32;
        write_scroll::<E>(cx, (x, y));
        Ok(cx.undefined())
    }
}

/// `__scrollBy(dx, dy)` → offset the document scroll (`window.scrollBy`).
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

/// `__scrollX()` → the document scroll x as a string (`window.scrollX` `Number()`s it).
struct ScrollX;
impl<E: ScriptEngine> NativeFn<E> for ScrollX {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let x = read_scroll::<E>(cx).0;
        cx.make_string(&x.to_string())
    }
}

/// `__scrollY()` → the document scroll y as a string (`window.scrollY` `Number()`s it).
struct ScrollY;
impl<E: ScriptEngine> NativeFn<E> for ScrollY {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let y = read_scroll::<E>(cx).1;
        cx.make_string(&y.to_string())
    }
}

/// The viewport's CSS-px size from host state (`read_scroll`'s sibling).
fn read_viewport_size<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> (f32, f32) {
    cx.host_data()
        .and_then(|d| {
            d.downcast_ref::<RefCell<HostState>>()
                .map(|h| h.borrow().viewport_size)
        })
        .unwrap_or((0.0, 0.0))
}

/// `__innerWidth()` → the viewport width in CSS px as a string.
struct InnerWidth;
impl<E: ScriptEngine> NativeFn<E> for InnerWidth {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let w = read_viewport_size::<E>(cx).0;
        cx.make_string(&w.to_string())
    }
}

/// `__innerHeight()` → the viewport height in CSS px as a string.
struct InnerHeight;
impl<E: ScriptEngine> NativeFn<E> for InnerHeight {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let h = read_viewport_size::<E>(cx).1;
        cx.make_string(&h.to_string())
    }
}

/// CSSOM View reads the layout viewport, the containing window and its scale.
/// Embedded surfaces use the viewport for their outer bounds. Numbers cross the
/// native boundary as strings, like `__scroll*`, so the getters `Number()` them.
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
})();
"#;

/// `window.scrollTo` / `scrollBy` (the `(x, y)` and `{ left, top }` forms) plus the
/// `scrollX` / `scrollY` / `pageXOffset` / `pageYOffset` getters, over the `__scroll*`
/// natives. `window` is the global, so these define on `globalThis`.
const SCROLL_BOOTSTRAP: &str = r#"
(function() {
  function coords(a, b) {
    if (a && typeof a === 'object') { return [a.left || 0, a.top || 0]; }
    return [a || 0, b || 0];
  }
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

/// `postMessage` (async `message` delivery to the global) plus minimal `location`
/// and `navigator` stubs the harness touches at load. Async delivery rides the
/// event loop, so a `postMessage` only arrives after `run_event_loop`.
const SHELL_GLOBALS_BOOTSTRAP: &str = r#"
(function() {
  var nextMessageId = 1;
  globalThis.postMessage = function(data) {
    var event = new Event('message');
    var id = String(nextMessageId++);
    event.data = data;
    __traceProtocol('post_message', 'enqueue', id);
    setTimeout(function() {
      __traceProtocol('post_message', 'deliver', id);
      dispatchEvent(event);
    }, 0);
  };
  // A top-level window: parent/top are itself, no opener. testharness walks
  // `while (w != w.parent)`, so a self-referential parent terminates the walk.
  globalThis.parent = globalThis;
  globalThis.top = globalThis;
  globalThis.opener = null;
  // `globalThis.location` is installed by the `platform` surface (a live view of
  // the document URL, defaulting to about:blank); not snapshotted here.
  function Navigator() {}
  globalThis.Navigator = Navigator;
  globalThis.navigator = new Navigator();
  globalThis.navigator.userAgent = 'genet';
  globalThis.navigator.platform = '';
  globalThis.navigator.language = 'en-US';

  // Window Controls Overlay's non-installed browsing-context answer. The
  // browser lane has no app-owned native title bar, so the overlay is hidden
  // and its titlebar area is the empty DOMRect. Keep this object stable: the
  // WebIDL attribute is [SameObject], and consumers retain it for
  // `geometrychange` listeners even while it is hidden.
  // DOMRectReadOnly / DOMRect (Geometry Interfaces): four doubles in a private
  // slot, the edges derived from them.
  var rectSlots = new WeakMap();
  // geometry.js serializes rects from their slots, not their getters.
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
  Object.defineProperty(Navigator.prototype, 'windowControlsOverlay', {
    configurable: true,
    enumerable: true,
    get: function() { return windowControlsOverlay; }
  });

  // Each document owns its callback map and handle counter; the agent owns
  // the rendering pass. All shared records have null prototypes, and no
  // authored Array/Object/Function prototype method sees foreign callbacks.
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
  // As for timers, the `this` an animation-frame callback sees is the browsing
  // context's WindowProxy, which `globalThis` already is.
  rafContext.global = globalThis;
  rafState.animationContexts[rafState.animationContexts.length++] = rafContext;
  if (rafState.animationPass === undefined) rafState.animationPass = null;
  // Browsing-context teardown's task-cancelling half. The host retains this
  // closure privately (see `AgentState::cancel_realm_tasks`) rather than
  // leaving it on a global, for the same reason the queue itself is private:
  // a discarded realm's callbacks are foreign functions, and nothing authored
  // may reach them or the queue that held them.
  if (rafState.cancelRealm === undefined) {
    var cancelTimers = rafState.timers;
    var cancelSplice = Array.prototype.splice;
    rafState.cancelRealm = function(id) {
      var target = rafNumber(id);
      var webglLives = rafState.webglRealmLifetimes;
      if (webglLives && webglLives[target]) {
        webglLives[target].current.live = false;
        webglLives[target].closed = true;
        // The record was built in the discarded realm; holding it here would
        // keep that realm, and its document, alive for the agent's life.
        delete webglLives[target];
      }
      for (var t = cancelTimers.length - 1; t >= 0; t--) {
        if (cancelTimers[t].realm === target) rafApply(cancelSplice, cancelTimers, [t, 1]);
      }
      if (rafState.taskHooks) delete rafState.taskHooks[target];
      // A realm whose setup failed never reached BOOTSTRAP_HANDOFFS.
      delete rafState.eventTask; delete rafState.eventHasListeners; delete rafState.reportException;
      delete rafState.geometry; delete rafState.makeStringList;
      var contexts = rafState.animationContexts;
      for (var c = contexts.length - 1; c >= 0; c--) {
        if (contexts[c].realm !== target) continue;
        for (var m = c; m < contexts.length - 1; m++) contexts[m] = contexts[m + 1];
        delete contexts[contexts.length - 1];
        contexts.length--;
      }
      // An in-flight pass holds direct references to the retired contexts, so
      // it is rebuilt from the surviving ones rather than resumed.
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
  // Run one callback per engine boundary, so the Rust driver checkpoints
  // microtasks between callbacks, including callbacks in different realms.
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
      // Snapshot each document when its rendering step begins. A callback
      // registered from its own callback waits for the following frame.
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
        var reportFrameException = rafState.taskHooks[context.realm].__reportListenerException;
        try { rafApply(callback, context.global, [now]); }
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

  // DOMException with the legacy name→code table, so tests that construct it,
  // check `instanceof DOMException`, or read `.code`/`.name` work. (DOM methods
  // throwing the *right* exception for bad input is later, deeper work.)
  var CODES = {
    IndexSizeError: 1, HierarchyRequestError: 3, WrongDocumentError: 4,
    InvalidCharacterError: 5, NoModificationAllowedError: 7, NotFoundError: 8,
    NotSupportedError: 9, InUseAttributeError: 10, InvalidStateError: 11,
    SyntaxError: 12, InvalidModificationError: 13, NamespaceError: 14,
    InvalidAccessError: 15, TypeMismatchError: 17, SecurityError: 18,
    NetworkError: 19, AbortError: 20, URLMismatchError: 21,
    QuotaExceededError: 22, TimeoutError: 23, InvalidNodeTypeError: 24,
    DataCloneError: 25
  };
  function DOMException(message, name) {
    this.message = message === undefined ? '' : String(message);
    this.name = name === undefined ? 'Error' : String(name);
    this.code = CODES[this.name] || 0;
  }
  DOMException.prototype = Object.create(Error.prototype);
  DOMException.prototype.constructor = DOMException;
  DOMException.prototype.toString = function() { return this.name + ': ' + this.message; };
  // Legacy ALLCAPS code constants on both constructor and prototype.
  var LEGACY = {
    INDEX_SIZE_ERR: 1, HIERARCHY_REQUEST_ERR: 3, WRONG_DOCUMENT_ERR: 4,
    INVALID_CHARACTER_ERR: 5, NO_MODIFICATION_ALLOWED_ERR: 7, NOT_FOUND_ERR: 8,
    NOT_SUPPORTED_ERR: 9, INUSE_ATTRIBUTE_ERR: 10, INVALID_STATE_ERR: 11,
    SYNTAX_ERR: 12, INVALID_MODIFICATION_ERR: 13, NAMESPACE_ERR: 14,
    INVALID_ACCESS_ERR: 15, TYPE_MISMATCH_ERR: 17, SECURITY_ERR: 18,
    NETWORK_ERR: 19, ABORT_ERR: 20, URL_MISMATCH_ERR: 21,
    QUOTA_EXCEEDED_ERR: 22, TIMEOUT_ERR: 23, INVALID_NODE_TYPE_ERR: 24,
    DATA_CLONE_ERR: 25
  };
  for (var k in LEGACY) { DOMException[k] = DOMException.prototype[k] = LEGACY[k]; }
  globalThis.DOMException = DOMException;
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

    /// The host surface, exercised against any backend: global aliases resolve and
    /// `console.log` reaches host state through real JS execution.
    fn host_surface_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        // `self` and `window` are the global.
        rt.eval("if (self !== globalThis || window !== globalThis) throw new Error('alias')")
            .expect("aliases");

        // console.log records into host state, in order.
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

    /// The event loop, exercised against any backend: timers fire in `(delay,
    /// insertion)` order when drained, `clearTimeout` cancels, the budget bounds
    /// intervals.
    fn event_loop_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        // Ordering: a later-scheduled shorter delay fires first; equal delays keep
        // insertion order. A cleared timer never fires.
        rt.eval(
            "setTimeout(function(){ console.log('a'); }, 10);\
             setTimeout(function(){ console.log('b'); }, 0);\
             setTimeout(function(){ console.log('c'); }, 0);\
             var id = setTimeout(function(){ console.log('canceled'); }, 0);\
             clearTimeout(id);",
        )
        .expect("schedule");

        // Nothing fires until the loop runs.
        assert!(rt.host().borrow().console.is_empty());

        rt.run_event_loop(100).expect("drain");
        assert_eq!(rt.host().borrow().console, vec!["b", "c", "a"]);

        // setInterval re-enqueues; the budget caps total firings.
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval("var n = 0; setInterval(function(){ n++; console.log('tick'); }, 0);")
            .expect("interval");
        rt.run_event_loop(3).expect("drain capped");
        assert_eq!(rt.host().borrow().console, vec!["tick", "tick", "tick"]);
    }

    /// EventTarget, exercised against any backend: listeners fire on dispatch,
    /// `removeEventListener` detaches, `preventDefault` flips the dispatch result.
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

        // First dispatch hits both listeners; after removing onX, only x2 fires.
        assert_eq!(rt.host().borrow().console, vec!["x:x", "x2", "x2"]);

        // preventDefault on a cancelable event makes dispatchEvent return false.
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

    /// Microtasks, against any backend: Promise continuations do not run until a
    /// checkpoint, then drain to quiescence (chained `.then` runs fully), and a
    /// promise resolved inside a timer callback drains during the event loop.
    fn microtasks_work<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        rt.eval(
            "Promise.resolve('v').then(function(v){ console.log('then:' + v); });\
             Promise.resolve().then(function(){ console.log('a'); }).then(function(){ console.log('b'); });",
        )
        .expect("promise script");

        // Nothing runs until the checkpoint.
        assert!(rt.host().borrow().console.is_empty());

        rt.run_microtasks();
        // Both chains drained, in enqueue order (a's second .then is queued after the
        // first then: and a callbacks run).
        assert_eq!(rt.host().borrow().console, vec!["then:v", "a", "b"]);

        // A promise resolved inside a timer callback drains during run_event_loop.
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval("setTimeout(function(){ Promise.resolve().then(function(){ console.log('timer-microtask'); }); }, 0);")
            .expect("timer script");
        rt.run_event_loop(10).expect("loop");
        assert_eq!(rt.host().borrow().console, vec!["timer-microtask"]);
    }

    /// A microtask queued by timer task N must run before timer task N+1. This is
    /// the fine-grained checkpoint shape the batch checkpoint missed.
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

    /// A `MediaQueryList`'s `.matches` is live, and `change` fires (via
    /// `addEventListener('change')`) when the host re-evaluates after the device
    /// flips — once per genuine flip, not on a no-op re-evaluation, and both
    /// directions.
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

        // Device flips to matching + notify -> one change; `.matches` now true.
        flag.set(true);
        rt.notify_media_features_changed().expect("notify");
        rt.eval("console.log('after:' + mql.matches + '|' + __seen.join(','));")
            .expect("read");
        assert_eq!(last(&rt), "after:true|c:true");

        // Re-notify with no state change -> no new event.
        rt.notify_media_features_changed().expect("notify2");
        rt.eval("console.log('again:' + __seen.join(','));")
            .expect("read2");
        assert_eq!(last(&rt), "again:c:true");

        // Flip back -> another change (both directions fire).
        flag.set(false);
        rt.notify_media_features_changed().expect("notify3");
        rt.eval("console.log('final:' + mql.matches + '|' + __seen.join(','));")
            .expect("read3");
        assert_eq!(last(&rt), "final:false|c:true,c:false");
    }

    /// rAF callbacks run once per pass in registration order with the frame
    /// timestamp; a microtask queued by callback N runs before callback N+1
    /// (same pass); a handle canceled mid-pass is skipped; a callback
    /// registered mid-pass lands in the next frame; an idle runtime reports no
    /// registered callbacks and a zero-count pass.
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

        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(script).expect("schedule");
        assert!(rt.has_animation_frame_callbacks().unwrap());

        // Pass 1: snapshot is the three registered handles; the mid-pass
        // registration ('next') must not run, the canceled one must be skipped,
        // and 'micro' must land between the two callbacks that do run.
        assert_eq!(rt.run_animation_frame_callbacks(16.0).expect("frame 1"), 2);
        assert_eq!(rt.host().borrow().console, vec!["one@16", "micro", "two"]);
        assert!(rt.has_animation_frame_callbacks().unwrap());

        // Pass 2: only the mid-pass registration remains.
        assert_eq!(rt.run_animation_frame_callbacks(32.0).expect("frame 2"), 1);
        assert_eq!(
            rt.host().borrow().console,
            vec!["one@16", "micro", "two", "next"]
        );

        // Idle: nothing registered, nothing runs.
        assert!(!rt.has_animation_frame_callbacks().unwrap());
        assert_eq!(rt.run_animation_frame_callbacks(48.0).expect("frame 3"), 0);
    }

    /// E4 trace seed: the runtime emits deterministic NDJSON over the named
    /// scheduler boundaries so a follow-on generator can lower it into TLA+
    /// constants.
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

    /// E4 protocol witness: `postMessage` records one enqueue mark during the
    /// calling script, one delivery mark during the later event-loop task, and
    /// delivery stays async.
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

    /// The window scroll API (`scrollTo` / `scrollBy` / `scrollX|Y`), against any
    /// backend: the host syncs the current document scroll into `HostState`, script
    /// reads it as numbers and sets it (absolute + relative + the `{left, top}`
    /// form), and the host reads back the value to clamp + apply.
    fn window_scroll_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");

        // The host syncs the current document scroll in before running script.
        rt.host().borrow_mut().viewport_scroll = (0.0, 120.0);
        // Script reads it through window.scrollX / scrollY as numbers (not strings).
        rt.eval("console.log((window.scrollX === 0) + ',' + (window.scrollY === 120));")
            .expect("read scroll");
        assert_eq!(rt.host().borrow().console, vec!["true,true"]);

        // scrollTo sets absolutely, scrollBy offsets; the host reads the value back.
        rt.eval("window.scrollTo(0, 500); window.scrollBy(0, 50);")
            .expect("set scroll");
        assert_eq!(rt.host().borrow().viewport_scroll, (0.0, 550.0));

        // The options form scrollTo({ left, top }) works too.
        rt.eval("window.scrollTo({ left: 10, top: 700 });")
            .expect("scroll options");
        assert_eq!(rt.host().borrow().viewport_scroll, (10.0, 700.0));
    }

    #[test]
    fn window_scroll_on_boa() {
        window_scroll_works::<script_engine_boa::BoaEngine>();
    }

    /// `Element.scrollIntoView`, against any backend: it records the element as the
    /// host's pending scroll-into-view target (the host resolves it to a viewport
    /// scroll after the run, since the runtime cannot lay out). The latest target
    /// wins, and an absolute `scrollTo` supersedes a pending one.
    fn scroll_into_view_works<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        let src = genet_static_dom::StaticDocument::parse(
            "<html><body><div id=\"a\"></div><div id=\"b\"></div></body></html>",
        );
        rt.load_dom(&src);

        // Nothing pending initially.
        assert!(rt.host().borrow().scroll_into_view.is_none());

        // scrollIntoView records the element as the host's pending target.
        rt.eval("document.getElementById('a').scrollIntoView();")
            .expect("scrollIntoView a");
        let a = rt.host().borrow().scroll_into_view.expect("a recorded");

        // A later call records a different element (element-specific, last wins).
        rt.eval("document.getElementById('b').scrollIntoView();")
            .expect("scrollIntoView b");
        let b = rt.host().borrow().scroll_into_view.expect("b recorded");
        assert_ne!(a, b, "scrollIntoView records the specific element");

        // An absolute scroll supersedes a pending scrollIntoView (last command wins).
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

    /// postMessage, against any backend: delivery is async (nothing until the loop
    /// runs), then the `message` event carries `data` to a global listener.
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

    /// Event-handler IDL attributes (`el.onclick = fn`), against any backend.
    /// Three things the WPT `dom/events` cluster depends on: an element handler
    /// fires on dispatch; `document.body.onload` reflects to the Window (the
    /// `load` event is dispatched at the window, and this is how the cluster's
    /// `body.onload = () => runTest()` ever runs); and reassigning a handler to
    /// null removes it while a coexisting addEventListener listener survives.
    fn event_handler_idl_attributes_work<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            r#"
            var h = document.createElement('html');
            var b = document.createElement('body');
            var d = document.createElement('div');
            b.appendChild(d); h.appendChild(b); document.appendChild(h);
            globalThis.__d = d;
            // Element handler + a coexisting addEventListener listener.
            d.onclick = function(){ console.log('onclick'); };
            d.addEventListener('click', function(){ console.log('listener'); });
            // body.onload must reflect to the window.
            document.body.onload = function(){ console.log('body.onload'); };
            // the presence + type checks the WPT tests do.
            console.log('has:' + ('onclick' in d) + ',' + (typeof window.onload));
            "#,
        )
        .expect("setup");

        // The load event is dispatched at the window; body.onload must catch it.
        rt.eval("window.dispatchEvent(new Event('load'));")
            .expect("dispatch load");
        // Click the div: onclick then the addEventListener listener, in set order.
        rt.eval("__d.dispatchEvent(new Event('click', { bubbles: true }));")
            .expect("dispatch click");
        // Null out onclick: the handler goes, the addEventListener listener stays.
        rt.eval(
            "__d.onclick = null;\
             __d.dispatchEvent(new Event('click', { bubbles: true }));",
        )
        .expect("null-out");

        assert_eq!(
            rt.host().borrow().console,
            vec![
                // `'onclick' in d` is true; `typeof window.onload` is 'function'
                // *because* the `document.body.onload =` above reflected onto the
                // window — the load handler is the same slot. That reflection is
                // the whole point.
                "has:true,function".to_string(),
                "body.onload".to_string(),
                "onclick".to_string(),
                "listener".to_string(),
                "listener".to_string(), // after onclick=null, only the listener fires
            ],
        );
    }

    #[test]
    fn event_handler_idl_attributes_on_boa() {
        event_handler_idl_attributes_work::<script_engine_boa::BoaEngine>();
    }

    /// The TouchEvent / WheelEvent / PointerEvent / KeyboardEvent interfaces
    /// construct, carry their fields, honor `cancelable`, and chain `instanceof`
    /// correctly. The `dom/events` passive/cancelable cluster reads
    /// `event.cancelable` off a `touchstart`, so the type and its cancelable flag
    /// must both be real.
    fn typed_event_interfaces_work<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            r#"
            function chain(e, names) {
              // e.g. names = ['TouchEvent','UIEvent','Event']
              return names.map(function(n){ return e instanceof globalThis[n]; }).join(',');
            }
            var t = new TouchEvent('touchstart', {
              cancelable: true, bubbles: true,
              changedTouches: [ new Touch({ identifier: 7, clientX: 30, clientY: 30 }) ],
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

    /// A listener's exception is **reported, not propagated** (DOM §dispatch):
    /// dispatch continues to the remaining listeners, `dispatchEvent` returns
    /// normally, and the exception surfaces as an `error` event at the global —
    /// which is exactly how `testharness.js` notices (it does
    /// `addEventListener("error", …)` and fails the running test). Before this,
    /// one throwing `onload` handler propagated out of the harness's load
    /// dispatch and errored out the entire test file.
    fn listener_exceptions_are_reported_not_propagated<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            r#"
            var h = document.createElement('html');
            var b = document.createElement('body');
            b.appendChild(document.createElement('div'));
            h.appendChild(b); document.appendChild(h);
            // testharness-shaped global error handler.
            addEventListener('error', function(e){ console.log('reported:' + e.message); });
            var d = b.firstChild;
            d.addEventListener('click', function(){ throw new Error('boom'); });
            d.addEventListener('click', function(){ console.log('second listener still ran'); });
            "#,
        )
        .expect("setup");

        // The throwing listener must not make dispatchEvent throw.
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

    /// A `window` listener fires for an event **bubbling up from a node**, and the
    /// listener options reach it.
    ///
    /// Both halves were broken: `globalThis.addEventListener` delegated to a
    /// private `EventTarget` instance, so the window's listeners lived somewhere
    /// path walk never looked (it fired the top of the propagation path by
    /// reading the window's own listener list) — meaning
    /// `window.addEventListener('click', …)` never saw a click on the page. And
    /// the wrapper dropped its third argument, so `{passive}` / `{capture}` /
    /// `{once}` silently never applied to a window listener.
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
            // Capture on the window runs before the target's own listeners.
            window.addEventListener('click', function(){ console.log('window capture'); }, { capture: true });
            // `once` must reach the window too.
            window.addEventListener('ping', function(){ console.log('once'); }, { once: true });
            d.addEventListener('click', function(){ console.log('div'); });
            globalThis.__d = d;
            "#,
        )
        .expect("setup");

        rt.eval("__d.dispatchEvent(new Event('click', { bubbles: true }));")
            .expect("dispatch");
        // `once` fired from the window: a second dispatch must not re-run it.
        rt.eval("__d.dispatchEvent(new Event('ping', { bubbles: true }));")
            .expect("ping 1");
        rt.eval("__d.dispatchEvent(new Event('ping', { bubbles: true }));")
            .expect("ping 2");

        assert_eq!(
            rt.host().borrow().console,
            vec![
                "window capture".to_string(),            // capture, root -> target
                "div".to_string(),                       // target
                "window saw click, phase=3".to_string(), // bubble (3 = BUBBLING_PHASE)
                "once".to_string(),                      // fires exactly once
            ],
        );
    }

    #[test]
    fn window_listeners_receive_bubbled_events_on_boa() {
        window_listeners_receive_bubbled_events::<script_engine_boa::BoaEngine>();
    }

    /// The G3 GC tick, against any backend: a detached node script holds is
    /// pinned on mint and spared by `collect_garbage`; once its reflector is
    /// reported dead it is reaped. The drain→retire path is covered in the engine
    /// crates (`reflector_for_reports_death_after_gc`); here we simulate the death
    /// by clearing the pin set, to test pin-on-mint + collect's pin-aware reaping.
    fn gc_tick_collects_unpinned_nodes<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        let base = rt.host().borrow().dom.live_node_count();

        // `createElement` hands script a reflector → pin-on-mint pins the node.
        rt.eval("globalThis.d = document.createElement('div');")
            .expect("create");
        rt.run_microtasks();
        assert_eq!(rt.host().borrow().dom.live_node_count(), base + 1);

        // Pinned + detached → collect_garbage spares it.
        let (_, collected) = rt.collect_garbage();
        assert_eq!(collected, 0, "a pinned detached node is spared");
        assert_eq!(rt.host().borrow().dom.live_node_count(), base + 1);

        // Reflector reported dead (simulated): unpin, then collect reaps the orphan.
        rt.host().borrow_mut().pins.clear();
        let (_, collected) = rt.collect_garbage();
        assert_eq!(collected, 1, "an unpinned detached node is reaped");
        assert_eq!(rt.host().borrow().dom.live_node_count(), base);
    }

    #[test]
    fn gc_tick_on_boa() {
        gc_tick_collects_unpinned_nodes::<script_engine_boa::BoaEngine>();
    }

    /// Milestone: the real WPT `testharness.js` loads on the host surface and
    /// defines its API (`test` / `async_test` / `promise_test`). Skips gracefully if
    /// the corpus is absent. The first end-to-end signal that the shell is harness-
    /// ready.
    fn testharness_loads<E: ScriptEngine>() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/wpt/tests/resources/testharness.js"
        );
        let Ok(src) = std::fs::read_to_string(path) else {
            eprintln!("skipping testharness_loads: not found at {path}");
            return;
        };

        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(&src).expect("testharness.js evaluates");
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

    /// The end-to-end milestone: a real `testharness.js` test runs and its per-
    /// subtest results come back through the bridge (a passing and a failing
    /// `assert_true`). Skips if the corpus is absent.
    fn testharness_results<E: ScriptEngine>() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/wpt/tests/resources/testharness.js"
        );
        let Ok(harness) = std::fs::read_to_string(path) else {
            eprintln!("skipping testharness_results: not found at {path}");
            return;
        };

        let mut rt = Runtime::<E>::new().expect("runtime");
        let results = rt
            .run_testharness(
                &harness,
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

    // Nova's regex engine (`regress`) rejects testharness's lone-surrogate scrub
    // regex (`[\ud800-\udbff]`, "not a Unicode scalar value"). `run_testharness`
    // neutralizes that one cosmetic regex (see `neutralize_surrogate_regex`), so
    // Nova now runs the harness to completion and returns results — the same
    // cross-backend path as Boa. (The scrub only ever touched lone-surrogate test
    // names, which the headless bridge does not serialize, so results are
    // unaffected.)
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
        drop(template); // Restored hooks must be rooted in the clone's heap.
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
