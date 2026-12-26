#![cfg(feature = "livery")]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use genet_host_api::{
    ResourceFetchEvent, ResourceFetchResponse, ResourceFetchSink, ResourceFetchStream,
    ResourceFetcher, ResourceRequest, ResourceResponse,
};
use genet_scripted::{LiveryScriptedDocument, ScriptResourceBridge, ScriptWake, ScriptedDocument};
use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchRequest};

#[derive(Clone, Default)]
struct Host {
    files: BTreeMap<String, (&'static str, String)>,
    by_address_only: bool,
    limit: usize,
    running: Arc<AtomicUsize>,
    busiest: Arc<AtomicUsize>,
}

impl Host {
    fn new(files: &[(&str, &'static str, &str)]) -> Self {
        let files = files.iter().map(|(url, mime, body)| {
            let url = format!("https://site.test/{url}");
            (url, (*mime, (*body).to_owned()))
        });
        Self {
            files: files.collect(),
            limit: 6,
            ..Self::default()
        }
    }

    fn with(mut self, url: &str, body: &str) -> Self {
        self.files
            .insert(url.to_owned(), ("text/javascript", body.to_owned()));
        self
    }
}

impl ResourceFetcher for Host {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        self.fetch_response(url).map(|response| response.bytes)
    }

    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        let (mime, body) = self.files.get(url)?;
        let response = ResourceResponse::new(url, body.clone().into_bytes());
        Some(if self.by_address_only {
            response
        } else {
            response.with_content_type(*mime)
        })
    }

    fn fetch_request(&self, request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        if self.by_address_only {
            return None;
        }
        let running = self.running.fetch_add(1, Ordering::AcqRel) + 1;
        self.busiest.fetch_max(running, Ordering::AcqRel);
        std::thread::sleep(std::time::Duration::from_millis(2));
        let response = self.fetch_response(&request.url);
        self.running.fetch_sub(1, Ordering::AcqRel);
        response.map(ResourceFetchResponse::from_local_plain_get)
    }

    fn max_concurrent_fetches(&self) -> usize {
        self.limit
    }
}

fn start(bridge: &ScriptResourceBridge, id: u64, url: &str) {
    let request = FetchRequest::plain_get(url);
    assert!(FetchHandler::start(bridge, id, request).is_none());
}

#[test]
fn waiting_takes_one_answer_and_leaves_the_others() {
    let host = Host::new(&[("1", "text/plain", "one"), ("2", "text/plain", "two")]);
    let bridge = ScriptResourceBridge::new(host, ScriptWake::new());
    start(&bridge, 1, "https://site.test/1");
    start(&bridge, 2, "https://site.test/2");
    assert_eq!(bridge.wait(2).unwrap().body, b"two");
    assert!(bridge.wait(2).is_none(), "an answer is taken once");
    assert!(bridge.wait(3).is_none());
    assert!(bridge.has_pending());
    assert_eq!(bridge.wait(1).unwrap().body, b"one");
    assert!(!bridge.has_pending());
    bridge.close();
    assert!(bridge.wait(1).unwrap().network_error);
}

#[test]
fn waiting_reaches_a_request_past_the_limit() {
    let mut host = Host::new(&[("1", "text/plain", "one"), ("2", "text/plain", "two")]);
    host.limit = 1;
    let bridge = ScriptResourceBridge::new(host, ScriptWake::new());
    start(&bridge, 1, "https://site.test/1");
    start(&bridge, 2, "https://site.test/2");
    assert_eq!(bridge.wait(2).unwrap().body, b"two");
    assert_eq!(bridge.wait(1).unwrap().body, b"one");
    bridge.close();
    let request = FetchRequest::plain_get("https://site.test/1");
    let refused = FetchHandler::start(&bridge, 3, request);
    assert!(refused.is_some_and(|outcome| outcome.network_error));
}

struct Streams(&'static [&'static str]);

struct Asked(Mutex<mpsc::Sender<()>>);

impl ResourceFetchStream for Asked {
    fn request_chunk(&self) {
        let _ = self.0.lock().unwrap().send(());
    }
}

