#![cfg(feature = "livery")]

use std::sync::{Arc, Mutex};

use document_session_api::{
    DocumentSession, HttpDocumentResponse, SessionClick, SessionEngine, SessionSpawnRequest,
};
use genet_documents::LiverySessionEngine;
use genet_host_api::{
    Asker, Destination, DocumentFetchKind, DocumentFetchResult, ResourceFetchResponse,
    ResourceFetcher, ResourceRequest,
};
use netrender::Scene;

const PAGE: &str = "https://site.test/dir/page?q";
const STYLE: &str = "<!doctype html><style>body { margin: 0 } a, button { display: block; \
     width: 100px; height: 20px; margin: 0; border: 0; padding: 0 }</style>";

#[derive(Clone, Default)]
struct Web {
    asked: Arc<Mutex<Vec<ResourceRequest>>>,
    status: u16,
}

impl ResourceFetcher for Web {
    fn fetch(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn fetch_request(&self, _: &ResourceRequest) -> Option<ResourceFetchResponse> {
        None
    }

    fn fetch_document(
        &self,
        request: &ResourceRequest,
        kind: DocumentFetchKind,
    ) -> DocumentFetchResult {
        assert_eq!(kind, DocumentFetchKind::TopLevel);
        self.asked.lock().unwrap().push(request.clone());
        DocumentFetchResult::Response(ResourceFetchResponse {
            final_url: request.url.clone(),
            content_type: None,
            bytes: format!("{STYLE}<title>caf\u{e9}</title><a href=/next>next</a>").into_bytes(),
            status: self.status,
            status_text: "OK".into(),
            headers: vec![
                ("Content-Type".into(), "text/html; charset=utf-8".into()),
                ("Referrer-Policy".into(), "origin".into()),
            ],
            response_type: "basic".into(),
            redirected: false,
            referrer: None,
        })
    }
}

type Session = Box<dyn DocumentSession<Scene>>;

fn plain(web: Web) -> Box<dyn SessionEngine<Scene>> {
    Box::new(LiverySessionEngine::new(web))
}

#[cfg(feature = "scripted")]
fn scripted(web: Web) -> Box<dyn SessionEngine<Scene>> {
    Box::new(genet_documents::ScriptedSessionEngine::<
        script_engine_boa::BoaEngine,
        _,
    >::new("scripted", web))
}

fn engines(status: u16) -> Vec<(Box<dyn SessionEngine<Scene>>, Web)> {
    let new = || Web {
        status,
        ..Web::default()
    };
    let mut engines = Vec::new();
    let web = new();
    engines.push((plain(web.clone()), web));
    #[cfg(feature = "scripted")]
    {
        let web = new();
        engines.push((scripted(web.clone()), web));
    }
    engines
}

fn open(engine: &dyn SessionEngine<Scene>, request: SessionSpawnRequest) -> Session {
    let mut session = engine
        .spawn(&request.with_viewport(320, 240))
        .expect("the page opens");
    session.frame(320, 240);
    session
}

fn follow(session: &mut Session, row: usize) -> (SessionClick, Option<Asker>) {
    let (x, y) = (50.0, row as f32 * 20.0 + 10.0);
    let shown = session.link_asker_at(x, y);
    let click = session.click_at(x, y);
    let asker = session.take_asker();
    if matches!(click, SessionClick::Navigate(_)) {
        assert_eq!(shown, asker);
    }
    (click, asker)
}

#[test]
fn a_followed_link_names_its_page() {
    let page = format!(
        "{STYLE}<meta name=referrer content=origin><a href=/a>a</a>\
         <a href=/a referrerpolicy=unsafe-url><b>a</b></a><a href=/a rel=noreferrer>a</a>"
    );
    for (engine, _) in engines(200) {
        let name = engine.engine_id().to_owned();
        let mut session = open(
            engine.as_ref(),
            SessionSpawnRequest::new(PAGE).with_body(page.clone()),
        );
        for (row, policy) in ["origin", "unsafe-url", "no-referrer"].iter().enumerate() {
            let (click, asker) = follow(&mut session, row);
            assert!(
                matches!(click, SessionClick::Navigate(_)),
                "{name} {click:?}"
            );
            let asker = asker.expect("a link says who asks");
            assert_eq!(asker.referrer, PAGE, "{name}");
            assert_eq!(asker.referrer_policy, *policy, "{name}");
            assert!(asker.origin.starts_with("https://site.test"), "{name}");
            assert!(asker.user_activation, "{name}");
            assert_eq!(session.take_asker(), None, "{name}");
        }
    }
}

#[test]
fn a_page_is_asked_for_in_the_name_of_whoever_linked_to_it() {
    let asker = Asker {
        origin: "https://other.test".into(),
        referrer: "https://other.test/list".into(),
        referrer_policy: "origin".into(),
        user_activation: true,
    };
    for (engine, web) in engines(200) {
        let name = engine.engine_id().to_owned();
        let request = SessionSpawnRequest::new(PAGE).with_asker(asker.clone());
        let mut session = open(engine.as_ref(), request);
        let asked = std::mem::take(&mut *web.asked.lock().unwrap());
        assert_eq!(
            asked,
            [asker.request(PAGE, Destination::Document)],
            "{name}"
        );
        let title = session.inspect().and_then(|page| page.title);
        assert_eq!(title.as_deref(), Some("caf\u{e9}"), "{name}");
        let (_, next) = follow(&mut session, 0);
        assert_eq!(
            next.unwrap().referrer_policy,
            "origin",
            "{name}: the answer's header"
        );
    }
    for (engine, _) in engines(204) {
        let refused = engine.spawn(&SessionSpawnRequest::new(PAGE).with_viewport(320, 240));
        assert!(refused.is_err(), "an empty answer is not a page");
    }
}

#[test]
fn a_form_names_its_page_under_the_pages_rules() {
    let page = "<form action=/send method=post><button>go</button></form>\
                <form action=/send rel=noreferrer><button>go</button></form>";
    let response =
        HttpDocumentResponse::new(PAGE, vec![("referrer-policy".into(), "same-origin".into())]);
    let engine = plain(Web::default());
    let request = SessionSpawnRequest::new(PAGE)
        .with_body(format!("{STYLE}{page}"))
        .with_http_response(Some(response));
    let mut session = open(engine.as_ref(), request);
    for (row, method, policy) in [(0, "POST", "same-origin"), (1, "GET", "no-referrer")] {
        let (click, asker) = follow(&mut session, row);
        assert!(matches!(click, SessionClick::Submit(_)), "{click:?}");
        let request = session.take_encoded_form_submission().unwrap().request;
        assert_eq!(asker, Some(Asker::of(&request)));
        assert_eq!(request.method, method);
        assert_eq!(request.referrer, PAGE);
        assert_eq!(request.referrer_policy, policy);
        assert!(request.origin.starts_with("https://site.test"));
        assert_eq!(request.destination, Destination::Document);
        assert_eq!(request.mode, "navigate");
        assert!(request.user_activation);
    }
}
