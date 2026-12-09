/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! The scripted document profile (V4): a live, script-mutated document.
//!
//! The host-neutral content half of a scripted browser surface: a
//! [`ScriptedDocument`] that
//! parses HTML into a live [`ScriptedDom`], runs its `<script>`s — inline *and*
//! external `<script src>` (fetched through the same [`ResourceFetcher`] the page
//! loaded over, in document order) — through [`script_runtime_api::Runtime`] on a
//! chosen JS engine (the host picks genet-bole or genet-vano). This type is
//! deliberately headless: no layout, no paint, no viewport. It runs script,
//! mutates the DOM, and exposes render-free extraction ([`ScriptedDocument::extract`]) —
//! GPU-free and testable here. A host that needs to paint the mutated DOM uses
//! [`LiveryScriptedDocument`], which owns the same script/runtime machinery plus a
//! live Livery CSSOM session (layout, paint, scroll, click hit-testing, text
//! selection). The two types do not wrap one another; they are parallel routes
//! over the same `Runtime` contract.
//!
//! Script timing follows the classic-script model: parser-blocking scripts (inline,
//! and external with neither `async` nor `defer`) run in document order; `defer` and
//! `async` external scripts run after that pass (`defer` in document order — the
//! guaranteed contract; `async` is unordered, and since the fetcher is synchronous,
//! document order is a faithful realization). `async`/`defer` are ignored on inline
//! scripts, per spec. A `type` that is neither empty nor a JavaScript MIME type nor
//! `module` is a data block and is not executed. `type=module` scripts (inline or
//! `src`) are **deferred** (run after the parser-blocking pass, in document order)
//! and evaluated with module scope via the engine's module path (`eval_module`); a
//! backend without module support logs and skips. Cross-module `import` works on a
//! module-capable backend: the engine's loader resolves each specifier against the
//! importing module's URL and pulls its source through this document's fetcher (the
//! `resolve` closure below), caching by URL so a diamond / cycle loads once. An
//! unresolvable or throwing import rejects the module, which is reported and skipped.
//! A failed/missing/integrity-rejected external script is likewise reported and
//! skipped, like an inline error, and the document keeps running.
//!
//! The GC tick (`Runtime::collect_garbage`) runs at frame cadence in
//! [`ScriptedDocument::pump`] — the first real frame-cadence caller the gc-arena
//! plan was waiting on. `LiveryScriptedDocument` drives the analogous
//! script/layout split against its own retained viewport scroll.

use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace};

use engine_observables_api::DomArenaStats;
#[cfg(feature = "livery")]
use genet_document_resources::ResolvedDocumentResources;
#[cfg(feature = "livery")]
use genet_document_resources::ResourceLimits;
#[cfg(feature = "livery")]
use genet_livery::{Device, NavigationFragment};
#[cfg(feature = "livery")]
use genet_scripted_dom::{NodeId, ScriptedDom};
#[cfg(test)]
use genet_static_dom::StaticDocument;
#[cfg(feature = "livery")]
use script_engine_api::RealmId;
use script_engine_api::ScriptEngine;
use script_runtime_api::{CookieProvider, Runtime, WebGlFactory};

use crate::{ResourceFetcher, ScriptedDocumentOptions};
use crate::capture::DomCaptureRecorder;
#[cfg(feature = "livery")]
use crate::{LiveryCssom, ScriptedClick};
#[cfg(feature = "livery")]
use crate::{ScriptResourceBridge, ScriptWake};

fn report_runtime_task_error<E: ScriptEngine>(rt: &mut Runtime<E>, task: &str, error: E::Error) {
    let message = rt.describe_error(&error);
    rt.report_script_exception(&format!("{task}: {message}"), None);
}

/// One scheduler state for both the headless and rendered document. Visibility
/// throttles task delivery; freezing suspends it altogether. The hidden wake
/// deadline is the same one that admits a pump, so a short interval cannot
/// repeatedly wake the host while every pump is skipped.
#[derive(Default)]
struct DocumentLifecycle {
    hidden: bool,
    frozen: bool,
    hidden_deadline_ms: Option<f64>,
    last_pump_ms: Option<f64>,
}

impl DocumentLifecycle {
    fn set_hidden(&mut self, hidden: bool) -> bool {
        if self.hidden == hidden {
            return false;
        }
        self.hidden = hidden;
        // The first hidden pump establishes the host's clock origin. An
        // immediate wake is needed only if a timer is pending.
        self.hidden_deadline_ms = None;
        true
    }

    fn freeze(&mut self) -> bool {
        if self.frozen {
            return false;
        }
        self.frozen = true;
        true
    }

    fn resume(&mut self) -> bool {
        if !self.frozen {
            return false;
        }
        self.frozen = false;
        if self.hidden {
            self.hidden_deadline_ms = None;
        }
        true
    }

    fn allows_pump(&mut self, now_ms: f64) -> bool {
        if self.frozen {
            return false;
        }
        self.last_pump_ms = Some(now_ms);
        if !self.hidden {
            return true;
        }
        match self.hidden_deadline_ms {
            None => {
                self.hidden_deadline_ms = Some(now_ms + 1000.0);
                false
            },
            Some(deadline) if now_ms < deadline => false,
            Some(_) => {
                self.hidden_deadline_ms = Some(now_ms + 1000.0);
                true
            },
        }
    }

    fn hidden_wake_delay(&self, source_delay: f64) -> f64 {
        match (self.hidden_deadline_ms, self.last_pump_ms) {
            (Some(deadline), Some(now)) => source_delay.max((deadline - now).max(0.0)),
            // Establish the first hidden deadline without delivering tasks.
            _ => 0.0,
        }
    }
}

fn next_document_wake_delay<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    lifecycle: &DocumentLifecycle,
    external_pending: bool,
) -> Option<f64> {
    if lifecycle.frozen {
        return None;
    }
    let timer = match rt.next_timer_delay() {
        Ok(delay) => delay,
        Err(error) => {
            report_runtime_task_error(rt, "timer wake probe", error);
            Some(0.0)
        },
    };
    let timer = match rt.next_webrtc_delay() {
        Some(rtc) => Some(timer.map_or(rtc, |d| d.min(rtc))),
        None => timer,
    };
    if lifecycle.hidden {
        // Timer and external work independently request an admitted turn.
        // A distant timer must not postpone an already queued completion.
        let timer_wake = timer.map(|delay| lifecycle.hidden_wake_delay(delay));
        let external_wake = external_pending.then(|| lifecycle.hidden_wake_delay(0.0));
        return match (timer_wake, external_wake) {
            (Some(timer), Some(external)) => Some(timer.min(external)),
            (Some(delay), None) | (None, Some(delay)) => Some(delay),
            (None, None) => None,
        };
    }
    match rt.has_animation_frame_callbacks() {
        Ok(true) => Some(0.0),
        Ok(false) => timer,
        Err(error) => {
            report_runtime_task_error(rt, "animation frame wake probe", error);
            Some(0.0)
        },
    }
}

/// Host-neutral keyboard scrolling for either scripted layout engine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScrollKey {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
}

#[cfg(test)]
mod extraction_tests {
    use super::*;
    use script_engine_boa::BoaEngine;

    #[test]
    fn spa_article_is_available_only_over_the_post_js_dom() {
        let source = "<body><script>\
            var main = document.createElement('main');\
            var h = document.createElement('h1');\
            h.appendChild(document.createTextNode('Injected article'));\
            main.appendChild(h);\
            var p = document.createElement('p');\
            p.appendChild(document.createTextNode('This substantial injected paragraph proves the article arrived only after the page script ran.'));\
            main.appendChild(p);\
            document.body.appendChild(main);\
            </script></body>";
        let static_dom = genet_static_dom::StaticDocument::parse(source);
        assert!(fleece::extract_article(&static_dom).is_none());
        assert!(fleece::carries_script(&static_dom));

        let scripted = ScriptedDocument::<BoaEngine>::parse(source).expect("runtime inits");
        assert_eq!(
            scripted
                .extract_article()
                .expect("post-JS article")
                .title
                .as_deref(),
            Some("Injected article")
        );
    }

    #[test]
    fn static_article_is_identical_under_static_and_scripted_profiles() {
        let source = "<main><h1>Static article 🙂</h1><p>This substantial static paragraph has e\u{301}, שלום, and enough readable text without executing page script.</p></main>";
        let expected = fleece::extract_document(&genet_static_dom::StaticDocument::parse(source));
        let scripted = ScriptedDocument::<BoaEngine>::parse(source).expect("runtime inits");
        assert_eq!(scripted.extract(), expected.page);
        assert_eq!(scripted.extract_article(), expected.article);
        assert!(!fleece::carries_script(
            &genet_static_dom::StaticDocument::parse(source)
        ));
    }

    /// A `ScriptedDocument` parses and runs interleaved: a script sees the tree
    /// only as far as its own position, and `document.write` re-enters the
    /// token stream rather than being appended after everything.
    #[test]
    fn the_document_parses_and_runs_interleaved() {
        let source = "<body><p id=before>b</p>            <script>window.probe = [!!document.getElementById('before'),                                     !!document.getElementById('after')];                    document.write('<b id=written>w</b>');</script>            <p id=after>a</p></body>";
        let mut scripted = ScriptedDocument::<BoaEngine>::parse(source).expect("runtime inits");
        assert_eq!(read(&mut scripted, "String(probe)"), "true,false");
        assert_eq!(
            read(&mut scripted, "!!document.getElementById('after')"),
            "true"
        );
        assert_eq!(
            read(
                &mut scripted,
                "document.getElementById('written').nextElementSibling.id"
            ),
            "after"
        );
        // The load sequence ran: readiness reached complete.
        assert_eq!(read(&mut scripted, "document.readyState"), "complete");
    }

    fn read(doc: &mut ScriptedDocument<BoaEngine>, expr: &str) -> String {
        let value = doc.rt.eval(expr).expect("eval");
        doc.rt.value_to_string(&value).expect("stringify")
    }
}

/// A headless document driven by script: a [`Runtime`] holding the mutable DOM.
/// No layout, no paint, no viewport — a host that needs those uses
/// [`LiveryScriptedDocument`] instead. Generic over the JS engine `E` (the
/// monomorphization the `--engine` selection picks, exactly as genet-wpt's
/// harness does); the bin instantiates `ScriptedDocument<BoaEngine>` or
/// `ScriptedDocument<NovaEngine>`.
pub struct ScriptedDocument<E: ScriptEngine> {
    /// The engine + browser host surface; owner of the live [`ScriptedDom`] that
    /// the page's script mutates.
    rt: Runtime<E>,
    capture: Option<DomCaptureRecorder>,
    lifecycle: DocumentLifecycle,
}

impl<E: ScriptEngine> ScriptedDocument<E> {
    /// The document's listener registry, shared with script. A host registers
    /// its own listeners here under a non-script owner and runs them with
    /// [`set_foreign_invoker`](Self::set_foreign_invoker).
    pub fn events(&self) -> std::rc::Rc<std::cell::RefCell<genet_events::Registry>> {
        self.rt.events()
    }

    /// Install the invoker for non-script owners' listeners; see
    /// [`Runtime::set_foreign_invoker`].
    pub fn set_foreign_invoker(&mut self, invoker: Option<Box<dyn genet_events::Invoker>>) {
        self.rt.set_foreign_invoker(invoker);
    }

    /// Fetch `url` through `fetcher`, parse it, and run its scripts — inline and
    /// external `<script src>` (each resolved against `url` and fetched through the
    /// same `fetcher`). `Err` on a failed fetch of the document, or a runtime that
    /// would not initialize.
    pub fn load(fetcher: &impl ResourceFetcher, url: &str) -> Result<Self, String> {
        Self::load_inner(fetcher, url, ScriptedDocumentOptions::default(), Default::default())
    }

