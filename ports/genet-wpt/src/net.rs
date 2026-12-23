use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use process_wrap::std::{ChildWrapper, CommandWrap};

use script_runtime_api::{
    FetchHandler, FetchOutcome, FetchRequest, ScriptResourceLoader, WebSocketHandler,
    WebSocketRequest,
};

use crate::harness::ScriptSrcLoader;

fn worker_jobs() -> std::sync::mpsc::Sender<Job> {
    static WORKER: OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<Job>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Job>();
            std::thread::spawn(move || worker_loop(rx));
            std::sync::Mutex::new(tx)
        })
        .lock()
        .expect("worker job sender")
        .clone()
}

fn worker_loop(rx: std::sync::mpsc::Receiver<Job>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("worker tokio runtime");
    rt.block_on(async move {
        let mut handles: std::collections::HashMap<u64, tokio::task::AbortHandle> =
            std::collections::HashMap::new();
        let mut pulls: std::collections::HashMap<u64, tokio::sync::mpsc::UnboundedSender<()>> =
            std::collections::HashMap::new();
        let mut sockets: std::collections::HashMap<u64, tokio::sync::mpsc::UnboundedSender<WsCmd>> =
            std::collections::HashMap::new();
        let mut rx = Some(rx);
        loop {
            let owned = rx.take().unwrap();
            let (owned, job) = tokio::task::spawn_blocking(move || {
                let j = owned.recv();
                (owned, j)
            })
            .await
            .expect("worker recv join");
            rx = Some(owned);
            match job {
                Ok(Job::Get(url, reply)) => {
                    tokio::spawn(async move {
                        let _ = reply.send(do_get(&url).await);
                    });
                },
                Ok(Job::GetDocument(url, options, reply)) => {
                    tokio::spawn(async move {
                        let _ = reply.send(do_get_document(&url, options).await);
                    });
                },
                Ok(Job::Fetch(key, id, req, destination, reply)) => {
                    let (pull_tx, pull_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
                    pulls.insert(id, pull_tx);
                    let h = tokio::spawn(run_fetch_streaming(id, req, destination, reply, pull_rx))
                        .abort_handle();
                    handles.insert(key, h);
                },
                Ok(Job::Pull(id)) => {
                    if let Some(tx) = pulls.get(&id) {
                        if tx.send(()).is_err() {
                            pulls.remove(&id);
                        }
                    }
                },
                Ok(Job::WsConnect(id, req, reply)) => {
                    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<WsCmd>();
                    sockets.insert(id, tx);
                    tokio::spawn(run_websocket(id, req, reply, rx));
                },
                Ok(Job::WsCommand(id, cmd)) => {
                    if let Some(tx) = sockets.get(&id) {
                        if tx.send(cmd).is_err() {
                            sockets.remove(&id);
                        }
                    }
                },
                Ok(Job::Cancel(key)) => {
                    if let Some(h) = handles.remove(&key) {
                        h.abort();
                    }
                },
                Err(_) => break,
            }
            sweep_fetch_jobs(&mut handles, &mut pulls);
        }
    });
}

fn sweep_fetch_jobs(
    handles: &mut std::collections::HashMap<u64, tokio::task::AbortHandle>,
    pulls: &mut std::collections::HashMap<u64, tokio::sync::mpsc::UnboundedSender<()>>,
) {
    handles.retain(|_, handle| !handle.is_finished());
    pulls.retain(|_, sender| !sender.is_closed());
}

fn shared_cache() -> std::sync::Arc<netfetcher::InMemoryHttpCache> {
    static CACHE: std::sync::OnceLock<std::sync::Arc<netfetcher::InMemoryHttpCache>> =
        std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| std::sync::Arc::new(netfetcher::InMemoryHttpCache::new()))
        .clone()
}

fn shared_cookies() -> std::sync::Arc<netfetcher::InMemoryCookieJar> {
    static JAR: std::sync::OnceLock<std::sync::Arc<netfetcher::InMemoryCookieJar>> =
        std::sync::OnceLock::new();
    JAR.get_or_init(|| std::sync::Arc::new(netfetcher::InMemoryCookieJar::default()))
        .clone()
}

struct SharedJar(std::sync::Arc<netfetcher::InMemoryCookieJar>);
impl netfetcher::CookieStore for SharedJar {
    fn cookies_for(&self, url: &url::Url, ctx: netfetcher::SameSiteContext) -> Vec<String> {
        self.0.cookies_for(url, ctx)
    }
    fn set_cookie(&self, url: &url::Url, header: &str) {
        self.0.set_cookie(url, header)
    }
}

static TRANSPORT: OnceLock<Arc<dyn netfetcher::Transport>> = OnceLock::new();

pub fn trust_wpt_ca(ca_pem: &Path) -> Result<(), String> {
    let engine = netfetcher::wire::hyper::HttpTransport::webpki_with_extra_roots(ca_pem, true)?;
    TRANSPORT
        .set(Arc::new(netfetcher::WireTransport::new(Arc::new(engine))))
        .map_err(|_| "the runner's transport was already set".to_owned())
}

fn base_context() -> netfetcher::FetchContext {
    let mut cx = netfetcher::FetchContext::permissive();
    if let Some(transport) = TRANSPORT.get() {
        cx.transport = transport.clone();
    }
    #[cfg(all(test, feature = "webgl-tests"))]
    crate::webgl_census::served::restrict(&mut cx);
    cx
}

fn fetch_context() -> netfetcher::FetchContext {
    let mut cx = base_context();
    cx.cache = shared_cache();
    cx.cookies = Box::new(SharedJar(shared_cookies()));
    cx
}

static PAGE_ORIGIN: std::sync::RwLock<Option<url::Origin>> = std::sync::RwLock::new(None);

pub fn set_page_origin(origin_str: &str) {
    if let Ok(u) = url::Url::parse(origin_str) {
        *PAGE_ORIGIN.write().expect("page origin") = Some(u.origin());
    }
}

