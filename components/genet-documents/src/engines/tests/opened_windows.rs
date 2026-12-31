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