    /// Load with host capabilities installed before parser scripts run.
    pub fn load_with_options(
        fetcher: &impl ResourceFetcher,
        url: &str,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String> {
        Self::load_inner(fetcher, url, options, Default::default())
    }

    /// Load a document with a host-owned WebGL factory installed before any
    /// parser-blocking script runs. A browser host uses this when the page can
    /// call `canvas.getContext('webgl')` during document load; installing the
    /// factory after [`load`](Self::load) is too late for that script timing.
    pub fn load_with_webgl_factory(
        fetcher: &impl ResourceFetcher,
        url: &str,
        webgl: WebGlFactory,
    ) -> Result<Self, String> {
        Self::load_inner(fetcher, url, ScriptedDocumentOptions {
            webgl: Some(webgl), ..ScriptedDocumentOptions::default()
        }, Default::default())
    }

    pub fn load_with_decode_options(
        fetcher: &impl ResourceFetcher,
        url: &str,
        decode_options: script_runtime_api::HtmlDecodeOptions,
    ) -> Result<Self, String> {
        Self::load_inner(fetcher, url, ScriptedDocumentOptions::default(), decode_options)
    }
    fn load_inner(
        fetcher: &impl ResourceFetcher,
        url: &str,
        options: ScriptedDocumentOptions,
        decode_options: script_runtime_api::HtmlDecodeOptions,
    ) -> Result<Self, String> {
        // Split a `url#id` fragment off before fetching (the fetcher takes the
        // resource, not the fragment).
        let (resource, fragment) = match url.split_once('#') {
            Some((res, frag)) => (res, (!frag.is_empty()).then(|| frag.to_string())),
            None => (url, None),
        };
        let response = fetcher
            .fetch_response(resource)
            .ok_or_else(|| format!("could not load {resource}"))?;
        let decoded = genet_scripted_dom::html_encoding::decode_html_document(
            &response.bytes,
            response.content_type.as_deref(),
            decode_options,
        );
        // External scripts resolve against the document URL and fetch through the
        // same fetcher; pass both into the builder.
        let me = Self::build_encoded(
            &decoded.source,
            Some((fetcher, &response.final_url)),
            None,
            options,
            decoded.encoding,
            decode_options,
        )?;
        // This headless route carries no layout to scroll a fragment into;
        // `LiveryScriptedDocument::load` (via `NavigationFragment`) is the
        // fragment-navigation-aware path.
        let _ = fragment;
        Ok(me)
    }

    /// Parse already-loaded HTML into a live DOM, then run its **inline** `<script>`s
    /// against it (settling microtasks). The fetch-free half, for tests and inline
    /// `data:` content — with no fetcher, external `<script src>` is reported and
    /// skipped. `Err` if the runtime fails to initialize.
    pub fn parse(html: &str) -> Result<Self, String> {
        Self::build(html, None, None, ScriptedDocumentOptions::default())
    }

    /// Parse with host capabilities installed before inline scripts run.
    pub fn parse_with_options(html: &str, options: ScriptedDocumentOptions) -> Result<Self, String> {
        Self::build(html, None, None, options)
    }

    /// Parse a document with a host-owned WebGL factory installed before its
    /// inline scripts run. This is the fetch-free companion to
    /// [`load_with_webgl_factory`](Self::load_with_webgl_factory).
    pub fn parse_with_webgl_factory(html: &str, webgl: WebGlFactory) -> Result<Self, String> {
        Self::build(html, None, None, ScriptedDocumentOptions {
            webgl: Some(webgl), ..ScriptedDocumentOptions::default()
        })
    }

    /// Parse an already-fetched `html` body and run its scripts, fetching external
    /// `<script src>` through `fetcher` (each resolved against `base_url`). Like
    /// [`parse`](Self::parse) but with external scripts; unlike [`load`](Self::load)
    /// it does **not** re-fetch the document — the caller supplies the body it already
    /// has (e.g. a host that fetched the page itself, then runs it on the scripted
    /// rung). `Err` only if the runtime fails to initialize.
    /// `cookies` installs the host's cookie store (e.g. meerkat's session jar) so
    /// `document.cookie` reads / writes it; `None` leaves the document cookieless.
    pub fn from_body(
        html: &str,
        fetcher: &dyn ResourceFetcher,
        base_url: &str,
        cookies: Option<Box<dyn CookieProvider>>,
    ) -> Result<Self, String> {
        Self::build(html, Some((fetcher, base_url)), cookies, ScriptedDocumentOptions::default())
    }

    /// Parse an already-fetched body with host capabilities set before scripts.
    pub fn from_body_with_options(
        html: &str,
        fetcher: &dyn ResourceFetcher,
        base_url: &str,
        cookies: Option<Box<dyn CookieProvider>>,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String> {
        Self::build(html, Some((fetcher, base_url)), cookies, options)
    }

    /// Parse an already-fetched body with a host-owned WebGL factory installed
    /// before parser-blocking scripts run.
    pub fn from_body_with_webgl_factory(
        html: &str,
        fetcher: &dyn ResourceFetcher,
        base_url: &str,
        cookies: Option<Box<dyn CookieProvider>>,
        webgl: WebGlFactory,
    ) -> Result<Self, String> {
        Self::build(html, Some((fetcher, base_url)), cookies, ScriptedDocumentOptions {
            webgl: Some(webgl), ..ScriptedDocumentOptions::default()
        })
    }

    /// Parse `html` into a live DOM and run its scripts in document order. With a
    /// `loader` (`(fetcher, base_url)`), external `<script src>` is resolved against
    /// `base_url` and fetched; without one (the [`parse`](Self::parse) path), an
    /// external script is reported and skipped. A script that errors (or whose fetch
    /// fails) is reported but does not abort the load — a browser keeps running the
    /// document's remaining scripts. `Err` only if the runtime fails to initialize.
    fn build(
        html: &str,
        loader: Option<(&dyn ResourceFetcher, &str)>,
        cookies: Option<Box<dyn CookieProvider>>,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String> {
        Self::build_encoded(
            html,
            loader,
            cookies,
            options,
            Default::default(),
            Default::default(),
        )
    }
    fn build_encoded(
        html: &str,
        loader: Option<(&dyn ResourceFetcher, &str)>,
        cookies: Option<Box<dyn CookieProvider>>,
        options: ScriptedDocumentOptions,
        encoding: script_runtime_api::DocumentEncoding,
        decode_options: script_runtime_api::HtmlDecodeOptions,
    ) -> Result<Self, String> {
        // This headless route carries no layout, so it resolves no stylesheets
        // and installs no `getComputedStyle` / `matchMedia` bridge — those are
        // `LiveryScriptedDocument`'s (its CSSOM owns both seams). The capture
        // recorder below still wants a stylesheet list; it gets none here.
        let sheets: Vec<String> = Vec::new();

        let mut rt = Runtime::<E>::new().map_err(|e| format!("script runtime init: {e:?}"))?;
        rt.host().borrow_mut().window_metrics = options.window_metrics.clone();
        if let Some((width, height)) = options.viewport {
            rt.set_viewport_size(width as f32, height as f32);
        }
        rt.set_worker_policy(options.worker_policy);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(launcher) = options.worker_process_launcher {
            rt.set_worker_process_launcher(launcher);
        }
        rt.set_validation_message_catalog(options.validation_message_catalog);
        rt.set_document_encoding(encoding);
        rt.set_html_decode_options(decode_options);
        // The document URL is the base for reflected URL attributes (`a.href`,
        // `img.src`, …) and for resolving fetches; set it from the loader when present
        // (the `parse()` path has no URL, so those reflect their raw values).
        if let Some((_, base)) = loader {
            let _ = rt.set_base_url(base);
        }
        // Install the host's cookie store (the session jar) before any script runs, so
        // a page reading / writing `document.cookie` on load sees the live session.
        if let Some(cookies) = cookies {
            rt.set_cookie_provider(cookies);
        }
        // Install the graphics seam before the parsed body enters the runtime
        // and before any parser-blocking script executes. Vano's nova_vm backend
        // and Boa receive the same engine-neutral factory contract here.
        if let Some(webgl) = options.webgl {
            rt.set_webgl_factory(webgl);
        }
        if let Some(gpu) = options.canvas_gpu.clone() {
            rt.host().borrow_mut().set_canvas_backend(
                script_runtime_api::CanvasBackendPolicy::PreferGpu,
                Some(gpu),
            );
        }
        if let Some(factory) = options.webrtc {
            rt.set_webrtc_factory(factory);
        }
        let mut capture = {
            let host = rt.host().borrow();
            DomCaptureRecorder::from_env(&host.dom, &sheets)
                .map_err(|e| format!("dom capture init: {e}"))?
        };

        // HTML's parsing model: the document is parsed and its scripts are run
        // *interleaved*, so each script sees the tree as far as its own
        // position and can change what the parser does next. The static
        // `doc` above is still parsed, but only to resolve the document's
        // stylesheets before the runtime exists; the live tree comes from
        // this parse.
        rt.parse_document_interleaved(html, &DocumentScriptLoader { loader });
        rt.run_microtasks();
        if let Some(recorder) = capture.as_mut() {
            let host = rt.host().borrow();
            recorder
                .record_pending(&host.dom)
                .map_err(|e| format!("dom capture write: {e}"))?;
        }
        // This route has no renderer to compact the journal. The parse result
        // is a baseline snapshot, whether capture is enabled or not.
        rt.host().borrow_mut().dom.drain_mutations(&mut Vec::new());

        Ok(Self {
            rt,
            capture,
            lifecycle: DocumentLifecycle::default(),
        })
    }

    /// Install the host-owned route retained for worker scripts and imports.
    /// The borrowed parser ResourceFetcher is not retained after construction.
    /// Install this before the first pump that services worker resource requests.
    pub fn set_script_resource_loader(
        &mut self,
        loader: Box<dyn script_runtime_api::ScriptResourceLoader>,
    ) {
        self.rt.set_script_resource_loader(loader);
    }

    /// Select the worker lifetime contract before evaluating Worker scripts.
    pub fn set_worker_policy(&mut self, policy: script_runtime_api::WorkerPolicy) {
        self.rt.set_worker_policy(policy);
    }

    /// Drive the runtime one frame's worth: fire due timers against the `now_ms`
    /// virtual clock, settle microtasks, then take the GC tick. Returns
    /// `(reflectors_unpinned, nodes_collected)` from the collection. This is the
    /// frame-cadence caller of [`Runtime::collect_garbage`] (gc-arena carve-out #1):
    /// a long-lived document churning nodes under `setInterval` is collected here,
    /// not at an explicit one-off call.
    pub fn pump(&mut self, now_ms: f64) -> (usize, usize) {
        // Page Lifecycle: a frozen document runs no tasks at all. Page
        // Visibility: a hidden one pumps timers at most once per second (the
        // HTML-spec-licensed clamp for hidden documents), so a background
        // page's interval loop stops driving per-frame work.
        if !self.lifecycle.allows_pump(now_ms) {
            return (0, 0);
        }
        if let Err(error) = self.rt.run_timers(64, now_ms) {
            report_runtime_task_error(&mut self.rt, "timer task", error);
        }
        self.rt.run_microtasks();
        let _ = self.rt.pump_workers();
        let _ = self.rt.pump_webrtc(64);
        self.rt.run_microtasks();
        if !self.lifecycle.hidden {
            if let Err(error) = self.rt.run_animation_frame_callbacks(now_ms) {
                report_runtime_task_error(&mut self.rt, "animation frame", error);
            }
            // After the frame callbacks, against geometry that has caught up
            // with them: the observers' update step, delivered later as a task.
            if let Err(error) = self.rt.update_intersection_observations() {
                report_runtime_task_error(&mut self.rt, "intersection observations", error);
            }
        }
        self.flush_dom_capture();
        self.rt.collect_garbage()
    }

    /// Evaluate a classic script against the live document and settle its
    /// microtasks. This is the engine-neutral operation used by worker hosts.
    pub fn evaluate(&mut self, source: &str) -> Result<(), String> {
        let result = self.rt.eval(source);
        if result.is_ok() {
            self.rt.run_microtasks();
        }
        self.flush_dom_capture();
        result
            .map(|_| ())
            .map_err(|e| format!("script evaluation: {e:?}"))
    }

    /// Evaluate a module without an external import loader. Imported modules are
    /// rejected until a host supplies the worker's fetch/resolve capability.
    pub fn evaluate_module(&mut self, source: &str, base_url: &str) -> Result<(), String> {
        let mut unavailable = |_referrer: &str, _specifier: &str| None;
        match self.rt.eval_module(source, base_url, &mut unavailable) {
            Ok(Some(_)) => {
                self.rt.run_microtasks();
                self.flush_dom_capture();
                Ok(())
            },
            Ok(None) => Err("selected script engine does not support modules".to_string()),
            Err(e) => {
                self.flush_dom_capture();
                Err(format!("module evaluation: {e:?}"))
            },
        }
    }

    /// Dispatch an event at a raw DOM node id and settle listener microtasks.
    pub fn dispatch_event(&mut self, raw_node_id: u64, event_type: &str) -> Result<bool, String> {
        let result = self.rt.dispatch_event(raw_node_id, event_type);
        self.flush_dom_capture();
        result.map_err(|e| format!("event dispatch: {e:?}"))
    }

    /// Serialize the live document root's children for backend-neutral comparison.
    pub fn dom_snapshot(&self) -> String {
        let host = self.rt.host().borrow();
        host.dom.inner_html(host.dom.document())
    }

    /// Force the engine/reflector collection cadence used by worker idle ticks.
    pub fn collect_garbage(&mut self) -> (usize, usize) {
        self.flush_dom_capture();
        self.rt.collect_garbage()
    }

    /// Whether an unfrozen runtime has a timer, animation frame, or worker work.
    /// Worker liveness keeps a polling host driving until acknowledged idle;
    /// it does not mean a message is ready now or provide a wake callback.
    pub fn has_pending_work(&mut self) -> bool {
        !self.lifecycle.frozen && (self.next_wake_delay().is_some() || self.rt.has_worker_work())
    }

    /// Milliseconds until the next timer or visible animation frame. A pending
    /// animation frame asks the host for the next rendering opportunity.
    pub fn next_wake_delay(&mut self) -> Option<f64> {
        let worker_pending = self.rt.has_worker_work();
        next_document_wake_delay(&mut self.rt, &self.lifecycle, worker_pending)
    }

    /// Set Page Visibility (W3C adoption plan P1). The host calls this as a
    /// card gains/loses presentation (focused card visible, preview hidden);
    /// each flip dispatches `visibilitychange` at the document per spec. The
    /// JS-visible `document.visibilityState`/`document.hidden` properties are
    /// an engine-side follow-up; the observable contract here is the event
    /// plus the hidden timer clamp in [`pump`](Self::pump).
    pub fn set_hidden(&mut self, hidden: bool) {
        if !self.lifecycle.set_hidden(hidden) {
            return;
        }
        let doc = self.rt.host().borrow().dom.document().raw();
        let _ = self.dispatch_event(doc, "visibilitychange");
    }

    /// Whether the document is currently hidden (Page Visibility).
    pub fn is_hidden(&self) -> bool {
        self.lifecycle.hidden
    }

    /// Whether the document is currently frozen (Page Lifecycle).
    pub fn is_frozen(&self) -> bool {
        self.lifecycle.frozen
    }

    /// Page Lifecycle freeze: dispatch `freeze` (listeners get a last turn to
    /// persist state, per spec), then stop running tasks until
    /// [`resume`](Self::resume). Idempotent.
    pub fn freeze(&mut self) {
        if self.lifecycle.frozen {
            return;
        }
        let doc = self.rt.host().borrow().dom.document().raw();
        let _ = self.dispatch_event(doc, "freeze");
        self.lifecycle.freeze();
    }

    /// Page Lifecycle resume: leave the frozen state and dispatch `resume`.
    /// Idempotent.
    pub fn resume(&mut self) {
        if !self.lifecycle.resume() {
            return;
        }
        let doc = self.rt.host().borrow().dom.document().raw();
        let _ = self.dispatch_event(doc, "resume");
    }

    /// The number of live nodes in the document — the soak's bounded-memory readout
    /// (after churn + GC it must not grow without bound).
    pub fn live_node_count(&self) -> usize {
        self.rt.host().borrow().dom.live_node_count()
    }

    /// Cheap live counts plus a rough byte estimate for the current DOM arena.
    pub fn dom_stats(&self) -> DomArenaStats {
        self.rt.host().borrow().dom.stats()
    }

    /// The `console.log` / `console.error` output the page's script produced, in call
    /// order (for tests and a future devtools surface).
    pub fn console(&self) -> Vec<String> {
        self.rt.host().borrow().console.clone()
    }

    /// The post-script document title used by a native host window. This is
    /// read from the same live DOM Livery lays out and paints.
    pub fn title(&self) -> Option<String> {
        let host = self.rt.host().borrow();
        fleece::extract_title(&host.dom)
    }

    /// Render-free extraction of the **post-JS** document: a
    /// [`PageExtract`](fleece::PageExtract) over the live `ScriptedDom` as the
    /// page's scripts have left it. This is the **headless-scripted-DOM scrape**: an
    /// SPA whose content is injected by JavaScript yields its real content here, where
    /// a static parse of the served HTML would find an empty shell. Same `extract()`
    /// the static lane runs, just over the mutated DOM — extraction is orthogonal to
    /// rendering, so no layout/paint is involved. Run after [`build`](Self::build) (and
    /// any [`pump`](Self::pump)s) so deferred / timer-driven mutations are in.
    pub fn extract(&self) -> fleece::PageExtract {
        let host = self.rt.host().borrow();
        fleece::extract(&host.dom)
    }

    /// Render-free article extraction over the post-JS DOM.
    pub fn extract_article(&self) -> Option<fleece::Article> {
        let host = self.rt.host().borrow();
        fleece::extract_article(&host.dom)
    }

    fn flush_dom_capture(&mut self) {
        let mut host = self.rt.host().borrow_mut();
        if let Some(mut recorder) = self.capture.take() {
            match recorder.record_pending(&host.dom) {
                Ok(_) => self.capture = Some(recorder),
                Err(err) => eprintln!("[pelt-scripted] dom capture disabled: {err}"),
            }
        }
        // Headless documents own journal compaction. Bound it on every script
        // turn, including when capture is disabled or a write failed.
        host.dom.drain_mutations(&mut Vec::new());
    }
}

#[cfg(feature = "livery")]
struct EmptyResourceFetcher;

#[cfg(feature = "livery")]
impl ResourceFetcher for EmptyResourceFetcher {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }
}

/// A live script runtime rendered entirely by its Livery CSSOM session.
///
/// The mutable `ScriptedDom` remains inside `Runtime`; this type deliberately
/// keeps no mirror DOM. Livery observes that runtime's exact mutation suffix,
/// resolves the same host-owned resource graph, then supplies shaped layout and
/// paint to the product shell.
#[cfg(feature = "livery")]
pub struct LiveryScriptedDocument<E: ScriptEngine> {
    // These retained engines are sizeable in a native UI event loop. Heap-own
    // them so the route does not consume the Windows main-thread stack merely
    // by carrying one live document through `ViewerApp`.
    rt: Box<Runtime<E>>,
    host_focused_node: Option<NodeId>,
    host_edit_node: Option<NodeId>,
    host_preedit: Option<String>,
    bridge: ScriptResourceBridge,
    cssom: Box<LiveryCssom>,
    child_cssoms: std::rc::Rc<
        std::cell::RefCell<std::collections::BTreeMap<script_engine_api::RealmId, LiveryCssom>>,
    >,
    pending_fragment: Option<NavigationFragment>,
    capture: Option<DomCaptureRecorder>,
    lifecycle: DocumentLifecycle,
    validation_notice: Option<ScriptedValidationNotice>,
    next_validation_notice_sequence: u64,
    last_error: Option<String>,
}

/// A native, inert presentation of an uncanceled constraint-validation
/// report. It is not inserted into the authored DOM or its accessibility tree.
#[cfg(feature = "livery")]
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptedValidationNotice {
    pub sequence: u64,
    pub realm: RealmId,
    pub node: NodeId,
    pub message: String,
    /// `[x, y, width, height]` for the painted background rectangle in the
    /// top session viewport, independent of document scroll and child-frame
    /// coordinates. This is `None` until a frame paints the notice.
    pub bounds: Option<[f32; 4]>,
}

#[cfg(feature = "livery")]
impl<E: ScriptEngine> LiveryScriptedDocument<E> {
    /// The document's listener registry, shared with script. A host registers
    /// its own listeners here under a non-script owner and runs them with
    /// [`set_foreign_invoker`](Self::set_foreign_invoker).
    pub fn events(&self) -> std::rc::Rc<std::cell::RefCell<genet_events::Registry>> {
        self.rt.events()
    }

    /// Install the invoker for non-script owners' listeners; see
    /// [`Runtime::set_foreign_invoker`].
    pub fn set_foreign_invoker(&mut self, invoker: Option<Box<dyn genet_events::Invoker>>) {
        self.rt.set_foreign_invoker(invoker);
    }

    /// Fetch a document and build the Livery CSSOM session before its first
    /// parser-blocking script executes.
    pub fn load<Fetch>(fetcher: Fetch, url: &str) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::load_with_wake(fetcher, url, ScriptWake::new())
    }

    pub fn load_with_wake<Fetch>(
        fetcher: Fetch,
        url: &str,
        wake: ScriptWake,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::load_with_wake_generation(fetcher, url, wake, 0)
    }

    pub fn load_with_wake_generation<Fetch>(
        fetcher: Fetch,
        url: &str,
        wake: ScriptWake,
        generation: u64,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::load_with_options_and_wake_generation(
            fetcher,
            url,
            wake,
            generation,
            ScriptedDocumentOptions::default(),
        )
    }

    /// Fetch a live document with host capabilities installed before its first
    /// parser-blocking script runs.
    pub fn load_with_options<Fetch>(
        fetcher: Fetch,
        url: &str,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::load_with_options_and_wake_generation(fetcher, url, ScriptWake::new(), 0, options)
    }

    /// Construct with explicit bridge wake/generation ownership and fresh host
    /// capabilities. Session hosts use this to keep replacement navigation
    /// cancellation/generation routing intact.
    pub fn load_with_options_and_wake_generation<Fetch>(
        fetcher: Fetch,
        url: &str,
        wake: ScriptWake,
        generation: u64,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::load_with_decode_options_and_wake_generation(
            fetcher,
            url,
            wake,
            generation,
            options,
            Default::default(),
        )
    }
    pub fn load_with_decode_options<Fetch>(
        fetcher: Fetch,
        url: &str,
        decode_options: script_runtime_api::HtmlDecodeOptions,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::load_with_decode_options_and_wake_generation(
            fetcher,
            url,
            ScriptWake::new(),
            0,
            Default::default(),
            decode_options,
        )
    }
    pub fn load_with_decode_options_and_wake_generation<Fetch>(
        fetcher: Fetch,
        url: &str,
        wake: ScriptWake,
        generation: u64,
        options: ScriptedDocumentOptions,
        decode_options: script_runtime_api::HtmlDecodeOptions,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        let navigation = NavigationFragment::parse(url);
        let fetcher = ScriptResourceBridge::new_with_generation(fetcher, wake, generation);
        let request = genet_host_api::ResourceRequest::plain_get(&navigation.resource_url);
        let (response, response_headers) =
            match fetcher.fetch_document(&request, genet_host_api::DocumentFetchKind::TopLevel) {
                genet_host_api::DocumentFetchResult::Unsupported => (
                    fetcher
                        .fetch_response(&navigation.resource_url)
                        .ok_or_else(|| format!("could not load {}", navigation.resource_url))?,
                    Vec::new(),
                ),
                genet_host_api::DocumentFetchResult::Response(mut response) => {
                    if matches!(response.status, 204 | 205)
                        || matches!(
                            response.response_type.as_str(),
                            "opaque" | "opaqueredirect" | "error"
                        )
                    {
                        return Err(format!("could not load {}", navigation.resource_url));
                    }
                    if response.content_type.is_none() {
                        response.content_type = response
                            .headers
                            .iter()
                            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                            .map(|(_, value)| value.clone());
                    }
                    let headers = std::mem::take(&mut response.headers);
                    (response.into_legacy_response(), headers)
                },
                genet_host_api::DocumentFetchResult::Failed => {
                    return Err(format!("could not load {}", navigation.resource_url));
                },
            };
        let decoded = genet_scripted_dom::html_encoding::decode_html_document(
            &response.bytes,
            response.content_type.as_deref(),
            decode_options,
        );
        let final_address = NavigationFragment::response_address(url, &response.final_url);
        let navigation = NavigationFragment::parse(&final_address);
        let mut document = Self::build_encoded(
            &decoded.source,
            fetcher,
            &navigation.script_visible_url,
            options,
            decoded.encoding,
            decode_options,
            response_headers,
        )?;
        document.pending_fragment = (!navigation.text_directives.is_empty()
            || navigation.element_fragment.is_some())
        .then_some(navigation);
        Ok(document)
    }

    /// Build a Livery-scripted document from already-fetched HTML. The fetcher
    /// remains retained for external scripts and later live stylesheet, image,
    /// and font reconciliation.
    pub fn from_body<Fetch>(html: &str, fetcher: Fetch, base_url: &str) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::from_body_with_wake(html, fetcher, base_url, ScriptWake::new())
    }

    pub fn from_body_with_wake<Fetch>(
        html: &str,
        fetcher: Fetch,
        base_url: &str,
        wake: ScriptWake,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::from_body_with_wake_generation(html, fetcher, base_url, wake, 0)
    }

    pub fn from_body_with_wake_generation<Fetch>(
        html: &str,
        fetcher: Fetch,
        base_url: &str,
        wake: ScriptWake,
        generation: u64,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::from_body_with_options_and_wake_generation(
            html,
            fetcher,
            base_url,
            wake,
            generation,
            ScriptedDocumentOptions::default(),
        )
    }

    /// Build a live document from fetched HTML with host capabilities installed
    /// before parser-blocking scripts run.
    pub fn from_body_with_options<Fetch>(
        html: &str,
        fetcher: Fetch,
        base_url: &str,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::from_body_with_options_and_wake_generation(
            html,
            fetcher,
            base_url,
            ScriptWake::new(),
            0,
            options,
        )
    }

    /// Construct fetched HTML with explicit bridge wake/generation ownership
    /// and fresh host capabilities.
    pub fn from_body_with_options_and_wake_generation<Fetch>(
        html: &str,
        fetcher: Fetch,
        base_url: &str,
        wake: ScriptWake,
        generation: u64,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        Self::from_body_with_response_headers(
            html,
            fetcher,
            base_url,
            wake,
            generation,
            options,
            Vec::new(),
        )
    }

    /// Install the policy of an already acquired response before parsing its body.
    pub fn from_body_with_response_headers<Fetch>(
        html: &str,
        fetcher: Fetch,
        base_url: &str,
        wake: ScriptWake,
        generation: u64,
        options: ScriptedDocumentOptions,
        response_headers: Vec<(String, String)>,
    ) -> Result<Self, String>
    where
        Fetch: ResourceFetcher + Send + Sync + 'static,
    {
        let navigation = NavigationFragment::parse(base_url);
        let mut document = Self::build_encoded(
            html,
            ScriptResourceBridge::new_with_generation(fetcher, wake, generation),
            &navigation.script_visible_url,
            options,
            Default::default(),
            Default::default(),
            response_headers,
        )?;
        document.pending_fragment = (!navigation.text_directives.is_empty()
            || navigation.element_fragment.is_some())
        .then_some(navigation);
        Ok(document)
    }

    /// Parse an inline fixture with an explicit empty host transport. Inline
    /// styles and scripts still use the same Livery CSSOM ownership path.
    pub fn parse(html: &str) -> Result<Self, String> {
        Self::parse_with_options(html, ScriptedDocumentOptions::default())
    }