fn page_origin() -> Option<url::Origin> {
    PAGE_ORIGIN.read().expect("page origin").clone()
}

const SYNC_FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

fn next_key() -> u64 {
    static KEY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    KEY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

pub fn http_get(url: &str) -> Option<String> {
    request_get(url)?.recv().ok().flatten()
}

fn request_get(url: &str) -> Option<std::sync::mpsc::Receiver<Option<String>>> {
    let (tx, rx) = std::sync::mpsc::channel();
    worker_jobs().send(Job::Get(url.to_owned(), tx)).ok()?;
    Some(rx)
}

#[derive(Clone, Debug)]
pub struct LoadedHtmlDocument {
    pub document: genet_scripted_dom::html_encoding::DecodedHtmlDocument,
    pub final_url: String,
    pub headers: Vec<(String, String)>,
}
pub fn http_get_document(
    url: &str,
    options: script_runtime_api::HtmlDecodeOptions,
) -> Option<LoadedHtmlDocument> {
    let (tx, rx) = std::sync::mpsc::channel();
    worker_jobs()
        .send(Job::GetDocument(url.to_owned(), options, tx))
        .ok()?;
    rx.recv().ok().flatten()
}
async fn do_get_document(
    url: &str,
    options: script_runtime_api::HtmlDecodeOptions,
) -> Option<LoadedHtmlDocument> {
    let req = netfetcher::Request::get(url::Url::parse(url).ok()?);
    let cx = base_context();
    let response = netfetcher::fetch(req, &cx).await;
    if response.is_network_error()
        || response.status < 200
        || response.status >= 300
        || matches!(response.status, 204 | 205)
    {
        return None;
    }
    let final_url = response
        .url_list
        .last()
        .map(ToString::to_string)
        .unwrap_or_else(|| url.to_owned());
    let content_type = response
        .headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.clone());
    let headers = response.headers.clone();
    let bytes = response.bytes().await.ok()?;
    Some(LoadedHtmlDocument {
        headers,
        document: genet_scripted_dom::html_encoding::decode_html_document(
            &bytes,
            content_type.as_deref(),
            options,
        ),
        final_url,
    })
}
async fn do_get(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let req = netfetcher::Request::get(u);
    let cx = base_context();
    let resp = netfetcher::fetch(req, &cx).await;
    if resp.is_network_error() || resp.status < 200 || resp.status >= 300 {
        return None;
    }
    resp.bytes()
        .await
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a Teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Entity",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        _ => "",
    }
}

fn map_response_type(t: netfetcher::ResponseType) -> String {
    match t {
        netfetcher::ResponseType::Basic => "basic",
        netfetcher::ResponseType::Cors => "cors",
        netfetcher::ResponseType::Opaque => "opaque",
        netfetcher::ResponseType::OpaqueRedirect => "opaqueredirect",
        netfetcher::ResponseType::Error => "error",
    }
    .to_owned()
}

async fn run_fetch_streaming(
    id: u64,
    req: FetchRequest,
    destination: netfetcher::Destination,
    reply: std::sync::mpsc::Sender<FetchEvent>,
    mut pull_rx: tokio::sync::mpsc::UnboundedReceiver<()>,
) {
    let Ok(url) = url::Url::parse(&req.url) else {
        let _ = reply.send(FetchEvent::Fail(id, "Failed to fetch".to_string()));
        return;
    };
    let mut request = netfetcher::Request::get(url);
    request.method = match req.method.as_str() {
        "GET" => netfetcher::Method::Get,
        "HEAD" => netfetcher::Method::Head,
        "POST" => netfetcher::Method::Post,
        "PUT" => netfetcher::Method::Put,
        "DELETE" => netfetcher::Method::Delete,
        "PATCH" => netfetcher::Method::Patch,
        "OPTIONS" => netfetcher::Method::Options,
        other => netfetcher::Method::Other(other.to_string()),
    };
    request.headers = req.headers;
    request.body = req.body.map(bytes::Bytes::from);
    request.cache = match req.cache.as_str() {
        "no-store" => netfetcher::CacheMode::NoStore,
        "reload" => netfetcher::CacheMode::Reload,
        "no-cache" => netfetcher::CacheMode::NoCache,
        "force-cache" => netfetcher::CacheMode::ForceCache,
        "only-if-cached" => netfetcher::CacheMode::OnlyIfCached,
        _ => netfetcher::CacheMode::Default,
    };
    request.redirect = match req.redirect.as_str() {
        "error" => netfetcher::RedirectMode::Error,
        "manual" => netfetcher::RedirectMode::Manual,
        _ => netfetcher::RedirectMode::Follow,
    };
    request.mode = match req.mode.as_str() {
        "no-cors" => netfetcher::RequestMode::NoCors,
        "same-origin" => netfetcher::RequestMode::SameOrigin,
        "navigate" => netfetcher::RequestMode::Navigate,
        _ => netfetcher::RequestMode::Cors,
    };
    request.referrer = (!req.referrer.is_empty())
        .then(|| url::Url::parse(&req.referrer).ok())
        .flatten();
    request.destination = destination;
    request.origin = if destination == netfetcher::Destination::Iframe {
        Some(
            request
                .referrer
                .as_ref()
                .map(url::Url::origin)
                .unwrap_or_else(url::Origin::new_opaque),
        )
    } else {
        page_origin()
    };
    request.referrer_policy = match req.referrer_policy.as_str() {
        "no-referrer" => netfetcher::ReferrerPolicy::NoReferrer,
        "no-referrer-when-downgrade" => netfetcher::ReferrerPolicy::NoReferrerWhenDowngrade,
        "same-origin" => netfetcher::ReferrerPolicy::SameOrigin,
        "origin" => netfetcher::ReferrerPolicy::Origin,
        "strict-origin" => netfetcher::ReferrerPolicy::StrictOrigin,
        "origin-when-cross-origin" => netfetcher::ReferrerPolicy::OriginWhenCrossOrigin,
        "strict-origin-when-cross-origin" => {
            netfetcher::ReferrerPolicy::StrictOriginWhenCrossOrigin
        },
        "unsafe-url" => netfetcher::ReferrerPolicy::UnsafeUrl,
        _ => netfetcher::ReferrerPolicy::Empty,
    };
    request.credentials = match req.credentials.as_str() {
        "omit" => netfetcher::Credentials::Omit,
        "include" => netfetcher::Credentials::Include,
        _ => netfetcher::Credentials::SameOrigin,
    };
    request.integrity = req.integrity.clone();
    request.upgrade_insecure_requests = req.upgrade_insecure_requests;
    request.block_all_mixed_content = req.block_all_mixed_content;

    let cx = fetch_context();
    let mut resp = netfetcher::fetch(request, &cx).await;
    if resp.is_network_error() {
        let _ = reply.send(FetchEvent::Fail(id, "Failed to fetch".to_string()));
        return;
    }
    let meta = FetchOutcome {
        network_error: false,
        status: resp.status,
        status_text: reason_phrase(resp.status).to_string(),
        response_type: map_response_type(resp.response_type),
        url: resp
            .url_list
            .last()
            .map(|u| u.to_string())
            .unwrap_or_default(),
        redirected: resp.url_list.len() > 1,
        headers: resp.headers.clone(),
        body: vec![],
    };
    if reply.send(FetchEvent::StartStream(id, meta)).is_err() {
        return;
    }
    while pull_rx.recv().await.is_some() {
        match resp.body.next_chunk().await {
            Some(Ok(bytes)) => {
                if reply.send(FetchEvent::Chunk(id, bytes.to_vec())).is_err() {
                    return;
                }
            },
            Some(Err(_)) => {
                let _ = reply.send(FetchEvent::Error(id));
                return;
            },
            None => {
                let _ = reply.send(FetchEvent::Close(id));
                return;
            },
        }
    }
}

