use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use genet_host_api::Destination;
use script_engine_api::ScriptEngine;
use script_runtime_api::{
    FetchHandler, FetchOutcome, FetchRequest, NoScriptLoader, Runtime, ScriptResourceLoader,
    WebSocketHandler, WebSocketRequest, WorkerPolicy,
};

const PAGE: &str = "https://page.test/dir/index.html";
const SITE: &str = "https://page.test";

const NATIVES: &str = "[typeof __fetch_start, typeof __fetch_sync, typeof __fetchRaw, \
                       typeof __request_referrer].join()";
const HIDDEN: &str = "undefined,undefined,undefined,undefined";

const WORKER: &str = "
  var out = [typeof __fetch_start, typeof __fetch_sync, typeof __fetchRaw, typeof __request_referrer];
  try { importScripts('file:///secret.js'); out.push('ran'); } catch (error) { out.push(error.name); }
  fetch('https://other.test/data').then(function() { postMessage(out.join()); });";

#[derive(Clone, Default)]
struct Host {
    requests: Rc<RefCell<Vec<FetchRequest>>>,
    sockets: Rc<RefCell<Vec<String>>>,
}

impl Host {
    fn page<E: ScriptEngine>(&self, address: &str, html: &str) -> Runtime<E> {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url(address).expect("document URL");
        rt.set_fetch_handler(Box::new(self.clone()));
        rt.set_websocket_handler(Box::new(self.clone()));
        rt.set_script_resource_loader(Box::new(self.clone()));
        rt.set_worker_policy(WorkerPolicy::TrustedCooperative {
            resource_timeout: Duration::from_secs(30),
            shutdown_grace: Duration::from_millis(500),
        });
        rt.parse_document_interleaved(html, &NoScriptLoader);
        rt.run_event_loop(100).expect("load");
        self.requests.borrow_mut().clear();
        rt
    }

    fn requested(&self) -> Vec<FetchRequest> {
        self.requests.borrow_mut().split_off(0)
    }

    fn origins_and_referrers(&self) -> Vec<(String, String)> {
        let requests = self.requested().into_iter();
        requests
            .map(|request| (request.origin, request.referrer))
            .collect()
    }
}

impl FetchHandler for Host {
    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        let refused = request.mode == "same-origin" && !request.url.starts_with(&request.origin);
        let body = match request.url.rsplit('/').next() {
            Some("a.js") => "import './b.js'; import 'https://page.test/c.js';",
            Some("worker.js") => WORKER,
            Some("imports.js") => {
                "importScripts('https://cdn.test/lib.js', '/own.js'); postMessage('imported');"
            },
            _ => "",
        };
        let outcome = FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".to_owned(),
            response_type: "basic".to_owned(),
            url: request.url.clone(),
            redirected: false,
            headers: vec![("content-type".to_owned(), "text/javascript".to_owned())],
            body: body.as_bytes().to_vec(),
        };
        self.requests.borrow_mut().push(request);
        if refused {
            FetchOutcome::network_error()
        } else {
            outcome
        }
    }
}

impl WebSocketHandler for Host {
    fn connect(&self, _id: u64, request: WebSocketRequest) {
        self.sockets.borrow_mut().push(request.origin);
    }
    fn send_text(&self, _id: u64, _text: String) {}
    fn send_binary(&self, _id: u64, _data: Vec<u8>) {}
    fn close(&self, _id: u64, _code: Option<u16>, _reason: String) {}
}

impl ScriptResourceLoader for Host {
    fn load(&self, _url: &str) -> Option<String> {
        Some("<p>a frame</p>".to_owned())
    }

    fn start(
        &self,
        _id: u64,
        request: FetchRequest,
        complete: Box<dyn FnOnce(FetchOutcome) + Send>,
    ) -> Option<FetchRequest> {
        complete(self.fetch(request));
        None
    }
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    let value = rt.eval(source).expect(source);
    rt.value_to_string(&value).expect("text")
}

fn requests_name_their_page_whatever_the_referrer<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(PAGE, "<p></p>");
    for (init, referrer) in [
        ("{}", PAGE),
        ("{ referrer: '' }", ""),
        ("{ referrer: 'about:client' }", PAGE),
        ("{ referrer: '/own' }", "https://page.test/own"),
        ("{ referrer: 'https://other.test/' }", PAGE),
    ] {
        read(
            &mut rt,
            &format!("fetch('https://other.test/data', {init});"),
        );
        rt.run_microtasks();
        let expected = (SITE.to_owned(), referrer.to_owned());
        assert_eq!(host.origins_and_referrers(), [expected], "{init}");
    }
    for asynchronous in ["true", "false"] {
        let open = format!("x.open('GET', 'https://other.test/data', {asynchronous});");
        read(
            &mut rt,
            &format!("var x = new XMLHttpRequest(); {open} x.send();"),
        );
        rt.run_microtasks();
        let expected = (SITE.to_owned(), PAGE.to_owned());
        assert_eq!(host.origins_and_referrers(), [expected], "{open}");
    }
}