    /// Parse an inline fixture with host capabilities installed before its
    /// authored scripts run.
    pub fn parse_with_options(
        html: &str,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String> {
        Self::build(
            html,
            ScriptResourceBridge::new(EmptyResourceFetcher, ScriptWake::new()),
            "about:blank",
            options,
        )
    }

    fn build(
        html: &str,
        fetcher: ScriptResourceBridge,
        base_url: &str,
        options: ScriptedDocumentOptions,
    ) -> Result<Self, String> {
        Self::build_encoded(
            html,
            fetcher,
            base_url,
            options,
            Default::default(),
            Default::default(),
            Vec::new(),
        )
    }
    fn build_encoded(
        html: &str,
        fetcher: ScriptResourceBridge,
        base_url: &str,
        options: ScriptedDocumentOptions,
        encoding: script_runtime_api::DocumentEncoding,
        decode_options: script_runtime_api::HtmlDecodeOptions,
        response_headers: Vec<(String, String)>,
    ) -> Result<Self, String> {
        let mut rt =
            Runtime::<E>::new().map_err(|error| format!("script runtime init: {error:?}"))?;
        rt.set_document_response_headers(response_headers);
        rt.set_document_encoding(encoding);
        rt.set_html_decode_options(decode_options);
        rt.set_validation_message_catalog(options.validation_message_catalog);
        rt.host().borrow_mut().window_metrics = options.window_metrics.clone();
        if let Some((width, height)) = options.viewport {
            rt.set_viewport_size(width as f32, height as f32);
        }
        rt.set_worker_policy(options.worker_policy);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(launcher) = options.worker_process_launcher {
            rt.set_worker_process_launcher(launcher);
        }
        rt.set_fetch_handler(Box::new(fetcher.clone()));
        rt.set_script_resource_loader(Box::new(fetcher.clone()));
        let worker_wake = fetcher.wake();
        let generation = fetcher.generation();
        rt.set_worker_wake(std::sync::Arc::new(move || {
            worker_wake.notify_worker_for(generation)
        }));
        let worker_resource_wake = fetcher.wake();
        rt.set_worker_resource_wake(std::sync::Arc::new(move |resource| {
            worker_resource_wake.notify_worker_resource(generation, resource)
        }));
        let _ = rt.set_base_url(base_url);
        if let Some(webgl) = options.webgl {
            rt.set_webgl_factory(webgl);
        }
        if let Some(gpu) = options.canvas_gpu.clone() {
            rt.host().borrow_mut().set_canvas_backend(
                script_runtime_api::CanvasBackendPolicy::PreferGpu,
                Some(gpu),
            );
        }
        if let Some(factory) = options.webrtc {
            rt.set_webrtc_factory(factory);
        }
        // The CSSOM is installed over the *empty* arena, before the parse, and
        // re-resolves its author sheets from the live DOM at every read. That
        // is what lets this constructor use the interleaved parse: a sheet
        // enters the cascade when the parser inserts it, so a script reading
        // computed style mid-parse sees the sheets parsed so far, and nothing
        // has to be resolved from a finished tree first.
        let (width, height) = rt.host().borrow().viewport_size;
        let cssom = LiveryCssom::install_live(
            &mut rt,
            fetcher.clone(),
            base_url,
            ResourceLimits::default(),
            Device::screen(width, height),
        );
        let child_cssoms =
            std::rc::Rc::new(std::cell::RefCell::new(std::collections::BTreeMap::new()));
        let child_cssom_registry = child_cssoms.clone();
        let child_fetcher = fetcher.clone();
        let window_metrics = options.window_metrics;
        rt.set_child_host_initializer(move |realm, host| {
            host.borrow_mut().window_metrics = window_metrics.clone();
            let (url, viewport) = {
                let host = host.borrow();
                (
                    host.document_base_url()
                        .unwrap_or_else(|| "about:blank".into()),
                    host.viewport_size,
                )
            };
            let cssom = LiveryCssom::install_live_for_host(
                host,
                child_fetcher.clone(),
                url,
                ResourceLimits::default(),
                Device::screen(viewport.0.max(1.0), viewport.1.max(1.0)),
            );
            child_cssom_registry.borrow_mut().insert(realm, cssom);
        });
        // HTML's parsing model: the tree is built and its scripts run
        // interleaved, so each script sees the document as far as its own
        // position — including the stylesheets parsed so far, through the live
        // CSSOM installed above.
        let loader: Option<(&dyn ResourceFetcher, &str)> = Some((&fetcher, base_url));
        rt.parse_document_interleaved(html, &DocumentScriptLoader { loader });
        rt.run_microtasks();

        // The capture recorder is opened after the parse, over the built tree,
        // which is the tree the parse-then-run route handed it too.
        let capture_sheets = cssom
            .resource_set()
            .map(|resources| {
                resources
                    .stylesheet_text()
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut capture = {
            let host = rt.host().borrow();
            DomCaptureRecorder::from_env(&host.dom, &capture_sheets)
                .map_err(|error| format!("dom capture init: {error}"))?
        };
        if let Some(recorder) = capture.as_mut() {
            let host = rt.host().borrow();
            recorder
                .record_pending(&host.dom)
                .map_err(|error| format!("dom capture write: {error}"))?;
        }

        let mut document = Self {
            rt: Box::new(rt),
            host_focused_node: None,
            host_edit_node: None,
            host_preedit: None,
            bridge: fetcher,
            cssom: Box::new(cssom),
            child_cssoms,
            pending_fragment: None,
            capture,
            lifecycle: DocumentLifecycle::default(),
            validation_notice: None,
            next_validation_notice_sequence: 0,
            last_error: None,
        };
        document.drain_validation_reports();
        Ok(document)
    }

    fn report_target_is_current(&self, realm: RealmId, node: NodeId) -> bool {
        let Ok(host) = self.rt.host_in_realm(realm) else {
            return false;
        };
        let host = host.borrow();
        let dom = &host.dom;
        if !dom.is_live(node) {
            return false;
        }
        let document = dom.document();
        if dom.tree_root(node) != Some(document) {
            return false;
        }
        dom.form_control_validity(node)
            .is_some_and(|validity| validity.will_validate && !validity.flags.valid())
    }

    /// Drain host-private reports after script work and keep the newest report
    /// whose control remains live, connected, and eligible for validation.
    fn drain_validation_reports(&mut self) {
        let reports = self.rt.take_validation_reports();
        if self
            .validation_notice
            .as_ref()
            .is_some_and(|notice| !self.report_target_is_current(notice.realm, notice.node))
        {
            self.validation_notice = None;
        }
        for report in reports {
            if !self.report_target_is_current(report.realm, report.node) {
                continue;
            }
            self.next_validation_notice_sequence = self
                .next_validation_notice_sequence
                .checked_add(1)
                .expect("validation notice sequence exhausted");
            self.validation_notice = Some(ScriptedValidationNotice {
                sequence: self.next_validation_notice_sequence,
                realm: report.realm,
                node: report.node,
                message: report.message,
                bounds: None,
            });
        }
    }

    /// The latest native validation notice, if its target is still connected
    /// and invalid. Bounds are populated after the next painted frame.
    pub fn validation_notice(&self) -> Option<&ScriptedValidationNotice> {
        self.validation_notice.as_ref()
    }

    /// The last frame's layout or paint translation failure, if any.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Dismiss the current native notice. A later uncanceled report creates a
    /// new notice with a new sequence number.
    pub fn dismiss_validation_notice(&mut self) -> bool {
        self.validation_notice.take().is_some()
    }

    /// Render the exact live runtime DOM through Livery and lower the resulting
    /// paint list into the existing host-neutral scene.
    pub fn frame(&mut self, width: u32, height: u32) -> netrender::Scene {
        self.frame_with_external_textures(width, height).scene
    }

    /// Render with ordered same-device producer-texture draws for the host
    /// compositor, preserving each WebGL context's texture key.
    pub fn frame_with_external_textures(
        &mut self,
        width: u32,
        height: u32,
    ) -> genet_render::RenderedFrame {
        let (requested_scroll, into_view) = {
            let mut host = self.rt.host().borrow_mut();
            host.viewport_size = (width as f32, height as f32);
            (host.viewport_scroll, host.scroll_into_view.take())
        };
        if let Some(node) = into_view {
            let _ = self.cssom.scroll_to_id(node);
        } else {
            self.cssom.scroll_to(requested_scroll.0, requested_scroll.1);
        }
        // Livery compacts the journal after painting. Publish every unseen
        // mutation, including script work performed since the last host turn,
        // before that compaction boundary.
        self.flush_dom_capture();
        let mut list = match self.cssom.frame(&mut self.rt, width, height) {
            Ok(list) => list,
            Err(error) => {
                self.last_error = Some(format!("layout: {error}"));
                eprintln!("[pelt-livery-scripted] layout error: {error}");
                return genet_render::RenderedFrame {
                    scene: netrender::Scene::new(width, height),
                    external_textures: Vec::new(),
                };
            },
        };
        if let Some(navigation) = self.pending_fragment.take() {
            let text_activated = self
                .cssom
                .activate_text_directives(&navigation.text_directives);
            if !text_activated && let Some(fragment) = navigation.element_fragment.as_deref() {
                self.scroll_to_fragment(fragment);
            }
            // Reframe retained geometry only. The source bytes were fetched and
            // the live DOM built before this navigation-time activation.
            self.flush_dom_capture();
            list = match self.cssom.frame(&mut self.rt, width, height) {
                Ok(list) => list,
                Err(error) => {
                    self.last_error = Some(format!("layout: {error}"));
                    eprintln!("[pelt-livery-scripted] layout error: {error}");
                    return genet_render::RenderedFrame {
                        scene: netrender::Scene::new(width, height),
                        external_textures: Vec::new(),
                    };
                },
            };
        }
        self.rt.host().borrow_mut().viewport_scroll = self.cssom.scroll();
        // A viewport change moves the device every live `MediaQueryList` was
        // evaluated against, so re-evaluate them and fire `change` where the
        // match state flipped. Only the owner of the `Runtime` can: the
        // handler itself runs inside a native and cannot re-enter the engine.
        if self.cssom.take_device_changed() {
            let _ = self.rt.notify_media_features_changed();
        }
        let mut reachable = std::collections::HashSet::new();
        let mut pending = vec![self.rt.top_realm()];
        while let Some(parent) = pending.pop() {
            for (_, realm) in self.rt.frame_realms(parent) {
                if reachable.insert(realm) {
                    pending.push(realm);
                }
            }
        }
        self.child_cssoms
            .borrow_mut()
            .retain(|realm, _| reachable.contains(realm));
        self.composite_child_realms(self.rt.top_realm(), &mut list);
        self.drain_validation_reports();
        // Media-query and frame callbacks can mutate after the paint drain.
        // Record them now; Livery will consume them on the next frame.
        self.flush_dom_capture();
        if let Some(notice) = &mut self.validation_notice {
            let message = notice.message.clone();
            notice.bounds = self.cssom.push_validation_notice(&mut list, &message);
        }
        match genet_render::translate_frame(&list) {
            Ok(frame) => {
                self.last_error = None;
                frame
            },
            Err(error) => {
                self.last_error = Some(format!("paint translation: {error}"));
                eprintln!("[pelt-livery-scripted] paint translation error: {error}");
                genet_render::RenderedFrame {
                    scene: netrender::Scene::new(width, height),
                    external_textures: Vec::new(),
                }
            },
        }
    }

    /// Child paint is inserted at the parent's replaced-content slot, inheriting
    /// its transform, clip and stacking order. The child retains its own cascade.
    fn composite_child_realms(
        &mut self,
        parent: script_engine_api::RealmId,
        list: &mut genet_livery::LiveryPaintList,
    ) {
        let frames = self.rt.frame_realms(parent);
        let slots = list.frame_slots().to_vec();
        let mut rendered = Vec::new();
        for slot in slots {
            let Some(&(_, realm)) = frames.iter().find(|(owner, _)| *owner == slot.owner_node)
            else {
                continue;
            };
            let width = slot.content_rect.width().max(0.0).round() as u32;
            let height = slot.content_rect.height().max(0.0).round() as u32;
            if width == 0 || height == 0 {
                continue;
            }
            let Ok(host) = self.rt.host_in_realm(realm) else {
                continue;
            };
            if !self.child_cssoms.borrow().contains_key(&realm) {
                let url = host
                    .borrow()
                    .document_base_url()
                    .unwrap_or_else(|| "about:blank".into());
                let cssom = LiveryCssom::install_live_for_host(
                    &host,
                    self.bridge.clone(),
                    url,
                    ResourceLimits::default(),
                    Device::screen(width as f32, height as f32),
                );
                self.child_cssoms.borrow_mut().insert(realm, cssom);
            }
            let cssom = self
                .child_cssoms
                .borrow()
                .get(&realm)
                .cloned()
                .expect("installed child CSSOM");
            let (requested_scroll, into_view) = {
                let mut host = host.borrow_mut();
                host.viewport_size = (width as f32, height as f32);
                (host.viewport_scroll, host.scroll_into_view.take())
            };
            if let Some(node) = into_view {
                let _ = cssom.scroll_to_id(node);
            } else {
                cssom.scroll_to(requested_scroll.0, requested_scroll.1);
            }
            let mut child_list = match cssom.frame_host(&host, width, height) {
                Ok(list) => list,
                Err(error) => {
                    eprintln!("[pelt-livery-scripted] child realm {realm} layout error: {error}");
                    continue;
                },
            };
            host.borrow_mut().viewport_scroll = cssom.scroll();
            if cssom.take_device_changed() {
                let _ = self.rt.eval_in_realm(
                    realm,
                    "globalThis.__reevaluateMediaQueries && globalThis.__reevaluateMediaQueries()",
                );
                self.rt.run_microtasks();
            }
            self.composite_child_realms(realm, &mut child_list);
            rendered.push((slot.owner_node, list.absorb_frame_commands(&child_list)));
        }
        list.splice_frame_slots(|owner| {
            rendered
                .iter()
                .find(|(node, _)| *node == owner)
                .map(|(_, commands)| commands.clone())
        });
    }

    pub fn scroll_by(&mut self, dx: f32, dy: f32) -> bool {
        let moved = self.cssom.scroll_by(dx, dy);
        if moved {
            self.rt.host().borrow_mut().viewport_scroll = self.cssom.scroll();
        }
        moved
    }

    /// The current Livery viewport offset after host or fragment navigation.
    pub fn scroll(&self) -> (f32, f32) {
        self.cssom.scroll()
    }

    pub fn scroll_for_key(&mut self, key: ScrollKey) -> bool {
        let (_, height) = self.cssom.viewport();
        let current = self.cssom.scroll();
        let next = match key {
            ScrollKey::Up => (current.0, current.1 - 40.0),
            ScrollKey::Down => (current.0, current.1 + 40.0),
            ScrollKey::Left => (current.0 - 40.0, current.1),
            ScrollKey::Right => (current.0 + 40.0, current.1),
            ScrollKey::PageUp => (current.0, current.1 - height as f32 * 0.9),
            ScrollKey::PageDown => (current.0, current.1 + height as f32 * 0.9),
            ScrollKey::Home => (0.0, 0.0),
            ScrollKey::End => (0.0, f32::MAX),
        };
        self.cssom.scroll_to(next.0, next.1);
        let moved = self.cssom.scroll() != current;
        if moved {
            self.rt.host().borrow_mut().viewport_scroll = self.cssom.scroll();
        }
        moved
    }

    /// Visible top-context identity from the retained host, with text directives hidden.
    pub fn current_document_address(&self) -> String {
        let host = self.rt.host().borrow();
        NavigationFragment::parse(host.base_url.as_deref().unwrap_or("about:blank")).script_visible_url
    }
    pub fn document_resolution_base(&self) -> Option<String> {
        self.rt.host().borrow().document_base_url()
    }
    fn host_focus_is_current(&self, node: NodeId) -> bool {
        let host = self.rt.host().borrow();
        host.dom.is_live(node) && host.dom.tree_root(node) == Some(host.dom.document())
            && !host.dom.form_control_is_disabled(node).unwrap_or(false)
    }
    fn finish_host_edit(&mut self, node: NodeId) {
        if self.host_preedit.take().is_some() {
            let _ = self.rt.dispatch_host_composition(node.raw(), "compositionend", "");
        }
        if let Some(edited) = self.host_edit_node.take() {
            if edited == node {
                let changed = self.with_dom(|dom| dom.form_control_interaction_state(node)
                    .is_some_and(|state| state.user_edit_pending));
                if changed { let _ = self.rt.dispatch_host_change(node.raw()); }
                self.rt.host().borrow_mut().dom.commit_form_control_user_edit(node);
            }
        }
    }
    fn clear_host_focus_step(&mut self) -> bool {
        if let Some(node) = self.host_focused_node.take() {
            self.finish_host_edit(node);
            let _ = self.rt.dispatch_host_focus_step(node.raw(), false);
            true
        } else { false }
    }
    pub fn clear_host_focus(&mut self) {
        if self.clear_host_focus_step() {
            self.rt.finish_host_input();
        }
    }
    pub fn focus_host_node(&mut self, node: NodeId) -> bool {
        if !self.host_focus_is_current(node) { self.clear_host_focus(); return false; }
        if self.host_focused_node == Some(node) { return true; }
        self.clear_host_focus_step();
        if !self.host_focus_is_current(node) { self.rt.finish_host_input(); return false; }
        if self.rt.dispatch_host_focus_step(node.raw(), true).unwrap_or(false) {
            if !self.host_focus_is_current(node) {
                let _ = self.rt.dispatch_host_focus_step(node.raw(), false);
                self.rt.finish_host_input();
                return false;
            }
            self.host_focused_node = Some(node);
            self.rt.finish_host_input();
            true
        } else { self.rt.finish_host_input(); false }
    }
    pub fn host_editable_focus(&self) -> bool {
        self.host_focused_node.is_some_and(|node| self.host_focus_is_current(node)
            && self.with_dom(|dom| dom.can_user_edit_text_control(node)))
    }
    /// Focused native editor metadata and current retained caret geometry.
    pub fn host_text_input_state(&self) -> Option<genet_render::text_input::SessionTextInputState> {
        let node = self.host_focused_node.filter(|node| self.host_focus_is_current(*node))?;
        self.with_dom(|dom| {
            let editing = dom.form_control_editing_value(node)?;
            let focus = match editing.selection_direction {
                layout_dom_api::SelectionDirection::Backward => editing.selection_start,
                _ => editing.selection_end,
            }.unwrap_or_else(|| editing.value.encode_utf16().count().min(u32::MAX as usize) as u32);
            let byte = genet_scripted_dom::form_edit_byte_offset_from_utf16(&editing.value, focus);
            let caret = self.cssom.text_control_caret(dom, node, byte)?;
            genet_render::text_input::text_input_state(dom, node, caret)
        })
    }
    /// Selected text for host Copy and Cut: the focused control's range, else
    /// the retained document range.
    pub fn host_selected_text(&self) -> Option<String> {
        self.host_focused_node
            .filter(|node| self.host_focus_is_current(*node))
            .and_then(|node| self.with_dom(|dom| genet_render::text_input::selected_text(dom, node)))
            .or_else(|| self.text_selection().map(|selection| selection.text))
    }
    pub fn host_has_focus(&self) -> bool { self.host_focused_node.is_some_and(|node| self.host_focus_is_current(node)) }
    pub fn host_focused_is_textarea(&self) -> bool {
        self.host_focused_node.is_some_and(|node| self.host_focus_is_current(node)
            && self.with_dom(|dom| dom.element_name(node).is_some_and(|name| name.local.as_str() == "textarea")))
    }
    pub fn host_text_input(&mut self, operation: &str, text: &str, input_type: &str) -> bool {
        let Some(node) = self.host_focused_node.filter(|node| self.host_focus_is_current(*node)) else { return false };
        if !self.with_dom(|dom| dom.can_user_edit_text_control(node)) { return false; }
        let result = self.rt.dispatch_host_text_edit(node.raw(), operation, text, input_type).unwrap_or_else(|_| "rejected".into());
        if result != "rejected" { self.host_edit_node = Some(node); }
        if !self.host_focus_is_current(node) { self.clear_host_focus(); }
        self.rt.finish_host_input();
        self.drain_validation_reports();
        self.flush_dom_capture();
        result != "rejected"
    }
    pub fn host_composition(&mut self, phase: &str, text: &str) -> bool {
        let Some(node) = self.host_focused_node.filter(|node| self.host_focus_is_current(*node)) else { return false };
        if !self.with_dom(|dom| dom.can_user_edit_text_control(node)) { return false; }
        let _ = self.rt.dispatch_host_composition(node.raw(), phase, text);
        if !self.host_focus_is_current(node) { self.clear_host_focus(); return false; }
        self.host_preedit = if phase == "compositionend" { None } else { Some(text.into()) };
        self.rt.finish_host_input();
        true
    }
    pub fn host_has_preedit(&self) -> bool { self.host_preedit.is_some() }
    pub fn cancel_host_preedit(&mut self) -> bool {
        if self.host_preedit.is_none() { return false; }
        if let Some(node) = self.host_focused_node {
            let _ = self.rt.dispatch_host_composition(node.raw(), "compositionend", "");
        }
        self.host_preedit = None;
        self.rt.finish_host_input();
        true
    }
    pub fn move_host_focus(&mut self, backward: bool) -> bool {
        let nodes = self.with_dom(|dom| {
            let mut stack = vec![dom.document()]; let mut nodes = Vec::new();
            while let Some(node) = stack.pop() {
                if let Some(name) = dom.element_name(node) {
                    let attr = |key: &str| {
                        dom.attribute(node, &Namespace::default(), &LocalName::from(key))
                    };
                    let tabindex = attr("tabindex").and_then(|v| v.parse::<i32>().ok());
                    if !dom.form_control_is_disabled(node).unwrap_or(false)
                        && tabindex.is_none_or(|i| i >= 0)
                        && (matches!(name.local.as_ref(), "input" | "button" | "select" | "textarea")
                            && !attr("type").is_some_and(|v| v.eq_ignore_ascii_case("hidden"))
                            || name.local.as_str() == "a" && attr("href").is_some() || tabindex.is_some()) {
                        nodes.push(node);
                    }
                }
                stack.extend(dom.dom_children(node).collect::<Vec<_>>().into_iter().rev());
            }
            nodes
        });
        let nodes = nodes
            .into_iter()
            .filter(|node| {
                self.cssom
                    .fragment_rect(*node)
                    .is_some_and(|[_, _, w, h]| w > 0.0 && h > 0.0)
            })
            .collect::<Vec<_>>();
        if nodes.is_empty() {
            self.clear_host_focus();
            return false;
        }
        let current = self
            .host_focused_node
            .and_then(|node| nodes.iter().position(|n| *n == node));
        let next = if backward {
            current.map_or(nodes.len() - 1, |i| (i + nodes.len() - 1) % nodes.len())
        } else {
            current.map_or(0, |i| (i + 1) % nodes.len())
        };
        self.focus_host_node(nodes[next])
    }
    pub fn dispatch_host_key(
        &mut self,
        key: &str,
        down: bool,
        repeat: bool,
        alt: bool,
        ctrl: bool,
        meta: bool,
        shift: bool,
    ) -> bool {
        let Some(node) = self.host_focused_node else {
            return false;
        };
        if !self.host_focus_is_current(node) {
            self.clear_host_focus();
            return false;
        }
        let allowed = self
            .rt
            .dispatch_host_key_step(
                node.raw(),
                key,
                down,
                repeat,
                script_runtime_api::FormKeyModifiers {
                    alt,
                    ctrl,
                    meta,
                    shift,
                },
            )
            .unwrap_or(false);
        if !self.host_focus_is_current(node) {
            self.clear_host_focus();
        }
        // The caller applies any text and Tab defaults before this checkpoint.
        // A canceled event is consumed so the shell cannot scroll it.
        self.drain_validation_reports();
        self.flush_dom_capture();
        !allowed
    }
    pub fn finish_host_key(&mut self) { self.rt.finish_host_input(); self.drain_validation_reports(); self.flush_dom_capture(); }

    pub fn click_at(&mut self, x: f32, y: f32) -> bool {
        !matches!(self.click_at_result(x, y), ScriptedClick::Miss)
    }

    /// Resolve the live pointer target without dispatching its click default.
    /// Session adapters retain the nearest link activation owner, or the
    /// ordinary pointer target, from press to release.
    pub fn click_target_at(&self, x: f32, y: f32) -> Option<NodeId> {
        self.cssom.activation_target_at(&self.rt, x, y)
    }

    /// Dispatch a live-DOM click and preserve its typed external-navigation
    /// default for the embedding document session.
    pub fn click_at_result(&mut self, x: f32, y: f32) -> ScriptedClick {
        if let Some(node) = self.click_target_at(x, y) { let _ = self.focus_host_node(node); }
        let outcome = self.cssom.click_at_result(&mut self.rt, x, y);
        self.drain_validation_reports();
        self.flush_dom_capture();
        outcome
    }

    pub fn links(&self) -> Vec<(String, [f32; 4])> {
        let host = self.rt.host().borrow();
        let mut links = Vec::new();
        collect_livery_links(&host.dom, host.dom.document(), &self.cssom, &mut links);
        let base = host.document_base_url();
        links
            .into_iter()
            .map(|(href, rect)| {
                (
                    crate::resolve_href(base.as_deref().unwrap_or("about:blank"), &href),
                    rect,
                )
            })
            .collect()
    }

    pub fn begin_text_selection(&mut self, x: f32, y: f32) -> bool {
        self.cssom.begin_text_selection(x, y)
    }

    pub fn extend_text_selection(&mut self, x: f32, y: f32) -> bool {
        self.cssom.extend_text_selection(x, y)
    }

    pub fn finish_text_selection(&mut self, x: f32, y: f32) -> bool {
        self.cssom.finish_text_selection(x, y)
    }

    pub fn cancel_text_selection(&mut self) -> bool {
        self.cssom.cancel_text_selection()
    }

    pub fn text_selection(&self) -> Option<genet_livery::TextSelection<NodeId>> {
        self.cssom.text_selection()
    }

    pub fn text_target(&self, text: &str) -> Option<([f32; 2], [f32; 2])> {
        self.cssom.text_target(text)
    }

    /// Read the runtime-owned live DOM without exposing the runtime handle or
    /// allowing a borrow to escape the callback.
    pub fn with_dom<R>(&self, inspect: impl FnOnce(&ScriptedDom) -> R) -> R {
        let host = self.rt.host().borrow();
        inspect(&host.dom)
    }

    /// Live nodes in the **top** browsing context's arena. A child frame keeps
    /// its own arena and is not counted here; after a top-level navigation this
    /// answers for the incoming document, because the runtime writes the new
    /// `HostState` into the cell the embedder already holds.
    pub fn live_node_count(&self) -> usize {
        self.rt.host().borrow().dom.live_node_count()
    }

    /// Read the top document's live DOM together with the retained layout of
    /// the last rendered frame, the scroll offset, and the viewport. `None`
    /// before the first frame.
    ///
    /// The DOM is the **top** browsing context's: a composited child frame
    /// keeps its own arena and its own retained layout, so a caller that wants
    /// a child's geometry asks that child's realm, not this.
    pub fn with_retained_frame_and_dom<R>(
        &self,
        read: impl FnOnce(
            &ScriptedDom,
            &genet_livery::LiveryLayout<NodeId>,
            (f32, f32),
            (u32, u32),
        ) -> R,
    ) -> Option<R> {
        let host = self.rt.host().borrow();
        self.cssom
            .with_retained_frame(|fragments, scroll, viewport| {
                read(&host.dom, fragments, scroll, viewport)
            })
    }

    /// Inspect top-context DOM, styles and geometry from the last rendered frame.
    /// This read neither resolves styles nor computes a frame.
    pub fn with_retained_styled_frame_and_dom<R>(
        &self,
        read: impl FnOnce(
            &ScriptedDom,
            &genet_livery::StylePlane<NodeId>,
            &genet_livery::LiveryLayout<NodeId>,
            (f32, f32),
            (u32, u32),
        ) -> R,
    ) -> Option<R> {
        let host = self.rt.host().borrow();
        self.cssom
            .with_retained_styled_frame(|styles, fragments, scroll, viewport| {
                read(&host.dom, styles, fragments, scroll, viewport)
            })
    }

    pub fn pump(&mut self, now_ms: f64) -> (usize, usize) {
        if !self.lifecycle.allows_pump(now_ms) {
            return (0, 0);
        }
        let external = match self.bridge.pump(&mut self.rt) {
            Ok(count) => count,
            Err(error) => {
                self.rt.report_script_exception(
                    &format!("resource completion: {error}"),
                    None,
                );
                1
            },
        };
        let mut workers = self.rt.pump_workers();
        if let Err(error) = self.rt.run_timers(64, now_ms) {
            report_runtime_task_error(&mut self.rt, "timer task", error);
        }
        self.rt.run_microtasks();
        workers += self.rt.pump_workers();
        workers += self.rt.pump_webrtc(64);
        workers += self.rt.pump_canvas_loss();
        self.rt.run_microtasks();
        if !self.lifecycle.hidden {
            if let Err(error) = self.rt.run_animation_frame_callbacks(now_ms) {
                report_runtime_task_error(&mut self.rt, "animation frame", error);
            }
            // After the frame callbacks, against geometry that has caught up
            // with them: the observers' update step, delivered later as a task.
            if let Err(error) = self.rt.update_intersection_observations() {
                report_runtime_task_error(&mut self.rt, "intersection observations", error);
            }
        }
        self.flush_dom_capture();
        let (unpinned, collected) = self.rt.collect_garbage();
        self.drain_validation_reports();
        (external + workers + unpinned, collected)
    }

    pub fn has_pending_work(&mut self) -> bool {
        !self.lifecycle.frozen
            && (self.next_wake_delay().is_some()
                || self.bridge.has_pending()
                || self.rt.has_worker_work())
    }

    /// Milliseconds until the next timer or visible animation frame. The
    /// document adapter hands this deadline to the host's pending-work report.
    pub fn next_wake_delay(&mut self) -> Option<f64> {
        let external_pending = self.bridge.has_pending()
            || self.rt.has_worker_work()
            || self.rt.pending_webrtc() != 0;
        next_document_wake_delay(&mut self.rt, &self.lifecycle, external_pending)
    }

    pub fn has_external_work(&self) -> bool {
        !self.lifecycle.frozen
            && (self.bridge.has_pending()
                || self.rt.has_worker_work()
                || self.rt.pending_webrtc() != 0)
    }

    /// Select the worker lifetime contract for workers created after this call.
    pub fn set_worker_policy(&mut self, policy: script_runtime_api::WorkerPolicy) {
        self.rt.set_worker_policy(policy);
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        if !self.lifecycle.set_hidden(hidden) {
            return;
        }
        let document = self.rt.host().borrow().dom.document().raw();
        let _ = self.rt.dispatch_event(document, "visibilitychange");
    }

    pub fn is_hidden(&self) -> bool {
        self.lifecycle.hidden
    }

    pub fn is_frozen(&self) -> bool {
        self.lifecycle.frozen
    }

    /// Dispatch the last lifecycle event before suspending timer, worker,
    /// resource, and animation-frame delivery. Idempotent.
    pub fn freeze(&mut self) {
        if self.lifecycle.frozen {
            return;
        }
        let document = self.rt.host().borrow().dom.document().raw();
        let _ = self.rt.dispatch_event(document, "freeze");
        self.lifecycle.freeze();
    }

    /// Resume the document and notify authored lifecycle listeners.
    pub fn resume(&mut self) {
        if !self.lifecycle.resume() {
            return;
        }
        let document = self.rt.host().borrow().dom.document().raw();
        let _ = self.rt.dispatch_event(document, "resume");
    }

    pub fn webgl_device_lost(&mut self) -> Result<(), String> {
        self.rt
            .webgl_device_lost()
            .map_err(|error| error.to_string())?;
        self.flush_dom_capture();
        Ok(())
    }

    pub fn webgl_device_restored(&mut self) -> Result<(), String> {
        self.rt
            .webgl_device_restored()
            .map_err(|error| error.to_string())?;
        self.flush_dom_capture();
        Ok(())
    }

    /// Evaluate in this document's live realm and return the script's string
    /// result to an attached host. Jobs and DOM capture follow normal evaluation.
    pub fn evaluate_to_string(&mut self, source: &str) -> Result<String, String> {
        let result = self.rt.eval(source)
            .and_then(|value| self.rt.value_to_string(&value));
        if result.is_ok() {
            self.rt.run_microtasks();
            self.drain_validation_reports();
        }
        self.flush_dom_capture();
        result.map_err(|error| format!("script evaluation: {error:?}"))
    }

    pub fn evaluate(&mut self, source: &str) -> Result<(), String> {
        let result = self.rt.eval(source);
        if result.is_ok() {
            self.rt.run_microtasks();
            self.drain_validation_reports();
        }
        self.flush_dom_capture();
        result
            .map(|_| ())
            .map_err(|error| format!("script evaluation: {error:?}"))
    }

    pub fn dom_snapshot(&self) -> String {
        let host = self.rt.host().borrow();
        host.dom.inner_html(host.dom.document())
    }

    pub fn console(&self) -> Vec<String> {
        self.rt.host().borrow().console.clone()
    }

    pub fn resource_set(&self) -> Option<ResolvedDocumentResources> {
        self.cssom.resource_set()
    }

    pub fn scroll_to_fragment(&mut self, fragment: &str) {
        let target = {
            let host = self.rt.host().borrow();
            find_id(&host.dom, host.dom.document(), fragment)
        };
        if let Some(target) = target {
            let _ = self.cssom.scroll_to_id(target);
        }
    }

    fn flush_dom_capture(&mut self) {
        let Some(mut recorder) = self.capture.take() else {
            return;
        };
        let result = {
            let host = self.rt.host().borrow();
            recorder.record_pending(&host.dom)
        };
        match result {
            Ok(_) => self.capture = Some(recorder),
            Err(error) => eprintln!("[pelt-livery-scripted] dom capture disabled: {error}"),
        }
    }

    /// Install the host-owned route retained for worker scripts and imports.
    /// The borrowed parser ResourceFetcher is not retained after construction.
    /// Install this before the first pump that services worker resource requests.
    pub fn set_script_resource_loader(
        &mut self,
        loader: Box<dyn script_runtime_api::ScriptResourceLoader>,
    ) {
        self.rt.set_script_resource_loader(loader);
    }
}

#[cfg(feature = "livery")]
impl<E: ScriptEngine> Drop for LiveryScriptedDocument<E> {
    fn drop(&mut self) {
        self.bridge.close();
    }
}

#[cfg(all(test, feature = "livery"))]
#[path = "journal_tests.rs"]
mod journal_tests;

#[cfg(all(test, feature = "livery"))]
mod livery_text_fragment_tests {
    use super::*;
    use script_engine_boa::BoaEngine;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct CountingFetcher {
        calls: Arc<Mutex<Vec<String>>>,
        body: Vec<u8>,
    }

    impl ResourceFetcher for CountingFetcher {
        fn fetch_request(
            &self,
            _request: &genet_host_api::ResourceRequest,
        ) -> Option<genet_host_api::ResourceFetchResponse> {
            None
        }

        fn fetch(&self, url: &str) -> Option<Vec<u8>> {
            self.calls.lock().unwrap().push(url.to_owned());
            (url == "https://example.test/article").then(|| self.body.clone())
        }
    }

    /// The two-phase CSSOM install, stated positionally: a sheet is in the
    /// cascade for a script *after* it and absent for a script *before* it,
    /// which is what "stylesheets attach at the point they are parsed" means
    /// and what a one-shot install over a finished tree cannot express.
    #[test]
    fn livery_stylesheets_attach_where_they_are_parsed_on_boa() {
        let html = r#"<!doctype html><html><body>
            <div id="t">x</div>
            <script>console.log('before:' + document.styleSheets.length + ':' +
              getComputedStyle(document.getElementById('t')).color);</script>
            <style>#t { color: rgb(0, 128, 0); }</style>
            <script>console.log('after:' + document.styleSheets.length + ':' +
              getComputedStyle(document.getElementById('t')).color);</script>
            </body></html>"#;
        let document = LiveryScriptedDocument::<BoaEngine>::parse(html)
            .expect("Livery scripted document builds");
        let log = document.console();
        assert_eq!(log.len(), 2, "one line per script: {log:?}");
        assert!(
            log[0].starts_with("before:0:"),
            "the sheet below is not in the cascade yet: {:?}",
            log[0]
        );
        assert_eq!(
            log[1], "after:1:rgb(0, 128, 0)",
            "the sheet is in the cascade the moment the parser inserts it"
        );
    }

    #[test]
    fn initial_text_fragment_selects_scrolls_and_hides_the_directive_on_boa() {
        let html = r#"<html><head><style>body { margin: 0; }</style></head><body>
            <div style="height: 900px"></div><p id="fallback">prefix needle end suffix</p>
            <script>console.log(document.URL + '|' + location.href + '|' + location.hash);</script>
            </body></html>"#;
        let mut document = LiveryScriptedDocument::<BoaEngine>::from_body(
            html,
            EmptyResourceFetcher,
            "https://example.test/article#fallback:~:text=prefix-,needle,end,-suffix",
        )
        .expect("Livery scripted document builds");

        let _scene = document.frame(320, 160);
        assert_eq!(
            document.console(),
            vec![
                "https://example.test/article#fallback|https://example.test/article#fallback|#fallback"
            ],
        );
        let selection = document
            .text_selection()
            .expect("the retained scripted frame matched the directive");
        assert_eq!(selection.text, "needle end");
        assert!(document.scroll().1 > 0.0, "the match is revealed");
    }

    #[test]
    fn initial_text_fragment_fetches_the_source_once_on_boa() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let fetcher = CountingFetcher {
            calls: calls.clone(),
            body: br#"<body><div style="height: 900px"></div><p>one needle two</p></body>"#
                .to_vec(),
        };
        let mut document = LiveryScriptedDocument::<BoaEngine>::load(
            fetcher,
            "https://example.test/article#:~:text=needle",
        )
        .expect("Livery scripted document loads");

        let _scene = document.frame(320, 160);
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            ["https://example.test/article"],
            "first-frame activation reuses the loaded source"
        );
        assert_eq!(
            document
                .text_selection()
                .expect("text directive matched")
                .text,
            "needle"
        );
    }

    #[test]
    fn scripted_text_fragment_falls_back_to_its_element_fragment_on_boa() {
        let mut document = LiveryScriptedDocument::<BoaEngine>::from_body(
            r#"<body><div style="height: 900px"></div><p id="fallback">ordinary target</p></body>"#,
            EmptyResourceFetcher,
            "https://example.test/article#fallback:~:text=missing",
        )
        .expect("Livery scripted document builds");

        let _scene = document.frame(320, 160);
        assert!(document.text_selection().is_none());
        assert!(document.scroll().1 > 0.0, "#fallback is revealed");
    }
}

#[cfg(feature = "livery")]
fn find_id(dom: &ScriptedDom, node: NodeId, id: &str) -> Option<NodeId> {
    if dom.kind(node) == layout_dom_api::NodeKind::Element
        && dom.attribute(node, &Namespace::default(), &LocalName::from("id")) == Some(id)
    {
        return Some(node);
    }
    dom.dom_children(node)
        .find_map(|child| find_id(dom, child, id))
}

#[cfg(feature = "livery")]
fn collect_livery_links(
    dom: &ScriptedDom,
    node: NodeId,
    cssom: &LiveryCssom,
    links: &mut Vec<(String, [f32; 4])>,
) {
    if dom.kind(node) == layout_dom_api::NodeKind::Element
        && dom
            .element_name(node)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("a"))
        && let Some(href) = dom.attribute(node, &Namespace::default(), &LocalName::from("href"))
        && let Some(rect) = cssom.fragment_rect(node)
    {
        links.push((href.to_owned(), rect));
    }
    for child in dom.dom_children(node) {
        collect_livery_links(dom, child, cssom, links);
    }
}