async fn run_websocket(
    id: u64,
    req: WebSocketRequest,
    reply: std::sync::mpsc::Sender<FetchEvent>,
    mut cmds: tokio::sync::mpsc::UnboundedReceiver<WsCmd>,
) {
    let Ok(url) = url::Url::parse(&req.url) else {
        let _ = reply.send(FetchEvent::WsError(id));
        return;
    };
    let mut request = netfetcher::WsRequest::new(url).with_protocols(req.protocols);
    if let Some(origin) = page_origin().or_else(|| {
        url::Url::parse(&req.origin)
            .ok()
            .map(|u| u.origin())
            .filter(|o| o.is_tuple())
    }) {
        request.secure_context = origin.ascii_serialization().starts_with("https://");
        request = request.with_origin(origin);
    }

    let cx = fetch_context();
    let mut socket = match netfetcher::connect_websocket(request, &cx).await {
        Ok(s) => s,
        Err(e) => {
            let _ = e;
            let _ = reply.send(FetchEvent::WsError(id));
            return;
        },
    };
    if reply
        .send(FetchEvent::WsOpen(
            id,
            socket.protocol().to_owned(),
            socket.extensions().to_owned(),
        ))
        .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            cmd = cmds.recv() => match cmd {
                Some(WsCmd::Text(text)) => {
                    let n = text.len() as u64;
                    if socket.send(netfetcher::WsMessage::Text(text)).await.is_err() {
                        let _ = reply.send(FetchEvent::WsError(id));
                        return;
                    }
                    if reply.send(FetchEvent::WsFlushed(id, n)).is_err() { return; }
                },
                Some(WsCmd::Binary(data)) => {
                    let n = data.len() as u64;
                    if socket.send(netfetcher::WsMessage::Binary(data)).await.is_err() {
                        let _ = reply.send(FetchEvent::WsError(id));
                        return;
                    }
                    if reply.send(FetchEvent::WsFlushed(id, n)).is_err() { return; }
                },
                Some(WsCmd::Close(code, reason)) => {
                    if socket.close(code.map(|c| (c, reason))).await.is_err() {
                        let _ = reply.send(FetchEvent::WsClose(
                            id,
                            netfetcher::WsClose::ABNORMAL,
                            String::new(),
                            false,
                        ));
                        return;
                    }
                },
                None => return,
            },
            incoming = socket.recv() => match incoming {
                Ok(Some(netfetcher::WsIncoming::Message(m))) => {
                    let event = match m {
                        netfetcher::WsMessage::Text(t) => FetchEvent::WsText(id, t),
                        netfetcher::WsMessage::Binary(b) => FetchEvent::WsBinary(id, b),
                        _ => continue,
                    };
                    if reply.send(event).is_err() { return; }
                },
                Ok(Some(netfetcher::WsIncoming::Close(c))) => {
                    let _ = reply.send(FetchEvent::WsClose(id, c.code, c.reason, c.clean));
                    return;
                },
                Ok(None) | Err(_) => {
                    let _ = reply.send(FetchEvent::WsError(id));
                    return;
                },
            },
        }
    }
}

pub enum Job {
    Get(String, std::sync::mpsc::Sender<Option<String>>),
    GetDocument(
        String,
        script_runtime_api::HtmlDecodeOptions,
        std::sync::mpsc::Sender<Option<LoadedHtmlDocument>>,
    ),
    Fetch(
        u64,
        u64,
        FetchRequest,
        netfetcher::Destination,
        std::sync::mpsc::Sender<FetchEvent>,
    ),
    Pull(u64),
    Cancel(u64),
    WsConnect(u64, WebSocketRequest, std::sync::mpsc::Sender<FetchEvent>),
    WsCommand(u64, WsCmd),
}

pub enum WsCmd {
    Text(String),
    Binary(Vec<u8>),
    Close(Option<u16>, String),
}