fn a_page_cannot_change_who_asks<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(PAGE, "<p></p>");
    assert_eq!(read(&mut rt, NATIVES), HIDDEN);
    read(
        &mut rt,
        "var request = new Request('https://other.test/data', { credentials: 'include' });
         request.referrer = 'https://other.test/';
         request.origin = 'https://other.test';
         request.mode = 'navigate';
         fetch(request).catch(function() {});",
    );
    rt.run_microtasks();
    let requests = host.requested();
    let [request] = requests.as_slice() else {
        panic!("{} requests", requests.len());
    };
    assert_eq!(request.origin, SITE);
    assert_eq!(request.referrer, PAGE);
    assert_eq!(request.mode, "same-origin");
}

fn a_page_cannot_say_what_the_browser_says_for_it<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(PAGE, "<p></p>");
    read(
        &mut rt,
        "var request = new Request('https://other.test/data', { headers: { 'x-own': '1' } });
         request.headers._h.push(['cookie', 'a=1'], ['Sec-Fetch-Site', 'none']);
         fetch(request).catch(function() {});",
    );
    rt.run_microtasks();
    let requests = host.requested();
    assert_eq!(requests.len(), 1);
    let sent = requests[0].headers.iter().map(|(name, _)| name.as_str());
    let sent: Vec<_> = sent.collect();
    assert_eq!(sent, ["x-own", "accept", "accept-language"]);
    read(
        &mut rt,
        "var request = new Request('https://other.test/data');
         request.method = 'TRACE';
         fetch(request).catch(function() {});
         var x = new XMLHttpRequest();
         x.open('GET', 'https://other.test/data', false);
         x._method = 'TRACE';
         try { x.send(); } catch (error) {}",
    );
    rt.run_microtasks();
    assert_eq!(host.requested().len(), 0);
}

fn a_request_shows_the_referrer_it_will_use<E: ScriptEngine>() {
    let mut rt = Host::default().page::<E>(PAGE, "<p></p>");
    let shown =
        "[{}, { referrer: '' }, { referrer: '/own#part' }, { referrer: 'https://other.test/' }]
        .map(function(init) { return new Request('/data', init).referrer; }).join(' ')";
    assert_eq!(
        read(&mut rt, shown),
        "about:client  https://page.test/own#part about:client"
    );
    let refused = "(function() {
        try { new Request('/data', { referrer: 'http://:not a valid URL' }); }
        catch (error) { return error.name; }
      })()";
    assert_eq!(read(&mut rt, refused), "TypeError");
}

fn frames_name_their_own_origin<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(
        PAGE,
        "<iframe srcdoc='<p>inherits</p>'></iframe>\
         <iframe srcdoc='<p>alone</p>' sandbox=allow-scripts></iframe>\
         <iframe src=https://frame.test/></iframe>",
    );
    let realms = rt.frame_realms(rt.top_realm());
    let expected = [SITE, "null", "https://frame.test"];
    assert_eq!(realms.len(), expected.len());
    for ((_, realm), origin) in realms.into_iter().zip(expected) {
        let hidden = rt.eval_in_realm(realm, NATIVES).expect("natives");
        assert_eq!(rt.value_to_string(&hidden).expect("text"), HIDDEN);
        rt.eval_in_realm(
            realm,
            "fetch('https://other.test/data', { referrer: 'https://other.test/' });
             new WebSocket('wss://other.test/');",
        )
        .expect("requests");
        rt.run_microtasks();
        let requests = host.requested();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].origin, origin);
        assert_eq!(host.sockets.borrow_mut().pop().as_deref(), Some(origin));
    }
}

fn blank_and_sandboxed_frames_show_no_referrer<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(
        PAGE,
        "<iframe></iframe>\
         <iframe srcdoc='<p>alone</p>' sandbox=allow-scripts></iframe>\
         <iframe srcdoc='<p>shares</p>' sandbox='allow-scripts allow-same-origin'></iframe>",
    );
    let blank = rt.frame_realms(rt.top_realm())[0].1;
    rt.eval_in_realm(
        blank,
        "var inner = document.createElement('iframe'); inner.srcdoc = 'inside';
         document.body.appendChild(inner);",
    )
    .expect("a frame in the blank one");
    rt.run_event_loop(100).expect("load");
    let mut realms = rt.frame_realms(rt.top_realm());
    realms.extend(rt.frame_realms(blank));
    let expected = [(SITE, ""), ("null", ""), (SITE, PAGE), (SITE, "")];
    assert_eq!(realms.len(), expected.len());
    for ((_, realm), (origin, referrer)) in realms.into_iter().zip(expected) {
        host.requested();
        for ask in [
            "fetch('https://other.test/data');",
            "import('https://cdn.test/d.js');",
        ] {
            rt.eval_in_realm(realm, ask).expect("request");
            rt.run_event_loop(100).expect("answers");
            let expected = (origin.to_owned(), referrer.to_owned());
            assert_eq!(host.origins_and_referrers(), [expected], "{ask}");
        }
    }
}

