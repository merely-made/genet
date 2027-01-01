use super::*;

#[derive(Clone)]
struct Pages;

impl ResourceFetcher for Pages {
    fn fetch_request(
        &self,
        request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        let html = self.fetch(&request.url)?;
        Some(t5_reply(&request.url, 200, "basic", html, "text/html"))
    }

    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        if url.ends_with("/second") {
            return Some(br#"<!doctype html><body><button onclick="document.body.textContent=opener === null || opener.closed ? 'Independent' : 'Attached'">Check</button>
            <button onclick="window.open('https://third.example.net/third')">Next</button>
            <script>onmessage=e=>{if(e.origin==='https://third.example.net' && e.data==='ok')document.body.textContent='Replied'}</script>"#.to_vec());
        }
        if url.ends_with("/third") {
            return Some(br#"<!doctype html><body><button onclick="opener.postMessage('ok','*');window.close()">Reply</button>
            <button onclick="document.body.textContent=opener === null || opener.closed ? 'Independent' : 'Attached'">Check</button>"#.to_vec());
        }
        url.ends_with("/login").then(|| br#"<!doctype html><body>
            <input id="code"><button onclick="opener.postMessage(document.getElementById('code').value,'https://parent.example.org');window.close()">Approve</button>"#.to_vec())
    }
}

fn press(session: &mut dyn DocumentSession<Scene>, label: &str) {
    session.try_frame(600, 320).unwrap();
    let t = session
        .text_target(label)
        .unwrap_or_else(|| panic!("missing {label} at {:?}", session.current_address()));
    let x = (t.anchor[0] + t.focus[0]) * 0.5;
    let y = (t.anchor[1] + t.focus[1]) * 0.5;
    assert_eq!(session.pointer_down(x, y), SessionClick::Handled);
    assert_eq!(session.pointer_up(x, y), SessionClick::Handled);
}

fn live_child<E: script_engine_api::ScriptEngine + 'static>(address: &str) {
    let engine = ScriptedSessionEngine::<E, _>::new("genet.scripted", Pages);
    let request = SessionSpawnRequest::new("https://parent.example.org/start")
        .with_body(format!(r#"<!doctype html><body><button onclick="child=window.open('{address}')">Continue</button>
        <script>var child; onmessage=e=>{{if(e.source===child && e.data==='approved')document.body.textContent='Welcome'}}</script>"#))
        .with_viewport(600,320);
    let mut parent = engine.spawn(&request).unwrap();
    parent.set_window_policy(Box::new(|req| {
        if req.has_activation && req.asker.user_activation {
            genet_host_api::WindowAnswer::Open
        } else {
            genet_host_api::WindowAnswer::Refuse
        }
    }));
    parent.pump(1.);
    press(parent.as_mut(), "Continue");
    for step in 1..5 {
        parent.pump(step as f64 * 16.);
    }
    let opened = parent.take_opened_window().expect("live child");
    let (request, mut child) = (opened.request, opened.session);
    assert!(parent.take_opened_window().is_none());
    assert_eq!(request.address, address);
    assert_eq!(child.current_address().as_deref(), Some(address));
    assert_eq!(
        parent.current_address().as_deref(),
        Some("https://parent.example.org/start")
    );
    child.try_frame(600, 320).unwrap();
    let projection = child.accessibility_projection().unwrap();
    assert!(
        projection
            .nodes()
            .iter()
            .any(|n| n.name.as_deref() == Some("Approve"))
    );
    assert_eq!(
        child.accessibility_projection().unwrap().revision(),
        projection.revision()
    );
    assert!(child.focus_move(document_session_api::SessionFocusDirection::Forward));
    parent.pump(70.);
    assert!(child.editable_focus());
    assert!(child.text_input("approved"));
    parent.pump(75.);
    press(child.as_mut(), "Approve");
    for step in 5..10 {
        parent.pump(step as f64 * 16.);
    }
    parent.try_frame(600, 320).unwrap();
    assert!(parent.text_target("Welcome").is_some());
    assert!(child.take_window_close_request());
    assert!(!parent.take_window_close_request());
}

#[test]
fn local_bole() {
    live_child::<script_engine_boa::BoaEngine>("https://parent.example.org/login")
}
#[test]
fn remote_bole() {
    live_child::<script_engine_boa::BoaEngine>("https://other.test/login")
}
#[cfg(genet_vano)]
#[test]
fn local_vano() {
    live_child::<script_engine_nova::NovaEngine>("https://parent.example.org/login")
}
#[cfg(genet_vano)]
#[test]
fn remote_vano() {
    live_child::<script_engine_nova::NovaEngine>("https://other.test/login")
}

fn tick(session: &mut dyn DocumentSession<Scene>, start: u32) {
    for step in start..start + 5 {
        session.pump(step as f64 * 16.);
    }
}

fn allow(req: &genet_host_api::WindowRequest) -> genet_host_api::WindowAnswer {
    assert!(req.has_activation && req.asker.user_activation);
    genet_host_api::WindowAnswer::Open
}

fn pair<E: script_engine_api::ScriptEngine + 'static>(
    host: &str,
) -> (
    Box<dyn DocumentSession<Scene>>,
    Box<dyn DocumentSession<Scene>>,
) {
    let engine = ScriptedSessionEngine::<E, _>::new("genet.scripted", Pages);
    let request = SessionSpawnRequest::new("https://parent.example.org/start")
        .with_body(format!(r#"<!doctype html><body><button onclick="window.open('https://{host}/second')">Continue</button>"#))
        .with_viewport(600,320);
    let mut parent = engine.spawn(&request).unwrap();
    parent.set_window_policy(Box::new(allow));
    parent.pump(1.);
    press(parent.as_mut(), "Continue");
    tick(parent.as_mut(), 1);
    let child = parent.take_opened_window().unwrap().session;
    (parent, child)
}

fn survives<E: script_engine_api::ScriptEngine + 'static>(host: &str) {
    let (parent, mut child) = pair::<E>(host);
    drop(parent);
    assert!(child.pending_work().external);
    assert!(!child.take_window_close_request());
    press(child.as_mut(), "Check");
    tick(child.as_mut(), 11);
    child.try_frame(600, 320).unwrap();
    assert!(child.text_target("Independent").is_some());
}

fn nested<E: script_engine_api::ScriptEngine + 'static>(reply: bool) {
    let (mut parent, mut child) = pair::<E>("other.test");
    parent.set_window_policy(Box::new(|_| panic!("used opener policy")));
    child.set_window_policy(Box::new(|_| genet_host_api::WindowAnswer::Refuse));
    press(child.as_mut(), "Next");
    tick(parent.as_mut(), 6);
    assert!(child.take_opened_window().is_none());
    child.set_window_policy(Box::new(allow));
    press(child.as_mut(), "Next");
    tick(parent.as_mut(), 11);
    assert!(parent.take_opened_window().is_none());
    let mut third = child.take_opened_window().expect("nested child").session;
    assert_eq!(
        third.current_address().as_deref(),
        Some("https://third.example.net/third")
    );
    drop(parent);
    if reply {
        press(third.as_mut(), "Reply");
        tick(child.as_mut(), 16);
        child.try_frame(600, 320).unwrap();
        assert!(child.text_target("Replied").is_some());
        assert!(third.take_window_close_request());
    } else {
        drop(child);
        tick(third.as_mut(), 16);
        press(third.as_mut(), "Check");
        tick(third.as_mut(), 21);
        third.try_frame(600, 320).unwrap();
        assert!(third.text_target("Independent").is_some());
    }
}

macro_rules! group_tests {
    ($name:ident,$engine:ty) => {
        mod $name {
            use super::*;
            #[test]
            fn local_survives() {
                survives::<$engine>("parent.example.org")
            }
            #[test]
            fn remote_survives() {
                survives::<$engine>("other.test")
            }
            #[test]
            fn nested_reply() {
                nested::<$engine>(true)
            }
            #[test]
            fn nested_survives() {
                nested::<$engine>(false)
            }
        }
    };
}
group_tests!(bole, script_engine_boa::BoaEngine);
#[cfg(genet_vano)]
group_tests!(vano, script_engine_nova::NovaEngine);

#[derive(Clone)]
struct Reports(std::sync::mpsc::Sender<genet_host_api::ResourceRequest>);

impl ResourceFetcher for Reports {
    fn fetch_request(
        &self,
        req: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        if req.destination == genet_host_api::Destination::Report {
            self.0.send(req.clone()).unwrap();
            return None;
        }
        Pages.fetch_request(req)
    }

    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        Pages.fetch(url)
    }
}

#[test]
fn session_keeps_headers_and_delivers_reports() {
    use document_session_api::HttpDocumentResponse;
    let (tx, rx) = std::sync::mpsc::channel();
    let engine = ScriptedSessionEngine::<script_engine_boa::BoaEngine, _>::new(
        "genet.scripted",
        Reports(tx),
    );
    let address = "https://parent.example.org/start";
    let response = HttpDocumentResponse::new(
        address,
        [
            (
                "Cross-Origin-Opener-Policy-Report-Only".into(),
                "same-origin; report-to=\"here\"".into(),
            ),
            ("Reporting-Endpoints".into(), "here=\"/collect\"".into()),
            ("Set-Cookie".into(), "private".into()),
        ],
    );
    assert_eq!(response.policy_headers().len(), 2);
    let body = r#"<!doctype html><body>
        <button onclick="child=window.open('/second')">Continue</button>
        <button onclick="child.blur()">Inspect</button>"#;
    let req = SessionSpawnRequest::new(address)
        .with_body(body)
        .with_http_response(Some(response))
        .with_viewport(600, 320);
    let mut parent = engine.spawn(&req).unwrap();
    parent.set_window_policy(Box::new(allow));
    parent.pump(1.);
    press(parent.as_mut(), "Continue");
    tick(parent.as_mut(), 1);
    let _child = parent.take_opened_window().unwrap();
    press(parent.as_mut(), "Inspect");
    tick(parent.as_mut(), 6);
    let req = rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
    assert_eq!(req.url, "https://parent.example.org/collect");
    let body = String::from_utf8(req.body.unwrap()).unwrap();
    assert!(body.contains(r#""property":"blur""#), "{body}");
    assert!(body.contains(r#""openedWindowURL":"https://parent.example.org/second""#));
}