pub enum FetchEvent {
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

pub struct NetFetchHandler {
    reply: std::sync::mpsc::Sender<FetchEvent>,
    keys: std::cell::RefCell<std::collections::HashMap<u64, u64>>,
}

impl NetFetchHandler {
    pub fn new(reply: std::sync::mpsc::Sender<FetchEvent>) -> Self {
        Self {
            reply,
            keys: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }
}

impl FetchHandler for NetFetchHandler {
    fn start(&self, id: u64, request: FetchRequest) -> Option<FetchOutcome> {
        let key = next_key();
        self.keys.borrow_mut().insert(id, key);
        let _ = worker_jobs().send(Job::Fetch(
            key,
            id,
            request,
            netfetcher::Destination::None,
            self.reply.clone(),
        ));
        None
    }
    fn cancel(&self, id: u64) {
        if let Some(key) = self.keys.borrow_mut().remove(&id) {
            let _ = worker_jobs().send(Job::Cancel(key));
        }
    }
    fn fetch_blocking(&self, request: FetchRequest) -> FetchOutcome {
        fetch_blocking_with_destination(request, netfetcher::Destination::None)
    }
    fn fetch_iframe(&self, request: FetchRequest) -> Option<FetchOutcome> {
        Some(fetch_blocking_with_destination(
            request,
            netfetcher::Destination::Iframe,
        ))
    }
    fn request_chunk(&self, id: u64) {
        let _ = worker_jobs().send(Job::Pull(id));
    }
}

fn fetch_blocking_with_destination(
    request: FetchRequest,
    destination: netfetcher::Destination,
) -> FetchOutcome {
    let key = next_key();
    let id = key | (1u64 << 40);
    let (tx, rx) = std::sync::mpsc::channel::<FetchEvent>();
    if worker_jobs()
        .send(Job::Fetch(key, id, request, destination, tx))
        .is_err()
    {
        return FetchOutcome::network_error();
    }
    let deadline = std::time::Instant::now() + SYNC_FETCH_TIMEOUT;
    let mut out: Option<FetchOutcome> = None;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            let _ = worker_jobs().send(Job::Cancel(key));
            return FetchOutcome::network_error();
        }
        match rx.recv_timeout(left) {
            Ok(FetchEvent::StartStream(_, meta)) => {
                out = Some(meta);
                let _ = worker_jobs().send(Job::Pull(id));
            },
            Ok(FetchEvent::Chunk(_, bytes)) => {
                if let Some(o) = out.as_mut() {
                    o.body.extend_from_slice(&bytes);
                }
                let _ = worker_jobs().send(Job::Pull(id));
            },
            Ok(FetchEvent::Close(_)) => {
                return out.unwrap_or_else(FetchOutcome::network_error);
            },
            Ok(_) | Err(_) => {
                let _ = worker_jobs().send(Job::Cancel(key));
                return FetchOutcome::network_error();
            },
        }
    }
}

impl Drop for NetFetchHandler {
    fn drop(&mut self) {
        for key in self.keys.borrow().values() {
            let _ = worker_jobs().send(Job::Cancel(*key));
        }
    }
}

pub struct NetWebSocketHandler {
    reply: std::sync::mpsc::Sender<FetchEvent>,
    live: std::cell::RefCell<Vec<u64>>,
}

impl NetWebSocketHandler {
    pub fn new(reply: std::sync::mpsc::Sender<FetchEvent>) -> Self {
        Self {
            reply,
            live: std::cell::RefCell::new(Vec::new()),
        }
    }
}

impl WebSocketHandler for NetWebSocketHandler {
    fn connect(&self, id: u64, request: WebSocketRequest) {
        self.live.borrow_mut().push(id);
        let _ = worker_jobs().send(Job::WsConnect(id, request, self.reply.clone()));
    }
    fn send_text(&self, id: u64, text: String) {
        let _ = worker_jobs().send(Job::WsCommand(id, WsCmd::Text(text)));
    }
    fn send_binary(&self, id: u64, data: Vec<u8>) {
        let _ = worker_jobs().send(Job::WsCommand(id, WsCmd::Binary(data)));
    }
    fn close(&self, id: u64, code: Option<u16>, reason: String) {
        let _ = worker_jobs().send(Job::WsCommand(id, WsCmd::Close(code, reason)));
    }
}

impl Drop for NetWebSocketHandler {
    fn drop(&mut self) {
        for id in self.live.borrow().iter() {
            let _ = worker_jobs().send(Job::WsCommand(
                *id,
                WsCmd::Close(Some(1001), "going away".to_owned()),
            ));
        }
    }
}

pub struct ChannelCompletion {
    rx: std::sync::mpsc::Receiver<FetchEvent>,
}

impl ChannelCompletion {
    pub fn new(rx: std::sync::mpsc::Receiver<FetchEvent>) -> Self {
        Self { rx }
    }
}

impl crate::harness::CompletionSource for ChannelCompletion {
    fn drain(&self, apply: &mut dyn FnMut(crate::harness::FetchCompletion)) -> usize {
        let mut n = 0;
        while let Ok(ev) = self.rx.try_recv() {
            apply(to_completion(ev));
            n += 1;
        }
        n
    }
    fn wait(
        &self,
        timeout: std::time::Duration,
        apply: &mut dyn FnMut(crate::harness::FetchCompletion),
    ) -> usize {
        match self.rx.recv_timeout(timeout) {
            Ok(ev) => {
                apply(to_completion(ev));
                1
            },
            Err(_) => 0,
        }
    }
}