fn a_srcdoc_frame_asks_as_its_embedder<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(
        PAGE,
        "<meta name=referrer content=unsafe-url><base href=https://base.test/>\
         <iframe srcdoc='<iframe srcdoc=inner></iframe>'></iframe>",
    );
    let mut realm = rt.top_realm();
    for _ in 0..2 {
        realm = rt.frame_realms(realm)[0].1;
        rt.eval_in_realm(realm, "fetch('https://other.test/data');")
            .expect("request");
        rt.run_microtasks();
        let requests = host.requested();
        let asked: Vec<_> = requests
            .iter()
            .map(|asked| (&*asked.origin, &*asked.referrer, &*asked.referrer_policy))
            .collect();
        assert_eq!(asked, [(SITE, PAGE, "unsafe-url")]);
    }
}

fn imported_modules_ask_for_the_page<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(PAGE, "<p></p>");
    read(&mut rt, "import('https://cdn.test/a.js');");
    rt.run_event_loop(100).expect("imports");
    let requests = host.requested();
    let seen = |url: &str| {
        let request = requests.iter().find(|request| request.url == url);
        let request = request.unwrap_or_else(|| panic!("no request for {url}"));
        (request.origin.as_str(), request.referrer.as_str())
    };
    assert!(
        requests
            .iter()
            .all(|request| request.destination == Destination::Script)
    );
    assert_eq!(seen("https://cdn.test/a.js"), (SITE, PAGE));
    let importer = "https://cdn.test/a.js";
    assert_eq!(seen("https://cdn.test/b.js"), (SITE, importer));
    assert_eq!(seen("https://page.test/c.js"), (SITE, importer));
}

fn run_worker<E: ScriptEngine>(rt: &mut Runtime<E>, url: &str) -> String {
    let source = format!(
        "var answer = undefined; var worker = new Worker('{url}');
         worker.onmessage = function(event) {{ answer = event.data; }};
         worker.onerror = function() {{ answer = 'refused'; }};"
    );
    rt.eval(&source).expect("worker");
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        rt.run_event_loop(100).expect("tasks");
        rt.pump_workers();
        if read(rt, "typeof answer") != "undefined" {
            return read(rt, "worker.terminate(); answer");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the worker never answered");
}

fn a_worker_starts_from_its_pages_site_only<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(PAGE, "<p></p>");
    let expected = format!("{HIDDEN},NetworkError");
    assert_eq!(run_worker(&mut rt, "/worker.js"), expected);
    let requests = host.requested();
    let asked: Vec<_> = requests
        .iter()
        .map(|request| (request.url.as_str(), request.origin.as_str()))
        .collect();
    assert_eq!(
        asked,
        [
            ("https://page.test/worker.js", SITE),
            ("https://other.test/data", SITE),
        ]
    );
    assert_eq!(
        run_worker(&mut rt, "https://other.test/worker.js"),
        "refused"
    );
    let requests = host.requested();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].origin, SITE);
    assert_eq!(requests[0].mode, "same-origin");
}

fn a_worker_sends_no_cookies_for_another_sites_scripts<E: ScriptEngine>() {
    let host = Host::default();
    let mut rt = host.page::<E>(PAGE, "<p></p>");
    assert_eq!(run_worker(&mut rt, "/imports.js"), "imported");
    let requests = host.requested();
    let asked: Vec<_> = requests
        .iter()
        .map(|request| {
            let credentials = request.credentials.as_str();
            (request.url.as_str(), credentials, request.destination)
        })
        .collect();
    let (own, script) = (Destination::Worker, Destination::Script);
    assert_eq!(
        asked,
        [
            ("https://page.test/imports.js", "same-origin", own),
            ("https://cdn.test/lib.js", "omit", script),
            ("https://page.test/own.js", "same-origin", script),
        ]
    );
}

fn only_local_pages_ask_for_local_files<E: ScriptEngine>() {
    let ask = "var out; fetch('file:///data.txt').then(function() { out = 'answered'; },
                 function(error) { out = error.name; });";
    for (page, outcome, asked) in [
        (PAGE, "TypeError", 0),
        ("file:///home/index.html", "answered", 1),
    ] {
        let host = Host::default();
        let mut rt = host.page::<E>(page, "<p></p>");
        read(&mut rt, ask);
        rt.run_microtasks();
        assert_eq!(read(&mut rt, "out"), outcome, "{page}");
        assert_eq!(host.requested().len(), asked, "{page}");
    }
}

macro_rules! both {
    ($($case:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $case() { super::$case::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $case() { super::$case::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both!(
    requests_name_their_page_whatever_the_referrer,
    a_page_cannot_change_who_asks,
    a_page_cannot_say_what_the_browser_says_for_it,
    a_request_shows_the_referrer_it_will_use,
    frames_name_their_own_origin,
    blank_and_sandboxed_frames_show_no_referrer,
    a_srcdoc_frame_asks_as_its_embedder,
    imported_modules_ask_for_the_page,
    a_worker_starts_from_its_pages_site_only,
    a_worker_sends_no_cookies_for_another_sites_scripts,
    only_local_pages_ask_for_local_files,
);
