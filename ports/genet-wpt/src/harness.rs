use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use genet_livery::Device;
use genet_scripted::LiveryCssom;
use genet_scripted_dom::NodeId as DomNodeId;
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use livery::media::{Device as MediaDevice, MediaQueryList};
use script_engine_api::ScriptEngine;
use script_runtime_api::{
    FetchHandler, FetchOutcome, HarnessCompletion, MediaQueryHandler, ParserScriptLoader, Runtime,
    ScriptResourceLoader, TestResult, WebGlFactory, WebSocketHandler, WorkerPolicy,
};

struct WptMediaQueries(MediaDevice);
impl MediaQueryHandler for WptMediaQueries {
    fn evaluate(&self, query: &str) -> (String, bool) {
        let matches = query
            .parse::<MediaQueryList>()
            .is_ok_and(|query| query.matches(&self.0));
        (query.to_string(), matches)
    }
}

#[cfg_attr(
    not(feature = "netfetch"),
    expect(
        dead_code,
        reason = "receiving half of fetch streaming; only the netfetch worker drives it"
    )
)]
pub enum FetchCompletion {
    StartStream(u64, FetchOutcome),
    Chunk(u64, Vec<u8>),
    Close(u64),
    Error(u64),
    Fail(u64, String),
    WsOpen(u64, String, String),
    WsText(u64, String),
    WsBinary(u64, Vec<u8>),
    WsFlushed(u64, u64),
    WsError(u64),
    WsClose(u64, u16, String, bool),
}

pub trait CompletionSource {
    fn drain(&self, apply: &mut dyn FnMut(FetchCompletion)) -> usize;
    fn wait(&self, timeout: Duration, apply: &mut dyn FnMut(FetchCompletion)) -> usize;
}

const DEFAULT_DRIVE_DEADLINE_SECS: u64 = 15;
static DRIVE_DEADLINE_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(DEFAULT_DRIVE_DEADLINE_SECS * 1000);

pub fn set_drive_deadline_secs(secs: u64) {
    DRIVE_DEADLINE_MS.store(
        secs.saturating_mul(1000),
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn drive_deadline() -> Duration {
    Duration::from_millis(DRIVE_DEADLINE_MS.load(std::sync::atomic::Ordering::Relaxed))
}
const TIMER_BUDGET: u32 = 64;

static HARNESS_GC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
const GC_TURN_INTERVAL: u64 = 1;

pub fn set_harness_gc(on: bool) {
    HARNESS_GC.store(on, std::sync::atomic::Ordering::Relaxed);
}

static CANVAS_GPU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_canvas_gpu(on: bool) {
    CANVAS_GPU.store(on, std::sync::atomic::Ordering::Relaxed);
}

struct LazyCanvasGpu;

impl script_runtime_api::SurfaceFactory for LazyCanvasGpu {
    fn gpu(&self, width: u32, height: u32) -> Option<Box<dyn script_runtime_api::CanvasSurface>> {
        script_runtime_api::SurfaceFactory::gpu(&canvas_gpu_host()?, width, height)
    }
}

fn canvas_gpu_host() -> Option<genet_render_host::canvas2d::Canvas2dGpuHost> {
    static HOST: std::sync::OnceLock<Option<genet_render_host::canvas2d::Canvas2dGpuHost>> =
        std::sync::OnceLock::new();
    if !CANVAS_GPU.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    HOST.get_or_init(|| {
        let core = genet_render_host::RenderCore::boot(netrender::NetrenderOptions {
            enable_vello: true,
            ..Default::default()
        })
        .map_err(|error| eprintln!("--canvas-gpu: no GPU ({error}); canvases stay on the CPU"))
        .ok()?;
        Some(genet_render_host::canvas2d::Canvas2dGpuHost::new(
            core.device().clone(),
            core.queue().clone(),
        ))
    })
    .clone()
}

#[allow(clippy::modulo_one, reason = "GC_TURN_INTERVAL is a tunable")]
fn harness_gc_turn<E: ScriptEngine>(rt: &mut Runtime<E>, turns: u64) {
    if turns % GC_TURN_INTERVAL == 0 && HARNESS_GC.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = rt.collect_garbage();
    }
}
const VIEWPORT_W: f32 = 800.0;
const VIEWPORT_H: f32 = 600.0;

const FRAME_MS: f64 = 1000.0 / 60.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Engine {
    #[default]
    Boa,
    Nova,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum StyleRoute {
    #[default]
    Livery,
}

impl Engine {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "boa" => Some(Engine::Boa),
            "nova" => Some(Engine::Nova),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Engine::Boa => "boa",
            Engine::Nova => "nova",
        }
    }
}

pub enum HarnessOutcome {
    Ran(Vec<TestResult>),
    Stopped {
        results: Vec<TestResult>,
        reason: &'static str,
        message: Option<String>,
    },
    Threw(String),
}

pub trait ScriptSrcLoader {
    fn load_script(&self, src: &str) -> Option<String>;

    fn resource_route(&self) -> Option<Box<dyn ScriptResourceLoader>> {
        None
    }

    fn stylesheet_route(&self) -> Option<Box<dyn ScriptResourceLoader>> {
        self.resource_route()
    }

    fn document_response_headers(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

pub struct DiskLoader<'a> {
    pub base_dir: &'a Path,
    pub tests_root: &'a Path,
    server_handler: Cell<bool>,
}

impl<'a> DiskLoader<'a> {
    pub fn new(base_dir: &'a Path, tests_root: &'a Path) -> Self {
        DiskLoader {
            base_dir,
            tests_root,
            server_handler: Cell::new(false),
        }
    }

    pub fn saw_server_handler(&self) -> bool {
        self.server_handler.get()
    }
}

impl ScriptSrcLoader for DiskLoader<'_> {
    fn load_script(&self, src: &str) -> Option<String> {
        if is_server_handler_src(src) {
            self.server_handler.set(true);
            return None;
        }
        let local = disk_origin_path(src);
        let path = resolve(local.as_deref().unwrap_or(src), self.base_dir, self.tests_root)?;
        read_lossy(&path)
    }

    fn resource_route(&self) -> Option<Box<dyn ScriptResourceLoader>> {
        Some(Box::new(DiskResources {
            base_dir: self.base_dir.to_path_buf(),
            tests_root: self.tests_root.to_path_buf(),
        }))
    }
}

struct DiskResources {
    base_dir: PathBuf,
    tests_root: PathBuf,
}

impl ScriptResourceLoader for DiskResources {
    fn load(&self, url: &str) -> Option<String> {
        let bare = url.split(['#', '?']).next().unwrap_or(url).trim();
        let local = disk_origin_path(bare);
        let bare = local.as_deref().unwrap_or(bare);
        if let Some(stem) = bare.strip_suffix(".any.worker.js") {
            let source = resolve(&format!("{stem}.any.js"), &self.base_dir, &self.tests_root)?;
            let src = read_lossy(&source)?;
            let name = source.file_name()?.to_str()?;
            return Some(any_worker_wrapper(&src, name, url));
        }
        let path = resolve(bare, &self.base_dir, &self.tests_root)?;
        read_lossy(&path)
    }

    fn load_bytes(&self, url: &str) -> Option<Vec<u8>> {
        let bare = url.split(['#', '?']).next().unwrap_or(url).trim();
        let local = disk_origin_path(bare);
        let path = resolve(
            local.as_deref().unwrap_or(bare),
            &self.base_dir,
            &self.tests_root,
        )?;
        fs::read(path).ok()
    }
}

fn disk_origin_path(url: &str) -> Option<String> {
    url.strip_prefix("http://web-platform.test/")
        .map(|path| format!("/{path}"))
}

fn read_lossy(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn meta_directives(src: &str) -> (Vec<String>, Option<String>) {
    let mut scripts = Vec::new();
    let mut globals = None;
    let mut in_block = false;
    for line in src.lines() {
        let t = line.trim();
        if in_block {
            if t.contains("*/") {
                in_block = false;
            }
            continue;
        }
        if t.starts_with("/*") {
            if !t.contains("*/") {
                in_block = true;
            }
            continue;
        }
        if let Some(meta) = t.strip_prefix("// META:") {
            let meta = meta.trim();
            if let Some(s) = meta.strip_prefix("script=") {
                scripts.push(s.trim().to_owned());
            } else if let Some(g) = meta.strip_prefix("global=") {
                globals = Some(g.trim().to_owned());
            }
            continue;
        }
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        break;
    }
    (scripts, globals)
}

fn any_worker_wrapper(src: &str, test_name: &str, variant_url: &str) -> String {
    let (scripts, _) = meta_directives(src);
    let mut out = String::from(
        "self.GLOBAL = { isWindow: function() { return false; },          isWorker: function() { return true; },          isShadowRealm: function() { return false; } };
         importScripts('/resources/testharness.js');
",
    );
    for s in scripts {
        out.push_str(&format!(
            "importScripts('{s}');
"
        ));
    }
    let query = variant_url
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(q))
        .filter(|q| !q.is_empty());
    match query {
        Some(q) => out.push_str(&format!(
            "importScripts('{test_name}?{q}');
"
        )),
        None => out.push_str(&format!(
            "importScripts('{test_name}');
"
        )),
    }
    out.push_str(
        "done();
",
    );
    out
}

fn is_server_handler_src(src: &str) -> bool {
    let s = src.split(['#', '?']).next().unwrap_or(src).trim();
    s.rsplit('/').next().is_some_and(|n| n.ends_with(".py"))
}

