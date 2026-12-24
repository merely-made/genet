#![cfg(feature = "netfetch")]

use script_engine_api::ScriptEngine;
use script_engine_boa::BoaEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, Runtime};

struct NetFetchHandler {
    rt: tokio::runtime::Runtime,
}

impl NetFetchHandler {
    fn new() -> Self {
        Self {
            rt: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
        }
    }
}

impl FetchHandler for NetFetchHandler {
    fn fetch(&self, req: FetchRequest) -> FetchOutcome {
        let Some(request) = netfetcher::Request::from_host(&req) else {
            return FetchOutcome::network_error();
        };
        self.rt.block_on(async move {
            let cx = netfetcher::FetchContext::permissive();
            let resp = netfetcher::fetch(request, &cx).await;
            if resp.is_network_error() {
                return FetchOutcome::network_error();
            }
            let status = resp.status;
            let headers = resp.headers.clone();
            let response_type = match resp.response_type {
                netfetcher::ResponseType::Basic => "basic",
                netfetcher::ResponseType::Cors => "cors",
                netfetcher::ResponseType::Opaque => "opaque",
                netfetcher::ResponseType::OpaqueRedirect => "opaqueredirect",
                netfetcher::ResponseType::Error => "error",
            }
            .to_owned();
            let url = resp
                .url_list
                .last()
                .map(|u| u.to_string())
                .unwrap_or_default();
            let redirected = resp.url_list.len() > 1;
            let body = resp.bytes().await.map(|b| b.to_vec()).unwrap_or_default();
            FetchOutcome {
                network_error: false,
                status,
                status_text: String::new(),
                response_type,
                url,
                redirected,
                headers,
                body,
            }
        })
    }
}

fn read(rt: &mut Runtime<BoaEngine>, expr: &str) -> String {
    let v = rt.eval(expr).expect("eval");
    rt.engine_mut()
        .value_to_string(&v)
        .expect("value_to_string")
}

#[test]
fn js_fetch_through_netfetcher_against_mock_server() {
    let mut server = mockito::Server::new();
    let _get = server
        .mock("GET", "/hi")
        .with_status(200)
        .with_header("content-type", "text/plain")
        .with_body("hello from netfetcher")
        .create();
    let _post = server
        .mock("POST", "/echo")
        .with_status(201)
        .with_body("created")
        .create();
    let base = server.url();

    let mut rt = Runtime::<BoaEngine>::new().unwrap();
    rt.set_base_url(&format!("{base}/")).unwrap();
    rt.set_fetch_handler(Box::new(NetFetchHandler::new()));

    rt.eval(&format!(
        r#"
        var G = {{}};
        fetch("{base}/hi")
          .then(function(res) {{ G.status = res.status; G.ok = res.ok; G.ct = res.headers.get("content-type"); return res.text(); }})
          .then(function(t) {{ G.body = t; }});
        "#
    ))
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "String(G.status)"), "200");
    assert_eq!(read(&mut rt, "String(G.ok)"), "true");
    assert_eq!(read(&mut rt, "G.ct"), "text/plain");
    assert_eq!(read(&mut rt, "G.body"), "hello from netfetcher");

    rt.eval(&format!(
        r#"
        var P = {{}};
        fetch("{base}/echo", {{ method: "POST", body: "payload" }})
          .then(function(res) {{ P.status = res.status; return res.text(); }})
          .then(function(t) {{ P.body = t; }});
        "#
    ))
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "String(P.status)"), "201");
    assert_eq!(read(&mut rt, "P.body"), "created");

    rt.eval(
        r#"
        var E = { rejected: false };
        fetch("http://127.0.0.1:1/nope").then(function() {}, function(err) { E.rejected = (err instanceof TypeError); });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "String(E.rejected)"), "true");
}

#[test]
fn a_page_cannot_read_another_site_by_changing_its_request() {
    let mut server = mockito::Server::new();
    let _private = server.mock("GET", "/private").with_body("secret").create();
    let _shared = server
        .mock("GET", "/shared")
        .with_header("access-control-allow-origin", "http://page.test")
        .with_body("for page.test")
        .create();
    let base = server.url();
    let mut rt = Runtime::<BoaEngine>::new().unwrap();
    rt.set_base_url("http://page.test/").unwrap();
    rt.set_fetch_handler(Box::new(NetFetchHandler::new()));
    rt.eval(&format!(
        r#"
        var TARGET = "{base}/", out = [];
        function ask(path, init, change) {{
          var request = new Request(TARGET + path, init);
          if (change) change(request);
          fetch(request).then(function(answer) {{
            answer.text().then(function(text) {{ out.push(text); }});
          }}, function(error) {{ out.push(error.name); }});
        }}
        ask("private", {{}});
        ask("private", {{ referrer: "" }});
        ask("private", {{ referrer: TARGET, credentials: "include" }});
        ask("private", {{}}, function(request) {{ request.referrer = TARGET; }});
        ask("private", {{}}, function(request) {{ request.mode = "navigate"; }});
        ask("private", {{ mode: "no-cors" }});
        ask("shared", {{ referrer: "" }});
        "#
    ))
    .unwrap();
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "out.join()"),
        "TypeError,TypeError,TypeError,TypeError,TypeError,,for page.test"
    );
}