/// Which JS engine the scripted profile runs on. Boa is pure Rust (all targets, the
/// default conformance oracle); Nova is 64-bit-target-only. The host links the
/// engine crate it selects (genet-bole or genet-vano); this crate depends on neither
/// (bole + vano + wgpu together exceed the Windows image-size link limit). Selected at the call site,
/// exactly as genet-wpt's `--engine` picks the monomorphization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScriptedEngine {
    #[default]
    Boa,
    Nova,
}

impl ScriptedEngine {
    /// Parse a `--js` value (`boa` / `nova`), case-insensitively.
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "boa" => Some(Self::Boa),
            "nova" => Some(Self::Nova),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Boa => "boa",
            Self::Nova => "nova",
        }
    }
}

/// Fetch an external script's source through the `loader` (`(fetcher, base_url)`),
/// resolving `src` against `base_url`, verifying any `integrity` (SRI) metadata, and
/// decoding the bytes per `charset` (default UTF-8). `None` (with a log) when there
/// is no loader (the fetch-free [`ScriptedDocument::parse`] path), the fetch fails,
/// or the integrity check rejects the bytes.
/// The document's resource route, as the parser driver's script loader. The
/// route is the same `ResourceFetcher` every other subresource travels, and it
/// is synchronous, which is what lets a parser-blocking script actually block
/// the parser.
struct DocumentScriptLoader<'a> {
    loader: Option<(&'a dyn ResourceFetcher, &'a str)>,
}

impl script_runtime_api::ParserScriptLoader for DocumentScriptLoader<'_> {
    fn load(&self, src: &str, charset: Option<&str>, integrity: Option<&str>) -> Option<String> {
        fetch_external(self.loader, src, charset, integrity)
    }

    fn resolve(&self, src: &str) -> String {
        match self.loader {
            Some((_, base)) => crate::resolve_href(base, src),
            None => src.to_owned(),
        }
    }

    fn load_module(
        &self,
        specifier: &str,
        referrer: &str,
        charset: Option<&str>,
        integrity: Option<&str>,
    ) -> Option<(String, String)> {
        let (fetcher, document_url) = self.loader?;
        let requested = crate::resolve_href(
            if referrer.is_empty() {
                document_url
            } else {
                referrer
            },
            specifier,
        );
        let response = fetcher.fetch_response(&requested)?;
        if let Some(metadata) = integrity {
            if !genet_sri::matches(metadata, &response.bytes) {
                eprintln!("[pelt-scripted] integrity mismatch for {requested}; script blocked");
                return None;
            }
        }
        Some((
            response.final_url,
            decode_script_bytes(&response.bytes, charset),
        ))
    }
}

pub(crate) fn fetch_external(
    loader: Option<(&dyn ResourceFetcher, &str)>,
    src: &str,
    charset: Option<&str>,
    integrity: Option<&str>,
) -> Option<String> {
    let Some((fetcher, base)) = loader else {
        eprintln!("[pelt-scripted] skipping external <script src=\"{src}\"> (no fetcher)");
        return None;
    };
    let url = crate::resolve_href(base, src);
    let bytes = match fetcher.fetch(&url) {
        Some(bytes) => bytes,
        None => {
            eprintln!("[pelt-scripted] could not fetch script {url}");
            return None;
        },
    };
    if let Some(metadata) = integrity {
        if !genet_sri::matches(metadata, &bytes) {
            eprintln!("[pelt-scripted] integrity mismatch for {url}; script blocked");
            return None;
        }
    }
    Some(decode_script_bytes(&bytes, charset))
}

