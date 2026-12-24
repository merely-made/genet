#![cfg(feature = "livery")]

use document_session_api::session_engine::{DocumentSession, SessionEngine, SessionSpawnRequest};
use genet_document_resources::{ResolvedResource, ResourceKind};
use genet_documents::{LiveryDocumentSession, LiverySessionEngine};
use genet_host_api::{ResourceFetchResponse, ResourceFetcher, ResourceRequest};
use layout_dom_api::LayoutDom;

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");

struct Fonts;

impl ResourceFetcher for Fonts {
    fn fetch_request(&self, _request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        None
    }

    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        (!url.ends_with("lost.ttf")).then(|| AHEM.to_vec())
    }
}

fn host_font(address: &str) -> ResolvedResource {
    ResolvedResource {
        kind: ResourceKind::Font,
        authored_url: address.to_owned(),
        resolved_url: address.to_owned(),
        final_url: address.to_owned(),
        content_type: Some("font/ttf".to_owned()),
        bytes: AHEM.to_vec(),
    }
}

fn livery(session: &mut Box<dyn DocumentSession<netrender::Scene>>) -> &mut LiveryDocumentSession {
    session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("a Livery session")
}

#[test]
fn only_a_font_the_host_adds_is_known_by_its_own_name() {
    let page = "<!DOCTYPE html><style>\
        @font-face { src: url(nameless.ttf) }\
        @font-face { font-family: Drawing; src: url(drawing.svg) format('svg'), url(drawing.ttf) }\
        @font-face { font-family: Lost; src: url(lost.ttf) }\
        b { display: inline-block; font: 10px Ahem } i { display: inline-block; font: 10px Drawing }\
        u { display: inline-block; font: 10px Lost }</style><b>iiii</b><i>iiii</i><u>iiii</u>";
    let request = SessionSpawnRequest::new("https://example.test/page.html")
        .with_body(page)
        .with_viewport(320, 240);
    let mut session = LiverySessionEngine::new(Fonts)
        .spawn(&request)
        .expect("the page opens");
    let mut widths = |added: Option<&str>| {
        if let Some(address) = added {
            let session = livery(&mut session);
            let mut resources = session.resource_set().clone();
            resources.resources.push(host_font(address));
            session
                .replace_resource_bytes(resources)
                .expect("the same sheets");
        }
        let _ = session.frame(320, 240);
        let document = livery(&mut session).document();
        let dom = document.dom();
        let mut found = Vec::new();
        let mut nodes = vec![dom.document()];
        while let Some(node) = nodes.pop() {
            let name = dom.element_name(node).map(|name| name.local.to_string());
            if matches!(name.as_deref(), Some("b" | "i" | "u")) {
                found.push(document.computed_style(node, "width") == Some("40px".to_owned()));
            }
            nodes.extend(dom.dom_children(node));
        }
        found.reverse();
        found
    };
    assert_eq!(widths(None), [false, true, false]);
    let lost = Some("https://example.test/lost.ttf");
    assert_eq!(widths(lost), [false, true, true]);
    assert_eq!(widths(Some("mere:pelt/host-font/0")), [true; 3]);
    assert_eq!(widths(Some("mere:pelt/host-font/1")), [true; 3]);
}