fn to_completion(ev: FetchEvent) -> crate::harness::FetchCompletion {
    match ev {
        FetchEvent::StartStream(id, o) => crate::harness::FetchCompletion::StartStream(id, o),
        FetchEvent::Chunk(id, b) => crate::harness::FetchCompletion::Chunk(id, b),
        FetchEvent::Close(id) => crate::harness::FetchCompletion::Close(id),
        FetchEvent::Error(id) => crate::harness::FetchCompletion::Error(id),
        FetchEvent::Fail(id, m) => crate::harness::FetchCompletion::Fail(id, m),
        FetchEvent::WsOpen(id, p, e) => crate::harness::FetchCompletion::WsOpen(id, p, e),
        FetchEvent::WsText(id, t) => crate::harness::FetchCompletion::WsText(id, t),
        FetchEvent::WsBinary(id, b) => crate::harness::FetchCompletion::WsBinary(id, b),
        FetchEvent::WsFlushed(id, n) => crate::harness::FetchCompletion::WsFlushed(id, n),
        FetchEvent::WsError(id) => crate::harness::FetchCompletion::WsError(id),
        FetchEvent::WsClose(id, c, r, clean) => {
            crate::harness::FetchCompletion::WsClose(id, c, r, clean)
        },
    }
}

pub struct ServerLoader {
    pub doc_url: String,
    pub headers: Vec<(String, String)>,
}

impl ScriptSrcLoader for ServerLoader {
    fn document_response_headers(&self) -> Vec<(String, String)> {
        self.headers.clone()
    }

    fn load_script(&self, src: &str) -> Option<String> {
        let base = url::Url::parse(&self.doc_url).ok()?;
        let abs = base.join(src).ok()?;
        http_get(abs.as_str())
    }

    fn stylesheet_route(&self) -> Option<Box<dyn script_runtime_api::ScriptResourceLoader>> {
        let route = crate::sheet_fetch::ServerSheets(self.doc_url.clone());
        Some(Box::new(route))
    }

    fn resource_route(&self) -> Option<Box<dyn ScriptResourceLoader>> {
        Some(Box::new(ServerClassicScripts))
    }
}

struct ServerClassicScripts;

impl ScriptResourceLoader for ServerClassicScripts {
    fn load(&self, _url: &str) -> Option<String> {
        None
    }

    fn load_classic_script(
        &self,
        url: &str,
        _charset: Option<&str>,
        integrity: Option<&str>,
    ) -> Option<String> {
        if integrity.is_some_and(|metadata| !metadata.trim().is_empty()) {
            return None;
        }
        http_get(url)
    }
}

pub struct ServerCtx {
    pub origin: String,
    https_origin: String,
    h2_origin: Option<String>,
    _spawned: Option<ServerHandle>,
}

const WPT_HTTPS_PORT: u16 = 8443;

fn https_origin_on(origin: &str, port: u16) -> String {
    let host = url::Url::parse(origin)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "web-platform.test".to_owned());
    format!("https://{host}:{port}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServeFlag {
    Plain,
    Https,
    H2,
}

fn serve_flag(test_rel: &str) -> ServeFlag {
    let path = test_rel.split(['?', '#']).next().unwrap_or(test_rel);
    let file = path.rsplit('/').next().unwrap_or(path);
    let mut flag = ServeFlag::Plain;
    for part in file.split('.').skip(1) {
        match part {
            "h2" => return ServeFlag::H2,
            "https" => flag = ServeFlag::Https,
            _ => {},
        }
    }
    flag
}

impl ServerCtx {
    pub fn connect(origin: String) -> Result<Self, String> {
        let origin = origin.trim_end_matches('/').to_owned();
        if http_get(&format!("{origin}/common/blank.html")).is_none() {
            return Err(format!(
                "no WPT server reachable at {origin} (is `wpt serve` up?)"
            ));
        }
        Ok(Self {
            https_origin: https_origin_on(&origin, WPT_HTTPS_PORT),
            h2_origin: None,
            origin,
            _spawned: None,
        })
    }

    pub fn with_secure_origins(mut self, https: Option<String>, h2: Option<String>) -> Self {
        if let Some(https) = https {
            self.https_origin = https.trim_end_matches('/').to_owned();
        }
        if let Some(h2) = h2 {
            self.h2_origin = Some(h2.trim_end_matches('/').to_owned());
        }
        self
    }

    pub fn spawn(tests_root: &Path) -> Result<Self, String> {
        let handle = ServerHandle::spawn(tests_root)?;
        let origin = handle.origin.clone();
        Ok(Self {
            https_origin: https_origin_on(&origin, WPT_HTTPS_PORT),
            h2_origin: None,
            origin,
            _spawned: Some(handle),
        })
    }

    pub fn origin_for(&self, test_rel: &str) -> &str {
        match serve_flag(test_rel) {
            ServeFlag::Plain => &self.origin,
            ServeFlag::Https => &self.https_origin,
            ServeFlag::H2 => self.h2_origin.as_deref().unwrap_or(&self.origin),
        }
    }

    pub fn doc_url(&self, test_rel: &str) -> String {
        format!(
            "{}/{}",
            self.origin_for(test_rel),
            test_rel.trim_start_matches('/')
        )
    }

    pub fn loader(&self, doc_url: &str, headers: Vec<(String, String)>) -> ServerLoader {
        ServerLoader {
            doc_url: doc_url.to_owned(),
            headers,
        }
    }
}

struct ServerProcess {
    child: Option<Box<dyn ChildWrapper>>,
    #[cfg(windows)]
    bound_ports: Option<std::sync::mpsc::Receiver<std::collections::BTreeSet<u16>>>,
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if let Err(error) = child.start_kill() {
            eprintln!("wpt serve: terminating the server tree: {error}");
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        #[cfg(unix)]
        let pgid = nix::unistd::Pid::from_raw(child.id() as i32);
        #[cfg(windows)]
        let ports = self.bound_ports.take();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = child.wait().map(|_| ());
            drop(child);
            #[cfg(windows)]
            let result = result.and_then(|()| wait_for_server_sockets(ports, deadline));
            #[cfg(unix)]
            let result = result.and_then(|()| wait_for_server_group(pgid, deadline));
            let _ = tx.send(result);
        });
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("wpt serve: waiting for shutdown: {error}"),
            Err(error) => {
                eprintln!("wpt serve: shutdown did not complete in five seconds: {error}")
            }
        }
    }
}