impl ResourceFetcher for Streams {
    fn fetch(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn fetch_request(&self, _: &ResourceRequest) -> Option<ResourceFetchResponse> {
        None
    }

    fn start_streaming_fetch(
        &self,
        request: &ResourceRequest,
        deliver: ResourceFetchSink,
    ) -> Option<Arc<dyn ResourceFetchStream>> {
        let (asked, asks) = mpsc::channel();
        let (events, url) = (self.0, request.url.clone());
        std::thread::spawn(move || {
            for event in events {
                let head = || {
                    let response = ResourceResponse::new(url.clone(), Vec::new());
                    ResourceFetchResponse::from_local_plain_get(response)
                };
                deliver(match *event {
                    "start" => ResourceFetchEvent::Start(head()),
                    "settle" => ResourceFetchEvent::Settle(Some(head())),
                    "close" => ResourceFetchEvent::Close,
                    "error" => ResourceFetchEvent::Error,
                    bytes => ResourceFetchEvent::Chunk(bytes.as_bytes().to_vec()),
                });
                if asks.recv().is_err() {
                    return;
                }
            }
        });
        Some(Arc::new(Asked(Mutex::new(asked))))
    }
}

#[test]
fn waiting_reads_a_stream_to_its_end() {
    let read = |events| {
        let bridge = ScriptResourceBridge::new(Streams(events), ScriptWake::new());
        start(&bridge, 1, "https://site.test/stream");
        let outcome = bridge.wait(1).expect("a stream that was started");
        assert!(!bridge.has_pending());
        assert!(bridge.wait(1).is_none());
        (!outcome.network_error).then(|| String::from_utf8(outcome.body).unwrap())
    };
    assert_eq!(read(&["start", "a", "b", "close"]).as_deref(), Some("ab"));
    assert_eq!(read(&["settle"]).as_deref(), Some(""));
    assert_eq!(read(&["start", "a", "error"]), None);
    assert_eq!(read(&["close"]), None);
}

fn wide_graph(files: &mut Host, entry: &str) {
    let mut source = String::new();
    for index in 0..12 {
        source += &format!("import './{entry}-{index}.js';");
        let part = format!("https://site.test/{entry}-{index}.js");
        *files = files.clone().with(&part, "globalThis.count += 1;");
    }
    source += &format!("console.log('{entry} ' + count);");
    *files = files
        .clone()
        .with(&format!("https://site.test/{entry}.js"), &source);
}

fn a_graph_wider_than_the_fetch_limit_loads<E: ScriptEngine + 'static>() {
    let mut host = Host::new(&[(
        "",
        "text/html",
        "<script>globalThis.count = 0;</script><script type=module src=early.js></script>",
    )]);
    host.limit = 2;
    wide_graph(&mut host, "early");
    wide_graph(&mut host, "late");
    let mut document =
        LiveryScriptedDocument::<E>::load(host.clone(), "https://site.test/").expect("page");
    let heard = |document: &LiveryScriptedDocument<E>, line: &str| {
        document.console().iter().any(|known| known == line)
    };
    assert!(heard(&document, "early 12"), "{:?}", document.console());
    document.evaluate("import('./late.js');").unwrap();
    let mut now = 0.0;
    while !heard(&document, "late 24") && now < 5_000.0 {
        document.pump(now);
        std::thread::sleep(std::time::Duration::from_millis(1));
        now += 1.0;
    }
    assert!(heard(&document, "late 24"), "{:?}", document.console());
    assert!(host.busiest.load(Ordering::Acquire) <= 2);
}

fn a_host_that_knows_only_addresses_serves_its_own_origin<E: ScriptEngine>() {
    let mut host = Host::new(&[
        (
            "",
            "text/html",
            "<script type=module src=own.js></script>\
             <script type=module src=https://other.test/other.js></script>",
        ),
        (
            "own.js",
            "",
            "import './dep.js'; console.log('own ' + import.meta.url);",
        ),
        ("dep.js", "", "console.log('dep');"),
    ])
    .with("https://other.test/other.js", "console.log('other');");
    host.by_address_only = true;
    let document = ScriptedDocument::<E>::load(&host, "https://site.test/").expect("page");
    let console = document.console();
    assert_eq!(console[..2], ["dep", "own https://site.test/own.js"]);
    assert_eq!(console.len(), 3, "{console:?}");
    assert!(
        console[2].contains("https://other.test/other.js"),
        "{console:?}"
    );
}

fn a_host_runs_a_module_on_its_page<E: ScriptEngine>() {
    let host = Host::new(&[
        (
            "",
            "text/html",
            "<p id=x></p><script type=module src=dep.js></script>",
        ),
        ("dep.js", "text/javascript", "export const word = 'known';"),
    ]);
    let mut document = ScriptedDocument::<E>::load(&host, "https://site.test/").expect("page");
    let url = "https://site.test/host.js";
    let source = "import { word } from './dep.js';\
         await null;\
         const seen = [word, typeof this, import.meta.url].join(' ');\
         document.getElementById('x').setAttribute('title', seen);";
    assert_eq!(document.evaluate_module(source, url), Ok(()));
    let page = document.dom_snapshot();
    let title = format!("title=\"known undefined {url}\"");
    assert!(page.contains(&title), "{page}");
    for (source, error) in [
        ("throw new Error('boom');", "Error: boom"),
        ("let 1;", "SyntaxError"),
        ("import './missing.js';", "TypeError"),
    ] {
        let thrown = document.evaluate_module(source, url).expect_err(source);
        let expected = format!("module evaluation: {error}");
        assert!(thrown.starts_with(&expected), "{thrown}");
    }
}

macro_rules! both {
    ($($case:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $case() { super::$case::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(genet_vano)]
        mod vano {
            $(#[test] fn $case() { super::$case::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both!(
    a_graph_wider_than_the_fetch_limit_loads,
    a_host_that_knows_only_addresses_serves_its_own_origin,
    a_host_runs_a_module_on_its_page,
);