pub fn run_test(
    testharness_js: &str,
    html: &str,
    loader: &dyn ScriptSrcLoader,
    base_url: Option<&str>,
    handler: Option<Box<dyn FetchHandler>>,
    completion: Option<&dyn CompletionSource>,
    engine: Engine,
) -> HarnessOutcome {
    run_test_with_style(
        testharness_js,
        html,
        loader,
        base_url,
        handler,
        completion,
        engine,
        StyleRoute::Livery,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_test_with_style(
    testharness_js: &str,
    html: &str,
    loader: &dyn ScriptSrcLoader,
    base_url: Option<&str>,
    handler: Option<Box<dyn FetchHandler>>,
    completion: Option<&dyn CompletionSource>,
    engine: Engine,
    style: StyleRoute,
) -> HarnessOutcome {
    run_test_with_webgl_and_style(
        testharness_js,
        html,
        loader,
        base_url,
        handler,
        None,
        completion,
        None,
        engine,
        style,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_test_with_style_and_ws(
    testharness_js: &str,
    html: &str,
    loader: &dyn ScriptSrcLoader,
    base_url: Option<&str>,
    handler: Option<Box<dyn FetchHandler>>,
    websocket: Option<Box<dyn WebSocketHandler>>,
    completion: Option<&dyn CompletionSource>,
    engine: Engine,
    style: StyleRoute,
) -> HarnessOutcome {
    run_test_with_webgl_and_style(
        testharness_js,
        html,
        loader,
        base_url,
        handler,
        websocket,
        completion,
        None,
        engine,
        style,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_test_with_webgl_and_style(
    testharness_js: &str,
    html: &str,
    loader: &dyn ScriptSrcLoader,
    base_url: Option<&str>,
    handler: Option<Box<dyn FetchHandler>>,
    websocket: Option<Box<dyn WebSocketHandler>>,
    completion: Option<&dyn CompletionSource>,
    webgl: Option<WebGlFactory>,
    engine: Engine,
    style: StyleRoute,
) -> HarnessOutcome {
    run_test_with_encoding_and_style(
        testharness_js,
        html,
        loader,
        base_url,
        handler,
        websocket,
        completion,
        webgl,
        engine,
        style,
        Default::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_test_with_encoding_and_style(
    testharness_js: &str,
    html: &str,
    loader: &dyn ScriptSrcLoader,
    base_url: Option<&str>,
    handler: Option<Box<dyn FetchHandler>>,
    websocket: Option<Box<dyn WebSocketHandler>>,
    completion: Option<&dyn CompletionSource>,
    webgl: Option<WebGlFactory>,
    engine: Engine,
    style: StyleRoute,
    encoding: script_runtime_api::DocumentEncoding,
) -> HarnessOutcome {
    run_test_with_capture(
        testharness_js,
        html,
        loader,
        base_url,
        handler,
        websocket,
        completion,
        webgl,
        engine,
        style,
        encoding,
        None,
    )
}

mod khronos;
pub(crate) use khronos::KhronosCapture;

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_test_with_capture(
    testharness_js: &str,
    html: &str,
    loader: &dyn ScriptSrcLoader,
    base_url: Option<&str>,
    handler: Option<Box<dyn FetchHandler>>,
    websocket: Option<Box<dyn WebSocketHandler>>,
    completion: Option<&dyn CompletionSource>,
    webgl: Option<WebGlFactory>,
    engine: Engine,
    style: StyleRoute,
    encoding: script_runtime_api::DocumentEncoding,
    capture: Option<&mut KhronosCapture>,
) -> HarnessOutcome {
    let route = loader.resource_route();

    match engine {
        Engine::Boa => run_with::<script_engine_boa::BoaEngine>(
            testharness_js,
            html,
            loader,
            base_url,
            handler,
            websocket,
            completion,
            webgl,
            style,
            route,
            encoding,
            capture,
        ),
        Engine::Nova => run_with::<script_engine_nova::NovaEngine>(
            testharness_js,
            html,
            loader,
            base_url,
            handler,
            websocket,
            completion,
            webgl,
            style,
            route,
            encoding,
            capture,
        ),
    }
}

struct HarnessParserLoader<'a> {
    inner: &'a dyn ScriptSrcLoader,
}

impl ParserScriptLoader for HarnessParserLoader<'_> {
    fn load(&self, src: &str, _charset: Option<&str>, _integrity: Option<&str>) -> Option<String> {
        if is_testdriver_vendor_src(src) {
            return Some(TESTDRIVER_VENDOR_JS.to_string());
        }
        if is_harness_src(src) {
            return None;
        }
        self.inner.load_script(src)
    }
}

pub struct NovaHarnessTemplate {
    rt: Runtime<script_engine_nova::NovaEngine>,
    testharness_js: String,
}

#[expect(dead_code, reason = "Nova convenience wrappers, reached another way")]
impl NovaHarnessTemplate {
    pub fn new(testharness_js: &str) -> Result<Self, String> {
        let mut rt = Runtime::<script_engine_nova::NovaEngine>::with_clock(
            script_runtime_api::SharedClock::skipping(),
        )
        .map_err(|e| format!("runtime init: {e:?}"))?;
        rt.load_testharness(testharness_js)
            .map_err(|e| format!("testharness load: {e:?}"))?;
        Ok(Self {
            rt,
            testharness_js: testharness_js.to_owned(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_test_with_webgl(
        &mut self,
        html: &str,
        loader: &dyn ScriptSrcLoader,
        base_url: Option<&str>,
        handler: Option<Box<dyn FetchHandler>>,
        completion: Option<&dyn CompletionSource>,
        webgl: Option<WebGlFactory>,
    ) -> HarnessOutcome {
        self.run_test_with_webgl_and_style(
            html,
            loader,
            base_url,
            handler,
            None,
            completion,
            webgl,
            StyleRoute::Livery,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_test_with_webgl_and_style(
        &mut self,
        html: &str,
        loader: &dyn ScriptSrcLoader,
        base_url: Option<&str>,
        handler: Option<Box<dyn FetchHandler>>,
        websocket: Option<Box<dyn WebSocketHandler>>,
        completion: Option<&dyn CompletionSource>,
        webgl: Option<WebGlFactory>,
        style: StyleRoute,
    ) -> HarnessOutcome {
        self.run_test_with_encoding_and_style(
            html,
            loader,
            base_url,
            handler,
            websocket,
            completion,
            webgl,
            style,
            Default::default(),
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn run_test_with_encoding_and_style(
        &mut self,
        html: &str,
        loader: &dyn ScriptSrcLoader,
        base_url: Option<&str>,
        handler: Option<Box<dyn FetchHandler>>,
        websocket: Option<Box<dyn WebSocketHandler>>,
        completion: Option<&dyn CompletionSource>,
        webgl: Option<WebGlFactory>,
        style: StyleRoute,
        encoding: script_runtime_api::DocumentEncoding,
    ) -> HarnessOutcome {
        let route = loader.resource_route();
        if html_requests_long_timeout(html) {
            return run_with::<script_engine_nova::NovaEngine>(
                &self.testharness_js,
                html,
                loader,
                base_url,
                handler,
                websocket,
                completion,
                webgl,
                style,
                route,
                encoding,
                None,
            );
        }
        let mut rt = match self.rt.snapshot_clone() {
            Ok(rt) => rt,
            Err(e) => return HarnessOutcome::Threw(format!("runtime snapshot clone: {e:?}")),
        };
        if looks_like_xml(html) {
            let doc = parse_doc(html);
            let mut scripts = Vec::new();
            collect_scripts(&doc, doc.document(), loader, &mut scripts);
            let test_src = scripts.join("\n;\n");
            rt.load_dom(&doc);
            rt.set_document_encoding(encoding);
            prepare_runtime(&mut rt, base_url, handler, websocket, webgl, route);
            return run_loaded_with(&mut rt, &test_src, completion, style);
        }
        rt.set_document_encoding(encoding);
        prepare_runtime(&mut rt, base_url, handler, websocket, webgl, route);
        run_parsed_with(&mut rt, html, loader, completion, style)
    }

    pub fn run_test(
        &mut self,
        html: &str,
        loader: &dyn ScriptSrcLoader,
        base_url: Option<&str>,
        handler: Option<Box<dyn FetchHandler>>,
        completion: Option<&dyn CompletionSource>,
    ) -> HarnessOutcome {
        self.run_test_with_webgl(html, loader, base_url, handler, completion, None)
    }

    pub fn run_test_with_style(
        &mut self,
        html: &str,
        loader: &dyn ScriptSrcLoader,
        base_url: Option<&str>,
        handler: Option<Box<dyn FetchHandler>>,
        completion: Option<&dyn CompletionSource>,
        style: StyleRoute,
    ) -> HarnessOutcome {
        self.run_test_with_webgl_and_style(
            html, loader, base_url, handler, None, completion, None, style,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_test_with_style_and_ws(
        &mut self,
        html: &str,
        loader: &dyn ScriptSrcLoader,
        base_url: Option<&str>,
        handler: Option<Box<dyn FetchHandler>>,
        websocket: Option<Box<dyn WebSocketHandler>>,
        completion: Option<&dyn CompletionSource>,
        style: StyleRoute,
    ) -> HarnessOutcome {
        self.run_test_with_webgl_and_style(
            html, loader, base_url, handler, websocket, completion, None, style,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn run_with<E: ScriptEngine>(
    testharness_js: &str,
    html: &str,
    loader: &dyn ScriptSrcLoader,
    base_url: Option<&str>,
    handler: Option<Box<dyn FetchHandler>>,
    websocket: Option<Box<dyn WebSocketHandler>>,
    completion: Option<&dyn CompletionSource>,
    webgl: Option<WebGlFactory>,
    style: StyleRoute,
    route: Option<Box<dyn ScriptResourceLoader>>,
    encoding: script_runtime_api::DocumentEncoding,
    mut capture: Option<&mut KhronosCapture>,
) -> HarnessOutcome {
    let mut rt = match Runtime::<E>::with_clock(
        script_runtime_api::SharedClock::skipping(),
    ) {
        Ok(rt) => rt,
        Err(e) => return HarnessOutcome::Threw(format!("runtime init: {e:?}")),
    };
    let xml_scripts = if looks_like_xml(html) {
        let doc = parse_doc(html);
        let mut scripts = Vec::new();
        collect_scripts(&doc, doc.document(), loader, &mut scripts);
        rt.load_dom(&doc);
        Some(scripts.join("\n;\n"))
    } else {
        if html_requests_long_timeout(html) {
            load_long_timeout_metadata(&mut rt);
        }
        None
    };
    rt.set_document_encoding(encoding);
    prepare_runtime(&mut rt, base_url, handler, websocket, webgl, route);
    if let Err(e) = rt.load_testharness(testharness_js) {
        return HarnessOutcome::Threw(format!("testharness load: {e:?}"));
    }
    if let Some(probe) = capture.as_deref_mut()
        && let Err(message) = KhronosCapture::install(&mut rt)
    {
        probe.result = Some(Err(message.clone()));
        return HarnessOutcome::Threw(message);
    }
    let outcome = if let Some(test_src) = xml_scripts {
        run_loaded_with(&mut rt, &test_src, completion, style)
    } else {
        run_parsed_with(&mut rt, html, loader, completion, style)
    };
    if let Some(probe) = capture {
        probe.read(&mut rt);
    }
    outcome
}

fn served_over_https(doc_url: &str) -> bool {
    let path = doc_url.split(['?', '#']).next().unwrap_or(doc_url);
    path.rsplit('/').next().is_some_and(|name| name.contains(".https."))
}

#[allow(clippy::too_many_arguments)]
fn prepare_runtime<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    base_url: Option<&str>,
    handler: Option<Box<dyn FetchHandler>>,
    websocket: Option<Box<dyn WebSocketHandler>>,
    webgl: Option<WebGlFactory>,
    route: Option<Box<dyn ScriptResourceLoader>>,
) {
    #[cfg(feature = "webrtc")]
    rt.set_webrtc_factory(std::rc::Rc::new(
        genet_webrtc::NativeWebRtcFactory::new(genet_webrtc::Settings::default())
            .expect("valid WPT RTC host budgets"),
    ));
    rt.set_worker_policy(WorkerPolicy::RequireCancellation);
    if let Some(launcher) = crate::worker_helper::launcher::<E>() {
        rt.set_worker_process_launcher(launcher);
    }
    if let Some(base) = base_url {
        let _ = rt.set_base_url(base);
        if served_over_https(base) {
            let _ = rt.set_secure_context(true);
        }
    }
    if let Some(h) = handler {
        rt.set_fetch_handler(h);
    }
    if let Some(h) = websocket {
        rt.set_websocket_handler(h);
    }
    if let Some(route) = route {
        rt.set_script_resource_loader(route);
    }
    rt.set_media_query_handler(Box::new(WptMediaQueries(MediaDevice::screen(
        VIEWPORT_W, VIEWPORT_H,
    ))));
    if let Some(factory) = webgl {
        rt.set_webgl_factory(factory);
    }
    if CANVAS_GPU.load(std::sync::atomic::Ordering::Relaxed) {
        rt.host().borrow_mut().set_canvas_backend(
            script_runtime_api::CanvasBackendPolicy::PreferGpu,
            Some(std::sync::Arc::new(LazyCanvasGpu)),
        );
    }
}

struct RenderSession {
    cssom: LiveryCssom,
    #[cfg(all(test, feature = "webgl-tests"))]
    webgl_images: std::cell::RefCell<genet_render_host::webgl::WebGlImages>,
}

#[cfg(all(test, feature = "webgl-tests"))]
impl Drop for RenderSession {
    fn drop(&mut self) {
        crate::webgl_census::retire_canvas_paints(self.webgl_images.get_mut());
    }
}

impl RenderSession {
    fn new<E: ScriptEngine>(
        rt: &mut Runtime<E>,
        _style: StyleRoute,
        loader: Option<&dyn ScriptSrcLoader>,
    ) -> Result<Self, String> {
        let document_url = rt
            .host()
            .borrow()
            .document_base_url()
            .unwrap_or_else(|| "about:blank".to_owned());
        let cssom = LiveryCssom::install_live(
            rt,
            crate::sheet_fetch::StylesheetRoute(
                loader.and_then(|loader| loader.stylesheet_route()),
            ),
            document_url,
            genet_document_resources::ResourceLimits::default(),
            Device::screen(VIEWPORT_W, VIEWPORT_H),
        );
        cssom
            .frame(rt, VIEWPORT_W as u32, VIEWPORT_H as u32)
            .map_err(|error| format!("initial retained frame: {error:?}"))?;
        rt.set_viewport_size(VIEWPORT_W, VIEWPORT_H);
        Ok(Self {
            cssom,
            #[cfg(all(test, feature = "webgl-tests"))]
            webgl_images: Default::default(),
        })
    }

    fn animating(&self) -> bool {
        false
    }

    fn turn<E: ScriptEngine>(&self, rt: &mut Runtime<E>, now_ms: f64) -> Result<usize, String> {
        let mut work = rt
            .run_animation_frame_callbacks(now_ms)
            .map_err(|error| format!("animation task: {error:?}"))?;
        let pending = {
            let host = rt.host().borrow();
            host.dom.pending_mutations().1.len()
        };
        #[cfg(not(all(test, feature = "webgl-tests")))]
        let stage_webgl = false;
        #[cfg(all(test, feature = "webgl-tests"))]
        let stage_webgl = rt.host().borrow().has_live_webgl_contexts()
            || self.webgl_images.borrow().staged_count() != 0;
        if pending > 0 || stage_webgl {
            let frame = self.cssom
                .frame(rt, VIEWPORT_W as u32, VIEWPORT_H as u32)
                .map_err(|error| format!("retained frame: {error:?}"))?;
            #[cfg(all(test, feature = "webgl-tests"))]
            if stage_webgl {
                crate::webgl_census::stage_canvas_paints(&mut self.webgl_images.borrow_mut(), &frame)?;
            }
            #[cfg(not(all(test, feature = "webgl-tests")))]
            let _ = frame;
            work += pending;
        }
        work += rt
            .update_intersection_observations()
            .map_err(|error| format!("intersection observations: {error:?}"))?;
        Ok(work)
    }
}

fn process_testdriver_actions<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    render: &RenderSession,
    now_ms: &mut f64,
    virtual_clock: bool,
) -> Result<usize, String> {
    let json = match rt.eval("String(typeof __tdTake === 'function' ? __tdTake() : '')") {
        Ok(v) => rt
            .value_to_string(&v)
            .map_err(|error| format!("action payload: {error:?}"))?,
        Err(error) => return Err(format!("action queue: {error:?}")),
    };
    if json.is_empty() {
        return Ok(0);
    }
    let settle = |rt: &mut Runtime<E>, err: Option<String>| -> Result<(), String> {
        let call = match err {
            Some(m) => format!("__tdSettle({:?})", m),
            None => "__tdSettle()".to_string(),
        };
        rt.eval(&call)
            .map_err(|error| format!("action settlement: {error:?}"))?;
        rt.run_microtasks();
        Ok(())
    };
    let sequences: Vec<webdriver::actions::ActionSequence> = match serde_json::from_str(&json) {
        Ok(s) => s,
        Err(e) => {
            settle(rt, Some(format!("malformed actions payload: {e}")))?;
            return Ok(1);
        },
    };
    let cssom = render.cssom.clone();
    let resolver = move |reference: &str| -> Option<(f64, f64)> {
        let raw: u64 = reference.parse().ok()?;
        let node = DomNodeId::from_raw(raw);
        let [x, y, w, h] = cssom.fragment_rect(node)?;
        Some((f64::from(x + w / 2.0), f64::from(y + h / 2.0)))
    };
    let ticks = match crate::testdriver::webdriver_actions::interpret_actions(&sequences, &resolver)
    {
        Ok(t) => t,
        Err(e) => {
            settle(rt, Some(format!("{e:?}")))?;
            return Ok(1);
        },
    };
    let mut touch_targets: std::collections::HashMap<i32, DomNodeId> =
        std::collections::HashMap::new();
    let mut keys = std::collections::HashSet::new();
    for tick in ticks {
        for event in tick.events {
            dispatch_input_event(rt, render, &event, &mut touch_targets, &mut keys)?;
        }
        if virtual_clock {
            *now_ms += tick.duration_ms as f64;
        }
        render.turn(rt, *now_ms)?;
    }
    settle(rt, None)?;
    Ok(1)
}

const LABEL_ABSENT: &str = "element not in accessibility projection";

fn process_testdriver_labels<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    render: &RenderSession,
) -> usize {
    let json = match rt.eval("String(typeof __tdTakeLabels === 'function' ? __tdTakeLabels() : '')")
    {
        Ok(v) => rt.value_to_string(&v).unwrap_or_default(),
        Err(_) => return 0,
    };
    if json.is_empty() {
        return 0;
    }
    let batch: Vec<(u64, String)> = serde_json::from_str(&json).unwrap_or_default();
    let _ = render.cssom.frame(rt, VIEWPORT_W as u32, VIEWPORT_H as u32);
    let answers: Vec<(u64, Result<String, &str>)> = {
        let host = rt.host().borrow();
        let dom = &host.dom;
        render
            .cssom
            .with_retained_styled_frame(|styles, fragments, _, _| {
                let projection = genet_render::document_a11y_projection_with_style(
                    dom,
                    fragments,
                    None,
                    0,
                    None,
                    &genet_render::A11yStyleQueries {
                        generated: &|node| genet_livery::rendered_generated_text(dom, styles, node),
                        rendered: &|node| genet_livery::rendered_visible(dom, styles, node),
                    },
                );
                batch
                    .iter()
                    .map(|(seq, id)| {
                        let node = id.parse::<u64>().ok().and_then(|raw| {
                            projection.nodes().iter().find(|node| node.id.get() == raw)
                        });
                        let name = node
                            .map(|node| node.name.clone().unwrap_or_default())
                            .ok_or(LABEL_ABSENT);
                        (*seq, name)
                    })
                    .collect()
            })
            .unwrap_or_else(|| {
                batch
                    .iter()
                    .map(|(seq, _)| (*seq, Err("no rendered frame")))
                    .collect()
            })
    };
    for (seq, answer) in &answers {
        let (ok, value) = match answer {
            Ok(name) => (true, name.as_str()),
            Err(message) => (false, *message),
        };
        let value = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
        let _ = rt.eval(&format!("__tdSettleLabel({seq}, {ok}, {value})"));
    }
    rt.run_microtasks();
    answers.len()
}

fn dispatch_input_event<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    render: &RenderSession,
    event: &crate::testdriver::input_events::InputEvent,
    touch_targets: &mut std::collections::HashMap<i32, DomNodeId>,
    keys: &mut std::collections::HashSet<String>,
) -> Result<(), String> {
    use crate::testdriver::WebViewPoint;
    use crate::testdriver::input_events::{InputEvent, MouseButtonAction, TouchEventType};
    let xy = |p: &WebViewPoint| match p {
        WebViewPoint::Page(pt) => (pt.x, pt.y),
        WebViewPoint::Device(pt) => (pt.x, pt.y),
    };
    let hit = |rt: &Runtime<E>, (x, y): (f32, f32)| -> Option<DomNodeId> {
        render.cssom.hit_test(rt, x, y)
    };

    match event {
        InputEvent::Touch(t) => {
            let (x, y) = xy(&t.point);
            let id = t.touch_id.0;
            let (kind, target) = match t.event_type {
                TouchEventType::Down => {
                    let Some(target) = hit(rt, (x, y)) else {
                        return Ok(());
                    };
                    touch_targets.insert(id, target);
                    ("touchstart", target)
                },
                TouchEventType::Move => match touch_targets.get(&id) {
                    Some(&target) => ("touchmove", target),
                    None => return Ok(()),
                },
                TouchEventType::Up => match touch_targets.remove(&id) {
                    Some(target) => ("touchend", target),
                    None => return Ok(()),
                },
                TouchEventType::Cancel => match touch_targets.remove(&id) {
                    Some(target) => ("touchcancel", target),
                    None => return Ok(()),
                },
            };
            rt.dispatch_touch_event(target.raw(), kind, f64::from(x), f64::from(y), id)
                .map_err(|error| format!("touch dispatch: {error:?}"))?;
        },
        InputEvent::Wheel(w) => {
            let (x, y) = xy(&w.point);
            let Some(target) = hit(rt, (x, y)) else {
                return Ok(());
            };
            rt.dispatch_wheel_event(
                target.raw(),
                f64::from(x),
                f64::from(y),
                -w.delta.x,
                -w.delta.y,
                0,
            )
            .map_err(|error| format!("wheel dispatch: {error:?}"))?;
        },
        InputEvent::MouseMove(m) => {
            let p = xy(&m.point);
            let Some(target) = hit(rt, p) else {
                return Ok(());
            };
            for kind in ["pointermove", "mousemove"] {
                rt.dispatch_event(target.raw(), kind)
                    .map_err(|error| format!("event dispatch: {error:?}"))?;
            }
        },
        InputEvent::MouseButton(b) => {
            let p = xy(&b.point);
            let Some(target) = hit(rt, p) else {
                return Ok(());
            };
            let kinds: &[&str] = match b.action {
                MouseButtonAction::Down => &["pointerdown", "mousedown"],
                MouseButtonAction::Up => &["pointerup", "mouseup", "click"],
            };
            for kind in kinds {
                let allowed = rt.dispatch_event(target.raw(), kind)
                    .map_err(|error| format!("event dispatch: {error:?}"))?;
                if *kind == "mousedown" && allowed {
                    rt.dispatch_pointer_focus(target.raw())
                        .map_err(|error| format!("pointer focus: {error:?}"))?;
                }
            }
        },
        InputEvent::Keyboard(k) => {
            let down = k.event.state == keyboard_types::KeyState::Down;
            let key = k.event.key.to_string();
            let repeat = if down {
                !keys.insert(key.clone())
            } else {
                keys.remove(&key);
                false
            };
            let modifiers = script_runtime_api::FormKeyModifiers {
                shift: keys.contains("Shift"),
                ctrl: keys.contains("Control"),
                alt: keys.contains("Alt"),
                meta: keys.contains("Meta"),
            };
            rt.dispatch_focused_key(&key, down, repeat, modifiers)
                .map_err(|error| format!("keyboard dispatch: {error:?}"))?;
        },
        _ => {},
    }
    Ok(())
}

fn run_loaded_with<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    test_src: &str,
    completion: Option<&dyn CompletionSource>,
    style: StyleRoute,
) -> HarnessOutcome {
    let render = match RenderSession::new(rt, style, None) {
        Ok(render) => render,
        Err(error) => return HarnessOutcome::Threw(error),
    };
    let timer_origin_ms = rt.clock_elapsed_ms();
    if let Err(e) = rt.begin_loaded_testharness(test_src) {
        return HarnessOutcome::Threw(truncate(&format!("{e:?}"), 200));
    }
    rt.run_microtasks();
    match completion {
        None => drive_virtual(rt, &render),
        Some(cs) => drive_wall(rt, &render, cs, timer_origin_ms),
    }
}

fn run_parsed_with<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    html: &str,
    loader: &dyn ScriptSrcLoader,
    completion: Option<&dyn CompletionSource>,
    style: StyleRoute,
) -> HarnessOutcome {
    let render = match RenderSession::new(rt, style, Some(loader)) {
        Ok(render) => render,
        Err(error) => return HarnessOutcome::Threw(error),
    };
    rt.set_document_response_headers(loader.document_response_headers());
    let parser_loader = HarnessParserLoader { inner: loader };
    let timer_origin_ms = rt.clock_elapsed_ms();
    if let Err(e) = rt.begin_parsed_testharness(html, &parser_loader) {
        return HarnessOutcome::Threw(truncate(&format!("{e:?}"), 200));
    }
    rt.run_microtasks();
    match completion {
        None => drive_virtual(rt, &render),
        Some(cs) => drive_wall(rt, &render, cs, timer_origin_ms),
    }
}

fn drive_virtual<E: ScriptEngine>(rt: &mut Runtime<E>, render: &RenderSession) -> HarnessOutcome {
    let start = Instant::now();
    let clock = rt.clock();
    let mut now_ms = 0.0f64;
    let mut skipped_ms = 0.0f64;
    let mut turns = 0u64;
    let mut stop_reason = "harness-incomplete";
    loop {
        if start.elapsed() >= drive_deadline() {
            rt.fail_all_pending("test timed out");
            rt.run_microtasks();
            let _ = rt.pump_workers();
            stop_reason = "drive-deadline";
            break;
        }
        turns += 1;
        harness_gc_turn(rt, turns);
        rt.run_microtasks();
        let fired = match rt.run_timers(TIMER_BUDGET, now_ms) {
            Ok(value) => value,
            Err(error) => return HarnessOutcome::Threw(format!("runtime turn: {error:?}")),
        };
        let rendered = match render.turn(rt, now_ms) {
            Ok(value) => value,
            Err(error) => return HarnessOutcome::Threw(format!("runtime turn: {error:?}")),
        };
        let labelled = process_testdriver_labels(rt, render);
        let before_actions = now_ms;
        let acted = match process_testdriver_actions(rt, render, &mut now_ms, true) {
            Ok(work) => work + labelled,
            Err(error) => return HarnessOutcome::Threw(error),
        };
        clock.skip(now_ms - before_actions);
        let worked = rt.pump_workers() + rt.pump_canvas_loss();
        let rtc_work = rt.pump_webrtc(64);
        let rtc_live = rt.pending_webrtc() != 0;
        let workers_live = rt.has_worker_work();
        let has_raf = match rt.has_animation_frame_callbacks() {
            Ok(value) => value,
            Err(error) => return HarnessOutcome::Threw(format!("runtime turn: {error:?}")),
        };
        let animating = render.animating();
        let next_timer = match rt.next_timer_delay() {
            Ok(value) => value,
            Err(error) => return HarnessOutcome::Threw(format!("runtime turn: {error:?}")),
        };
        if rt.harness_completion().is_some() {
            break;
        }
        if fired == 0
            && rendered == 0
            && acted == 0
            && worked == 0
            && rtc_work == 0
            && !rtc_live
            && !workers_live
            && !has_raf
            && !animating
            && next_timer.is_none()
        {
            break;
        }
        if workers_live || rtc_live {
            now_ms = now_ms.max(start.elapsed().as_millis() as f64 + skipped_ms);
            if fired == 0 && rendered == 0 && acted == 0 && worked == 0 && rtc_work == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            continue;
        }
        let step = if acted > 0 {
            0.0
        } else if has_raf || animating {
            match next_timer {
                Some(d) if d < FRAME_MS => d.max(0.0),
                _ => FRAME_MS,
            }
        } else if let Some(d) = next_timer {
            d.max(0.0)
        } else {
            0.0
        };
        clock.skip(step);
        now_ms += step;
        skipped_ms += step;
    }
    finish_drive(rt, stop_reason)
}

fn drive_wall<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    render: &RenderSession,
    cs: &dyn CompletionSource,
    timer_origin_ms: f64,
) -> HarnessOutcome {
    let start = Instant::now();
    let deadline = drive_deadline();
    let skipping = rt.clock();
    let elapsed_ms =
        |start: Instant| (Instant::now().saturating_duration_since(start)).as_millis() as f64;
    let mut turns = 0u64;
    let mut stop_reason = "harness-incomplete";
    loop {
        turns += 1;
        harness_gc_turn(rt, turns);
        if elapsed_ms(start) >= deadline.as_millis() as f64 {
            rt.fail_all_pending("test timed out");
            rt.fail_all_websockets();
            rt.run_microtasks();
            let _ = rt.pump_workers();
            stop_reason = "drive-deadline";
            break;
        }
        rt.run_microtasks();
        let mut delivery_error = None;
        let applied = cs.drain(&mut |c| match c {
            FetchCompletion::StartStream(id, o) => {
                if let Err(error) = rt.start_stream(id, o) {
                    delivery_error = Some(format!("fetch delivery: {error:?}"));
                }
            },
            FetchCompletion::Chunk(id, b) => {
                if let Err(error) = rt.push_chunk(id, &b) {
                    delivery_error = Some(format!("fetch delivery: {error:?}"));
                }
            },
            FetchCompletion::Close(id) => {
                if let Err(error) = rt.close_stream(id) {
                    delivery_error = Some(format!("fetch delivery: {error:?}"));
                }
            },
            FetchCompletion::Error(id) => {
                if let Err(error) = rt.error_stream(id) {
                    delivery_error = Some(format!("fetch delivery: {error:?}"));
                }
            },
            FetchCompletion::Fail(id, m) => {
                if let Err(error) = rt.fail_fetch(id, &m) {
                    delivery_error = Some(format!("fetch delivery: {error:?}"));
                }
            },
            FetchCompletion::WsOpen(id, p, e) => rt.ws_open(id, &p, &e),
            FetchCompletion::WsText(id, t) => rt.ws_message_text(id, &t),
            FetchCompletion::WsBinary(id, b) => rt.ws_message_binary(id, &b),
            FetchCompletion::WsFlushed(id, n) => rt.ws_flushed(id, n),
            FetchCompletion::WsError(id) => rt.ws_error(id),
            FetchCompletion::WsClose(id, c, r, clean) => rt.ws_close(id, c, &r, clean),
        });
        if let Some(error) = delivery_error.take() {
            return HarnessOutcome::Threw(error);
        }
        let clock = rt.clock_elapsed_ms();
        let fired = match rt.run_timers(TIMER_BUDGET, clock - timer_origin_ms) {
            Ok(value) => value,
            Err(error) => return HarnessOutcome::Threw(format!("runtime turn: {error:?}")),
        };
        let rendered = match render.turn(rt, clock) {
            Ok(value) => value,
            Err(error) => return HarnessOutcome::Threw(format!("runtime turn: {error:?}")),
        };
        let mut wall_now = clock;
        let acted = match process_testdriver_actions(rt, render, &mut wall_now, false) {
            Ok(work) => work + process_testdriver_labels(rt, render),
            Err(error) => return HarnessOutcome::Threw(error),
        };
        let worked = rt.pump_workers() + rt.pump_canvas_loss();
        let rtc_work = rt.pump_webrtc(64);
        let rtc_live = rt.pending_webrtc() != 0;
        let workers_live = rt.has_worker_work();
        let has_raf = match rt.has_animation_frame_callbacks() {
            Ok(value) => value,
            Err(error) => return HarnessOutcome::Threw(format!("runtime turn: {error:?}")),
        };
        let animating = render.animating();
        let pending = rt.pending_fetches() + rt.pending_websockets() + rt.pending_webrtc();
        let next_timer = match rt.next_timer_delay() {
            Ok(value) => value,
            Err(error) => return HarnessOutcome::Threw(format!("runtime turn: {error:?}")),
        };
        #[cfg(all(test, feature = "webgl-tests"))]
        crate::webgl_census::diagnostics::turn(
            turns, next_timer.is_some(), pending, workers_live, has_raf || animating,
        );
        if rt.harness_completion().is_some() {
            break;
        }
        if pending == 0
            && next_timer.is_none()
            && fired == 0
            && applied == 0
            && rendered == 0
            && acted == 0
            && worked == 0
            && rtc_work == 0
            && !workers_live
            && !has_raf
            && !animating
        {
            break;
        }
        if worked != 0 || rtc_work != 0 {
            continue;
        }
        if workers_live || rtc_live {
            if fired == 0 && applied == 0 && rendered == 0 && acted == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            continue;
        }
        if fired == 0 && applied == 0 && rendered == 0 && acted == 0 {
            if pending == 0 && !has_raf && !animating {
                if let Some(d) = next_timer {
                    skipping.skip(d.max(0.0));
                    continue;
                }
            }
            let remaining = (deadline.as_millis() as f64 - elapsed_ms(start)).max(0.0);
            let mut wait_ms = remaining;
            if let Some(delay) = rt.next_webrtc_delay() {
                wait_ms = wait_ms.min(delay);
            }
            if let Some(d) = next_timer {
                wait_ms = wait_ms.min(d);
            }
            if has_raf || animating {
                wait_ms = wait_ms.min(FRAME_MS);
            }
            if pending > 0 {
                cs.wait(
                    Duration::from_millis(wait_ms.ceil() as u64),
                    &mut |c| match c {
                        FetchCompletion::StartStream(id, o) => {
                            if let Err(error) = rt.start_stream(id, o) {
                                delivery_error = Some(format!("fetch delivery: {error:?}"));
                            }
                        },
                        FetchCompletion::Chunk(id, b) => {
                            if let Err(error) = rt.push_chunk(id, &b) {
                                delivery_error = Some(format!("fetch delivery: {error:?}"));
                            }
                        },
                        FetchCompletion::Error(id) => {
                            if let Err(error) = rt.error_stream(id) {
                                delivery_error = Some(format!("fetch delivery: {error:?}"));
                            }
                        },
                        FetchCompletion::Close(id) => {
                            if let Err(error) = rt.close_stream(id) {
                                delivery_error = Some(format!("fetch delivery: {error:?}"));
                            }
                        },
                        FetchCompletion::Fail(id, m) => {
                            if let Err(error) = rt.fail_fetch(id, &m) {
                                delivery_error = Some(format!("fetch delivery: {error:?}"));
                            }
                        },
                        FetchCompletion::WsOpen(id, p, e) => rt.ws_open(id, &p, &e),
                        FetchCompletion::WsText(id, t) => rt.ws_message_text(id, &t),
                        FetchCompletion::WsBinary(id, b) => rt.ws_message_binary(id, &b),
                        FetchCompletion::WsFlushed(id, n) => rt.ws_flushed(id, n),
                        FetchCompletion::WsError(id) => rt.ws_error(id),
                        FetchCompletion::WsClose(id, c, r, clean) => rt.ws_close(id, c, &r, clean),
                    },
                );
                if let Some(error) = delivery_error.take() {
                    return HarnessOutcome::Threw(error);
                }
            } else if wait_ms > 0.0 {
                std::thread::sleep(Duration::from_millis(wait_ms.ceil() as u64));
            }
        }
    }
    finish_drive(rt, stop_reason)
}

fn finish_drive<E: ScriptEngine>(rt: &Runtime<E>, stop_reason: &'static str) -> HarnessOutcome {
    let results = rt.results();
    if stop_reason == "drive-deadline" {
        return HarnessOutcome::Stopped {
            results,
            reason: stop_reason,
            message: rt
                .harness_completion()
                .and_then(|completion| completion.message),
        };
    }
    match rt.harness_completion() {
        Some(HarnessCompletion { status: 0, .. }) => HarnessOutcome::Ran(results),
        Some(HarnessCompletion { status: 2, message }) => HarnessOutcome::Stopped {
            results,
            reason: "harness-timeout",
            message,
        },
        Some(HarnessCompletion { message, .. }) => HarnessOutcome::Stopped {
            results,
            reason: "harness-error",
            message,
        },
        None => HarnessOutcome::Stopped {
            results,
            reason: stop_reason,
            message: None,
        },
    }
}

#[cfg(all(test, feature = "webgl-tests"))]
pub(crate) fn declares_wpt_harness(html: &str) -> bool {
    let document = parse_doc(html);
    let mut pending = vec![document.document()];
    let namespace = Namespace::default();
    let src = LocalName::from("src");
    while let Some(node) = pending.pop() {
        if document
            .element_name(node)
            .is_some_and(|name| name.local.as_str() == "script")
            && document
                .attribute(node, &namespace, &src)
                .is_some_and(is_harness_src)
        {
            return true;
        }
        pending.extend(document.dom_children(node));
    }
    false
}

fn load_long_timeout_metadata<E: ScriptEngine>(rt: &mut Runtime<E>) {
    rt.load_dom(&parse_doc(
        "<!doctype html><meta name=\"timeout\" content=\"long\">",
    ));
}

fn html_requests_long_timeout(html: &str) -> bool {
    let document = parse_doc(html);
    let mut pending = vec![document.document()];
    while let Some(node) = pending.pop() {
        if document
            .element_name(node)
            .is_some_and(|name| name.local.as_str() == "meta")
            && document.attribute(node, &Namespace::default(), &LocalName::from("name"))
                == Some("timeout")
        {
            return document.attribute(node, &Namespace::default(), &LocalName::from("content"))
                == Some("long");
        }
        let children: Vec<_> = document.dom_children(node).collect();
        pending.extend(children.into_iter().rev());
    }
    false
}

#[cfg(test)]
mod timeout_metadata_tests {
    use super::html_requests_long_timeout;

    #[test]
    fn timeout_metadata_uses_first_real_meta_element() {
        assert!(html_requests_long_timeout(
            "<!doctype html><meta content='long' name='timeout'>"
        ));
        assert!(!html_requests_long_timeout(
            "<meta name='timeout' content='normal'><meta name='timeout' content='long'>"
        ));
        assert!(!html_requests_long_timeout(
            "<script>const s = '<meta name=timeout content=long>';</script>"
        ));
        assert!(!html_requests_long_timeout(
            "<!-- <meta name=timeout content=long> -->"
        ));
        assert!(!html_requests_long_timeout(
            "<meta name='timeout' content='Long'>"
        ));
    }
}

fn collect_scripts<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    loader: &dyn ScriptSrcLoader,
    out: &mut Vec<String>,
) {
    if dom
        .element_name(node)
        .is_some_and(|q| q.local.as_str() == "script")
    {
        match dom.attribute(node, &Namespace::default(), &LocalName::from("src")) {
            Some(src) if is_testdriver_vendor_src(src) => {
                out.push(TESTDRIVER_VENDOR_JS.to_string());
            },
            Some(src) if !is_harness_src(src) => {
                if let Some(text) = loader.load_script(src) {
                    out.push(text);
                }
            },
            Some(_) => {},
            None => {
                let mut text = String::new();
                for child in dom.dom_children(node) {
                    if let Some(t) = dom.text(child) {
                        text.push_str(t);
                    }
                }
                if !text.trim().is_empty() {
                    out.push(text);
                }
            },
        }
    }
    for child in dom.dom_children(node) {
        collect_scripts(dom, child, loader, out);
    }
}

fn looks_like_xml(html: &str) -> bool {
    let head = html.trim_start();
    if head.starts_with("<?xml") {
        return true;
    }
    let mut end = head.len().min(512);
    while end > 0 && !head.is_char_boundary(end) {
        end -= 1;
    }
    let head = &head[..end];
    head.starts_with("<svg") && head.contains("xmlns:")
}

fn parse_doc(html: &str) -> StaticDocument {
    if looks_like_xml(html) {
        StaticDocument::parse_xml(html)
    } else {
        StaticDocument::parse(html)
    }
}

fn is_harness_src(src: &str) -> bool {
    let s = src.split(['#', '?']).next().unwrap_or(src);
    let name = s.rsplit('/').next().unwrap_or(s);
    matches!(
        name,
        "testharness.js" | "testharnessreport.js" | "testharnesscss.css"
    )
}

fn is_testdriver_vendor_src(src: &str) -> bool {
    let s = src.split(['#', '?']).next().unwrap_or(src);
    s.ends_with("testdriver-vendor.js")
}

const TESTDRIVER_VENDOR_JS: &str = r#"
(function() {
  if (typeof window === 'undefined' || !window.test_driver_internal) { return; }
  globalThis.__tdQueue = [];
  globalThis.__tdActive = null;
  globalThis.__tdTake = function() {
    if (globalThis.__tdActive || globalThis.__tdQueue.length === 0) { return ''; }
    globalThis.__tdActive = globalThis.__tdQueue.shift();
    return JSON.stringify(globalThis.__tdActive.actions);
  };
  globalThis.__tdSettle = function(err) {
    var e = globalThis.__tdActive;
    globalThis.__tdActive = null;
    if (!e) { return; }
    if (err) { e.reject(new Error(String(err))); } else { e.resolve(); }
  };
  window.test_driver_internal.in_automation = true;
  window.test_driver_internal.action_sequence = function(actions) {
    var fixed = (actions || []).map(function(src) {
      var copy = {};
      for (var k in src) { copy[k] = src[k]; }
      if (src.actions) {
        copy.actions = src.actions.map(function(a) {
          var b = {};
          for (var j in a) { b[j] = a[j]; }
          if (b.origin && typeof b.origin === 'object' && b.origin.__ref !== undefined) {
            b.origin = { 'element-6066-11e4-a52e-4f735466cecf': String(__nodeRawId(b.origin.__ref)) };
          }
          return b;
        });
      }
      return copy;
    });
    return new Promise(function(resolve, reject) {
      globalThis.__tdQueue.push({ actions: fixed, resolve: resolve, reject: reject });
    });
  };
  window.test_driver_internal.send_keys = function(element, keys) {
    if (element.ownerDocument !== document) return Promise.reject(new Error("foreign element"));
    if (document.activeElement !== element) element.focus();
    var actions = [], held = [];
    function release() {
      while (held.length) actions.push({type:'keyUp', value:held.pop()});
    }
    Array.from(keys).forEach(function(value) {
      if (value === '\uE000') return release();
      if (/^[\uE008-\uE00A\uE03D]$/.test(value)) {
        if (held.indexOf(value) < 0) {
          held.push(value);
          actions.push({type:'keyDown', value:value});
        }
      } else {
        actions.push({type:'keyDown', value:value}, {type:'keyUp', value:value});
      }
    });
    release();
    return window.test_driver_internal.action_sequence([{type:'key', id:'keyboard', actions:actions}]);
  };
  window.test_driver_internal.click = function(element, coords) {
    if (element.ownerDocument !== document) {
      return Promise.reject(new Error('click target belongs to a different document'));
    }
    return window.test_driver_internal.action_sequence([{
      type: 'pointer', id: 'click', parameters: { pointerType: 'mouse' },
      actions: [
        { type: 'pointerMove', origin: 'viewport', x: coords.x, y: coords.y },
        { type: 'pointerDown', button: 0 },
        { type: 'pointerUp', button: 0 }
      ]
    }]);
  };
  globalThis.__tdLabelSeq = 0;
  globalThis.__tdLabelQueue = [];
  globalThis.__tdLabelPending = {};
  globalThis.__tdTakeLabels = function() {
    if (globalThis.__tdLabelQueue.length === 0) { return ''; }
    var batch = globalThis.__tdLabelQueue;
    globalThis.__tdLabelQueue = [];
    return JSON.stringify(batch);
  };
  globalThis.__tdSettleLabel = function(seq, ok, value) {
    var p = globalThis.__tdLabelPending[seq];
    delete globalThis.__tdLabelPending[seq];
    if (!p) { return; }
    if (ok) { p.resolve(value); } else { p.reject(new Error(value)); }
  };
  window.test_driver_internal.get_computed_label = function(element) {
    var ref = element && element.__ref;
    var id = ref === undefined ? '' : String(__nodeRawId(ref));
    return new Promise(function(resolve, reject) {
      var seq = ++globalThis.__tdLabelSeq;
      globalThis.__tdLabelPending[seq] = { resolve: resolve, reject: reject };
      globalThis.__tdLabelQueue.push([seq, id]);
    });
  };
})();
"#;

fn resolve(src: &str, base_dir: &Path, tests_root: &Path) -> Option<PathBuf> {
    let src = src.split(['#', '?']).next().unwrap_or(src).trim();
    if src.is_empty()
        || src.starts_with("http://")
        || src.starts_with("https://")
        || src.starts_with("//")
        || src.starts_with("data:")
    {
        return None;
    }
    Some(match src.strip_prefix('/') {
        Some(rest) => tests_root.join(rest),
        None => base_dir.join(src),
    })
}

fn truncate(s: &str, max: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= max {
        s
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_origin_urls_resolve_under_the_tests_root() {
        let root = Path::new("root");
        let local = disk_origin_path("http://web-platform.test/css/a/support/m.js").unwrap();
        assert_eq!(
            resolve(&local, Path::new("root/css/a"), root),
            Some(root.join("css/a/support/m.js"))
        );
        assert_eq!(disk_origin_path("http://example.test/m.js"), None);
    }

    #[test]
    fn only_https_named_tests_are_served_over_https() {
        assert!(super::served_over_https("http://web-platform.test/WebCryptoAPI/digest/digest.https.any.html"));
        assert!(super::served_over_https("http://web-platform.test:8000/a/b.https.any.worker.html?1-10"));
        assert!(!super::served_over_https("http://web-platform.test/WebCryptoAPI/historical.any.html"));
        assert!(!super::served_over_https("http://web-platform.test/x.https/plain.html"));
        assert!(!super::served_over_https("http://web-platform.test/plain.html?x.https.y"));
    }

    #[test]
    fn the_xml_probe_survives_a_multibyte_char_at_the_cut() {
        let mut html = "x".repeat(511);
        html.push('\u{fffd}');
        html.push_str("<svg xmlns:h=\"y\">");
        assert!(!looks_like_xml(&html));
        assert!(looks_like_xml(
            "<svg xmlns:h=\"http://www.w3.org/1999/xhtml\"></svg>"
        ));
    }

    #[test]
    fn only_the_harness_itself_is_filtered_from_script_src() {
        assert!(is_harness_src("/resources/testharness.js"));
        assert!(is_harness_src("/resources/testharnessreport.js"));
        assert!(is_harness_src("../../resources/testharness.js?x=1"));
        assert!(!is_harness_src(
            "/resources/SVGAnimationTestCase-testharness.js"
        ));
        assert!(!is_harness_src("/css/support/parsing-testcommon.js"));
        assert!(!is_harness_src("support/my-testharness.js"));
    }

    #[test]
    fn server_side_handlers_are_not_loaded_as_javascript() {
        assert!(is_server_handler_src("/common/echo.py?content=x"));
        assert!(is_server_handler_src("resources/log.py"));
        assert!(!is_server_handler_src("/resources/testdriver.js"));
        assert!(!is_server_handler_src("/support/py-helper.js"));
    }

    #[test]
    fn xml_prologue_and_bare_namespaced_svg_are_recognized_as_xml() {
        assert!(looks_like_xml(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg/>"
        ));
        assert!(looks_like_xml(
            "<svg xmlns=\"http://www.w3.org/2000/svg\"\n     xmlns:h=\"http://www.w3.org/1999/xhtml\">"
        ));
        assert!(!looks_like_xml("<!doctype html><html><body></body></html>"));
        assert!(!looks_like_xml(
            "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"
        ));
    }

    #[test]
    fn namespaced_svg_script_includes_resolve_through_xml_parsing() {
        let wpt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt");
        let testharness_js =
            fs::read_to_string(wpt.join("tests/resources/testharness.js")).expect("harness");
        let tests_root = wpt.join("tests");
        let test_path = tests_root.join("svg/painting/parsing/fill-valid.svg");
        let html = fs::read_to_string(&test_path).expect("test svg");
        let base_dir = test_path.parent().unwrap().to_path_buf();
        let loader = DiskLoader::new(base_dir.as_path(), tests_root.as_path());
        let results = unwrap_ran(run_test(
            &testharness_js,
            &html,
            &loader,
            None,
            None,
            None,
            Engine::Boa,
        ));
        assert!(
            !results.is_empty(),
            "test_valid_value should have registered subtests instead of throwing"
        );
        assert!(
            results.iter().all(|r| r.passed()),
            "fill-valid.svg should pass end to end: {results:?}"
        );
    }

    struct EmptyLoader;

    impl ScriptSrcLoader for EmptyLoader {
        fn load_script(&self, _src: &str) -> Option<String> {
            None
        }
    }

    const MINI_TESTHARNESS: &str = r#"
var __tests = [];
var __result_callbacks = [];
var __completion_callbacks = [];
function setup() {}
function add_result_callback(cb) { __result_callbacks.push(cb); }
function add_completion_callback(cb) { __completion_callbacks.push(cb); }
function assert_true(value, message) {
  if (!value) throw new Error(message || "assert_true failed");
}
function test(fn, name) {
  try {
    fn();
    __tests.push({ name: name, status: 0, message: null });
  } catch (e) {
    __tests.push({ name: name, status: 1, message: String((e && e.message) || e) });
  }
  var result = __tests[__tests.length - 1];
  for (var i = 0; i < __result_callbacks.length; i++) {
    __result_callbacks[i](result);
  }
}
window.addEventListener("load", function() {
  var snapshot = __tests.slice();
  for (var i = 0; i < __completion_callbacks.length; i++) {
    __completion_callbacks[i](snapshot, { status: 0, message: null });
  }
});
"#;

    const LONG_TIMEOUT_PAGE: &str = r#"<!doctype html>
<meta name="timeout" content="long">
<script>
var late = async_test('long metadata preserves authored timer delay');
late.step_timeout(function() {
  assert_equals(document.querySelectorAll('meta[name=timeout]').length, 1,
                'the seed metadata must not survive authored parsing');
  late.done();
}, 11000);
</script>"#;

    fn real_testharness_source() -> String {
        let root = std::env::var_os("GENET_WPT_TESTS_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt/tests")
            });
        fs::read_to_string(root.join("resources/testharness.js")).expect("real WPT harness")
    }

    #[cfg(feature = "netfetch")]
    #[test]
    fn served_page_timers_start_at_test_entry_after_runtime_setup() {
        let clock = script_runtime_api::SharedClock::from_reader(0.0, || 0.0);
        let mut rt = Runtime::<script_engine_boa::BoaEngine>::with_clock(clock.clone())
            .expect("runtime");
        clock.skip(20_000.0);
        rt.load_testharness(&real_testharness_source()).expect("harness");
        let (_tx, rx) = std::sync::mpsc::channel();
        let completions = crate::net::ChannelCompletion::new(rx);
        let page = r#"<script>
          async_test(t => {
            const start = performance.now();
            t.step_timeout(() => {
              assert_greater_than_equal(performance.now() - start, 1000);
              t.done();
            }, 1000);
          }, 'a served timer receives its full delay');
        </script>"#;
        let results = unwrap_ran(run_parsed_with(
            &mut rt, page, &EmptyLoader, Some(&completions), StyleRoute::Livery,
        ));
        assert_eq!(results.len(), 1);
        assert!(results[0].passed(), "{results:?}");
    }

    #[test]
    fn long_metadata_preserves_authored_timer_delay_on_boa() {
        let results = unwrap_ran(run_test(
            &real_testharness_source(),
            LONG_TIMEOUT_PAGE,
            &EmptyLoader,
            None,
            None,
            None,
            Engine::Boa,
        ));
        assert_eq!(results.len(), 1, "one completed assertion: {results:?}");
        assert!(
            results[0].passed(),
            "unscaled eleven-second timer: {results:?}"
        );
    }

    #[test]
    fn nova_long_template_uses_fresh_harness_without_extending_normal_runs() {
        let mut template = NovaHarnessTemplate::new(&real_testharness_source()).expect("templates");
        let harness = real_testharness_source();
        let normal = LONG_TIMEOUT_PAGE.replace("<meta name=\"timeout\" content=\"long\">", "");
        for long in [true, false, true, false] {
            let outcome = if long {
                template.run_test(LONG_TIMEOUT_PAGE, &EmptyLoader, None, None, None)
            } else {
                run_test(
                    &harness,
                    &normal,
                    &EmptyLoader,
                    None,
                    None,
                    None,
                    Engine::Nova,
                )
            };
            if long {
                let results = unwrap_ran(outcome);
                assert_eq!(results.len(), 1, "one completed assertion: {results:?}");
                assert!(
                    results[0].passed(),
                    "unscaled eleven-second timer: {results:?}"
                );
            } else {
                match outcome {
                    HarnessOutcome::Stopped {
                        results,
                        reason: "harness-timeout",
                        ..
                    } => {
                        assert_eq!(results.len(), 1);
                        assert!(!results[0].passed());
                    },
                    _ => panic!("normal metadata must keep its original harness timeout"),
                }
            }
        }
    }

    #[test]
    fn livery_style_route_exposes_cssom_to_testharness() {
        let html = r#"<!doctype html>
<style>.card { --accent: #ff0000; color: var(--accent); }</style>
<div id="card" class="card"></div>
<script>
test(function() {
  var card = document.getElementById('card');
  var sheet = document.styleSheets[0];
  assert_true(document.styleSheets.length === 1, 'one author sheet');
  assert_true(sheet.cssRules.length === 1, 'one initial rule');
  assert_true(getComputedStyle(card).color === 'rgb(255, 0, 0)', 'initial color');
  assert_true(sheet.insertRule('.card { --accent: #0000ff; }', 1) === 1, 'insert index');
  assert_true(getComputedStyle(card).color === 'rgb(0, 0, 255)', 'mutated color');
  assert_true(getComputedStyle(card).getPropertyValue('--accent') === '#0000ff', 'custom value');
  sheet.deleteRule(1);
  assert_true(getComputedStyle(card).color === 'rgb(255, 0, 0)', 'deleted rule');
}, 'Livery CSSOM composes through the WPT harness');
</script>"#;
        let results = unwrap_ran(run_test_with_style(
            MINI_TESTHARNESS,
            html,
            &EmptyLoader,
            None,
            None,
            None,
            Engine::Boa,
            StyleRoute::Livery,
        ));
        assert_eq!(results.len(), 1, "one subtest: {results:?}");
        assert!(results[0].passed(), "Livery route should pass: {results:?}");
    }

    fn retained_animation_turn<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::with_clock(
            script_runtime_api::SharedClock::skipping(),
        )
        .expect("runtime");
        let render = RenderSession::new(&mut rt, StyleRoute::Livery, None).expect("render session");
        rt.parse_document_interleaved_with(
            "<div id='box' style='width:10px;height:10px'></div>",
            &HarnessParserLoader {
                inner: &EmptyLoader,
            },
            false,
        );
        let node = {
            let host = rt.host().borrow();
            let mut pending = vec![host.dom.document()];
            loop {
                let node = pending.pop().expect("box node");
                if host
                    .dom
                    .element_name(node)
                    .is_some_and(|name| name.local.as_str() == "div")
                {
                    break node;
                }
                pending.extend(host.dom.dom_children(node));
            }
        };
        render.turn(&mut rt, 0.0).expect("initial retained frame");
        assert_eq!(
            render.cssom.fragment_rect(node).expect("initial box")[2],
            10.0
        );
        rt.eval("var order=[]; requestAnimationFrame(function(){order.push('frame'); document.getElementById('box').style.width='40px'; Promise.resolve().then(function(){order.push('micro');}); requestAnimationFrame(function(){order.push('next');});}); var cancelled=requestAnimationFrame(function(){order.push('cancelled');}); cancelAnimationFrame(cancelled);").unwrap();
        assert!(rt.has_animation_frame_callbacks().unwrap());
        rt.run_timers(0, 16.0).unwrap();
        assert!(render.turn(&mut rt, 16.0).unwrap() > 0);
        assert_eq!(
            render
                .cssom
                .fragment_rect(node)
                .expect("mutated retained box")[2],
            40.0
        );
        let value = rt
            .eval("order.join(',') + ':' + getComputedStyle(document.getElementById('box')).width")
            .unwrap();
        assert_eq!(
            rt.engine_mut().value_to_string(&value).unwrap(),
            "frame,micro:40px"
        );
        assert!(rt.has_animation_frame_callbacks().unwrap());
        rt.run_timers(0, 32.0).unwrap();
        assert!(render.turn(&mut rt, 32.0).unwrap() > 0);
        assert!(!rt.has_animation_frame_callbacks().unwrap());
        let value = rt.eval("order.join(',')").unwrap();
        assert_eq!(
            rt.engine_mut().value_to_string(&value).unwrap(),
            "frame,micro,next"
        );
    }

    #[test]
    fn retained_animation_turn_on_boa() {
        retained_animation_turn::<script_engine_boa::BoaEngine>();
    }
    #[test]
    fn retained_animation_turn_on_nova() {
        retained_animation_turn::<script_engine_nova::NovaEngine>();
    }

    #[test]
    fn animationevent_types_survives_the_rendering_session() {
        let wpt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt");
        let testharness_js =
            fs::read_to_string(wpt.join("tests/resources/testharness.js")).expect("harness");
        let test_path = wpt.join("tests/css/css-animations/animationevent-types.html");
        let html = fs::read_to_string(&test_path).expect("test html");
        let base_dir = test_path.parent().unwrap().to_path_buf();
        let tests_root = wpt.join("tests");
        let loader = DiskLoader::new(base_dir.as_path(), tests_root.as_path());
        let outcome = run_test(
            &testharness_js,
            &html,
            &loader,
            None,
            None,
            None,
            Engine::Boa,
        );
        match outcome {
            HarnessOutcome::Ran(results) => {
                assert!(
                    !results.is_empty(),
                    "the animation events should reach testharness"
                );
            },
            HarnessOutcome::Stopped {
                results,
                reason: "harness-timeout",
                ..
            } => {
                assert_eq!(results.len(), 3, "expected animation results: {results:?}");
                assert!(results.iter().all(|result| result.status == 2));
            },
            HarnessOutcome::Threw(m) => panic!("threw instead of reporting: {m}"),
            HarnessOutcome::Stopped {
                results,
                reason,
                message,
            } => panic!("stopped as {reason} ({message:?}) with {results:?}"),
        }
    }

    #[test]
    fn test_driver_action_sequence_synthesizes_a_click() {
        let wpt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt");
        let testharness_js =
            fs::read_to_string(wpt.join("tests/resources/testharness.js")).expect("harness");
        let tests_root = wpt.join("tests");
        let base_dir = tests_root.join("dom");
        let loader = DiskLoader::new(base_dir.as_path(), tests_root.as_path());
        let html = r#"<!DOCTYPE html>
<script src="/resources/testdriver.js"></script>
<script src="/resources/testdriver-vendor.js"></script>
<div id="target" style="position:absolute;left:0;top:0;width:100px;height:100px"></div>
<script>
async_test(function(t) {
  var el = document.getElementById('target');
  el.addEventListener('click', t.step_func_done(function() {}));
  var actions = [{
    type: 'pointer', id: 'p1', parameters: { pointerType: 'mouse' },
    actions: [
      { type: 'pointerMove', duration: 0, origin: el, x: 0, y: 0 },
      { type: 'pointerDown', button: 0 },
      { type: 'pointerUp', button: 0 },
    ],
  }];
  window.test_driver_internal.action_sequence(actions).then(
    function() {},
    function(e) {
      t.step_func(function() {
        assert_unreached('action_sequence rejected: ' + (e && e.message));
      })();
    });
}, 'a synthesized click reaches the element listener');
</script>"#;
        let results = unwrap_ran(run_test(
            &testharness_js,
            html,
            &loader,
            None,
            None,
            None,
            Engine::Boa,
        ));
        assert_eq!(results.len(), 1, "one subtest: {results:?}");
        assert!(
            results[0].passed(),
            "the synthesized click should complete the async_test: {results:?}"
        );
    }

    #[test]
    fn test_driver_chained_keys_finish_before_virtual_timeout() {
        let tests = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt/tests");
        let harness = fs::read_to_string(tests.join("resources/testharness.js")).unwrap();
        let loader = DiskLoader::new(&tests, &tests);
        let html = r#"<!DOCTYPE html>
<script src="/resources/testdriver.js"></script>
<script src="/resources/testdriver-vendor.js"></script>
<input id="a"><button id="b">next</button>
<script>
promise_test(async () => {
  const a = document.getElementById('a'), seen = [];
  document.addEventListener('keydown', e => seen.push([e.target.id,e.key,e.shiftKey,e.isTrusted].join(':')));
  await test_driver.send_keys(a, '\uE008x');
  await test_driver.send_keys(a, '\uE004');
  assert_array_equals(seen, ['a:Shift:true:true','a:x:true:true','a:Tab:false:true']);
  assert_equals(document.activeElement.id, 'b');
}, 'modifier release and Tab in separate transactions');
</script>"#;
        let results = unwrap_ran(run_test(&harness, html, &loader, None, None, None, Engine::Boa));
        assert_eq!(results.len(), 1);
        assert!(results[0].passed(), "{results:?}");
    }

    #[test]
    fn test_driver_bless_clicks_the_inserted_button() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt/tests");
        let harness = fs::read_to_string(root.join("resources/testharness.js")).expect("harness");
        let loader = DiskLoader::new(&root, &root);
        let html = r#"<!doctype html><body>
<script src="/resources/testdriver.js"></script>
<script src="/resources/testdriver-vendor.js"></script>
<script>
promise_test(async function() {
  assert_equals(await test_driver.bless('click a new button', function() { return 17; }), 17);
}, 'clicking the freshly appended button runs the callback');
</script>"#;
        let results = unwrap_ran(run_test(
            &harness,
            html,
            &loader,
            None,
            None,
            None,
            Engine::Boa,
        ));
        assert_eq!(results.len(), 1, "{results:?}");
        assert!(results[0].passed(), "{results:?}");
    }

    #[test]
    fn test_driver_get_computed_label_reads_the_projection() {
        let wpt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt");
        let testharness_js =
            fs::read_to_string(wpt.join("tests/resources/testharness.js")).expect("harness");
        let tests_root = wpt.join("tests");
        let base_dir = tests_root.join("accname");
        let loader = DiskLoader::new(base_dir.as_path(), tests_root.as_path());
        let html = r#"<!DOCTYPE html>
<script src="/resources/testdriver.js"></script>
<script src="/resources/testdriver-vendor.js"></script>
<button id="labelled" aria-label="Known name">ignored</button>
<button id="content">Save <span>draft</span></button>
<div id="hidden" style="display:none" aria-label="Hidden name"></div>
<script>
function label(id) {
  return test_driver.get_computed_label(document.getElementById(id));
}
promise_test(async () => {
  assert_equals(await label('labelled'), 'Known name');
}, 'aria-label');
promise_test(async () => {
  assert_equals(await label('content'), 'Save draft');
}, 'name from content');
promise_test(async () => {
  assert_equals(await label('labelled'), 'Wrong name');
}, 'wrong expectation');
promise_test(async () => {
  let message = 'resolved';
  try { await label('hidden'); } catch (e) { message = String(e && e.message); }
  assert_equals(message, 'element not in accessibility projection');
}, 'absent element');
</script>"#;
        let results = unwrap_ran(run_test(
            &testharness_js,
            html,
            &loader,
            None,
            None,
            None,
            Engine::Boa,
        ));
        let outcome = |name: &str| {
            results
                .iter()
                .find(|r| r.name == name)
                .unwrap_or_else(|| panic!("no subtest {name}: {results:?}"))
        };
        assert!(outcome("aria-label").passed(), "{results:?}");
        assert!(outcome("name from content").passed(), "{results:?}");
        assert!(outcome("absent element").passed(), "{results:?}");
        let wrong = outcome("wrong expectation");
        assert!(
            !wrong.passed(),
            "a wrong expected name must fail: {wrong:?}"
        );
        assert!(
            format!("{wrong:?}").contains("Known name"),
            "it fails on the name, not on the hook: {wrong:?}"
        );
    }

    #[test]
    fn a_touch_action_produces_a_touchevent_whose_cancelable_respects_passive() {
        let wpt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt");
        let testharness_js =
            fs::read_to_string(wpt.join("tests/resources/testharness.js")).expect("harness");
        let tests_root = wpt.join("tests");
        let base_dir = tests_root.join("dom");
        let loader = DiskLoader::new(base_dir.as_path(), tests_root.as_path());
        let page = |passive: bool| {
            format!(
                r#"<!DOCTYPE html>
<script src="/resources/testdriver.js"></script>
<script src="/resources/testdriver-actions.js"></script>
<script src="/resources/testdriver-vendor.js"></script>
<div id="t" style="position:absolute;left:0;top:0;width:200px;height:200px"></div>
<script>
async_test(function(t) {{
  var el = document.getElementById('t');
  el.addEventListener('touchstart', t.step_func_done(function(e) {{
    assert_true(e instanceof TouchEvent, 'a real TouchEvent');
    assert_equals(e.cancelable, {expected}, 'cancelable follows the non-passive rule');
    assert_equals(e.changedTouches.length, 1, 'carries the touch point');
  }}), {{ passive: {passive} }});
  new test_driver.Actions()
    .addPointer('finger', 'touch')
    .pointerMove(0, 0, {{ origin: el }})
    .pointerDown()
    .pointerUp()
    .send();
}}, 'touchstart cancelable with passive={passive}');
</script>"#,
                passive = passive,
                expected = !passive,
            )
        };
        for passive in [false, true] {
            let results = unwrap_ran(run_test(
                &testharness_js,
                &page(passive),
                &loader,
                None,
                None,
                None,
                Engine::Boa,
            ));
            assert_eq!(
                results.len(),
                1,
                "passive={passive}: one subtest: {results:?}"
            );
            assert!(results[0].passed(), "passive={passive}: {:?}", results[0]);
        }
    }

    fn unwrap_ran(outcome: HarnessOutcome) -> Vec<TestResult> {
        match outcome {
            HarnessOutcome::Ran(results) => results,
            HarnessOutcome::Threw(message) => panic!("harness threw: {message}"),
            HarnessOutcome::Stopped {
                results,
                reason,
                message,
            } => panic!("stopped as {reason} ({message:?}) with {results:?}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn nova_harness_template_reuses_loaded_harness_without_result_leak() {
        let mut template = NovaHarnessTemplate::new(MINI_TESTHARNESS).expect("template");
        let loader = EmptyLoader;

        let first = unwrap_ran(template.run_test(
            r#"<script>test(function(){ assert_true(true); }, "first");</script>"#,
            &loader,
            Some("file:///first.html"),
            None,
            None,
        ));
        let second = unwrap_ran(template.run_test(
            r#"<script>test(function(){ assert_true(true); }, "second");</script>"#,
            &loader,
            Some("file:///second.html"),
            None,
            None,
        ));

        assert_eq!(first.len(), 1, "{first:?}");
        assert_eq!(first[0].name, "first");
        assert!(first[0].passed(), "{first:?}");
        assert_eq!(second.len(), 1, "{second:?}");
        assert_eq!(second[0].name, "second");
        assert!(second[0].passed(), "{second:?}");
    }
}

pub fn bench(tests_root: &str) {
    use std::time::Instant;
    use script_engine_boa::BoaEngine;
    let root = Path::new(tests_root);
    let testharness_js = match fs::read_to_string(root.join("resources/testharness.js")) {
        Ok(s) => s,
        Err(_) => {
            eprintln!("bench: testharness.js not found under {tests_root}/resources");
            std::process::exit(2);
        },
    };
    let n = 50;

    let t = Instant::now();
    for _ in 0..n {
        let _rt = Runtime::<BoaEngine>::new().expect("new");
    }
    let new_ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;

    let t = Instant::now();
    for _ in 0..n {
        let mut rt = Runtime::<BoaEngine>::new().expect("new");
        rt.eval(&testharness_js).expect("harness eval");
    }
    let new_harness_ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;

    let html = "<!doctype html><script src=/resources/testharness.js></script>\
                <script>test(function(){ assert_true(true); }, 'x');</script>";
    let loader = DiskLoader::new(root, root);
    let t = Instant::now();
    for _ in 0..n {
        let _ = run_test(
            &testharness_js,
            html,
            &loader,
            None,
            None,
            None,
            Engine::Boa,
        );
    }
    let run_ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;

    let mut rt = Runtime::<BoaEngine>::new().expect("new");
    let r1 = rt.run_testharness(
        &testharness_js,
        "test(function(){ assert_true(true); }, 'a');",
    );
    let r2 = rt.run_testharness(
        &testharness_js,
        "test(function(){ assert_true(true); }, 'b');",
    );
    let leak = match (&r1, &r2) {
        (Ok(a), Ok(b)) => format!(
            "run1={} subtests, run2={} subtests (want 1 and 1; >1 = leak)",
            a.len(),
            b.len()
        ),
        _ => "a run errored".to_string(),
    };

    println!("bench (Boa, {n} iters, ms/iter):");
    println!("  (a) Runtime::new()                  {new_ms:8.2}");
    println!(
        "  (b) new() + eval(testharness.js)    {new_harness_ms:8.2}  (harness eval = {:.2})",
        new_harness_ms - new_ms
    );
    println!("  (c) full run_test (trivial test)    {run_ms:8.2}");
    println!("  (d) reuse isolation: {leak}");
    println!(
        "\nFinding: the dominant per-test cost is the harness eval (~{:.0} ms), not\n\
         Runtime::new() (~{:.0} ms). Reusing a Runtime across tests LEAKS — testharness's\n\
         `tests` singleton accumulates across re-evals (see (d)) — so realm-reuse is\n\
         incorrect without a reset. Correct amortization needs a post-(harness-eval)\n\
         snapshot cloned per test (a fresh `tests` each time): the GcAgent::clone path.",
        new_harness_ms - new_ms,
        new_ms,
    );
}