#[cfg(unix)]
fn wait_for_server_group(pgid: nix::unistd::Pid, deadline: Instant) -> std::io::Result<()> {
    loop {
        match nix::sys::signal::killpg(pgid, None) {
            Err(nix::errno::Errno::ESRCH) => return Ok(()),
            Err(error) => return Err(error.into()),
            Ok(()) if Instant::now() >= deadline => {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            Ok(()) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

#[cfg(windows)]
fn wait_for_server_sockets(
    ports: Option<std::sync::mpsc::Receiver<std::collections::BTreeSet<u16>>>,
    deadline: Instant,
) -> std::io::Result<()> {
    let Some(ports) = ports else { return Ok(()) };
    let ports = ports
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))?;
    for port in ports {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            if std::net::TcpStream::connect_timeout(&addr, remaining.min(Duration::from_millis(75)))
                .is_err()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}

pub struct ServerHandle {
    _process: ServerProcess,
    pub origin: String,
}

impl ServerHandle {
    fn command(tests_root: &Path) -> Command {
        let venv = std::env::var_os("GENET_WPT_VENV").map(std::path::PathBuf::from);
        let mut cmd = match &venv {
            Some(path) => {
                let python = if cfg!(windows) {
                    "Scripts/python.exe"
                } else {
                    "bin/python"
                };
                Command::new(path.join(python))
            }
            None => Command::new("python"),
        };
        cmd.arg("-u").arg("wpt");
        if let Some(path) = venv {
            cmd.arg("--venv").arg(path);
        }
        cmd.arg("serve").current_dir(tests_root);
        cmd
    }

    fn spawn(tests_root: &Path) -> Result<Self, String> {
        Self::start(Self::command(tests_root), Duration::from_secs(60))
    }

    fn start(mut cmd: Command, timeout: Duration) -> Result<Self, String> {
        cmd.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut cmd = CommandWrap::from(cmd);
        #[cfg(unix)]
        cmd.wrap(process_wrap::std::ProcessGroup::leader());
        #[cfg(windows)]
        cmd.wrap(process_wrap::std::JobObject)
            .wrap(process_wrap::std::KillOnDrop);
        let child = cmd
            .spawn()
            .map_err(|e| format!("starting wpt serve: {e}"))?;
        let mut process = ServerProcess {
            child: Some(child),
            #[cfg(windows)]
            bound_ports: None,
        };
        let child = process.child.as_mut().expect("newly spawned server");
        let stdout = child.stdout().take().ok_or("no stdout from wpt serve")?;
        let (first_http, rx) = std::sync::mpsc::channel();
        #[cfg(windows)]
        let bound_ports = {
            let (tx, rx) = std::sync::mpsc::channel();
            process.bound_ports = Some(rx);
            tx
        };
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            let mut first_http = Some(first_http);
            #[cfg(windows)]
            let mut ports = std::collections::BTreeSet::new();
            while reader.read_line(&mut line).is_ok_and(|len| len > 0) {
                if let Some((worker, port)) = bound_wpt_listener(&line) {
                    #[cfg(windows)]
                    ports.insert(port);
                    if worker == "http" {
                        if let Some(tx) = first_http.take() {
                            let _ = tx.send(port);
                        }
                    }
                }
                line.clear();
            }
            #[cfg(windows)]
            let _ = bound_ports.send(ports);
        });
        let deadline = Instant::now() + timeout;
        let port = rx
            .recv_timeout(timeout)
            .map_err(|e| format!("waiting for wpt serve HTTP announcement: {e}"))?;
        let mut config_url =
            url::Url::parse(&format!("http://web-platform.test:{port}/common/echo.py"))
                .expect("WPT listener URL");
        config_url
            .query_pairs_mut()
            .append_pair("content", "{{ports[http][0]}}")
            .append_pair("pipe", "sub");
        let config = get_before(config_url.as_str(), deadline).ok_or_else(|| {
            format!("WPT did not serve its HTTP port configuration at {config_url}")
        })?;
        let port: u16 = config
            .trim()
            .parse()
            .map_err(|_| format!("WPT returned an invalid primary HTTP port: {config:?}"))?;
        let origin = format!("http://web-platform.test:{port}");
        get_before(&format!("{origin}/common/blank.html"), deadline).ok_or_else(|| {
            format!("WPT primary origin {origin} did not become ready within {timeout:?}")
        })?;
        Ok(Self {
            _process: process,
            origin,
        })
    }
}

fn get_before(url: &str, deadline: Instant) -> Option<String> {
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if let Some(reply) = request_get(url) {
            if let Ok(Some(body)) = reply.recv_timeout(remaining) {
                return Some(body);
            }
        }
        std::thread::sleep(
            Duration::from_millis(100).min(deadline.saturating_duration_since(Instant::now())),
        );
    }
    None
}