/// Decode fetched script bytes into source text using the `<script charset>`
/// encoding (resolved through `encoding_rs`), defaulting to UTF-8. An unknown label
/// also falls back to UTF-8.
fn decode_script_bytes(bytes: &[u8], charset: Option<&str>) -> String {
    let encoding = charset
        .and_then(|label| encoding_rs::Encoding::for_label(label.trim().as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    encoding.decode(bytes).0.into_owned()
}

/// Script-timing, module-loading, GC, extraction and Livery-render receipts.
///
/// Most of these exercise [`ScriptedDocument`] headlessly (script execution,
/// DOM mutation, extraction — no layout needed at all). The handful that need
/// to see something painted (`mutation_renders`, `click_dispatches_to_script`,
/// …) run against [`LiveryScriptedDocument`] instead, in the nested
/// `livery_render_tests` module: Livery is the crate's one live render route
/// now that the old genet-layout route (`#[cfg(feature = "render")]`, a
/// feature this crate never declared) is gone. See
/// `design_docs/archive_docs/2026-11-03/2026-09-08_parser_script_interleaving_plan.md`'s Findings
/// entry for what was ported, deleted, or left `#[ignore]`d and why.
#[cfg(test)]
mod tests {
    use super::*;
    use script_engine_boa::BoaEngine;
    use script_runtime_api::WebGlHandler;

    struct NullWebGl(Option<std::rc::Rc<std::cell::Cell<usize>>>);

    impl Drop for NullWebGl {
        fn drop(&mut self) {
            if let Some(drops) = &self.0 {
                drops.set(drops.get() + 1);
            }
        }
    }

    impl WebGlHandler for NullWebGl {
        fn external_texture_key(&self) -> Option<u64> {
            Some(17)
        }
        fn clear_color(&mut self, _r: f32, _g: f32, _b: f32, _a: f32) {}
        fn clear(&mut self, _mask: u32) {}
        fn viewport(&mut self, _x: i32, _y: i32, _width: u32, _height: u32) {}
        fn enable(&mut self, _cap: u32) {}
        fn disable(&mut self, _cap: u32) {}
        fn is_enabled(&mut self, _cap: u32) -> bool {
            false
        }
        fn color_mask(&mut self, _r: bool, _g: bool, _b: bool, _a: bool) {}
        fn create_buffer(&mut self) -> u64 {
            1
        }
        fn bind_buffer(&mut self, _target: u32, _buffer: Option<u64>) {}
        fn buffer_data_f32(&mut self, _target: u32, _data: &[f32], _usage: u32) {}
        fn create_shader(&mut self, _stage: u32) -> u64 {
            1
        }
        fn shader_source(&mut self, _shader: u64, _source: &str) {}
        fn compile_shader(&mut self, _shader: u64) {}
        fn get_shader_compile_status(&mut self, _shader: u64) -> bool {
            true
        }
        fn get_shader_info_log(&mut self, _shader: u64) -> String {
            String::new()
        }
        fn create_program(&mut self) -> u64 {
            1
        }
        fn attach_shader(&mut self, _program: u64, _shader: u64) {}
        fn link_program(&mut self, _program: u64) {}
        fn get_program_link_status(&mut self, _program: u64) -> bool {
            true
        }
        fn get_program_info_log(&mut self, _program: u64) -> String {
            String::new()
        }
        fn use_program(&mut self, _program: Option<u64>) {}
        fn get_attrib_location(&mut self, _program: u64, _name: &str) -> i32 {
            0
        }
        fn get_uniform_location(&mut self, _program: u64, _name: &str) -> i32 {
            -1
        }
        fn enable_vertex_attrib_array(&mut self, _index: u32) {}
        fn vertex_attrib_pointer_f32(
            &mut self,
            _index: u32,
            _size: u32,
            _normalized: bool,
            _stride: u32,
            _offset: u32,
        ) {
        }
        fn uniform4f(&mut self, _location: i32, _x: f32, _y: f32, _z: f32, _w: f32) {}
        fn uniform_matrix4fv(&mut self, _location: i32, _transpose: bool, _value: &[f32]) {}
        fn uniform1i(&mut self, _location: i32, _value: i32) {}
        fn create_texture(&mut self) -> u64 {
            1
        }
        fn bind_texture_2d(&mut self, _texture: Option<u64>) {}
        fn active_texture(&mut self, _unit: u32) {}
        fn tex_image_2d_rgba8(&mut self, _width: u32, _height: u32, _pixels: &[u8]) {}
        fn draw_arrays(&mut self, _mode: u32, _first: i32, _count: i32) {}
        fn get_error(&mut self) -> u32 {
            0
        }
        fn read_pixels_rgba8(&mut self, _x: i32, _y: i32, _width: u32, _height: u32) -> Vec<u8> {
            Vec::new()
        }
    }

    /// The WebGL factory installs before any parser-blocking inline script runs
    /// — a headless `ScriptedDocument` capability (`Runtime::set_webgl_factory`
    /// is called unconditionally in `build`, not gated on rendering).
    fn webgl_factory_is_installed_before_inline_script<E: ScriptEngine>() {
        let created = std::rc::Rc::new(std::cell::Cell::new(false));
        let marker = created.clone();
        let html = r#"<body><canvas id="c"></canvas><script>
            document.getElementById('c').getContext('webgl');
        </script></body>"#;
        let _doc = ScriptedDocument::<E>::parse_with_webgl_factory(
            html,
            Box::new(move |_width, _height| {
                marker.set(true);
                Some(Box::new(NullWebGl(None)))
            }),
        )
        .expect("runtime inits");
        assert!(
            created.get(),
            "the factory ran during parser-blocking script execution"
        );
    }

    /// The rendered route installs the same per-document capability before
    /// parsing. An authored texture-key attribute alone cannot mint a draw.
    #[cfg(feature = "livery")]
    fn livery_webgl_factory_is_installed_before_inline_script<E: ScriptEngine>() {
        let created = std::rc::Rc::new(std::cell::Cell::new(false));
        let marker = created.clone();
        let drops = std::rc::Rc::new(std::cell::Cell::new(0));
        let recorded_drops = drops.clone();
        let html = r#"
            <style>canvas { display: block; width: 20px; height: 10px }</style>
            <canvas data-genet-external-texture-key="999"></canvas>
            <canvas id="real" width="4" height="4"></canvas>
            <script>document.getElementById('real').getContext('webgl')</script>
        "#;
        let frame = {
            let mut document = LiveryScriptedDocument::<E>::from_body_with_options(
                html,
                EmptyResourceFetcher,
                "https://example.test/",
                ScriptedDocumentOptions {
                    webgl: Some(Box::new(move |_width, _height| {
                        marker.set(true);
                        Some(Box::new(NullWebGl(Some(recorded_drops.clone()))))
                    })),
                    ..ScriptedDocumentOptions::default()
                },
            )
            .expect("rendered document builds");
            document.frame_with_external_textures(200, 100)
        };
        assert!(created.get(), "factory ran during parser-blocking script");
        assert_eq!(frame.external_textures.len(), 1);
        assert_eq!(frame.external_textures[0].texture_key, 17);
        assert_eq!(
            drops.get(),
            1,
            "dropping the document releases its WebGL context"
        );
    }

    #[cfg(feature = "livery")]
    fn canvas_2d_repaints_and_keeps_readback_in_sync<E: ScriptEngine>() {
        use paint_list_api::{PaintCmd, PaintList};

        let html = r#"<canvas id="c" width="4" height="2"><p>Fallback</p></canvas><script>
            var c = document.getElementById('c');
            var ctx = c.getContext('2d');
            if (ctx.canvas !== c || c.getContext('2d') !== ctx || c.getContext('webgl') !== null)
                throw new Error('canvas context identity or mode');
            ctx.fillStyle = 'lime';
            ctx.fillRect(0, 0, 4, 2);
        </script>"#;
        let mut doc = LiveryScriptedDocument::<E>::from_body_with_options(
            html,
            EmptyResourceFetcher,
            "https://example.test/",
            ScriptedDocumentOptions::default(),
        )
        .expect("canvas document");
        let first = doc.cssom.frame(&mut doc.rt, 200, 100).expect("first canvas frame");
        let image = first.images().iter().find(|image| image.width == 4 && image.height == 2)
            .expect("canvas bitmap in paint resources");
        assert!(first.commands().iter().any(|cmd| {
            matches!(cmd, PaintCmd::DrawImage(draw) if draw.image_key == image.key)
        }));
        assert_eq!(&image.data[..4], &[0, 255, 0, 255]);

        doc.evaluate(r#"
            ctx.fillStyle = '#ff0000';
            ctx.fillRect(2, 1, -3, -1);
            var pixels = ctx.getImageData(-1, 0, 4, 1).data;
            if (!(pixels instanceof Uint8ClampedArray) ||
                Array.from(pixels).join() !== '0,0,0,0,255,0,0,255,255,0,0,255,0,255,0,255')
                throw new Error('clipped draw or readback');
        "#).expect("bitmap mutation");
        let next = doc.cssom.frame(&mut doc.rt, 200, 100).expect("updated canvas frame");
        let updated = next.images().iter().find(|image| image.width == 4 && image.height == 2)
            .expect("updated paint bitmap");
        assert_eq!(&updated.data[..4], &[255, 0, 0, 255]);
        assert_eq!(&image.data[..4], &[0, 255, 0, 255], "old frame keeps its snapshot");

        doc.evaluate(r#"
            c.width = c.width;
            if (Array.from(ctx.getImageData(0,0,1,1).data).join() !== '0,0,0,0' ||
                ctx.fillStyle !== '#000000')
                throw new Error('width assignment must reset bitmap and fill style');
        "#).expect("same-size reset");
    }

    #[cfg(feature = "livery")]
    #[test]
    fn canvas_2d_repaints_on_boa() {
        canvas_2d_repaints_and_keeps_readback_in_sync::<BoaEngine>();
    }

    #[cfg(all(feature = "livery", genet_vano, target_pointer_width = "64"))]
    #[test]
    fn canvas_2d_repaints_on_nova() {
        canvas_2d_repaints_and_keeps_readback_in_sync::<script_engine_nova::NovaEngine>();
    }

    /// Node identity survives the WeakMap wrapper cache: the same node yields the same
    /// JS wrapper (`getElementById('x') === getElementById('x')`) and a created node's
    /// `parentNode` round-trips. Guards the strong-Map → WeakMap change (a broken cache
    /// would mint a fresh wrapper per call and `===` would be false).
    fn node_identity_is_stable<E: ScriptEngine>() {
        let html = "<body><div id=\"x\"></div><script>\
            var same = document.getElementById('x') === document.getElementById('x');\
            var p = document.createElement('p');\
            document.body.appendChild(p);\
            var parented = p.parentNode === document.body;\
            console.log('same:' + same + ' parented:' + parented);\
            </script></body>";
        let doc = ScriptedDocument::<E>::parse(html).expect("runtime inits");
        assert!(
            doc.console().iter().any(|l| l == "same:true parented:true"),
            "node identity preserved through the WeakMap cache: {:?}",
            doc.console(),
        );
    }

    /// The GC tick reaps a node the script orphaned and dropped its only reference to:
    /// after building then detaching + dereferencing a subtree, [`pump`] collects it.
    fn pump_collects_orphans<E: ScriptEngine>() {
        let html = "<body><script>\
            var keep = document.createElement('div');\
            document.body.appendChild(keep);\
            var gone = document.createElement('span');\
            keep.appendChild(gone);\
            keep.removeChild(gone);\
            gone = null;\
            </script></body>";
        let mut doc = ScriptedDocument::<E>::parse(html).expect("runtime inits");
        let before = doc.live_node_count();
        // Drive a frame's worth: forcing the engine GC drops the dropped <span>
        // wrapper, the weak reflector cache reports it dead, the pin retires, and the
        // orphan is reaped — the live set actually shrinks (the WeakMap-cache contract;
        // a strong cache would leave it flat).
        let (unpinned, collected) = doc.pump(16.0);
        let after = doc.live_node_count();
        assert!(
            after < before,
            "the orphaned node is reaped: {before} -> {after}"
        );
        assert!(
            collected >= 1,
            "collect_garbage reaped at least the orphan (got {collected})"
        );
        let _ = unpinned;
    }

    fn animation_frames_follow_visible_document_turn<E: ScriptEngine>() {
        let mut doc = ScriptedDocument::<E>::parse("<body></body>").expect("runtime inits");
        doc.evaluate(
            "var canceled = requestAnimationFrame(function(){ console.log('canceled'); });\
             cancelAnimationFrame(canceled);\
             requestAnimationFrame(function(now) {\
               console.log('first@' + now);\
               Promise.resolve().then(function(){ console.log('microtask'); });\
               requestAnimationFrame(function(next) { console.log('next@' + next); });\
             });\
             requestAnimationFrame(function(){ console.log('peer'); });",
        )
        .expect("schedule animation frames");
        assert!(
            doc.has_pending_work(),
            "rAF alone keeps the document pending"
        );
        assert_eq!(doc.next_wake_delay(), Some(0.0));
        doc.pump(16.0);
        assert_eq!(doc.console(), vec!["first@16", "microtask", "peer"]);
        assert_eq!(
            doc.next_wake_delay(),
            Some(0.0),
            "next-frame callback remains"
        );
        doc.pump(32.0);
        assert_eq!(
            doc.console(),
            vec!["first@16", "microtask", "peer", "next@32"]
        );
        assert!(!doc.has_pending_work());

        doc.evaluate("requestAnimationFrame(function(){ console.log('resumed'); });")
            .expect("schedule hidden frame");
        doc.set_hidden(true);
        assert_eq!(doc.next_wake_delay(), None, "hidden rAF does not wake");
        doc.pump(1000.0);
        doc.pump(2000.0);
        assert_eq!(doc.console().last().map(String::as_str), Some("next@32"));
        doc.set_hidden(false);
        assert_eq!(doc.next_wake_delay(), Some(0.0));
        doc.freeze();
        assert_eq!(doc.next_wake_delay(), None, "frozen work cannot wake");
        doc.pump(2016.0);
        assert_eq!(doc.console().last().map(String::as_str), Some("next@32"));
        doc.resume();
        assert_eq!(doc.next_wake_delay(), Some(0.0));
        doc.pump(2032.0);
        assert_eq!(doc.console().last().map(String::as_str), Some("resumed"));
        assert!(!doc.has_pending_work());
    }

    /// Page Visibility + Page Lifecycle (W3C adoption plan P1): a hidden
    /// document's interval loop clamps to at most one pump per second, a frozen
    /// one runs nothing, resume + visible restores frame cadence, and each
    /// visibility flip fires `visibilitychange` at the document (observed here
    /// by a page listener counting into an attribute).
    fn hidden_clamps_timers_frozen_stops_them<E: ScriptEngine>() {
        let html = "<body><div id='c' data-ticks='0' data-vis='0'></div><script>            var c = document.getElementById('c');            var ticks = 0;            setInterval(function(){ ticks++; c.setAttribute('data-ticks', String(ticks)); }, 16);            var vis = 0;            document.addEventListener('visibilitychange', function(){                vis++; c.setAttribute('data-vis', String(vis));            });            </script></body>";
        let mut doc = ScriptedDocument::<E>::parse(html).expect("runtime inits");
        // Read the counters back through the serialized snapshot (no direct
        // attribute query surface on ScriptedDom; the snapshot is exact).
        fn attr_u32<E: ScriptEngine>(doc: &ScriptedDocument<E>, name: &str) -> u32 {
            let snap = doc.dom_snapshot();
            let pat = format!("{name}=\"");
            snap.find(&pat)
                .map(|i| {
                    let rest = &snap[i + pat.len()..];
                    let end = rest.find('"').unwrap_or(0);
                    rest[..end].parse().unwrap_or(0)
                })
                .unwrap_or(0)
        }
        let ticks = |doc: &ScriptedDocument<E>| attr_u32(doc, "data-ticks");
        let vis_count = |doc: &ScriptedDocument<E>| attr_u32(doc, "data-vis");
        let mut now = 0.0;
        for _ in 0..10 {
            now += 16.0;
            doc.pump(now);
        }
        let visible_ticks = ticks(&doc);
        assert!(visible_ticks >= 5, "visible interval runs at frame cadence");

        doc.set_hidden(true);
        assert_eq!(vis_count(&doc), 1, "visibilitychange fired on hide");
        let hidden_start = ticks(&doc);
        for _ in 0..30 {
            now += 16.0;
            doc.pump(now); // 480ms of hidden pumps, all inside the 1s clamp
        }
        assert_eq!(
            ticks(&doc),
            hidden_start,
            "hidden pumps inside the clamp run no timers"
        );
        now += 1100.0;
        doc.pump(now);
        let after_clamp = ticks(&doc);
        assert!(
            after_clamp > hidden_start,
            "the once-per-second hidden pump still advances timers"
        );

        doc.freeze();
        for _ in 0..10 {
            now += 1100.0;
            doc.pump(now);
        }
        assert_eq!(ticks(&doc), after_clamp, "a frozen document runs nothing");
        assert!(!doc.has_pending_work(), "frozen reports no pending work");

        doc.resume();
        doc.set_hidden(false);
        assert_eq!(vis_count(&doc), 2, "visibilitychange fired on show");
        for _ in 0..5 {
            now += 16.0;
            doc.pump(now);
        }
        assert!(
            ticks(&doc) > after_clamp,
            "visible again: the interval resumes at frame cadence"
        );
    }

    fn lifecycle_wake_matches_task_delivery<E: ScriptEngine>() {
        let mut doc = ScriptedDocument::<E>::parse(
            "<body><script>\
             document.addEventListener('visibilitychange', () => console.log('visibility'));\
             document.addEventListener('freeze', () => console.log('freeze'));\
             document.addEventListener('resume', () => console.log('resume'));\
             setInterval(() => console.log('tick'), 16);\
             </script></body>",
        ).expect("headless document");
        doc.set_hidden(true);
        assert!(doc.is_hidden());
        assert!(!doc.is_frozen());
        assert_eq!(doc.next_wake_delay(), Some(0.0), "first hidden wake anchors the clamp");
        doc.pump(0.0);
        assert_eq!(doc.next_wake_delay(), Some(1000.0));
        doc.pump(16.0);
        assert_eq!(doc.next_wake_delay(), Some(984.0));
        assert!(!doc.console().iter().any(|line| line == "tick"));
        doc.pump(1000.0);
        assert!(doc.console().iter().any(|line| line == "tick"));
        assert_eq!(doc.next_wake_delay(), Some(1000.0));
        let before = doc.console().len();
        doc.freeze();
        assert!(doc.is_frozen());
        assert_eq!(doc.next_wake_delay(), None);
        assert!(!doc.has_pending_work());
        doc.pump(2000.0);
        assert_eq!(doc.console().len(), before + 1, "only freeze event ran");
        doc.resume();
        assert!(doc.is_hidden(), "resume does not change visibility");
        assert_eq!(doc.next_wake_delay(), Some(0.0));
        doc.pump(2000.0);
        assert_eq!(doc.next_wake_delay(), Some(1000.0));
        doc.set_hidden(false);
        assert!(!doc.is_hidden());
        doc.pump(2016.0);
        assert_eq!(doc.console().last().map(String::as_str), Some("tick"));
    }

    /// The gc-arena soak (carve-out #2): a page that churns nodes under `setInterval`
    /// is driven through [`pump`](ScriptedDocument::pump) at frame cadence; the GC tick
    /// keeps the live set bounded rather than growing one batch per frame. Without a
    /// working frame-cadence collector this peaks in the thousands; with it, a handful.
    fn gc_soak_bounds_memory<E: ScriptEngine>() {
        // Each tick: append a batch of fresh nodes to a host, then remove them all.
        // The removed nodes are orphaned + unreachable from script (the locals fall out
        // of scope), so the collector should reap them.
        let html = "<body><script>\
            var host = document.createElement('div');\
            document.body.appendChild(host);\
            function churn() {\
                for (var i = 0; i < 50; i++) {\
                    var n = document.createElement('span');\
                    n.appendChild(document.createTextNode('x'));\
                    host.appendChild(n);\
                }\
                while (host.firstChild) { host.removeChild(host.firstChild); }\
            }\
            setInterval(churn, 16);\
            </script></body>";
        let mut doc = ScriptedDocument::<E>::parse(html).expect("runtime inits");
        let mut now = 0.0;
        let mut peak = 0;
        for _ in 0..120 {
            now += 16.0;
            doc.pump(now);
            peak = peak.max(doc.live_node_count());
        }
        // Bounded: a few structural nodes + at most a batch or two in flight — not the
        // ~6000 (50 × 120) an uncollected churn would accumulate.
        assert!(
            peak < 1000,
            "frame-cadence GC bounds the churned DOM; peak live = {peak}"
        );
    }

    /// In-memory [`ResourceFetcher`] for the external-script tests: a fixed
    /// URL→bytes map, so a `load` resolves the page and its `<script src>`s without
    /// touching the network or disk.
    #[derive(Clone)]
    struct MapFetcher(std::collections::HashMap<String, Vec<u8>>);
    impl ResourceFetcher for MapFetcher {
        fn fetch_request(
            &self,
            _request: &genet_host_api::ResourceRequest,
        ) -> Option<genet_host_api::ResourceFetchResponse> {
            None
        }

        fn fetch(&self, url: &str) -> Option<Vec<u8>> {
            self.0.get(url).cloned()
        }
    }
    fn map_fetcher(files: &[(&str, &str)]) -> MapFetcher {
        MapFetcher(
            files
                .iter()
                .map(|(u, b)| (u.to_string(), b.as_bytes().to_vec()))
                .collect(),
        )
    }
    /// Build a fetcher from owned `(url, bytes)` pairs — for fixtures whose script
    /// bytes are not valid UTF-8 (charset) or are hashed (integrity).
    fn map_of(files: Vec<(&str, Vec<u8>)>) -> MapFetcher {
        MapFetcher(files.into_iter().map(|(u, b)| (u.to_string(), b)).collect())
    }

    /// A cookie provider passed to `from_body` is installed before scripts run: a page
    /// reads `document.cookie` on load and a write reaches the host store. (Render
    /// ladder 2c — `document.cookie` over the host's session jar.)
    fn from_body_wires_document_cookie<E: ScriptEngine>() {
        use std::cell::RefCell;
        use std::rc::Rc;
        struct Jar {
            written: Rc<RefCell<Vec<String>>>,
        }
        impl script_runtime_api::CookieProvider for Jar {
            fn get_cookies(&self) -> String {
                "sid=abc".to_string()
            }
            fn set_cookie(&self, cookie: &str) {
                self.written.borrow_mut().push(cookie.to_string());
            }
        }
        let written = Rc::new(RefCell::new(Vec::new()));
        let body = "<body><script>\
            document.title = document.cookie;\
            document.cookie = 'theme=dark';\
            console.log(document.cookie);\
            </script></body>";
        let _doc = ScriptedDocument::<E>::from_body(
            body,
            &map_fetcher(&[]),
            "http://x/",
            Some(Box::new(Jar {
                written: written.clone(),
            })),
        )
        .expect("from_body with cookies");
        assert_eq!(
            *written.borrow(),
            vec!["theme=dark".to_string()],
            "the write reached the jar"
        );
    }

    /// Inline and external scripts run in document order: three scripts (inline,
    /// external, inline) each log a letter, and the console shows `A`, `B`, `C` in
    /// order — proving inline and external interleave in authored order (the ordering
    /// the old inline-only path explicitly could not guarantee).
    fn scripts_run_in_document_order<E: ScriptEngine>() {
        let files = map_fetcher(&[
            (
                "http://x/index.html",
                "<body>\
                    <script>console.log('A');</script>\
                    <script src=\"b.js\"></script>\
                    <script>console.log('C');</script>\
                 </body>",
            ),
            ("http://x/b.js", "console.log('B');"),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert_eq!(
            doc.console(),
            vec!["A".to_string(), "B".to_string(), "C".to_string()],
            "scripts ran in document order (inline A, external B, inline C)",
        );
    }

    /// A relative `src` resolves against the document URL's directory, not the host
    /// root: `sub/app.js` on `http://x/dir/index.html` fetches
    /// `http://x/dir/sub/app.js`.
    fn relative_src_resolves_against_page_url<E: ScriptEngine>() {
        let files = map_fetcher(&[
            (
                "http://x/dir/index.html",
                "<body><script src=\"sub/app.js\"></script></body>",
            ),
            ("http://x/dir/sub/app.js", "console.log('relative-ok');"),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/dir/index.html").expect("loads");
        assert!(
            doc.console().iter().any(|l| l == "relative-ok"),
            "relative src resolved against the page directory: {:?}",
            doc.console(),
        );
    }

    /// A missing external script is reported and skipped, not fatal: the page still
    /// loads and its inline siblings still run (browser resilience).
    fn missing_external_script_is_skipped<E: ScriptEngine>() {
        let files = map_fetcher(&[(
            "http://x/index.html",
            "<body><script src=\"gone.js\"></script><script>console.log('still-here');</script></body>",
        )]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads anyway");
        assert!(
            doc.console().iter().any(|l| l == "still-here"),
            "inline sibling runs despite the missing external script: {:?}",
            doc.console(),
        );
    }

    /// `defer` runs the external script *after* the parser-blocking pass: a deferred
    /// script that appears *before* a later inline script nonetheless runs *after* it.
    /// Document-order execution would log `defer` first; deferral logs `inline` first.
    fn defer_runs_after_parser_blocking<E: ScriptEngine>() {
        let files = map_fetcher(&[
            (
                "http://x/index.html",
                "<body>\
                    <script src=\"defer.js\" defer></script>\
                    <script>console.log('inline');</script>\
                 </body>",
            ),
            ("http://x/defer.js", "console.log('defer');"),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert_eq!(
            doc.console(),
            vec!["inline".to_string(), "defer".to_string()],
            "the inline (parser-blocking) script runs before the earlier-positioned defer",
        );
    }

    /// `defer` scripts run in document order among themselves (the deferral guarantee).
    fn defer_scripts_run_in_document_order<E: ScriptEngine>() {
        let files = map_fetcher(&[
            (
                "http://x/index.html",
                "<body>\
                    <script src=\"d1.js\" defer></script>\
                    <script src=\"d2.js\" defer></script>\
                 </body>",
            ),
            ("http://x/d1.js", "console.log('d1');"),
            ("http://x/d2.js", "console.log('d2');"),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert_eq!(
            doc.console(),
            vec!["d1".to_string(), "d2".to_string()],
            "defer scripts keep document order",
        );
    }

    /// `async` does not block the parser: an async script positioned before a later
    /// inline script runs after it (the async script is deferred past the blocking pass).
    ///
    /// This was `#[ignore]`d until 2026-09-08, when the assertion was read as
    /// wrong because `ScriptTiming::Async` documented running at the pause. The
    /// spec is the authority and it says otherwise: an async classic script is
    /// executed by a *queued task*, so it never blocks the parser and a later
    /// parser-blocking inline script runs first. The driver now collects async
    /// scripts and runs them when the token stream stops, so the order this
    /// test always asserted is the order genet produces.
    fn async_runs_after_parser_blocking<E: ScriptEngine>() {
        let files = map_fetcher(&[
            (
                "http://x/index.html",
                "<body>\
                    <script src=\"a.js\" async></script>\
                    <script>console.log('inline');</script>\
                 </body>",
            ),
            ("http://x/a.js", "console.log('async');"),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert_eq!(
            doc.console(),
            vec!["inline".to_string(), "async".to_string()],
            "the async script does not block the later inline script",
        );
    }

    /// A non-JavaScript `type` (here `application/json`) is a data block: its content
    /// is never executed, even though it is syntactically runnable JS. A classic
    /// sibling still runs.
    fn script_type_data_block_is_not_executed<E: ScriptEngine>() {
        let html = "<body>\
            <script type=\"application/json\">console.log('json-ran');</script>\
            <script>console.log('classic-ran');</script>\
         </body>";
        let doc = ScriptedDocument::<E>::parse(html).expect("loads");
        assert_eq!(
            doc.console(),
            vec!["classic-ran".to_string()],
            "the application/json data block did not execute",
        );
    }

    /// A `type=module` script never breaks the page: its classic siblings run
    /// regardless of whether this backend supports modules. (Engine-agnostic: a
    /// module-capable backend also runs the module — after the parser-blocking pass —
    /// but that is asserted in the Boa-only module tests below.)
    fn module_keeps_classic_siblings_running<E: ScriptEngine>() {
        let html = "<body>\
            <script type=\"module\">globalThis.__m = 1;</script>\
            <script>console.log('classic-ran');</script>\
         </body>";
        let doc = ScriptedDocument::<E>::parse(html).expect("loads");
        assert!(
            doc.console().iter().any(|l| l == "classic-ran"),
            "the classic sibling runs regardless of module support: {:?}",
            doc.console(),
        );
    }

    /// A `type=module` script executes with **module scope**: its top-level
    /// `var` is module-local and does not leak to `globalThis` (a classic script's
    /// `var` would). Proves modules run with real module semantics, not script eval.
    fn module_executes_with_module_scope<E: ScriptEngine>() {
        let html = "<body><script type=\"module\">\
            var moduleLocal = 7;\
            console.log('module:' + moduleLocal + ',' + (typeof globalThis.moduleLocal));\
            </script></body>";
        let doc = ScriptedDocument::<E>::parse(html).expect("loads");
        assert!(
            doc.console().iter().any(|l| l == "module:7,undefined"),
            "module ran with module scope (local visible, not leaked): {:?}",
            doc.console(),
        );
    }

    /// Modules are deferred: an inline classic script runs before a module that
    /// precedes it in document order.
    fn module_runs_after_parser_blocking<E: ScriptEngine>() {
        let html = "<body>\
            <script type=\"module\">console.log('module');</script>\
            <script>console.log('classic');</script>\
         </body>";
        let doc = ScriptedDocument::<E>::parse(html).expect("loads");
        assert_eq!(
            doc.console(),
            vec!["classic".to_string(), "module".to_string()],
            "the classic script runs before the earlier-positioned module (modules defer)",
        );
    }

    /// A module that `import`s another but cannot fetch it (the fetch-free
    /// `parse` path has no loader) fails gracefully: the import rejects, the module is
    /// reported and skipped, and a classic sibling still runs (the page is not broken).
    fn module_import_fails_gracefully<E: ScriptEngine>() {
        let html = "<body>\
            <script type=\"module\">import x from './dep.js'; console.log('after-import');</script>\
            <script>console.log('sibling');</script>\
         </body>";
        let doc = ScriptedDocument::<E>::parse(html).expect("loads");
        assert!(
            !doc.console().iter().any(|l| l == "after-import"),
            "the import rejected, so the module body past the import did not run: {:?}",
            doc.console(),
        );
        assert!(
            doc.console().iter().any(|l| l == "sibling"),
            "the failed module is not fatal — the classic sibling still runs: {:?}",
            doc.console(),
        );
    }

    /// An external `<script type=module src=…>` is fetched (like a classic
    /// external) and evaluated as a module.
    fn external_module_runs<E: ScriptEngine>() {
        let files = map_fetcher(&[
            (
                "http://x/index.html",
                "<body><script type=\"module\" src=\"m.js\"></script></body>",
            ),
            (
                "http://x/m.js",
                "console.log('ext-module:' + (typeof globalThis.x));\nvar x = 1;",
            ),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert!(
            doc.console().iter().any(|l| l == "ext-module:undefined"),
            "external module fetched and run with module scope: {:?}",
            doc.console(),
        );
    }

    /// Cross-module `import` works: an entry module imports a named export from
    /// a relative dependency (resolved against the entry's URL and fetched through the
    /// host loader) and uses it.
    ///
    /// This was `#[ignore]`d until 2026-09-08: `crate::resolve_href` was plain
    /// prefix concatenation, so `./dep.js` resolved to `http://x/./dep.js` and
    /// never matched the route's key. `resolve_href` now runs the URL
    /// standard's relative resolution and the test passes as authored.
    fn module_imports_dependency<E: ScriptEngine>() {
        let files = map_fetcher(&[
            (
                "http://x/index.html",
                "<body><script type=\"module\" src=\"main.js\"></script></body>",
            ),
            (
                "http://x/main.js",
                "import { greet } from './dep.js';\nconsole.log(greet('world'));",
            ),
            (
                "http://x/dep.js",
                "export function greet(name) { return 'hello ' + name; }",
            ),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert!(
            doc.console().iter().any(|l| l == "hello world"),
            "the entry module imported and used the dependency's export: {:?}",
            doc.console(),
        );
    }

    /// A diamond import (`main` → `b`, `c` → `shared`) loads `shared` exactly
    /// once: its top-level side effect fires a single time (the loader caches by URL).
    ///
    /// Also `#[ignore]`d until 2026-09-08 for the same `resolve_href` reason
    /// (`b.js`/`c.js` importing `./shared.js` failed to resolve).
    fn module_import_diamond_loads_shared_once<E: ScriptEngine>() {
        let files = map_fetcher(&[
            (
                "http://x/index.html",
                "<body><script type=\"module\" src=\"main.js\"></script></body>",
            ),
            (
                "http://x/main.js",
                "import { b } from './b.js';\nimport { c } from './c.js';\nconsole.log('main:' + b + c);",
            ),
            (
                "http://x/b.js",
                "import { x } from './shared.js';\nexport var b = x;",
            ),
            (
                "http://x/c.js",
                "import { x } from './shared.js';\nexport var c = x;",
            ),
            (
                "http://x/shared.js",
                "console.log('shared-init');\nexport var x = 'S';",
            ),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        let console = doc.console();
        assert_eq!(
            console.iter().filter(|l| *l == "shared-init").count(),
            1,
            "the shared module initializes exactly once across the diamond: {console:?}",
        );
        assert!(
            console.iter().any(|l| l == "main:SS"),
            "both branches see the shared export: {console:?}",
        );
    }

    /// Redirected entries and dependencies use their final URL as the next
    /// import base and as the cache key. Inline modules use the live <base>.
    fn module_graph_uses_importer_final_urls_and_inline_base<E: ScriptEngine>() {
        use genet_host_api::ResourceResponse;
        use std::collections::HashMap;
        use std::sync::Mutex;

        struct Modules {
            files: HashMap<String, (String, String)>,
            requested: Mutex<Vec<String>>,
        }
        impl ResourceFetcher for Modules {
            fn fetch_request(
                &self,
                _request: &genet_host_api::ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                None
            }

            fn fetch(&self, url: &str) -> Option<Vec<u8>> {
                self.fetch_response(url).map(|response| response.bytes)
            }
            fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
                self.requested.lock().unwrap().push(url.into());
                let (final_url, source) = self.files.get(url)?;
                Some(ResourceResponse::new(
                    final_url.clone(),
                    source.as_bytes().to_vec(),
                ))
            }
        }
        const ENTRY: &str = "import { left } from './branch/left.js';\
             import { right } from './branch/right.js';\
             console.log('entry-once'); console.log('joined:' + left + right);";
        let files = [
            (
                "https://site.test/page/index.html",
                "https://site.test/page/index.html",
                "<head><script type=module>import { value } from './early.js'; console.log('early:' + value);</script>\
                 <base href='https://site.test/assets/'></head><body>\
                 <script type=module src='../redirect/entry.js'></script>\
                 <script type=module>import { value } from './inline.js'; console.log('inline:' + value);</script></body>",
            ),
            (
                "https://site.test/page/early.js",
                "https://site.test/page/early.js",
                "export const value = 'E';",
            ),
            (
                "https://site.test/redirect/entry.js",
                "https://site.test/modules/a/entry.js",
                ENTRY,
            ),
            (
                "https://site.test/modules/a/entry.js",
                "https://site.test/modules/a/entry.js",
                ENTRY,
            ),
            (
                "https://site.test/modules/a/branch/left.js",
                "https://site.test/modules/a/branch/left.js",
                "import '../entry.js'; import { token } from '../../shared/alias-a.js'; export const left = token;",
            ),
            (
                "https://site.test/modules/a/branch/right.js",
                "https://site.test/modules/a/branch/right.js",
                "import { token } from '../../shared/alias-b.js'; export const right = token;",
            ),
            (
                "https://site.test/modules/shared/alias-a.js",
                "https://site.test/canonical/shared.js",
                "console.log('shared-once'); export const token = 'S';",
            ),
            (
                "https://site.test/modules/shared/alias-b.js",
                "https://site.test/canonical/shared.js",
                "console.log('shared-once'); export const token = 'S';",
            ),
            (
                "https://site.test/assets/inline.js",
                "https://site.test/assets/inline.js",
                "export const value = 'I';",
            ),
        ];
        let fetcher = Modules {
            files: files
                .into_iter()
                .map(|(requested, final_url, source)| {
                    (requested.into(), (final_url.into(), source.into()))
                })
                .collect(),
            requested: Mutex::new(Vec::new()),
        };
        let document = ScriptedDocument::<E>::load(&fetcher, "https://site.test/page/index.html")
            .expect("module document loads");
        let console = document.console();
        assert!(console.iter().any(|line| line == "early:E"), "{console:?}");
        assert!(
            console.iter().any(|line| line == "joined:SS"),
            "{console:?}"
        );
        assert!(console.iter().any(|line| line == "inline:I"), "{console:?}");
        assert_eq!(
            console.iter().filter(|line| *line == "entry-once").count(),
            1
        );
        assert_eq!(
            console.iter().filter(|line| *line == "shared-once").count(),
            1
        );
        let requested = fetcher.requested.lock().unwrap();
        for url in [
            "https://site.test/page/early.js",
            "https://site.test/redirect/entry.js",
            "https://site.test/modules/a/entry.js",
            "https://site.test/modules/a/branch/left.js",
            "https://site.test/modules/a/branch/right.js",
            "https://site.test/modules/shared/alias-a.js",
            "https://site.test/modules/shared/alias-b.js",
            "https://site.test/assets/inline.js",
        ] {
            assert!(
                requested.iter().any(|seen| seen == url),
                "missing {url}: {requested:?}"
            );
        }
    }

    /// `<script charset>` decodes the fetched bytes with the named encoding, not
    /// UTF-8: an ISO-8859-1 script with a `0xE9` byte ('é') decodes to `café`. As
    /// UTF-8 the lone `0xE9` is invalid and would become a replacement char.
    fn external_script_charset_decodes<E: ScriptEngine>() {
        let mut script = b"console.log('caf".to_vec();
        script.push(0xE9); // 'é' in ISO-8859-1; invalid as UTF-8
        script.extend_from_slice(b"');");
        let files = map_of(vec![
            (
                "http://x/index.html",
                b"<body><script src=\"app.js\" charset=\"iso-8859-1\"></script></body>".to_vec(),
            ),
            ("http://x/app.js", script),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert!(
            doc.console().iter().any(|l| l == "caf\u{e9}"),
            "iso-8859-1 script decoded to 'café': {:?}",
            doc.console(),
        );
    }

    /// A matching `integrity` (SRI) hash lets the external script run.
    fn integrity_match_runs<E: ScriptEngine>() {
        use base64::Engine as _;
        use sha2::Digest as _;
        let script = b"console.log('sri-ok');";
        let hash = base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(script));
        let files = map_of(vec![
            (
                "http://x/index.html",
                format!(
                    "<body><script src=\"app.js\" integrity=\"sha256-{hash}\"></script></body>"
                )
                .into_bytes(),
            ),
            ("http://x/app.js", script.to_vec()),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert!(
            doc.console().iter().any(|l| l == "sri-ok"),
            "matching integrity runs the script: {:?}",
            doc.console(),
        );
    }

    /// A mismatched `integrity` hash blocks the external script (it never runs), but a
    /// classic sibling still runs — the block is per-script, not fatal.
    fn integrity_mismatch_blocks<E: ScriptEngine>() {
        use base64::Engine as _;
        use sha2::Digest as _;
        // A hash of *different* content: the fetched script will not match it.
        let wrong =
            base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(b"other bytes"));
        let files = map_of(vec![
            (
                "http://x/index.html",
                format!(
                    "<body>\
                        <script src=\"app.js\" integrity=\"sha256-{wrong}\"></script>\
                        <script>console.log('after');</script>\
                     </body>"
                )
                .into_bytes(),
            ),
            (
                "http://x/app.js",
                b"console.log('should-not-run');".to_vec(),
            ),
        ]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/index.html").expect("loads");
        assert!(
            !doc.console().iter().any(|l| l == "should-not-run"),
            "mismatched integrity blocks the script: {:?}",
            doc.console(),
        );
        assert!(
            doc.console().iter().any(|l| l == "after"),
            "the blocked script is not fatal — the sibling still runs: {:?}",
            doc.console(),
        );
    }

    /// `ScriptedDocument::load` sets the runtime base URL from the page URL, so a
    /// reflected URL attribute (`a.href`) resolves to an absolute URL against it.
    fn url_attributes_resolve_against_page_url<E: ScriptEngine>() {
        let files = map_fetcher(&[(
            "http://x/dir/index.html",
            "<body><a id='a' href='sub/p.html'></a>\
             <script>console.log(document.getElementById('a').href);</script></body>",
        )]);
        let doc = ScriptedDocument::<E>::load(&files, "http://x/dir/index.html").expect("loads");
        assert!(
            doc.console().iter().any(|l| l == "http://x/dir/sub/p.html"),
            "a.href resolved against the page URL: {:?}",
            doc.console(),
        );
    }

    /// The headless-scripted-DOM scrape: `extract()` reads the **post-JS** DOM, so a
    /// page whose heading + link are injected by JavaScript yields them — where a
    /// static parse of the served HTML sees only the empty shell. Proves the
    /// extraction lane reaches JS-rendered (SPA) content.
    fn extract_sees_post_js_dom<E: ScriptEngine>() {
        let html = "<body><script>\
            var h = document.createElement('h1');\
            h.appendChild(document.createTextNode('Injected Title'));\
            document.body.appendChild(h);\
            var a = document.createElement('a');\
            a.setAttribute('href', '/spa/route');\
            a.appendChild(document.createTextNode('go'));\
            document.body.appendChild(a);\
            </script></body>";

        // Control: a static parse of the same HTML sees the shell — no heading, no link.
        let static_extract = fleece::extract(&StaticDocument::parse(html));
        assert!(
            static_extract.headings.is_empty(),
            "static parse sees no JS-injected heading"
        );
        assert!(
            static_extract.links.is_empty(),
            "static parse sees no JS-injected link"
        );

        // Post-JS: the scripted document's extract has the injected content.
        let doc = ScriptedDocument::<E>::parse(html).expect("runtime inits");
        let page = doc.extract();
        assert_eq!(
            page.headings,
            vec![fleece::Heading {
                level: 1,
                text: "Injected Title".into()
            }],
        );
        assert_eq!(page.links.len(), 1, "the injected link is extracted");
        assert_eq!(page.links[0].href, "/spa/route");
        assert_eq!(page.links[0].text, "go");
    }

    #[test]
    fn webgl_factory_is_installed_before_inline_script_on_boa() {
        webgl_factory_is_installed_before_inline_script::<BoaEngine>();
    }

    #[cfg(feature = "livery")]
    #[test]
    fn livery_webgl_factory_is_installed_before_inline_script_on_boa() {
        livery_webgl_factory_is_installed_before_inline_script::<BoaEngine>();
    }
    #[test]
    fn node_identity_is_stable_on_boa() {
        node_identity_is_stable::<BoaEngine>();
    }
    #[test]
    fn pump_collects_orphans_on_boa() {
        pump_collects_orphans::<BoaEngine>();
    }
    #[test]
    fn animation_frames_follow_visible_document_turn_on_boa() {
        animation_frames_follow_visible_document_turn::<BoaEngine>();
    }
    #[test]
    fn hidden_clamps_timers_frozen_stops_them_on_boa() {
        hidden_clamps_timers_frozen_stops_them::<BoaEngine>();
    }
    #[test]
    fn lifecycle_wake_matches_task_delivery_on_boa() {
        lifecycle_wake_matches_task_delivery::<BoaEngine>();
    }
    #[test]
    fn gc_soak_bounds_memory_on_boa() {
        gc_soak_bounds_memory::<BoaEngine>();
    }
    #[test]
    fn from_body_wires_document_cookie_on_boa() {
        from_body_wires_document_cookie::<BoaEngine>();
    }
    #[test]
    fn scripts_run_in_document_order_on_boa() {
        scripts_run_in_document_order::<BoaEngine>();
    }
    #[test]
    fn relative_src_resolves_against_page_url_on_boa() {
        relative_src_resolves_against_page_url::<BoaEngine>();
    }
    #[test]
    fn missing_external_script_is_skipped_on_boa() {
        missing_external_script_is_skipped::<BoaEngine>();
    }
    #[test]
    fn defer_runs_after_parser_blocking_on_boa() {
        defer_runs_after_parser_blocking::<BoaEngine>();
    }
    #[test]
    fn defer_scripts_run_in_document_order_on_boa() {
        defer_scripts_run_in_document_order::<BoaEngine>();
    }
    #[test]
    fn async_runs_after_parser_blocking_on_boa() {
        async_runs_after_parser_blocking::<BoaEngine>();
    }
    #[test]
    fn script_type_data_block_is_not_executed_on_boa() {
        script_type_data_block_is_not_executed::<BoaEngine>();
    }
    #[test]
    fn module_keeps_classic_siblings_running_on_boa() {
        module_keeps_classic_siblings_running::<BoaEngine>();
    }
    #[test]
    fn module_executes_with_module_scope_on_boa() {
        module_executes_with_module_scope::<BoaEngine>();
    }
    #[test]
    fn module_runs_after_parser_blocking_on_boa() {
        module_runs_after_parser_blocking::<BoaEngine>();
    }
    #[test]
    fn module_import_fails_gracefully_on_boa() {
        module_import_fails_gracefully::<BoaEngine>();
    }
    #[test]
    fn external_module_runs_on_boa() {
        external_module_runs::<BoaEngine>();
    }
    #[test]
    fn module_imports_dependency_on_boa() {
        module_imports_dependency::<BoaEngine>();
    }
    #[test]
    fn module_import_diamond_loads_shared_once_on_boa() {
        module_import_diamond_loads_shared_once::<BoaEngine>();
    }
    #[test]
    fn module_graph_uses_importer_final_urls_and_inline_base_on_boa() {
        module_graph_uses_importer_final_urls_and_inline_base::<BoaEngine>();
    }
    #[test]
    fn external_script_charset_decodes_on_boa() {
        external_script_charset_decodes::<BoaEngine>();
    }
    #[test]
    fn integrity_match_runs_on_boa() {
        integrity_match_runs::<BoaEngine>();
    }
    #[test]
    fn integrity_mismatch_blocks_on_boa() {
        integrity_mismatch_blocks::<BoaEngine>();
    }
    #[test]
    fn url_attributes_resolve_against_page_url_on_boa() {
        url_attributes_resolve_against_page_url::<BoaEngine>();
    }
    #[test]
    fn extract_sees_post_js_dom_on_boa() {
        extract_sees_post_js_dom::<BoaEngine>();
    }

    #[cfg(genet_vano)]
    mod nova {
        use super::*;
        use script_engine_nova::NovaEngine;

        #[test]
        fn webgl_factory_is_installed_before_inline_script_on_nova() {
            webgl_factory_is_installed_before_inline_script::<NovaEngine>();
        }
        #[test]
        fn node_identity_is_stable_on_nova() {
            node_identity_is_stable::<NovaEngine>();
        }
        #[test]
        fn pump_collects_orphans_on_nova() {
            pump_collects_orphans::<NovaEngine>();
        }
        #[test]
        fn animation_frames_follow_visible_document_turn_on_nova() {
            animation_frames_follow_visible_document_turn::<NovaEngine>();
        }
        #[test]
        fn lifecycle_wake_matches_task_delivery_on_nova() {
            lifecycle_wake_matches_task_delivery::<NovaEngine>();
        }
        #[test]
        fn gc_soak_bounds_memory_on_nova() {
            gc_soak_bounds_memory::<NovaEngine>();
        }
        #[test]
        fn scripts_run_in_document_order_on_nova() {
            scripts_run_in_document_order::<NovaEngine>();
        }
        #[test]
        fn relative_src_resolves_against_page_url_on_nova() {
            relative_src_resolves_against_page_url::<NovaEngine>();
        }
        #[test]
        fn missing_external_script_is_skipped_on_nova() {
            missing_external_script_is_skipped::<NovaEngine>();
        }
        #[test]
        fn defer_runs_after_parser_blocking_on_nova() {
            defer_runs_after_parser_blocking::<NovaEngine>();
        }
        #[test]
        fn defer_scripts_run_in_document_order_on_nova() {
            defer_scripts_run_in_document_order::<NovaEngine>();
        }
        #[test]
        fn async_runs_after_parser_blocking_on_nova() {
            async_runs_after_parser_blocking::<NovaEngine>();
        }
        #[test]
        fn script_type_data_block_is_not_executed_on_nova() {
            script_type_data_block_is_not_executed::<NovaEngine>();
        }
        #[test]
        fn module_keeps_classic_siblings_running_on_nova() {
            module_keeps_classic_siblings_running::<NovaEngine>();
        }
        #[test]
        fn module_executes_with_module_scope_on_nova() {
            module_executes_with_module_scope::<NovaEngine>();
        }
        #[test]
        fn module_runs_after_parser_blocking_on_nova() {
            module_runs_after_parser_blocking::<NovaEngine>();
        }
        #[test]
        fn module_import_fails_gracefully_on_nova() {
            module_import_fails_gracefully::<NovaEngine>();
        }
        #[test]
        fn external_module_runs_on_nova() {
            external_module_runs::<NovaEngine>();
        }
        #[test]
        fn module_imports_dependency_on_nova() {
            module_imports_dependency::<NovaEngine>();
        }
        #[test]
        fn module_import_diamond_loads_shared_once_on_nova() {
            module_import_diamond_loads_shared_once::<NovaEngine>();
        }
        #[test]
        fn module_graph_uses_importer_final_urls_and_inline_base_on_nova() {
            module_graph_uses_importer_final_urls_and_inline_base::<NovaEngine>();
        }
        #[test]
        fn external_script_charset_decodes_on_nova() {
            external_script_charset_decodes::<NovaEngine>();
        }
        #[test]
        fn integrity_match_runs_on_nova() {
            integrity_match_runs::<NovaEngine>();
        }
        #[test]
        fn integrity_mismatch_blocks_on_nova() {
            integrity_mismatch_blocks::<NovaEngine>();
        }
        #[test]
        fn url_attributes_resolve_against_page_url_on_nova() {
            url_attributes_resolve_against_page_url::<NovaEngine>();
        }
        #[test]
        fn extract_sees_post_js_dom_on_nova() {
            extract_sees_post_js_dom::<NovaEngine>();
        }
    }

    /// The render-needing receipts: ported onto [`LiveryScriptedDocument`], the
    /// crate's one live paint route. Everything here that used to run through
    /// the retired genet-layout `ScriptedDocument::frame`/`click_at`/`scroll_by`
    /// etc. now runs through Livery's equivalents.
    #[cfg(feature = "livery")]
    mod livery_render_tests {
        use super::*;
        use script_engine_boa::BoaEngine;

        fn scripted_frame_paints_groove_shading<E: ScriptEngine>() {
            let mut doc = LiveryScriptedDocument::<E>::parse(
                "<body><div id='target' style='width: 32px; height: 32px; border: 4px solid red'>Text</div></body>",
            ).expect("scripted document");
            let assert_frame = |doc: &mut LiveryScriptedDocument<E>, colors: &[[f32; 4]]| {
                let scene = doc.frame(64, 64);
                assert_eq!(doc.last_error(), None);
                assert!(scene.iter_glyph_runs().next().is_some(), "text stays visible");
                for &color in colors {
                    assert!(
                        scene.ops.iter().any(|op| matches!(
                            op, netrender::SceneOp::Shape(shape) if shape.fill_color == Some(color)
                        )),
                        "border paints with {color:?}"
                    );
                }
            };
            assert_frame(&mut doc, &[[1.0, 0.0, 0.0, 1.0]]);

            doc.evaluate("document.getElementById('target').setAttribute('style', 'width: 32px; height: 32px; border: 4px groove blue')")
                .expect("change border style");
            assert_frame(&mut doc, &[[0.0, 0.0, 0.67, 1.0], [0.33, 0.33, 1.0, 1.0]]);

            doc.evaluate("document.getElementById('target').setAttribute('style', 'width: 32px; height: 32px; border: 4px solid red')")
                .expect("restore solid border");
            assert_frame(&mut doc, &[[1.0, 0.0, 0.0, 1.0]]);
        }

        #[test]
        fn scripted_frame_paints_groove_shading_on_boa() {
            scripted_frame_paints_groove_shading::<BoaEngine>();
        }

        #[test]
        #[cfg(all(target_pointer_width = "64", genet_vano))]
        fn scripted_frame_paints_groove_shading_on_nova() {
            scripted_frame_paints_groove_shading::<script_engine_nova::NovaEngine>();
        }

        fn child_realm_mutations_render<E: ScriptEngine>() {
            let mut doc = LiveryScriptedDocument::<E>::parse(
                r#"<body><iframe id="f" style="width:180px;height:90px;border:2px solid" srcdoc='<body><p id="target" style="margin:0;width:20px;height:10px;background:red">child</p><script>globalThis.initialWidth=getComputedStyle(document.getElementById("target")).width;</script></body>'></iframe></body>"#,
            ).expect("hosted document");
            // The child's load is an agent task. Pump it before inspecting the
            // first child script, while retaining the before-first-paint gate.
            doc.pump(0.0);
            let value = doc
                .rt
                .eval("document.getElementById('f').contentWindow.initialWidth")
                .expect("initial child script");
            assert_eq!(
                doc.rt.value_to_string(&value).unwrap(),
                "20px",
                "child CSSOM is bound before its first inline script and before paint"
            );
            let first = doc.frame(400, 300);
            assert_eq!(doc.last_error(), None);
            assert!(
                first
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "child text enters parent paint slot"
            );
            let realm = doc.rt.frame_realms(doc.rt.top_realm())[0].1;
            let host = doc.rt.host_in_realm(realm).expect("child host");
            let node = {
                let h = host.borrow();
                find_id(&h.dom, h.dom.document(), "target").expect("same child arena")
            };
            let before = doc.child_cssoms.borrow()[&realm]
                .fragment_rect(node)
                .expect("initial child layout");
            doc.evaluate("var p=document.getElementById('f').contentWindow.document.getElementById('target'); p.textContent=''; p.style.width='75px'; p.style.height='30px'; p.style.backgroundColor='blue';").expect("mutate child from parent");
            let second = doc.frame(400, 300);
            assert_eq!(doc.last_error(), None);
            assert!(
                !second
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "removing child text removes its glyph commands"
            );
            let after = doc.child_cssoms.borrow()[&realm]
                .fragment_rect(node)
                .expect("mutated child layout");
            // fragment_rect returns [x, y, width, height] in viewport coordinates.
            assert!(
                (before[2] - 20.0).abs() < 0.5,
                "initial child width: {before:?}"
            );
            assert!(
                (after[2] - 75.0).abs() < 0.5 && (after[3] - 30.0).abs() < 0.5,
                "child inline-style mutations change retained geometry: {after:?}"
            );
            let value = doc
                .rt
                .eval_in_realm(
                    realm,
                    "getComputedStyle(document.getElementById('target')).width",
                )
                .unwrap();
            assert_eq!(doc.rt.value_to_string(&value).unwrap(), "75px");
        }

        /// A node created in the child realm, adopted into the parent document
        /// and then mutated there: its identity still carries the child arena,
        /// so the capture record must name that origin and replay must
        /// translate it back to the same live node rather than remint a serial.
        fn adopted_node_capture_replays_to_the_same_live_node<E: ScriptEngine>() {
            use crate::capture::{
                DomCaptureRecord, DomCaptureRecorder, RecordedMutation, read_capture_records,
            };
            let mut doc = LiveryScriptedDocument::<E>::parse(
                r#"<body><iframe id="f" style="border:2px solid" srcdoc='<body><p id="target">child</p></body>'></iframe></body>"#,
            )
            .expect("hosted document");
            doc.pump(0.0);
            let _ = doc.frame(400, 300);
            assert_eq!(doc.last_error(), None);
            let child_realm = doc.rt.frame_realms(doc.rt.top_realm())[0].1;
            let child_arena = doc
                .rt
                .host_in_realm(child_realm)
                .expect("child host")
                .borrow()
                .dom
                .arena_id();
            doc.evaluate(
                "var p = document.getElementById('f').contentWindow.document.getElementById('target');                 p.remove(); document.body.appendChild(document.adoptNode(p));",
            )
            .expect("cross-arena adoption");
            let _ = doc.frame(400, 300);
            assert_eq!(doc.last_error(), None);
            let host = doc
                .rt
                .host_in_realm(doc.rt.top_realm())
                .expect("parent host");
            let adopted = {
                let h = host.borrow();
                find_id(&h.dom, h.dom.document(), "target").expect("adopted into the parent arena")
            };
            assert_eq!(
                adopted.origin_arena_id(),
                child_arena,
                "adoption preserves the child arena's identity"
            );
            assert_ne!(child_arena, host.borrow().dom.arena_id());
            let path = std::env::temp_dir().join(format!(
                "genet-adopted-capture-{}-{}.bin",
                std::process::id(),
                adopted.raw()
            ));
            let mut recorder = {
                let mut h = host.borrow_mut();
                DomCaptureRecorder::open_at_path(&path, &mut h.dom, &[]).expect("recorder")
            };
            doc.evaluate("p.setAttribute('data-adopted', '1');")
                .expect("mutate the adopted node in its new document");
            let recorded = {
                let mut h = host.borrow_mut();
                recorder
                    .record_pending(&mut h.dom)
                    .expect("record the batch")
            };
            assert!(recorded >= 1, "the mutation was recorded");
            let records = read_capture_records(&path).expect("read back");
            let mut attribute = None;
            for record in &records {
                if let DomCaptureRecord::MutationBatch { mutations, .. } = record {
                    for mutation in mutations {
                        if let RecordedMutation::AttributeChanged { node, name, .. } = mutation {
                            if name.local == "data-adopted" {
                                attribute = Some((*node, mutation.clone()));
                            }
                        }
                    }
                }
            }
            let (captured, mutation) = attribute.expect("the adopted node's attribute record");
            assert_eq!(
                captured.arena, child_arena,
                "the record names the origin arena, not the recording one"
            );
            let h = host.borrow();
            assert_eq!(
                mutation.replay_node(&h.dom).expect("replay translation"),
                adopted,
                "replay resolves to the same live node"
            );
            assert!(h.dom.is_live(adopted));
            drop(h);
            drop(recorder);
            let _ = std::fs::remove_file(path);
        }

        #[test]
        fn adopted_node_capture_replays_to_the_same_live_node_on_boa() {
            adopted_node_capture_replays_to_the_same_live_node::<BoaEngine>();
        }
        #[test]
        #[cfg(all(target_pointer_width = "64", genet_vano))]
        fn adopted_node_capture_replays_to_the_same_live_node_on_nova() {
            adopted_node_capture_replays_to_the_same_live_node::<script_engine_nova::NovaEngine>();
        }

        #[test]
        fn child_realm_mutations_render_on_boa() {
            child_realm_mutations_render::<BoaEngine>();
        }
        #[test]
        #[cfg(all(target_pointer_width = "64", genet_vano))]
        fn child_realm_mutations_render_on_nova() {
            child_realm_mutations_render::<script_engine_nova::NovaEngine>();
        }

        /// A page whose inline script injects a `<p>` with text: the rendered scene gains
        /// glyph runs that an empty body would not have — the load → run-script → mutate →
        /// render path end to end.
        fn mutation_renders<E: ScriptEngine>() {
            let html = "<body><script>\
                var p = document.createElement('p');\
                p.appendChild(document.createTextNode('injected'));\
                document.body.appendChild(p);\
                </script></body>";
            let mut doc = LiveryScriptedDocument::<E>::parse(html).expect("runtime inits");
            let scene = doc.frame(400, 300);
            assert!(
                scene
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "script-injected text renders as glyphs",
            );
        }

        /// rAF mutation lands before the next retained Livery frame consumes
        /// the DOM journal; a frame painted before the pump stays unchanged.
        fn animation_frame_mutation_renders<E: ScriptEngine>() {
            let mut doc = LiveryScriptedDocument::<E>::parse(
                "<body><script>requestAnimationFrame(function() {\
                   var p = document.createElement('p');\
                   p.textContent = 'frame mutation';\
                   document.body.appendChild(p);\
                 });</script></body>",
            )
            .expect("runtime inits");
            assert_eq!(doc.next_wake_delay(), Some(0.0));
            let before = doc.frame(400, 300);
            assert!(
                !before
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "the callback has not run before the pump"
            );
            doc.pump(16.0);
            let after = doc.frame(400, 300);
            assert!(
                after
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "the retained frame paints the rAF mutation"
            );
            assert!(doc.dom_snapshot().contains("frame mutation"));
            assert_eq!(doc.next_wake_delay(), None);
        }

        fn live_lifecycle_wake_matches_delivery<E: ScriptEngine>() {
            let mut doc = LiveryScriptedDocument::<E>::parse(
                "<body><script>\
                 document.addEventListener('visibilitychange', () => console.log('visibility'));\
                 document.addEventListener('freeze', () => console.log('freeze'));\
                 document.addEventListener('resume', () => console.log('resume'));\
                 setInterval(() => console.log('tick'), 16);\
                 </script></body>",
            ).expect("live document");
            doc.set_hidden(true);
            assert!(doc.is_hidden());
            assert_eq!(doc.next_wake_delay(), Some(0.0));
            doc.pump(0.0);
            assert_eq!(doc.next_wake_delay(), Some(1000.0));
            doc.pump(16.0);
            assert_eq!(doc.next_wake_delay(), Some(984.0));
            assert!(!doc.console().iter().any(|line| line == "tick"));
            doc.pump(1000.0);
            assert!(doc.console().iter().any(|line| line == "tick"));
            assert_eq!(doc.next_wake_delay(), Some(1000.0));
            let before = doc.console().len();
            doc.freeze();
            assert!(doc.is_frozen());
            assert_eq!(doc.next_wake_delay(), None);
            assert!(!doc.has_external_work());
            doc.pump(2000.0);
            assert_eq!(doc.console().len(), before + 1, "only freeze event ran");
            doc.resume();
            assert!(doc.is_hidden());
            assert_eq!(doc.next_wake_delay(), Some(0.0));
            doc.pump(2000.0);
            assert_eq!(doc.next_wake_delay(), Some(1000.0));
            doc.set_hidden(false);
            doc.pump(2016.0);
            assert_eq!(doc.console().last().map(String::as_str), Some("tick"));
        }

        /// Control: with no script, the same empty body paints no text — so the glyphs in
        /// [`mutation_renders`] came from the script, not the markup.
        fn empty_body_has_no_text<E: ScriptEngine>() {
            let mut doc =
                LiveryScriptedDocument::<E>::parse("<body></body>").expect("runtime inits");
            let scene = doc.frame(400, 300);
            assert!(
                !scene
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "an empty body paints no text",
            );
        }

        /// Script that builds tall content makes the document scrollable: the offset
        /// advances on a wheel delta and clamps at the bottom.
        fn scripted_content_scrolls<E: ScriptEngine>() {
            let html = "<body><script>\
                var d = document.createElement('div');\
                d.setAttribute('style', 'height: 2000px');\
                document.body.appendChild(d);\
                </script></body>";
            let mut doc = LiveryScriptedDocument::<E>::parse(html).expect("runtime inits");
            let _ = doc.frame(400, 300);
            assert_eq!(doc.scroll(), (0.0, 0.0), "starts at the top");
            assert!(doc.scroll_by(0.0, 250.0), "tall scripted content scrolls");
            assert!(
                (doc.scroll().1 - 250.0).abs() < 0.5,
                "offset advanced: {:?}",
                doc.scroll()
            );
            let _ = doc.scroll_by(0.0, 100_000.0);
            assert!(!doc.scroll_by(0.0, 100.0), "clamped at the bottom edge");
        }

        /// `links()` is empty before the first frame; after a frame it reports the href +
        /// a positive-area rect for a script-injected link, from the retained Livery
        /// geometry — the same table a host resolves a click against, no per-click query
        /// into the live DOM needed.
        fn scripted_links_report_after_a_frame<E: ScriptEngine>() {
            let html = "<body><script>\
                var a = document.createElement('a');\
                a.setAttribute('href', 'https://example.test/');\
                a.appendChild(document.createTextNode('go'));\
                document.body.appendChild(a);\
                </script></body>";
            let mut doc = LiveryScriptedDocument::<E>::parse(html).expect("runtime inits");
            assert!(doc.links().is_empty(), "no rects before the first frame");
            let _ = doc.frame(400, 300);
            let links = doc.links();
            assert!(
                !links.is_empty(),
                "the script-injected link harvested at least one rect"
            );
            for (href, rect) in &links {
                assert_eq!(href, "https://example.test/");
                assert!(
                    rect[2] > rect[0] && rect[3] > rect[1],
                    "positive-area rect: {rect:?}"
                );
            }
        }

        /// An external `<script src>` is fetched and executed: the script injects a `<p>`,
        /// so the rendered scene gains glyph runs an empty body would not have — the
        /// load → fetch-script → run → mutate → render path end to end.
        fn external_script_runs<E: ScriptEngine>() {
            let files = map_fetcher(&[
                (
                    "http://x/index.html",
                    "<body><script src=\"app.js\"></script></body>",
                ),
                (
                    "http://x/app.js",
                    "var p=document.createElement('p');\
                     p.appendChild(document.createTextNode('ext'));\
                     document.body.appendChild(p);",
                ),
            ]);
            let mut doc =
                LiveryScriptedDocument::<E>::load(files, "http://x/index.html").expect("loads");
            let scene = doc.frame(400, 300);
            assert!(
                scene
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "external-script-injected text renders as glyphs",
            );
        }

        /// `from_body` runs an external `<script src>` against an already-fetched body,
        /// without re-fetching the document: the caller supplies the page HTML, the fetcher
        /// supplies only the script, and the injected text renders.
        fn from_body_runs_external_script<E: ScriptEngine>() {
            let files = map_fetcher(&[(
                "http://x/app.js",
                "var p=document.createElement('p');\
                 p.appendChild(document.createTextNode('ext'));\
                 document.body.appendChild(p);",
            )]);
            let body = "<body><script src=\"app.js\"></script></body>";
            let mut doc =
                LiveryScriptedDocument::<E>::from_body(body, files, "http://x/index.html")
                    .expect("from_body");
            let scene = doc.frame(400, 300);
            assert!(
                scene
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "external script run against a host-supplied body renders glyphs",
            );
        }

        /// End-to-end: `getComputedStyle` reads the rendered frame's cascade through
        /// Livery's `LiveryComputedStyle` bridge. The page schedules the read in a
        /// timer; `frame()` lays out (populating the bridge), then `pump()` fires the
        /// timer so the read sees real computed values.
        fn get_computed_style_reads_cascade<E: ScriptEngine>() {
            let mut doc = LiveryScriptedDocument::<E>::parse(
                "<html><body><div id='d' style='color: red; display: inline'></div>\
                 <script>setTimeout(function(){\
                   var cs = getComputedStyle(document.getElementById('d'));\
                   console.log(cs.color + '|' + cs.display);\
                 }, 0);</script></body></html>",
            )
            .expect("doc");
            let _ = doc.frame(400, 300); // lay out -> populate the bridge
            doc.pump(16.0); // fire the timer -> getComputedStyle reads the cascade
            assert!(
                doc.console().iter().any(|l| l == "rgb(255, 0, 0)|inline"),
                "getComputedStyle read the cascade: {:?}",
                doc.console(),
            );
        }

        /// The input → event bridge end to end: a `click_at` over a laid-out element
        /// hit-tests it and dispatches a `click` that runs the page's listener.
        fn click_dispatches_to_script<E: ScriptEngine>() {
            let html = "<body>\
                <div id='hit' style='width:300px;height:200px'></div>\
                <script>document.getElementById('hit')\
                    .addEventListener('click', function(){ console.log('clicked-div'); });</script>\
                </body>";
            let mut doc = LiveryScriptedDocument::<E>::parse(html).expect("runtime inits");
            let _ = doc.frame(400, 300); // lay out so hit-testing resolves the div
            let _ = doc.click_at(50.0, 50.0); // inside the 300×200 div
            assert!(
                doc.console().iter().any(|l| l == "clicked-div"),
                "the click dispatched to the div's listener: {:?}",
                doc.console(),
            );
        }

        /// A click listener calling `preventDefault` suppresses the default action: the
        /// control (no listener) scrolls to the anchor's `#bot` target, while the same
        /// page with a `preventDefault` listener does not.
        ///
        /// Unlike the retired `ScriptedDocument::click_at` (whose bool return was
        /// "did the default action move the scroll"), Livery's `click_at` returns "did
        /// the click hit anything at all" (`ScriptedClick::Miss` vs not) — a listener
        /// calling `preventDefault` still counts as a hit. So this port asserts
        /// directly on `scroll()` rather than reusing the return value as a stand-in
        /// for "scrolled".
        fn prevent_default_blocks_anchor_nav<E: ScriptEngine>() {
            let page = |listener: &str| {
                format!(
                    "<body>\
                        <a id='lnk' href='#bot' style='display:block;width:300px;height:40px'>go</a>\
                        <div style='height:2000px'></div>\
                        <div id='bot'>end</div>\
                        <script>{listener}</script>\
                     </body>"
                )
            };
            // Control: no preventDefault — clicking the anchor scrolls to #bot.
            let mut nav = LiveryScriptedDocument::<E>::parse(&page("")).expect("doc");
            let _ = nav.frame(400, 300);
            assert!(
                nav.click_at(20.0, 20.0),
                "the anchor is a Livery hit target"
            );
            assert!(
                nav.scroll().1 > 0.0,
                "anchor nav scrolls without preventDefault: scroll={:?}",
                nav.scroll(),
            );
            // preventDefault on the anchor's click suppresses that scroll.
            let mut blocked = LiveryScriptedDocument::<E>::parse(&page(
                "document.getElementById('lnk')\
                 .addEventListener('click', function(e){ e.preventDefault(); });",
            ))
            .expect("doc");
            let _ = blocked.frame(400, 300);
            assert!(
                blocked.click_at(20.0, 20.0),
                "the anchor is still hit even though its default is blocked"
            );
            assert_eq!(
                blocked.scroll().1,
                0.0,
                "preventDefault blocks anchor nav: scroll={:?}",
                blocked.scroll(),
            );
        }

        fn native_validation_notice_is_painted_and_dismissible<E: ScriptEngine>() {
            let html = r#"<body><input id="required" required>
                <script>setTimeout(function(){
                  document.getElementById('required').reportValidity();
                }, 0);</script></body>"#;
            let mut doc = LiveryScriptedDocument::<E>::parse(html).expect("document");
            let authored_dom = doc.dom_snapshot();
            assert!(doc.validation_notice().is_none());
            doc.pump(0.0);
            let notice = doc
                .validation_notice()
                .expect("timer reports invalid control");
            assert_eq!(notice.realm, doc.rt.top_realm());
            assert!(!notice.message.is_empty());
            assert!(notice.bounds.is_none(), "bounds wait for native paint");
            let first_sequence = notice.sequence;

            let scene = doc.frame(320, 180);
            let notice = doc.validation_notice().expect("notice remains live");
            let [x, y, width, height] = notice.bounds.expect("paint returns viewport bounds");
            assert!(x >= 0.0 && y >= 0.0 && width > 0.0 && height > 0.0);
            assert!(x + width <= 320.0 && y + height <= 180.0);
            assert!(
                scene
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "host validation text is painted with the retained text system"
            );
            assert_eq!(
                doc.dom_snapshot(),
                authored_dom,
                "the native notice does not mutate authored DOM"
            );

            doc.evaluate("document.getElementById('required').reportValidity();")
                .expect("repeat report");
            let repeated = doc.validation_notice().expect("repeated report retained");
            assert!(repeated.sequence > first_sequence);
            assert!(doc.dismiss_validation_notice());
            assert!(doc.validation_notice().is_none());
            assert!(!doc.dismiss_validation_notice());
        }

        fn canceled_and_ineligible_reports_do_not_remain<E: ScriptEngine>() {
            let mut canceled = LiveryScriptedDocument::<E>::parse(
                r#"<body><input id="required" required><script>
                  var field = document.getElementById('required');
                  field.addEventListener('invalid', function(event){ event.preventDefault(); });
                  setTimeout(function(){ field.reportValidity(); }, 0);
                </script></body>"#,
            )
            .expect("canceled fixture");
            canceled.pump(0.0);
            assert!(
                canceled.validation_notice().is_none(),
                "preventDefault suppresses native notice"
            );

            for mutation in [
                "field.disabled = true;",
                "field.value = 'accepted';",
                "field.remove();",
            ] {
                let mut doc = LiveryScriptedDocument::<E>::parse(
                    r#"<body><input id="required" required></body>"#,
                )
                .expect("invalidation fixture");
                doc.evaluate(
                    "var field = document.getElementById('required'); field.reportValidity();",
                )
                .expect("initial report");
                assert!(doc.validation_notice().is_some());
                doc.evaluate(mutation).expect("change eligibility");
                assert!(
                    doc.validation_notice().is_none(),
                    "native notice clears after {mutation}"
                );
            }
        }

        fn validation_feedback_follows_adoption_and_clears_after_teardown<E: ScriptEngine>() {
            let mut doc = LiveryScriptedDocument::<E>::parse(
                r#"<body><iframe id="frame" style="border:2px solid" srcdoc="&lt;body&gt;&lt;input id='field' required&gt;&lt;/body&gt;"></iframe></body>"#,
            ).expect("framed validation document");
            doc.frame(320, 220);
            assert_eq!(doc.last_error(), None);
            doc.pump(0.0);
            doc.evaluate("var frame = document.getElementById('frame'); var field = frame.contentDocument.getElementById('field'); field.setCustomValidity('  exact\\nmessage  '); field.reportValidity();")
                .expect("child report");
            let child_realm = doc.validation_notice().expect("child notice").realm;
            assert_ne!(child_realm, doc.rt.top_realm());
            doc.evaluate("document.body.appendChild(document.adoptNode(field));")
                .expect("adopt reported control");
            assert!(
                doc.validation_notice().is_none(),
                "old owner feedback clears"
            );
            doc.evaluate("field.reportValidity();")
                .expect("adopted report");
            let adopted = doc.validation_notice().expect("new owner notice");
            assert_eq!(adopted.realm, doc.rt.top_realm());
            assert_eq!(adopted.message, "  exact\nmessage  ");
            doc.evaluate("frame.contentDocument.body.appendChild(frame.contentDocument.adoptNode(field)); field.reportValidity();")
                .expect("return to child");
            assert_eq!(
                doc.validation_notice().expect("child again").realm,
                child_realm
            );
            doc.evaluate("frame.remove();").expect("detach child frame");
            doc.pump(16.0);
            doc.frame(320, 220);
            assert!(
                doc.validation_notice().is_none(),
                "destroyed realm loses feedback"
            );
        }

        fn child_frame_timer_report_keeps_its_realm<E: ScriptEngine>() {
            let mut doc = LiveryScriptedDocument::<E>::parse(
                r#"<body><iframe style="width:200px;height:100px;border:2px solid" srcdoc="&lt;body&gt;&lt;input id='child' required&gt;&lt;script&gt;setTimeout(function(){document.getElementById('child').reportValidity()},0)&lt;/script&gt;&lt;/body&gt;"></iframe></body>"#,
            )
            .expect("framed document");
            let authored_dom = doc.dom_snapshot();
            doc.pump(0.0);
            let _ = doc.frame(320, 220);
            assert_eq!(doc.last_error(), None);
            doc.pump(16.0);
            let notice = doc.validation_notice().expect("child timer report");
            assert_ne!(notice.realm, doc.rt.top_realm());
            let frame = doc.frame(320, 220);
            assert_eq!(doc.last_error(), None);
            assert!(
                frame
                    .ops
                    .iter()
                    .any(|op| matches!(op, netrender::SceneOp::GlyphRun(_))),
                "the child report is painted by the parent's native overlay"
            );
            assert_eq!(doc.dom_snapshot(), authored_dom);
        }

        fn validation_catalog_is_installed_before_scripts_and_shared_with_children<
            E: ScriptEngine,
        >() {
            let child_html = "<body><input id='child' required><script>\
                var field = document.getElementById('child');\
                parent.document.body.setAttribute('child-validation-message', field.validationMessage);\
                setTimeout(function(){ field.reportValidity(); }, 0);\
            </script></body>";
            let escaped_child = child_html
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let html = format!(
                "<body><input id='top' required><iframe style='width:200px;height:100px;border:2px solid' srcdoc=\"{escaped_child}\"></iframe><script>\
                    var field = document.getElementById('top');\
                    if (field.validationMessage !== 'A value is required (embedder).') throw new Error('top catalog missing');\
                    document.body.setAttribute('top-validation-message', field.validationMessage);\
                    field.reportValidity();\
                </script></body>"
            );
            let mut options = ScriptedDocumentOptions::default();
            options.validation_message_catalog.value_missing =
                "A value is required (embedder).".into();
            let mut doc = LiveryScriptedDocument::<E>::parse_with_options(&html, options)
                .expect("catalog fixture");
            assert_eq!(
                doc.validation_notice()
                    .expect("top authored report")
                    .message,
                "A value is required (embedder)."
            );
            assert!(
                doc.dom_snapshot()
                    .contains("top-validation-message=\"A value is required (embedder).\""),
                "the top validationMessage observes the configured catalog"
            );

            doc.pump(0.0);
            let _ = doc.frame(320, 220);
            assert_eq!(doc.last_error(), None);
            doc.pump(16.0);
            let child_notice = doc
                .validation_notice()
                .expect("child authored report reaches host notice");
            assert_ne!(child_notice.realm, doc.rt.top_realm());
            assert_eq!(child_notice.message, "A value is required (embedder).");
            assert!(
                doc.dom_snapshot()
                    .contains("child-validation-message=\"A value is required (embedder).\""),
                "the child validationMessage observes the configured catalog"
            );
        }

        /// `matchMedia` evaluates against the device the frame was laid out
        /// with. `LiveryCssom` now installs a `MediaQueryHandler`
        /// (`LiveryMediaQueries`) beside its `ComputedStyleHandler`, over
        /// `livery::media::MediaQueryList` and the same retained `Device`; a
        /// viewport change reports through `take_device_changed`, so
        /// `LiveryScriptedDocument::frame` fires the `change` events too. This
        /// was `#[ignore]`d until 2026-09-08 for want of exactly that handler.
        #[test]
        fn match_media_evaluates_against_the_frame_on_boa() {
            let mut doc = LiveryScriptedDocument::<BoaEngine>::parse(
                "<html><body><script>setTimeout(function(){\
                   var w = matchMedia('(min-width: 100px)');\
                   var n = matchMedia('(min-width: 9999px)');\
                   var rm = matchMedia('(prefers-reduced-motion: no-preference)');\
                   console.log(w.matches + '|' + n.matches + '|' + rm.matches + '|' + (w.media.length > 0));\
                 }, 0);</script></body></html>",
            )
            .expect("doc");
            let _ = doc.frame(400, 300); // populate the retained frame/device
            doc.pump(16.0); // fire the timer -> matchMedia evaluates
            assert!(
                doc.console().iter().any(|l| l == "true|false|true|true"),
                "matchMedia evaluated against the frame: {:?}",
                doc.console(),
            );
        }

        #[test]
        fn validation_feedback_follows_adoption_and_clears_after_teardown_on_boa() {
            validation_feedback_follows_adoption_and_clears_after_teardown::<BoaEngine>();
        }
        #[cfg(all(target_pointer_width = "64", genet_vano))]
        #[test]
        fn validation_feedback_follows_adoption_and_clears_after_teardown_on_vano() {
            validation_feedback_follows_adoption_and_clears_after_teardown::<
                script_engine_nova::NovaEngine,
            >();
        }
        #[test]
        fn mutation_renders_on_boa() {
            mutation_renders::<BoaEngine>();
        }
        #[test]
        fn animation_frame_mutation_renders_on_boa() {
            animation_frame_mutation_renders::<BoaEngine>();
        }
        #[test]
        fn live_lifecycle_wake_matches_delivery_on_boa() {
            live_lifecycle_wake_matches_delivery::<BoaEngine>();
        }
        #[test]
        fn native_validation_notice_is_painted_and_dismissible_on_boa() {
            native_validation_notice_is_painted_and_dismissible::<BoaEngine>();
        }
        #[test]
        fn canceled_and_ineligible_reports_do_not_remain_on_boa() {
            canceled_and_ineligible_reports_do_not_remain::<BoaEngine>();
        }
        #[test]
        fn child_frame_timer_report_keeps_its_realm_on_boa() {
            child_frame_timer_report_keeps_its_realm::<BoaEngine>();
        }
        #[test]
        fn validation_catalog_is_installed_before_scripts_and_shared_with_children_on_boa() {
            validation_catalog_is_installed_before_scripts_and_shared_with_children::<BoaEngine>();
        }
        #[cfg(all(target_pointer_width = "64", genet_vano))]
        #[test]
        fn native_validation_notice_is_painted_and_dismissible_on_nova() {
            native_validation_notice_is_painted_and_dismissible::<script_engine_nova::NovaEngine>();
        }
        #[cfg(all(target_pointer_width = "64", genet_vano))]
        #[test]
        fn canceled_and_ineligible_reports_do_not_remain_on_nova() {
            canceled_and_ineligible_reports_do_not_remain::<script_engine_nova::NovaEngine>();
        }
        #[cfg(all(target_pointer_width = "64", genet_vano))]
        #[test]
        fn child_frame_timer_report_keeps_its_realm_on_nova() {
            child_frame_timer_report_keeps_its_realm::<script_engine_nova::NovaEngine>();
        }
        #[cfg(all(target_pointer_width = "64", genet_vano))]
        #[test]
        fn validation_catalog_is_installed_before_scripts_and_shared_with_children_on_nova() {
            validation_catalog_is_installed_before_scripts_and_shared_with_children::<
                script_engine_nova::NovaEngine,
            >();
        }
        #[test]
        fn empty_body_has_no_text_on_boa() {
            empty_body_has_no_text::<BoaEngine>();
        }
        #[test]
        fn scripted_content_scrolls_on_boa() {
            scripted_content_scrolls::<BoaEngine>();
        }
        #[test]
        fn scripted_links_report_after_a_frame_on_boa() {
            scripted_links_report_after_a_frame::<BoaEngine>();
        }
        #[test]
        fn external_script_runs_on_boa() {
            external_script_runs::<BoaEngine>();
        }
        #[test]
        fn from_body_runs_external_script_on_boa() {
            from_body_runs_external_script::<BoaEngine>();
        }
        #[test]
        fn get_computed_style_reads_cascade_on_boa() {
            get_computed_style_reads_cascade::<BoaEngine>();
        }
        #[test]
        fn click_dispatches_to_script_on_boa() {
            click_dispatches_to_script::<BoaEngine>();
        }
        #[test]
        fn prevent_default_blocks_anchor_nav_on_boa() {
            prevent_default_blocks_anchor_nav::<BoaEngine>();
        }

        #[cfg(genet_vano)]
        mod nova {
            use super::*;
            use script_engine_nova::NovaEngine;

            #[test]
            fn mutation_renders_on_nova() {
                mutation_renders::<NovaEngine>();
            }
            #[test]
            fn animation_frame_mutation_renders_on_nova() {
                animation_frame_mutation_renders::<NovaEngine>();
            }
            #[test]
            fn live_lifecycle_wake_matches_delivery_on_nova() {
                live_lifecycle_wake_matches_delivery::<NovaEngine>();
            }
            #[test]
            fn scripted_content_scrolls_on_nova() {
                scripted_content_scrolls::<NovaEngine>();
            }
            #[test]
            fn external_script_runs_on_nova() {
                external_script_runs::<NovaEngine>();
            }
            #[test]
            fn get_computed_style_reads_cascade_on_nova() {
                get_computed_style_reads_cascade::<NovaEngine>();
            }
            #[test]
            fn click_dispatches_to_script_on_nova() {
                click_dispatches_to_script::<NovaEngine>();
            }
            #[test]
            fn prevent_default_blocks_anchor_nav_on_nova() {
                prevent_default_blocks_anchor_nav::<NovaEngine>();
            }
        }

        #[derive(Clone)]
        struct LiveryFixtureFetcher {
            resources: std::collections::BTreeMap<String, Vec<u8>>,
        }

        impl LiveryFixtureFetcher {
            fn new() -> Self {
                let image = include_bytes!("../../resources/merely_64.png").to_vec();
                let mut resources = std::collections::BTreeMap::new();
                resources.insert(
                    "https://f4.test/route/theme.css".to_string(),
                    b".card { color: rgb(0, 0, 255); } .floor { height: 600px; }".to_vec(),
                );
                resources.insert("https://f4.test/route/first.png".to_string(), image.clone());
                resources.insert(
                    "https://f4.test/route/second.png".to_string(),
                    image.clone(),
                );
                resources.insert(
                    "https://f4.test/route/font-a.woff2".to_string(),
                    image.clone(),
                );
                resources.insert("https://f4.test/route/font-b.woff2".to_string(), image);
                Self { resources }
            }
        }

        impl ResourceFetcher for LiveryFixtureFetcher {
            fn fetch_request(
                &self,
                _request: &genet_host_api::ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                None
            }

            fn fetch(&self, url: &str) -> Option<Vec<u8>> {
                self.resources.get(url).cloned()
            }
        }

        /// F4's core receipt: scripts see Livery CSSOM before parser-blocking
        /// execution, then the one runtime DOM drives a resource-backed Livery
        /// frame after both image and font source replacements.
        ///
        /// Relocated: this test already targeted `LiveryScriptedDocument`, but
        /// was trapped inside the crate's dead `#[cfg(feature = "render")]` test
        /// module and so never ran. It moves here unchanged.
        #[test]
        fn livery_scripted_document_owns_live_cssom_resources_and_frame_on_boa() {
            let html = r#"<!doctype html><html><head>
                <link rel="stylesheet" href="theme.css">
                <style id="faces">@font-face { font-family: F4; src: url(font-a.woff2); }</style>
                </head><body>
                <img id="hero" src="first.png" width="64" height="64">
                <div id="card" class="card">before</div>
                <div class="floor"></div>
                <script>
                  const card = document.getElementById('card');
                  console.log(document.styleSheets.length + '|' +
                    String(getComputedStyle(card).color === 'rgb(0, 0, 255)'));
                  document.getElementById('hero').src = 'second.png';
                  document.getElementById('faces').textContent =
                    '@font-face { font-family: F4; src: url(font-b.woff2); }';
                  card.textContent = 'after';
                  document.body.addEventListener('click', function () {
                    card.setAttribute('data-clicked', 'yes');
                  });
                </script>
                </body></html>"#;
            let mut document = LiveryScriptedDocument::<BoaEngine>::from_body(
                html,
                LiveryFixtureFetcher::new(),
                "https://f4.test/route/index.html",
            )
            .expect("Livery scripted document builds");

            let initial_scene = document.frame(320, 180);
            assert_eq!(document.console(), vec!["2|true"]);
            assert!(document.dom_snapshot().contains("after"));
            assert!(
                document.scroll_by(0.0, 30.0),
                "Livery owns live viewport input"
            );
            assert!(
                document.click_at(16.0, 16.0),
                "Livery hit-tests into the runtime DOM"
            );
            assert!(document.dom_snapshot().contains("data-clicked=\"yes\""));
            let post_click_scene = document.frame(320, 180);
            assert!(
                initial_scene.dump_ops().contains("images=1")
                    && post_click_scene.dump_ops().contains("images=1"),
                "the Livery paint list survives a live event-driven resource replacement"
            );
            let resources = document.resource_set().expect("live Livery ledger");
            let urls = resources
                .resources
                .iter()
                .map(|resource| resource.resolved_url.as_str())
                .collect::<Vec<_>>();
            assert!(urls.contains(&"https://f4.test/route/second.png"));
            assert!(urls.contains(&"https://f4.test/route/font-b.woff2"));
            assert!(!urls.contains(&"https://f4.test/route/first.png"));
            assert!(!urls.contains(&"https://f4.test/route/font-a.woff2"));
        }

        /// A real F4 control is an inline/block layout target, not merely the body
        /// fallback used by the resource receipt above. Its listener must therefore
        /// receive the Livery hit-test target itself.
        ///
        /// Relocated alongside the receipt above — same dead-module trap.
        #[test]
        fn livery_scripted_button_hit_dispatches_to_its_listener_on_boa() {
            let html = r#"<style>
                html, body { margin: 0; padding: 0; }
                button { display: block; width: 240px; height: 80px; margin: 0; padding: 0; }
            </style>
            <button id="swap">Mutate live DOM</button>
            <script>
                document.getElementById('swap').addEventListener('click', function () {
                    this.setAttribute('data-clicked', 'yes');
                });
            </script>"#;
            let mut document = LiveryScriptedDocument::<BoaEngine>::parse(html)
                .expect("Livery scripted button fixture builds");

            let _ = document.frame(320, 180);
            assert!(
                document.click_at(120.0, 40.0),
                "the button's painted box is a Livery hit target"
            );
            assert!(
                document.dom_snapshot().contains("data-clicked=\"yes\""),
                "the hit button received its own runtime click listener"
            );
        }
    }
}

#[cfg(test)]
mod phase_c_document_encoding_fixtures {
    use super::*;
    use genet_host_api::ResourceResponse;

    #[derive(Clone)]
    struct Pages;
    impl ResourceFetcher for Pages {
        fn fetch_request(
            &self,
            _request: &genet_host_api::ResourceRequest,
        ) -> Option<genet_host_api::ResourceFetchResponse> {
            None
        }

        fn fetch(&self, url: &str) -> Option<Vec<u8>> {
            self.fetch_response(url).map(|response| response.bytes)
        }
        fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
            let (header, bytes): (&str, &[u8]) = match url.rsplit('/').next()? {
                "sj" => ("text/html;charset=shift_jis", b"<meta charset=utf-8><input id=v value='\x82\xA0'><script>window.seen=document.characterSet+'|'+document.getElementById('v').value</script>"),
                "kr" => ("text/html;charset=euc-kr", b"<input id=v value='\xB0\xA1'><script>window.seen=document.characterSet+'|'+document.getElementById('v').value</script>"),
                "fallback" => ("text/html", b"<input id=v value='\xE9'><script>window.seen=document.characterSet+'|'+document.getElementById('v').value</script>"),
                _ => return None,
            };
            Some(ResourceResponse {
                final_url: url.replace("/sj", "/final-sj"),
                content_type: Some(header.into()),
                bytes: bytes.to_vec(),
            })
        }
    }
    fn read<E: ScriptEngine>(rt: &mut Runtime<E>, js: &str) -> String {
        let value = rt.eval(js).expect("read initial document");
        rt.value_to_string(&value).expect("string projection")
    }
    fn headless_initial<E: ScriptEngine>() {
        let mut document =
            ScriptedDocument::<E>::load(&Pages, "https://encoding.test/sj").expect("load");
        assert_eq!(
            read(&mut document.rt, "document.getElementById('v').value"),
            "あ",
            "real initial bytes"
        );
        assert_eq!(
            read(&mut document.rt, "seen"),
            "Shift_JIS|あ",
            "metadata before authored parser script"
        );
        assert_eq!(
            read(&mut document.rt, "location.href"),
            "https://encoding.test/final-sj"
        );
    }
    fn headless_euckr<E: ScriptEngine>() {
        let mut document =
            ScriptedDocument::<E>::load(&Pages, "https://encoding.test/kr").expect("load");
        assert_eq!(
            read(&mut document.rt, "document.getElementById('v').value"),
            "가"
        );
        assert_eq!(read(&mut document.rt, "seen"), "EUC-KR|가");
    }
    #[cfg(feature = "livery")]
    fn livery_initial<E: ScriptEngine>() {
        let mut document =
            LiveryScriptedDocument::<E>::load(Pages, "https://encoding.test/sj#part")
                .expect("livery load");
        assert_eq!(
            read(&mut document.rt, "document.getElementById('v').value"),
            "あ"
        );
        assert_eq!(read(&mut document.rt, "seen"), "Shift_JIS|あ");
        assert_eq!(
            read(&mut document.rt, "location.href"),
            "https://encoding.test/final-sj#part"
        );
    }
    // Test-local adapter configures the actual initial byte-load API.
    fn configured_headless_load<E: ScriptEngine>() -> ScriptedDocument<E> {
        ScriptedDocument::<E>::load_with_decode_options(
            &Pages,
            "https://encoding.test/fallback",
            script_runtime_api::HtmlDecodeOptions {
                fallback: genet_scripted_dom::form_encoding::Encoding::for_label(b"windows-1252")
                    .unwrap(),
                ..Default::default()
            },
        )
        .expect("configured initial load")
    }
    fn headless_configured_fallback<E: ScriptEngine>() {
        let mut document = configured_headless_load::<E>();
        assert_eq!(
            read(&mut document.rt, "document.getElementById('v').value"),
            "é"
        );
        assert_eq!(read(&mut document.rt, "seen"), "windows-1252|é");
    }
    #[test]
    fn phase_c_document_encoding_headless_configured_fallback_boa() {
        headless_configured_fallback::<script_engine_boa::BoaEngine>();
    }
    #[cfg(all(genet_vano, target_pointer_width = "64"))]
    #[test]
    fn phase_c_document_encoding_headless_configured_fallback_nova() {
        headless_configured_fallback::<script_engine_nova::NovaEngine>();
    }
    #[test]
    fn phase_c_document_encoding_headless_initial_boa() {
        headless_initial::<script_engine_boa::BoaEngine>();
    }
    #[test]
    fn phase_c_document_encoding_headless_euckr_boa() {
        headless_euckr::<script_engine_boa::BoaEngine>();
    }
    #[cfg(feature = "livery")]
    #[test]
    fn phase_c_document_encoding_livery_initial_boa() {
        livery_initial::<script_engine_boa::BoaEngine>();
    }
    #[cfg(all(genet_vano, target_pointer_width = "64"))]
    #[test]
    fn phase_c_document_encoding_headless_initial_nova() {
        headless_initial::<script_engine_nova::NovaEngine>();
    }
    #[cfg(all(genet_vano, target_pointer_width = "64"))]
    #[test]
    fn phase_c_document_encoding_headless_euckr_nova() {
        headless_euckr::<script_engine_nova::NovaEngine>();
    }
    #[cfg(all(
        feature = "livery",
        genet_vano,
        target_pointer_width = "64"
    ))]
    #[test]
    fn phase_c_document_encoding_livery_initial_nova() {
        livery_initial::<script_engine_nova::NovaEngine>();
    }
}