fn bound_wpt_listener(line: &str) -> Option<(&str, u16)> {
    let (name, message) = line.split_once("] INFO - Starting ")?;
    if !message.contains(" server on ") {
        return None;
    }
    let (name, port) = name.rsplit_once(" on port ")?;
    let worker = name.split_whitespace().next_back()?;
    if !matches!(
        worker,
        "http"
            | "https"
            | "http-local"
            | "http-public"
            | "https-local"
            | "https-public"
            | "ws"
            | "wss"
            | "h2"
    ) {
        return None;
    }
    Some((worker, port.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn completed_fetch_jobs_release_pull_channels() {
        let (closed_tx, closed_rx) = tokio::sync::mpsc::unbounded_channel();
        drop(closed_rx);
        let (live_tx, mut live_rx) = tokio::sync::mpsc::unbounded_channel();
        let (stream_tx, mut stream_rx) = tokio::sync::mpsc::unbounded_channel();
        let completed = tokio::spawn(async {});
        let completed_handle = completed.abort_handle();
        completed.await.unwrap();
        let live = tokio::spawn(async move { stream_rx.recv().await });
        let mut handles =
            std::collections::HashMap::from([(1, completed_handle), (2, live.abort_handle())]);
        let mut pulls = std::collections::HashMap::from([(1, closed_tx), (2, live_tx)]);
        sweep_fetch_jobs(&mut handles, &mut pulls);
        assert!(!handles.contains_key(&1));
        assert!(handles.contains_key(&2));
        assert!(!pulls.contains_key(&1));
        pulls.get(&2).unwrap().send(()).unwrap();
        assert_eq!(live_rx.recv().await, Some(()));
        stream_tx.send(()).unwrap();
        live.await.unwrap();
    }

    #[test]
    #[ignore = "requires a configured WPT checkout, Python environment and unused test ports"]
    fn owned_wpt_server_releases_its_ports_on_success_and_failed_startup() {
        use std::io::Read;
        use std::net::TcpListener;

        let root = std::env::var_os("GENET_WPT_SERVER_TEST_ROOT").expect("WPT test root");
        let config =
            std::env::var_os("GENET_WPT_SERVER_TEST_CONFIG").expect("private WPT port config");
        let root = Path::new(&root);
        let config_json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
        let ports = |scheme: &str| -> Vec<u16> {
            config_json["ports"][scheme]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| u16::try_from(value.as_u64().expect("fixed private port")).unwrap())
                .collect()
        };
        let http = ports("http");
        let listeners: Vec<_> = http
            .iter()
            .copied()
            .chain(ports("https"))
            .map(|port| std::net::SocketAddr::from(([127, 0, 0, 1], port)))
            .collect();
        for reverse_logs in [true, false] {
            let mut command = ServerHandle::command(root);
            command.arg("--config").arg(&config);
            if reverse_logs {
                let mut relay = Command::new(command.get_program());
                relay
                    .current_dir(root)
                    .arg("-u")
                    .arg("-c")
                    .arg(
                        r#"
import subprocess, sys
primary, secondary = [f' http on port {p}]' for p in sys.argv[1:3]]
child = subprocess.Popen(sys.argv[3:], stdout=subprocess.PIPE, text=True)
held = None
seen_secondary = False
for line in child.stdout:
    if '] INFO - Starting ' in line:
        if primary in line and not seen_secondary:
            held = line
            continue
        if secondary in line:
            seen_secondary = True
    print(line, end='', flush=True)
    if seen_secondary and held:
        print(held, end='', flush=True)
        held = None
sys.exit(child.wait())
"#,
                    )
                    .arg(http[0].to_string())
                    .arg(http[1].to_string())
                    .arg(command.get_program())
                    .args(command.get_args());
                command = relay;
            }
            let handle = ServerHandle::start(command, Duration::from_secs(60)).unwrap();
            let observed = url::Url::parse(&handle.origin).unwrap().port().unwrap();
            assert_eq!(observed, http[0], "WPT configured primary HTTP origin");
            let deadline = Instant::now() + Duration::from_secs(10);
            for addr in &listeners {
                while std::net::TcpStream::connect_timeout(addr, Duration::from_millis(100))
                    .is_err()
                {
                    assert!(Instant::now() < deadline, "WPT never bound {addr}");
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            drop(handle);
            for addr in &listeners {
                assert!(
                    std::net::TcpStream::connect_timeout(addr, Duration::from_millis(100)).is_err(),
                    "WPT left {addr} open"
                );
            }
        }

        let witness = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let child_script = "import socket,sys,time; s=socket.socket(); s.bind(('127.0.0.1',0)); s.listen(); w=socket.create_connection(('127.0.0.1',int(sys.argv[1]))); w.sendall(str(s.getsockname()[1]).encode()); w.close(); time.sleep(60)";
        let python = ServerHandle::command(root).get_program().to_owned();
        let mut launcher = Command::new(python);
        launcher
            .arg("-c")
            .arg("import subprocess,sys; subprocess.Popen([sys.executable,'-c',*sys.argv[1:]])")
            .arg(child_script)
            .arg(witness.local_addr().unwrap().port().to_string());
        let start = Instant::now();
        let error = ServerHandle::start(launcher, Duration::from_secs(5))
            .err()
            .expect("missing announcement");
        assert!(error.contains("HTTP announcement"), "{error}");
        assert!(start.elapsed() < Duration::from_secs(12));
        witness.set_nonblocking(true).unwrap();
        let mut socket = witness.accept().expect("grandchild opened its port").0;
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut text = String::new();
        socket.read_to_string(&mut text).unwrap();
        let port: u16 = text.parse().unwrap();
        TcpListener::bind(("127.0.0.1", port)).expect("orphaned listener was released");
    }

    #[test]
    fn parses_the_primary_http_port_only() {
        let parse_http_port = |line: &str| bound_wpt_listener(line)
            .and_then(|(worker, port)| (worker == "http").then_some(port));
        assert_eq!(
            parse_http_port(
                "[2026-06-02 21:48:27,647 http on port 8000] INFO - Starting http server on http://web-platform.test:8000"
            ),
            Some(8000)
        );
        assert_eq!(
            parse_http_port("[ts http on port 8000] INFO - Starting https server on https://web-platform.test:8000"),
            Some(8000)
        );
        assert_eq!(
            parse_http_port("[ts https on port 8443] INFO - Starting https server on https://web-platform.test:8443"),
            None
        );
        assert_eq!(
            parse_http_port("[ts http-local on port 62276] INFO - ..."),
            None
        );
        assert_eq!(
            parse_http_port("[ts http-public on port 62277] INFO - ..."),
            None
        );
        assert_eq!(parse_http_port("[ts h2 on port 9000] INFO - ..."), None);
        assert_eq!(parse_http_port("[ts ws on port 62280] INFO - ..."), None);
        assert_eq!(
            parse_http_port("[ts http on port 8000] CRITICAL - Socket error on port 8000"),
            None
        );
        assert_eq!(parse_http_port("INFO:root:Status of subprocess ..."), None);
    }

    #[test]
    fn doc_url_joins_origin_and_test_path() {
        let ctx = ServerCtx {
            origin: "http://web-platform.test:8000".into(),
            https_origin: "https://web-platform.test:8443".into(),
            h2_origin: None,
            _spawned: None,
        };
        assert_eq!(
            ctx.doc_url("fetch/api/basic/x.any.js"),
            "http://web-platform.test:8000/fetch/api/basic/x.any.js"
        );
        assert_eq!(
            ctx.doc_url("/fetch/api/basic/x.any.js"),
            "http://web-platform.test:8000/fetch/api/basic/x.any.js"
        );
    }

    fn ctx() -> ServerCtx {
        ServerCtx {
            origin: "http://web-platform.test:8000".into(),
            https_origin: https_origin_on("http://web-platform.test:8000", WPT_HTTPS_PORT),
            h2_origin: None,
            _spawned: None,
        }
    }

    #[test]
    fn the_serving_scheme_follows_the_dotted_flags_in_the_file_name() {
        assert_eq!(serve_flag("fetch/api/basic/x.any.html"), ServeFlag::Plain);
        assert_eq!(
            serve_flag("fetch/api/basic/x.https.any.html"),
            ServeFlag::Https
        );
        assert_eq!(
            serve_flag("mixed-content/gen/top.meta/opt-in/fetch.https.html"),
            ServeFlag::Https
        );
        assert_eq!(
            serve_flag("fetch/api/basic/status.h2.any.html?x"),
            ServeFlag::H2
        );
        assert_eq!(serve_flag("https/a/x.html"), ServeFlag::Plain);
        assert_eq!(serve_flag("a/x.html?y=.https."), ServeFlag::Plain);
        assert_eq!(serve_flag("a/https.html"), ServeFlag::Plain);
    }

    #[test]
    fn a_secure_test_is_served_from_the_https_origin_on_the_same_host() {
        let ctx = ctx();
        assert_eq!(ctx.origin_for("a/b.html"), "http://web-platform.test:8000");
        assert_eq!(
            ctx.doc_url("upgrade-insecure-requests/x.https.sub.html"),
            "https://web-platform.test:8443/upgrade-insecure-requests/x.https.sub.html"
        );
        assert_eq!(
            ctx.doc_url("fetch/api/basic/status.h2.any.html"),
            "http://web-platform.test:8000/fetch/api/basic/status.h2.any.html"
        );
        let ctx = ctx.with_secure_origins(
            Some("https://example.test:1/".into()),
            Some("https://example.test:2".into()),
        );
        assert_eq!(ctx.origin_for("a/b.https.html"), "https://example.test:1");
        assert_eq!(ctx.origin_for("a/b.h2.html"), "https://example.test:2");
    }
}

#[cfg(test)]
mod phase_c_document_encoding_fixtures {
    use super::*;
    fn initial_document_adapter(url: &str) -> (String, Option<&'static str>, String) {
        let loaded = http_get_document(url, Default::default()).expect("actual initial HTTP GET");
        (
            loaded.document.source,
            Some(loaded.document.encoding.encoding.name()),
            loaded.final_url,
        )
    }
    #[test]
    fn phase_c_document_encoding_actual_net_initial_header_bytes() {
        let mut server = mockito::Server::new();
        let page = server
            .mock("GET", "/page")
            .with_status(200)
            .with_header("Content-Type", "text/html;charset=euc-kr")
            .with_body(b"<input value='\xB0\xA1'>")
            .expect(1)
            .create();
        let (source, name, _) = initial_document_adapter(&format!("{}/page", server.url()));
        assert_eq!(
            source, "<input value='가'>",
            "actual netfetch initial byte decoding"
        );
        assert_eq!(name, Some("EUC-KR"));
        page.assert();
    }
    #[test]
    fn phase_c_document_encoding_actual_net_initial_redirect_bom_metadata() {
        let mut server = mockito::Server::new();
        let final_url = format!("{}/final", server.url());
        let first = server
            .mock("GET", "/requested")
            .with_status(302)
            .with_header("Location", &final_url)
            .expect(1)
            .create();
        let last = server
            .mock("GET", "/final")
            .with_status(200)
            .with_header("Content-Type", "text/html;charset=windows-1252")
            .with_body(b"\xEF\xBB\xBF<p>\xC3\xA9</p>")
            .expect(1)
            .create();
        let (source, name, actual_url) =
            initial_document_adapter(&format!("{}/requested", server.url()));
        assert_eq!(source, "<p>é</p>", "leading BOM is consumed");
        assert_eq!(name, Some("UTF-8"));
        assert_eq!(
            actual_url, final_url,
            "redirect identity retained by initial loader"
        );
        first.assert();
        last.assert();
    }
    #[test]
    fn the_initial_document_keeps_the_final_responses_headers() {
        let mut server = mockito::Server::new();
        let first = server
            .mock("GET", "/requested")
            .with_status(302)
            .with_header("Location", "/final")
            .with_header("Referrer-Policy", "no-referrer")
            .expect(1)
            .create();
        let last = server
            .mock("GET", "/final")
            .with_status(200)
            .with_header("Content-Type", "text/html")
            .with_header("Referrer-Policy", "origin")
            .with_body("<p>x</p>")
            .expect(1)
            .create();
        let loaded = http_get_document(&format!("{}/requested", server.url()), Default::default())
            .expect("actual initial HTTP GET");
        let policies: Vec<&str> = loaded
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("referrer-policy"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(
            policies,
            ["origin"],
            "the final response's header, not the redirect's"
        );
        let loader = ServerLoader {
            doc_url: "http://x/".into(),
            headers: loaded.headers.clone(),
        };
        assert_eq!(loader.document_response_headers(), loaded.headers);
        first.assert();
        last.assert();
    }
}
