// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[cfg(feature = "livery")]
#[path = "tests/text_input.rs"]
mod text_input_tests;

use std::any::Any;

use document_session_api::session_engine::SessionRegistry;
use document_session_api::session_engine::{
    DocumentClip, DocumentClipArtifact, DocumentClipArtifactRole, DocumentFindDirection,
    DocumentFindMatch, DocumentFindQuery, DocumentFindReveal, DocumentFindState, DocumentSession,
    DocumentZoomState, SessionButtonState, SessionClick, SessionCursor, SessionEffect,
    SessionEngine, SessionError, SessionFocusDirection, SessionFormMethod, SessionFormSubmission,
    SessionIme, SessionKey, SessionLink, SessionModifiers, SessionScrollKey, SessionSpawnRequest,
    SessionTextTarget,
};
#[cfg(feature = "livery")]
use document_session_api::{
    DocumentA11yAction, DocumentA11yActionData, DocumentA11yActionRequest, DocumentA11yNodeId,
};
use document_session_api::{DocumentCapabilities, DocumentCapabilityStatus};
#[cfg(feature = "livery")]
use genet_document_resources::{ResourceKind, ResourceLimits, StylesheetOwner};
use genet_host_api::ResourceFetcher;
#[cfg(feature = "livery")]
use genet_host_api::ResourceResponse;
#[cfg(feature = "livery")]
use layout_dom_api::LayoutDom;
use layout_dom_api::{LayoutDomMut, LocalName, Namespace, NodeKind, QualName};
use netrender::Scene;
#[cfg(feature = "livery")]
use std::sync::{Arc, Mutex};

/// Byte source for spawn-with-body tests; never fetches.
#[derive(Clone)]
struct NoFetch;
impl ResourceFetcher for NoFetch {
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

#[cfg(feature = "scripted")]
fn prefetched_http_document_policy<E: script_engine_api::ScriptEngine + 'static>() {
    use document_session_api::HttpDocumentResponse;
    use genet_host_api::{
        DocumentFetchKind, DocumentFetchResult, ResourceFetchResponse, ResourceRequest,
    };

    #[derive(Clone, Default)]
    struct Host(Arc<Mutex<Vec<ResourceRequest>>>);

    impl ResourceFetcher for Host {
        fn fetch(&self, url: &str) -> Option<Vec<u8>> {
            panic!("unexpected byte fetch for {url}");
        }

        fn fetch_request(&self, request: &ResourceRequest) -> Option<ResourceFetchResponse> {
            panic!("unexpected generic fetch for {}", request.url);
        }

        fn fetch_document(
            &self,
            request: &ResourceRequest,
            kind: DocumentFetchKind,
        ) -> DocumentFetchResult {
            assert_eq!(
                kind,
                DocumentFetchKind::Iframe,
                "the host already owns the parent body"
            );
            self.0.lock().unwrap().push(request.clone());
            DocumentFetchResult::Response(ResourceFetchResponse::from_local_plain_get(
                ResourceResponse::new(&request.url, b"<p>child</p>".to_vec()),
            ))
        }
    }

    let host = Host::default();
    let engine = ScriptedSessionEngine::<E, _>::new("prefetched-policy-test", host.clone());
    let response = HttpDocumentResponse::new(
        "https://prefetch.test/final/page",
        [
            ("Referrer-Policy".into(), "unsafe-url".into()),
            ("Set-Cookie".into(), "fixture=value".into()),
            (
                "Content-Security-Policy".into(),
                "upgrade-insecure-requests".into(),
            ),
            ("REFERRER-POLICY".into(), "no-referrer".into()),
            (
                "Content-Security-Policy-Report-Only".into(),
                "block-all-mixed-content".into(),
            ),
        ],
    );
    assert_eq!(response.policy_headers().len(), 3);
    let request = SessionSpawnRequest::new("https://prefetch.test/start#anchor")
        .with_viewport(320, 240)
        .with_body("<iframe src=child></iframe>")
        .with_http_response(Some(response));
    assert!(request.clone().with_body("replacement").http_response.is_none());
    let mut session = engine.spawn(&request).unwrap();
    session.frame(320, 240);
    let requests = host.0.lock().unwrap();
    let [child] = requests.as_slice() else {
        panic!("expected one iframe acquisition, got {requests:?}");
    };
    assert_eq!(child.url, "https://prefetch.test/final/child");
    assert_eq!(
        session.current_address().as_deref(),
        Some("https://prefetch.test/final/page#anchor"),
    );
    assert_eq!(child.referrer, "https://prefetch.test/final/page#anchor");
    assert_eq!(child.referrer_policy, "no-referrer");
    assert!(child.upgrade_insecure_requests);
    assert!(!child.block_all_mixed_content);
}

#[cfg(feature = "scripted")]
#[test]
fn prefetched_http_document_policy_boa() {
    prefetched_http_document_policy::<script_engine_boa::BoaEngine>();
}

#[cfg(feature = "scripted-nova")]
#[test]
fn prefetched_http_document_policy_vano() {
    prefetched_http_document_policy::<script_engine_nova::NovaEngine>();
}

#[cfg(feature = "livery")]
struct ImageFetch {
    bytes: Vec<u8>,
    requests: Arc<Mutex<Vec<String>>>,
}

#[cfg(feature = "livery")]
impl ResourceFetcher for ImageFetch {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        self.requests.lock().unwrap().push(url.to_owned());
        Some(self.bytes.clone())
    }
}

#[cfg(feature = "livery")]
fn livery_node_with_id(
    session: &LiveryDocumentSession,
    wanted_id: &str,
) -> genet_scripted_dom::NodeId {
    fn find(
        dom: &genet_scripted_dom::ScriptedDom,
        node: genet_scripted_dom::NodeId,
        wanted_id: &str,
    ) -> Option<genet_scripted_dom::NodeId> {
        if dom.attribute(node, &Namespace::default(), &LocalName::from("id")) == Some(wanted_id) {
            return Some(node);
        }
        dom.dom_children(node)
            .find_map(|child| find(dom, child, wanted_id))
    }

    let dom = session.document().dom();
    find(dom, dom.document(), wanted_id)
        .unwrap_or_else(|| panic!("expected retained node #{wanted_id}"))
}

#[cfg(feature = "livery")]
struct LinkedResourceFetch {
    image: Vec<u8>,
    font: Vec<u8>,
    requests: Arc<Mutex<Vec<String>>>,
}

#[cfg(feature = "livery")]
impl ResourceFetcher for LinkedResourceFetch {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        self.requests.lock().unwrap().push(url.to_owned());
        match url {
            "https://example.test/docs/styles/site.css" => Some(
                br#".card { display: block; width: 80px; height: 40px; background-image: url(images/hero.png); }
@font-face { font-family: linked; src: url(../fonts/text.woff2); }"#
                    .to_vec(),
            ),
            "https://example.test/docs/styles/images/hero.png" => Some(self.image.clone()),
            "https://example.test/docs/fonts/text.woff2" => Some(self.font.clone()),
            _ => None,
        }
    }
}

#[cfg(feature = "livery")]
struct ImportedSheetFetch;

#[cfg(feature = "livery")]
impl ResourceFetcher for ImportedSheetFetch {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    fn fetch_response(&self, url: &str) -> Option<genet_host_api::ResourceResponse> {
        match url {
            "https://example.test/docs/styles/root.css" => Some(
                genet_host_api::ResourceResponse::new(
                    "https://cdn.example.test/styles/root.css",
                    br#"@import "palette.css"; .card { color: rgb(255, 0, 0); }"#.to_vec(),
                )
                .with_content_type("text/css"),
            ),
            "https://cdn.example.test/styles/palette.css" => Some(
                genet_host_api::ResourceResponse::new(
                    url,
                    br#".card { color: rgb(0, 0, 255); }"#.to_vec(),
                )
                .with_content_type("text/css; charset=utf-8"),
            ),
            _ => None,
        }
    }
}

#[cfg(feature = "livery")]
struct RedirectedDocumentFetch;

#[cfg(feature = "livery")]
impl ResourceFetcher for RedirectedDocumentFetch {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    fn fetch_response(&self, url: &str) -> Option<genet_host_api::ResourceResponse> {
        match url {
            "https://example.test/start" => Some(
                genet_host_api::ResourceResponse::new(
                    "https://cdn.example.test/final/index.html",
                    br#"<link rel="stylesheet" href="site.css"><main class="card"><h1>final base</h1></main>"#
                        .to_vec(),
                )
                .with_content_type("text/html"),
            ),
            "https://cdn.example.test/final/site.css" => Some(
                genet_host_api::ResourceResponse::new(
                    url,
                    br#".card { color: rgb(0, 128, 0); }"#.to_vec(),
                )
                .with_content_type("text/css"),
            ),
            _ => None,
        }
    }
}

#[cfg(feature = "scripted")]
#[test]
fn scripted_session_selects_and_clips_the_live_dom() {
    let engine =
        ScriptedSessionEngine::<script_engine_boa::BoaEngine, _>::new("genet.scripted", NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/report")
        .with_body(
            "<html><head><title>Live Page</title></head><body style=\"margin:0\">\
             <p style=\"margin:0\">before <a id=\"choice\" href=\"/chosen\"></a> and \
             <a href=\"/also\">second link</a> after <a href=\"/outside\">outside</a></p>\
             <script>document.getElementById('choice').appendChild(\
             document.createTextNode('selected link'));</script>\
             </body></html>",
        )
        .with_viewport(640, 200);
    let mut session = engine.spawn(&request).expect("scripted lane spawns");
    let unselected = session.frame(640, 200);
    let unselected_rects = unselected
        .ops
        .iter()
        .filter(|op| matches!(op, netrender::SceneOp::Rect(_)))
        .count();
    let report = session.inspect().expect("live DOM is inspectable");
    assert_eq!(report.title.as_deref(), Some("Live Page"));

    let target = session
        .text_target("selected link")
        .expect("post-script first link resolves to pointer endpoints");
    let second = session
        .text_target("second link")
        .expect("second link resolves to pointer endpoints");
    assert_eq!(
        session.pointer_down(target.anchor[0], target.anchor[1]),
        SessionClick::Handled
    );
    assert!(
        session.pointer_move(second.focus[0], second.focus[1]),
        "the live range extends through ordinary pointer input"
    );
    assert_eq!(
        session.pointer_up(second.focus[0], second.focus[1]),
        SessionClick::Handled
    );
    let selected = session.frame(640, 200);
    let selected_rects = selected
        .ops
        .iter()
        .filter(|op| matches!(op, netrender::SceneOp::Rect(_)))
        .count();
    assert!(
        selected_rects > unselected_rects,
        "the retained live range paints selection geometry"
    );

    let clip = session.clip().expect("live selection supplies a clip");
    assert_eq!(clip.source_url, "https://example.test/report");
    assert_eq!(clip.text, "selected link and second link");
    assert_eq!(clip.links, vec!["/chosen", "/also"]);
    let selector: serde_json::Value =
        serde_json::from_str(clip.selector.as_deref().expect("range selector"))
            .expect("selector is typed JSON");
    assert_eq!(selector["type"], "dom-range");
    assert_eq!(selector["version"], 1);
    assert_eq!(selector["quote"], "selected link and second link");
    assert!(selector["anchor"]["path"].is_array());
    assert!(selector["focus"]["path"].is_array());
}

#[cfg(feature = "scripted")]
#[test]
fn scripted_session_returns_only_uncancelled_external_navigation() {
    let engine =
        ScriptedSessionEngine::<script_engine_boa::BoaEngine, _>::new("genet.scripted", NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/start")
        .with_body(
            r#"<body style="margin:0">
                <style>a { display:block; width:180px; padding:20px; }</style>
                <p>Selection start</p>
                <a href="next.html"><span>Open next</span></a>
                <a id="blocked" href="blocked.html">Stay here</a>
                <a id="changed" href="old.html">Change target</a>
                <script>
                  document.addEventListener('click', function (event) {
                    if (event.target.id === 'blocked') event.preventDefault();
                    if (event.target.id === 'changed') {
                      event.target.setAttribute('href', 'changed.html');
                    }
                  });
                </script>
            </body>"#,
        )
        .with_viewport(640, 200);
    let mut session = engine.spawn(&request).expect("scripted lane spawns");
    let _scene = session.frame(640, 200);
    session.pump(1.0);

    let right_padding = |target: SessionTextTarget| {
        (
            target.focus[0] + 8.0,
            (target.anchor[1] + target.focus[1]) * 0.5,
        )
    };
    let next_text = session
        .text_target("Open next")
        .expect("next link geometry");
    let next_padding = right_padding(next_text);
    assert_eq!(
        session.pointer_down(next_padding.0, next_padding.1),
        SessionClick::Handled,
        "an anchor-padding press starts capture without navigating"
    );
    assert_eq!(
        session.pointer_up(
            next_text.focus[0] - 0.5,
            (next_text.anchor[1] + next_text.focus[1]) * 0.5,
        ),
        SessionClick::Navigate("next.html".to_owned()),
        "release on the same anchor's inline child keeps one activation target"
    );

    assert_eq!(
        session.pointer_down(next_padding.0, next_padding.1),
        SessionClick::Handled
    );
    assert_eq!(
        session.pointer_up(500.0, 190.0),
        SessionClick::Handled,
        "release outside consumes the captured gesture without navigating"
    );
    assert_eq!(
        session.pointer_up(next_padding.0, next_padding.1),
        SessionClick::Miss,
        "a mismatched release clears the retained press"
    );

    let blocked = right_padding(
        session
            .text_target("Stay here")
            .expect("cancelled link geometry"),
    );
    assert_eq!(
        session.pointer_down(blocked.0, blocked.1),
        SessionClick::Handled
    );
    assert_eq!(
        session.pointer_up(blocked.0, blocked.1),
        SessionClick::Handled,
        "preventDefault cancels navigation through the ordinary release path"
    );

    let changed = right_padding(
        session
            .text_target("Change target")
            .expect("mutating link geometry"),
    );
    assert_eq!(
        session.pointer_down(changed.0, changed.1),
        SessionClick::Handled
    );
    assert_eq!(
        session.pointer_up(changed.0, changed.1),
        SessionClick::Navigate("changed.html".to_owned()),
        "the default action reads href after uncancelled listeners run"
    );

    assert_eq!(
        session.pointer_down(blocked.0, blocked.1),
        SessionClick::Handled
    );
    let cancelled = session.input(document_session_api::SessionInput::Cancel);
    assert_eq!(cancelled.effect, SessionEffect::Cancelled);
    assert_eq!(
        session.pointer_up(blocked.0, blocked.1),
        SessionClick::Miss,
        "cancelled capture cannot activate on a later release"
    );

    assert_eq!(
        session.pointer_down(changed.0, changed.1),
        SessionClick::Handled
    );
    let blurred = session.input(document_session_api::SessionInput::Focus(false));
    assert_eq!(blurred.effect, SessionEffect::Handled);
    assert_eq!(
        session.pointer_up(changed.0, changed.1),
        SessionClick::Miss,
        "focus loss clears a captured press before its later release"
    );

    let drag_start = session
        .text_target("Selection start")
        .expect("selection start geometry");
    assert_eq!(
        session.pointer_down(drag_start.anchor[0], drag_start.anchor[1]),
        SessionClick::Handled
    );
    assert!(session.pointer_move(next_text.focus[0], next_text.focus[1]));
    assert_eq!(
        session.pointer_up(next_text.focus[0], next_text.focus[1]),
        SessionClick::Handled,
        "a drag selection ending on a link wins over navigation"
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_routes_retained_structural_and_text_paint() {
    let mut registry: SessionRegistry<Scene> = SessionRegistry::new();
    registry.register(Box::new(LiverySessionEngine::new(NoFetch)));
    assert!(registry.contains(document_session_api::engine_ids::ENGINE_GENET_LIVERY));

    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body(
            r#"<html><head><style>.card { background-color: navy; color: white; width: 120px; }</style></head><body><div class="card">Livery <span>session</span></div></body></html>"#,
        )
        .with_viewport(320, 240);
    let mut session = registry
        .spawn(
            document_session_api::engine_ids::ENGINE_GENET_LIVERY,
            &request,
        )
        .expect("registered Livery lane spawns from body");

    let first = session.frame(320, 240);
    assert!(
        first
            .ops
            .iter()
            .any(|operation| matches!(operation, netrender::SceneOp::Rect(_)))
    );
    assert!(
        first
            .ops
            .iter()
            .any(|operation| matches!(operation, netrender::SceneOp::GlyphRun(_)))
    );
    let concrete = session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("session keeps its concrete Livery owner");
    let generation = concrete.document().generation();
    let shape_count = concrete.document().text_system().shape_count();
    assert_eq!(concrete.last_error(), None);

    let _cached = session.frame(320, 240);
    let concrete = session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("session keeps its concrete Livery owner");
    assert_eq!(concrete.document().generation(), generation);
    assert_eq!(concrete.document().text_system().shape_count(), shape_count);
    assert!(!session.scroll_by(0.0, 100.0));
    assert_eq!(session.click_at(20.0, 20.0), SessionClick::Miss);
}

#[cfg(feature = "livery")]
#[test]
fn unsupported_css_borders_keep_the_rest_of_the_document_visible() {
    for border in [
        "<hr>",
        "<div style='height: 20px; border-bottom: 1px dashed red'></div>",
    ] {
        let body = format!("<p>Above</p>{border}<p>Below</p>");
        let request = SessionSpawnRequest::new("https://border.test/")
            .with_body(&body)
            .with_viewport(400, 240);
        let mut boxed = LiverySessionEngine::new(NoFetch).spawn(&request).unwrap();
        let session = boxed.as_any().downcast_mut::<LiveryDocumentSession>().unwrap();
        let scene = session.frame(400, 240);
        assert_eq!(session.last_error(), None, "{border}");
        assert_eq!(scene.iter_glyph_runs().count(), 2, "{border}");
        assert!(
            scene.ops.iter().any(|op| matches!(op, netrender::SceneOp::Shape(_))),
            "{border}",
        );
    }
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_paints_groove_after_border_style_mutation() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body("<html><body><div id='target' style='width: 32px; height: 32px; border: 4px solid red'></div></body></html>")
        .with_viewport(64, 64);
    let mut session = engine.spawn(&request).expect("retained Livery session");
    assert!(!session.try_frame(64, 64).expect("valid frame").ops.is_empty());

    let concrete = session.as_any().downcast_mut::<LiveryDocumentSession>().unwrap();
    let target = livery_node_with_id(concrete, "target");
    concrete.doc.mutate_dom(|dom| {
        dom.set_attribute(
            target,
            QualName::new(None, Namespace::default(), LocalName::from("style")),
            "width: 32px; height: 32px; border: 4px groove red",
        );
    });
    let scene = session.try_frame(64, 64).expect("groove frame");
    for color in [[0.67, 0.0, 0.0, 1.0], [1.0, 0.33, 0.33, 1.0]] {
        assert!(scene.ops.iter().any(|op| matches!(
            op, netrender::SceneOp::Shape(shape) if shape.fill_color == Some(color)
        )));
    }
    let concrete = session.as_any().downcast_mut::<LiveryDocumentSession>().unwrap();
    assert_eq!(concrete.last_error(), None);

    concrete.doc.mutate_dom(|dom| {
        dom.set_attribute(
            target,
            QualName::new(None, Namespace::default(), LocalName::from("style")),
            "width: 32px; height: 32px; border: 4px solid red",
        );
    });
    assert!(!session.try_frame(64, 64).expect("corrected frame").ops.is_empty());
    let concrete = session.as_any().downcast_mut::<LiveryDocumentSession>().unwrap();
    assert_eq!(concrete.last_error(), None);
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_paints_blurred_shadows_in_css_order() {
    use netrender::SceneOp;

    let request = SessionSpawnRequest::new("https://shadow.test/")
        .with_body(r#"<style>
            body { margin: 0; background: white }
            div { position: absolute; width: 32px; height: 32px; background: white }
            #outset { left: 16px; top: 16px; box-shadow: 0 0 8px black }
            #inset { left: 56px; top: 56px; border: 2px solid red; box-shadow: inset 4px 4px 8px black }
        </style><div id="outset"></div><div id="inset"></div>"#)
        .with_viewport(96, 96);
    let mut session = LiverySessionEngine::new(NoFetch).spawn(&request).unwrap();
    let scene = session.try_frame(96, 96).unwrap();
    let shadow_at = |inset| {
        scene.ops.iter().position(|op| matches!(op, SceneOp::BoxShadow(s) if s.invert == inset))
            .expect("blurred shadow reaches the scene")
    };
    let outset = shadow_at(false);
    let inset = shadow_at(true);
    assert!(matches!(&scene.ops[outset + 1], SceneOp::Rect(rect) if rect.x0 == 16.0));
    assert!(matches!(&scene.ops[inset - 1], SceneOp::Rect(rect) if rect.x0 == 56.0));
    assert!(matches!(
        &scene.ops[inset],
        SceneOp::BoxShadow(shadow) if shadow.clip.local_aabb() == Some([58.0, 58.0, 90.0, 90.0])
    ));
}

#[cfg(feature = "livery")]
#[test]
fn default_iframe_border_draws_without_losing_parent_paint() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body("<p>Parent text</p><iframe></iframe>")
        .with_viewport(400, 300);
    let mut session = engine.spawn(&request).expect("iframe session");
    let scene = session.try_frame(400, 300).expect("UA inset border draws a fallback");
    assert!(scene.iter_glyph_runs().next().is_some());
    assert!(scene.ops.iter().any(|op| matches!(op, netrender::SceneOp::Shape(_))));
}

#[cfg(feature = "scripted")]
#[test]
fn scripted_session_uses_solid_fallback_after_border_style_mutation() {
    let engine =
        ScriptedSessionEngine::<script_engine_boa::BoaEngine, _>::new("genet.scripted", NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body("<body><div id='target' style='width: 32px; height: 32px; border: 4px solid red'></div></body>")
        .with_viewport(64, 64);
    let mut session = engine.spawn(&request).expect("scripted session");
    assert!(!session.try_frame(64, 64).expect("valid frame").ops.is_empty());

    let concrete = session
        .as_any()
        .downcast_mut::<ScriptedDocumentSession<script_engine_boa::BoaEngine>>()
        .unwrap();
    concrete.document_mut().evaluate("document.getElementById('target').setAttribute('style', 'width: 32px; height: 32px; border: 4px double red')")
        .expect("change border style");
    let scene = session.try_frame(64, 64).expect("double draws a fallback");
    assert!(scene.ops.iter().any(|op| matches!(
        op, netrender::SceneOp::Shape(shape) if shape.fill_color == Some([1.0, 0.0, 0.0, 1.0])
    )));

    let concrete = session
        .as_any()
        .downcast_mut::<ScriptedDocumentSession<script_engine_boa::BoaEngine>>()
        .unwrap();
    assert_eq!(concrete.last_error(), None);
    concrete.document_mut().evaluate("document.getElementById('target').setAttribute('style', 'width: 32px; height: 32px; border: 4px solid red')")
        .expect("restore supported border");
    assert!(!session.try_frame(64, 64).expect("corrected frame").ops.is_empty());
    let concrete = session
        .as_any()
        .downcast_mut::<ScriptedDocumentSession<script_engine_boa::BoaEngine>>()
        .unwrap();
    assert_eq!(concrete.last_error(), None);
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_activates_the_first_matching_text_directive() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new(
        "https://example.test/article#:~:text=missing&text=prefix-,target,end,-suffix",
    )
    .with_body(
        r#"<html><head><style>body { margin: 0; }</style></head><body>
            <div style="height: 900px"></div><p>prefix target end suffix</p>
            </body></html>"#,
    )
    .with_viewport(320, 160);
    let mut session = engine.spawn(&request).expect("livery session spawns");

    let scene = session.frame(320, 160);
    let concrete = session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("retained static session");
    let selection = concrete
        .document()
        .text_selection()
        .expect("the second directive matched in source order");
    assert_eq!(selection.text, "target end");
    assert!(
        concrete.document().scroll().1 > 0.0,
        "activation reveals the retained match"
    );
    assert!(
        scene
            .ops
            .iter()
            .any(|operation| matches!(operation, netrender::SceneOp::Rect(_))),
        "the selection is emitted as scene indication geometry"
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_falls_back_to_the_ordinary_element_fragment() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request =
        SessionSpawnRequest::new("https://example.test/article#fallback:~:text=not-present")
            .with_body(
                r#"<html><head><style>body { margin: 0; }</style></head><body>
            <div style="height: 900px"></div><p id="fallback">ordinary fallback</p>
            </body></html>"#,
            )
            .with_viewport(320, 160);
    let mut session = engine.spawn(&request).expect("livery session spawns");

    let _scene = session.frame(320, 160);
    let concrete = session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("retained static session");
    assert!(concrete.document().text_selection().is_none());
    assert!(
        concrete.document().scroll().1 > 0.0,
        "an unmatched text directive falls through to #fallback"
    );
}

/// Page zoom is a document scale the host requests and the engine bounds:
/// the requested factor comes back untouched for the host to persist, while
/// `applied` is what this lane could honour.
#[cfg(feature = "livery")]
#[test]
fn livery_page_zoom_reports_requested_and_clamped_applied() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body("<html><body><p>zoom</p></body></html>")
        .with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("livery lane spawns");

    let state = session
        .set_page_zoom(1.25)
        .expect("livery honours page zoom");
    assert_eq!(state.requested, 1.25);
    assert_eq!(state.applied, 1.25);
    assert_eq!((state.min, state.max), (0.25, 5.0));
    assert_eq!(
        session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .expect("livery session remains observable")
            .page_zoom(),
        1.25
    );

    let state = session
        .set_page_zoom(12.0)
        .expect("an out-of-range request");
    assert_eq!(state.requested, 12.0, "the request stays the caller's");
    assert_eq!(state.applied, 5.0, "the engine owns its bounds");

    let state = session
        .set_page_zoom(0.05)
        .expect("an out-of-range request");
    assert_eq!(state.requested, 0.05);
    assert_eq!(state.applied, 0.25);

    let state = session.set_page_zoom(1.0).expect("reset is factor 1.0");
    assert_eq!(state.applied, 1.0);
}

/// Zoom is a user-agent document scale, not a CSS `zoom`: the CSS viewport
/// shrinks by the factor, so a `max-width` media query flips at a wider
/// presentation viewport than its own boundary.
#[cfg(feature = "livery")]
#[test]
fn livery_page_zoom_shrinks_the_css_viewport_media_queries_see() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                .grow { height: 100px; }
                @media (max-width: 500px) { .grow { height: 900px; } }
            </style></head><body><div class="grow"></div></body></html>"#,
        )
        .with_viewport(600, 300);
    let mut session = engine.spawn(&request).expect("livery lane spawns");

    let _scene = session.frame(600, 300);
    assert!(
        session.content_height(600, 300) < 500,
        "a 600px presentation viewport is a 600px CSS viewport at 100 %"
    );

    session
        .set_page_zoom(1.25)
        .expect("livery honours page zoom");
    let _scene = session.frame(600, 300);
    let content = session.content_height(600, 300);
    assert!(
        content > 1000,
        "the 480px CSS viewport matches the query and the 900px block \
         scales back up: {content}"
    );
}

/// The boundary space is stable: link rects leave in presentation space and
/// pointer coordinates arrive in it, so one visual point keeps resolving to
/// the same node as the document scales under it.
#[cfg(feature = "livery")]
#[test]
fn livery_page_zoom_keeps_hit_testing_at_the_same_visual_point() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                a { display: block; height: 20px; width: 100px; }
            </style></head><body><a href="/next">next</a></body></html>"#,
        )
        .with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("livery lane spawns");
    let _scene = session.frame(320, 240);

    let rect = session
        .links()
        .into_iter()
        .next()
        .expect("retained link")
        .rect;
    assert!((rect[2] - 100.0).abs() < 1.0, "{rect:?}");
    assert_eq!(
        session.click_at(rect[0] + 10.0, rect[1] + 5.0),
        SessionClick::Navigate("/next".to_owned())
    );
    // Activation restyles the anchor, so the retained layout the hit table
    // reads is only current again after the next frame.
    let _scene = session.frame(320, 240);
    assert_eq!(session.click_at(110.0, 5.0), SessionClick::Miss);

    session
        .set_page_zoom(1.25)
        .expect("livery honours page zoom");
    let _scene = session.frame(320, 240);

    let zoomed = session
        .links()
        .into_iter()
        .next()
        .expect("retained link")
        .rect;
    assert!(
        (zoomed[2] - 125.0).abs() < 1.0,
        "the reported rect is presentation space: {zoomed:?}"
    );
    assert_eq!(
        session.click_at(rect[0] + 10.0, rect[1] + 5.0),
        SessionClick::Navigate("/next".to_owned()),
        "the same visual point still hits the link"
    );
    let _scene = session.frame(320, 240);
    assert_eq!(
        session.click_at(110.0, 5.0),
        SessionClick::Navigate("/next".to_owned()),
        "and the point the grown link now covers hits it too"
    );
}

/// A find reveal is a document offset the host applies in presentation
/// space, so it scales with zoom and survives the round trip back into the
/// retained CSS-space scroll.
#[cfg(feature = "livery")]
#[test]
fn livery_page_zoom_keeps_find_reveal_in_presentation_space() {
    fn reveal(state: &DocumentFindState) -> f32 {
        match state.current_match().expect("a current match").reveal {
            DocumentFindReveal::ScrollY(y) => y,
            DocumentFindReveal::EngineManaged => panic!("the livery lane reveals by offset"),
        }
    }

    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/find")
        .with_body(
            r#"<html><head><style>html, body { margin: 0; padding: 0; }</style></head>
            <body><div style="height: 1200px"></div><p>Last finding.</p>
            <div style="height: 1200px"></div></body></html>"#,
        )
        .with_viewport(480, 240);
    let mut session = engine.spawn(&request).expect("livery lane spawns");
    let _scene = session.frame(480, 240);

    let query = DocumentFindQuery::new("finding");
    let at_100 = reveal(&session.document_find(&query).expect("retained find"));
    assert!(at_100 > 1000.0, "the match sits below the fold: {at_100}");

    session
        .set_page_zoom(1.25)
        .expect("livery honours page zoom");
    let _scene = session.frame(480, 240);
    let at_125 = reveal(&session.document_find(&query).expect("retained find"));
    assert!(
        (at_125 - at_100 * 1.25).abs() < 1.0,
        "the reveal offset scales with the document: {at_100} {at_125}"
    );

    let concrete = session
        .as_any()
        .downcast_ref::<LiveryDocumentSession>()
        .expect("session keeps its concrete Livery owner");
    let scrolled = concrete.document().scroll().1;
    assert!(
        (at_125 / 1.25 - 24.0 - scrolled).abs() < 1.0,
        "the same offset converts back into the retained CSS scroll: \
         {at_125} {scrolled}"
    );
}

/// The livery lane's structural report through the trait — the same
/// contract the static lane serves, so a viewer override to livery keeps
/// the Inspector/a11y read instead of degrading to "none for this lane".
#[cfg(feature = "livery")]
#[test]
fn livery_session_reports_structure_through_the_trait() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body(
            "<html><head><title>The Page</title></head>\
             <body><h1>Heading</h1><a href=\"/next\">next</a></body></html>",
        )
        .with_viewport(640, 480);
    let mut session = engine.spawn(&request).expect("livery lane spawns");
    let report = session
        .inspect()
        .expect("the livery lane has a structural read");
    assert_eq!(report.title.as_deref(), Some("The Page"));
    assert_eq!(report.headings, vec!["Heading"]);
    assert_eq!(report.links, vec!["/next"]);

    let _scene = session.frame(640, 480);
    let link = session.links().into_iter().next().expect("retained link");
    let pointer = |state| document_session_api::SessionInput::PointerButton {
        x: link.rect[0] + 2.0,
        y: link.rect[1] + 2.0,
        button: document_session_api::SessionPointerButton::Primary,
        state,
        modifiers: SessionModifiers::default(),
    };
    let pressed = session.input(pointer(SessionButtonState::Pressed));
    assert_eq!(pressed.effect, SessionEffect::Handled);
    assert_eq!(pressed.capture, Some(true));
    let released = session.input(pointer(SessionButtonState::Released));
    assert_eq!(released.effect, SessionEffect::Navigate("/next".to_owned()));
    assert_eq!(released.capture, Some(false));
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_retains_structural_find_and_wraps_reveal() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/find")
        .with_body(
            "<html><body><h1>Finding heading</h1><p>First finding.</p>\
             <div style=\"height: 1200px\"></div><p>Last finding.</p></body></html>",
        )
        .with_viewport(480, 240);
    let mut session = engine.spawn(&request).expect("livery lane spawns");
    let _ = session.frame(480, 240);

    let capabilities = session.document_capabilities();
    assert_eq!(
        capabilities.find_in_page,
        DocumentCapabilityStatus::Supported
    );
    assert_eq!(capabilities.page_zoom, DocumentCapabilityStatus::Supported);
    assert!(matches!(
        capabilities.page_capture,
        DocumentCapabilityStatus::Unsupported { .. }
    ));
    assert!(matches!(
        capabilities.navigation,
        DocumentCapabilityStatus::Partial { .. }
    ));

    let state = session
        .document_find(&DocumentFindQuery::new("finding"))
        .expect("livery supplies retained find");
    assert_eq!(state.matches.len(), 3);
    assert_eq!(state.count, 3);
    assert_eq!(state.current, Some(0));
    assert_eq!(
        state.current_match().and_then(|item| item.role.as_deref()),
        Some("heading")
    );
    assert_eq!(
        state.current_match().map(|item| item.label.as_str()),
        Some("Finding heading")
    );

    let state = session
        .document_find_step(DocumentFindDirection::Previous)
        .expect("previous wraps");
    assert_eq!(state.current, Some(2));
    assert_eq!(
        state.current_match().map(|item| item.label.as_str()),
        Some("Last finding.")
    );
    let concrete = session
        .as_any_ref()
        .downcast_ref::<LiveryDocumentSession>()
        .expect("livery session remains concrete");
    assert!(
        concrete.document().scroll().1 > 0.0,
        "wrapped match is revealed"
    );
    assert!(concrete.document().text_selection().is_some());

    let state = session
        .document_find_step(DocumentFindDirection::Next)
        .expect("next wraps");
    assert_eq!(state.current, Some(0));

    let changed = session
        .document_find(&DocumentFindQuery::new("LAST"))
        .expect("query replacement recomputes the model");
    assert_eq!(changed.matches.len(), 1);
    assert_eq!(changed.current, Some(0));
    assert_eq!(changed.matches[0].role.as_deref(), Some("paragraph"));
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_clip_retains_the_source_response() {
    let engine = LiverySessionEngine::new(NoFetch);
    let body = "<html><head><title>The Page</title></head><body><main>\
                <h1>Heading</h1><p>A useful finding.</p></main></body></html>";
    let request = SessionSpawnRequest::new("https://example.test/report")
        .with_body(body)
        .with_content_type("text/html; charset=utf-8");
    let session = engine.spawn(&request).expect("livery lane spawns");
    let clip = session.clip().expect("the livery lane can supply a clip");

    assert_eq!(clip.artifacts.len(), 1);
    assert_eq!(
        clip.artifacts[0].role,
        DocumentClipArtifactRole::SourceResponse
    );
    assert_eq!(clip.artifacts[0].media_type, "text/html; charset=utf-8");
    assert_eq!(
        clip.artifacts[0].canonical_uri,
        "https://example.test/report"
    );
    assert_eq!(clip.artifacts[0].bytes, body.as_bytes());
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_pointer_selection_scopes_clip_and_selector() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/report")
        .with_body(
            "<html><head><title>The Page</title><style>\
             html, body, p { margin: 0; padding: 0; }\
             </style></head><body><p>before \
             <a href=\"/chosen\">selected link</a> after \
             <a href=\"/outside\">outside</a></p></body></html>",
        )
        .with_viewport(640, 200);
    let mut session = engine.spawn(&request).expect("spawns");
    let unselected = session.frame(640, 200);
    let unselected_rects = unselected
        .ops
        .iter()
        .filter(|op| matches!(op, netrender::SceneOp::Rect(_)))
        .count();
    let target = session
        .text_target("selected link")
        .expect("Livery source ranges resolve to pointer endpoints");

    assert_eq!(
        session.pointer_down(target.anchor[0], target.anchor[1]),
        SessionClick::Handled
    );
    assert!(
        session.pointer_move(target.focus[0], target.focus[1]),
        "the range extends through ordinary pointer input"
    );
    assert_eq!(
        session.pointer_up(target.focus[0], target.focus[1]),
        SessionClick::Handled
    );

    let selected = session.frame(640, 200);
    let selected_rects = selected
        .ops
        .iter()
        .filter(|op| matches!(op, netrender::SceneOp::Rect(_)))
        .count();
    assert!(
        selected_rects > unselected_rects,
        "the retained Livery range paints selection geometry"
    );

    let clip = session.clip().expect("selection supplies a clip");
    assert_eq!(clip.source_url, "https://example.test/report");
    assert_eq!(clip.text, "selected link");
    assert_eq!(clip.links, vec!["/chosen"]);
    let selector: serde_json::Value =
        serde_json::from_str(clip.selector.as_deref().expect("range selector"))
            .expect("selector is typed JSON");
    assert_eq!(selector["type"], "dom-range");
    assert_eq!(selector["version"], 1);
    assert_eq!(selector["quote"], "selected link");
    assert!(selector["anchor"]["path"].is_array());
    assert!(selector["focus"]["path"].is_array());
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_routes_scroll_focus_and_links() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body(
            r##"<html><head><style>
                html, body { margin: 0; padding: 0; }
                .link, .target { display: block; width: 100px; height: 20px; }
                .spacer { height: 500px; }
            </style></head><body>
                <a class="link" href="#target">top</a>
                <div class="spacer"></div>
                <div id="target" class="target">target</div>
            </body></html>"##,
        )
        .with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("spawns");
    let _scene = session.frame(320, 240);

    assert!(session.content_height(320, 240) > 240);
    let link = session.links().into_iter().next().expect("retained link");
    let click = session.click_at(link.rect[0] + 5.0, link.rect[1] + 5.0);
    assert_eq!(click, SessionClick::Handled);
    assert!(session.scroll_for_key(SessionScrollKey::Home));
    assert!(session.scroll_by(0.0, 100.0));
    assert!(session.scroll_for_key(SessionScrollKey::Home));
    assert!(session.scroll_at(10.0, 10.0, 0.0, 100.0));
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_replaces_accessible_native_text_values() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("fixtures/form/index.html")
        .with_body(
            r#"<html><body><form action="result.html" method="get">
                <input id="query" name="query" type=" EMAIL " value="cedar">
                <textarea id="note" name="note">old note</textarea>
            </form></body></html>"#,
        )
        .with_viewport(400, 240);
    let mut boxed = engine.spawn(&request).expect("form session spawns");
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("Livery engine retains its concrete session");
    let query = livery_node_with_id(session, "query");
    let note = livery_node_with_id(session, "note");
    let query_id = session.document().dom().opaque_id(query);
    let note_id = session.document().dom().opaque_id(note);

    assert!(session.replace_accessible_text_value(query_id, "birch"));
    assert_eq!(session.attribute(query, "value"), Some("cedar"));
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(query)
            .unwrap()
            .value,
        "birch"
    );
    assert_eq!(
        session
            .editor
            .as_ref()
            .map(|editor| (editor.node, editor.kind)),
        Some((query, EditableKind::Input))
    );
    assert_eq!(
        session.form_submission("fallback.html").fields,
        [
            ("query".to_owned(), "birch".to_owned()),
            ("note".to_owned(), "old note".to_owned()),
        ]
    );

    assert!(session.replace_accessible_text_value(note_id, "new note"));
    assert_eq!(
        session.text_content(note),
        "old note",
        "author children remain the default value"
    );
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(note)
            .unwrap()
            .value,
        "new note"
    );
    assert_eq!(
        session
            .editor
            .as_ref()
            .map(|editor| (editor.node, editor.kind)),
        Some((note, EditableKind::Textarea))
    );
    let submission = session.form_submission("fallback.html");
    assert_eq!(submission.action, "result.html");
    assert_eq!(submission.method, SessionFormMethod::Get);
    assert_eq!(
        submission.fields,
        [
            ("query".to_owned(), "birch".to_owned()),
            ("note".to_owned(), "new note".to_owned()),
        ]
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_rejects_inaccessible_native_text_value_replacements_and_text_edits() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("fixtures/form/index.html")
        .with_body(
            r#"<html><body><form action="result.html">
                <input id="disabled" disabled value="locked">
                <textarea id="readonly" readonly>fixed</textarea>
                <input id="aria-disabled" aria-disabled=" TRUE " value="aria locked">
                <textarea id="aria-readonly" aria-readonly="true">aria fixed</textarea>
                <input id="checkbox" type="checkbox" value="on">
                <input id="password" type="password" value="secret">
                <button id="disabled-submit" disabled tabindex="0" type="submit">send</button>
            </form></body></html>"#,
        )
        .with_viewport(400, 240);
    let mut boxed = engine.spawn(&request).expect("control session spawns");
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("Livery engine retains its concrete session");
    let disabled = livery_node_with_id(session, "disabled");
    let readonly = livery_node_with_id(session, "readonly");
    let aria_disabled = livery_node_with_id(session, "aria-disabled");
    let aria_readonly = livery_node_with_id(session, "aria-readonly");
    let checkbox = livery_node_with_id(session, "checkbox");
    let password = livery_node_with_id(session, "password");
    let disabled_submit = livery_node_with_id(session, "disabled-submit");
    let disabled_id = session.document().dom().opaque_id(disabled);
    let readonly_id = session.document().dom().opaque_id(readonly);
    let aria_disabled_id = session.document().dom().opaque_id(aria_disabled);
    let aria_readonly_id = session.document().dom().opaque_id(aria_readonly);
    let checkbox_id = session.document().dom().opaque_id(checkbox);
    let password_id = session.document().dom().opaque_id(password);

    assert!(!session.replace_accessible_text_value(disabled_id, "changed"));
    assert!(!session.replace_accessible_text_value(readonly_id, "changed"));
    assert!(!session.replace_accessible_text_value(aria_disabled_id, "changed"));
    assert!(!session.replace_accessible_text_value(aria_readonly_id, "changed"));
    assert!(!session.replace_accessible_text_value(checkbox_id, "changed"));
    assert!(!session.replace_accessible_text_value(password_id, "changed"));
    assert!(
        !session.replace_accessible_text_value(u64::MAX, "changed"),
        "malformed or foreign local IDs are inert"
    );
    assert_eq!(session.attribute(disabled, "value"), Some("locked"));
    assert_eq!(session.text_content(readonly), "fixed");
    assert_eq!(
        session.attribute(aria_disabled, "value"),
        Some("aria locked")
    );
    assert_eq!(session.text_content(aria_readonly), "aria fixed");
    assert_eq!(session.attribute(checkbox, "value"), Some("on"));
    assert_eq!(session.attribute(password, "value"), Some("secret"));
    assert!(
        session.editor.is_none(),
        "rejected controls do not take edit focus"
    );

    for node in [disabled, readonly, aria_disabled, aria_readonly] {
        // Clicking can invalidate retained layout through focus styling. Render
        // the next frame before resolving the next control's hit geometry.
        let _scene = session.frame(400, 240);
        let [x, y, width, height] = session.document().fragment_rect(node).unwrap_or_else(|| {
            panic!(
                "native control {:?} has retained geometry",
                session.attribute(node, "id")
            )
        });
        let _ = session.click_at(x + width * 0.5, y + height * 0.5);
        assert!(
            !session.text_input("changed"),
            "disabled and readonly controls reject ordinary text input"
        );
        assert_eq!(
            session.key_input(
                SessionKey::Enter,
                SessionButtonState::Pressed,
                SessionModifiers::default(),
                false,
            ),
            SessionEffect::Ignored,
            "disabled and readonly controls do not retain a form submit target"
        );
    }
    assert_eq!(session.attribute(disabled, "value"), Some("locked"));
    assert_eq!(session.text_content(readonly), "fixed");
    assert_eq!(
        session.attribute(aria_disabled, "value"),
        Some("aria locked")
    );
    assert_eq!(session.text_content(aria_readonly), "aria fixed");
    let _scene = session.frame(400, 240);
    let [x, y, width, height] = session
        .document()
        .fragment_rect(disabled_submit)
        .expect("disabled submit has retained geometry");
    assert!(
        !matches!(
            session.click_at(x + width * 0.5, y + height * 0.5),
            SessionClick::Submit(_)
        ),
        "a disabled submit control is inert under physical click"
    );
    assert_eq!(
        session.key_input(
            SessionKey::Enter,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false,
        ),
        SessionEffect::Ignored,
        "a disabled submit control cannot retain an Enter submit target"
    );
    let mut focusable = Vec::new();
    session.collect_focusable(session.document().dom().document(), &mut focusable);
    assert!(
        !focusable.contains(&disabled_submit),
        "a disabled tabindex submit control stays out of sequential focus"
    );
    session.focused_node = None;
    session.active_form = None;
    let _scene = session.frame(400, 240);
    assert!(session.focus_move(SessionFocusDirection::Forward));
    assert_ne!(session.focused_node, Some(disabled_submit));
    assert_eq!(
        session.key_input(
            SessionKey::Enter,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false,
        ),
        SessionEffect::Ignored,
        "Tab cannot leave a disabled submit control armed for Enter"
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_projects_accessible_pointer_targets_in_css_space() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                #scroller { width: 100px; height: 40px; overflow-y: auto; }
                #before { height: 30px; }
                #target, #label { display: block; width: 100px; height: 40px; }
                #tail { height: 120px; }
            </style></head><body><div id="scroller"><div id="before"></div>
            <a id="target" href="/next"><span id="label">Open</span></a>
            <div id="tail"></div></div></body></html>"#,
        )
        .with_viewport(320, 160);
    let mut boxed = engine.spawn(&request).expect("Livery session spawns");
    boxed
        .set_page_zoom(1.25)
        .expect("Livery accepts the focused page zoom");
    let _scene = boxed.frame(320, 160);
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("Livery engine retains its concrete session");
    let scroller = livery_node_with_id(session, "scroller");
    let target = livery_node_with_id(session, "target");
    let target_id = session.document().dom().opaque_id(target);
    assert!(session.doc.scroll_at(5.0, 5.0, 0.0, 45.0));

    let css = session
        .document()
        .accessible_pointer_target(target)
        .expect("partly visible link has a CSS-space target");
    assert_eq!(
        session.accessible_pointer_target(target_id),
        Some(css),
        "the concrete session preserves Livery's CSS coordinate ownership"
    );
    assert_eq!(
        session.click_at(css.0 * 1.25, css.1 * 1.25),
        SessionClick::Navigate("/next".to_owned()),
        "the host-side CSS-to-presentation transform reaches normal Livery input"
    );
    assert!(
        session
            .document()
            .element_scroll()
            .get(&scroller)
            .is_some_and(|&(_, y)| y > 0.0),
        "activation leaves the nested retained scroll state in Livery"
    );
    assert_eq!(
        session.accessible_pointer_target(u64::MAX),
        None,
        "foreign local ids are inert"
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_accessibility_projection_revisions_follow_semantics_and_geometry() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body(
            r#"<html><body>
                <a id="next" href="/next">Next page</a>
                <input id="query" aria-label="Search" value="cedar">
            </body></html>"#,
        )
        .with_viewport(400, 240);
    let mut boxed = engine.spawn(&request).expect("Livery session spawns");
    let _scene = boxed.frame(400, 240);
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("Livery engine retains its concrete session");

    let first = session
        .accessibility_projection()
        .expect("retained layout supplies an accessibility projection");
    let next = livery_node_with_id(session, "next");
    let next_id = DocumentA11yNodeId::new(session.document().dom().opaque_id(next));
    let next_node = first.node(next_id).expect("link is projected");
    assert_eq!(next_node.name.as_deref(), Some("Next page"));
    assert!(next_node.actions.contains(&DocumentA11yAction::Click));

    let unchanged = session
        .accessibility_projection()
        .expect("unchanged projection remains available");
    assert_eq!(unchanged.revision(), first.revision());
    assert_eq!(unchanged.nodes(), first.nodes());

    session
        .set_page_zoom(1.25)
        .expect("Livery accepts page zoom");
    let zoomed = session
        .accessibility_projection()
        .expect("zoomed projection remains available");
    assert!(
        zoomed.revision() > first.revision(),
        "presentation geometry changes advance the projection revision"
    );
    let zoomed_node = zoomed.node(next_id).expect("link remains projected");
    assert_ne!(zoomed_node.bounds, next_node.bounds);
}

#[cfg(feature = "livery")]
#[test]
fn livery_accessibility_projection_uses_zoomed_bounds_and_click_targets() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                #target { display: block; width: 100px; height: 30px; }
            </style></head><body><a id="target" href="/next">Open</a></body></html>"#,
        )
        .with_viewport(320, 160);
    let mut boxed = engine.spawn(&request).expect("Livery session spawns");
    boxed.set_page_zoom(1.25).expect("page zoom is supported");
    let _scene = boxed.frame(320, 160);
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("Livery engine retains its concrete session");
    let target = livery_node_with_id(session, "target");
    let target_id = DocumentA11yNodeId::new(session.document().dom().opaque_id(target));
    let projection = session
        .accessibility_projection()
        .expect("retained layout supplies an accessibility projection");
    let bounds = projection
        .node(target_id)
        .and_then(|node| node.bounds)
        .expect("link bounds are projected");
    let css_bounds = session
        .document()
        .fragment_rect(target)
        .expect("link has retained CSS geometry");
    assert_eq!(bounds.x, css_bounds[0] * 1.25);
    assert_eq!(bounds.y, css_bounds[1] * 1.25);
    assert_eq!(bounds.width, css_bounds[2] * 1.25);
    assert_eq!(bounds.height, css_bounds[3] * 1.25);

    let css_point = session
        .document()
        .accessible_pointer_target(target)
        .expect("link has a current CSS click target");
    let click = session
        .accessibility_click_target(target_id)
        .expect("projected link has a current click target");
    assert_eq!(click.revision, projection.revision());
    assert_eq!(click.point.x, css_point.0 * 1.25);
    assert_eq!(click.point.y, css_point.1 * 1.25);
}

#[cfg(feature = "livery")]
#[test]
fn livery_accessibility_actions_reject_stale_revisions() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("fixtures/form/index.html")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                #scroller { width: 100px; height: 40px; overflow-y: auto; }
                #before { height: 30px; }
                #tail { height: 120px; }
            </style></head><body><input id="query" aria-label="Search" value="cedar">
                <div id="scroller"><div id="before"></div><div id="tail">tail</div></div>
            </body></html>"#,
        )
        .with_viewport(400, 160);
    let mut boxed = engine.spawn(&request).expect("Livery session spawns");
    let _scene = boxed.frame(400, 160);
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("Livery engine retains its concrete session");
    let input = livery_node_with_id(session, "query");
    let input_id = DocumentA11yNodeId::new(session.document().dom().opaque_id(input));
    let first = session
        .accessibility_projection()
        .expect("retained layout supplies an accessibility projection");
    let set_value = DocumentA11yActionRequest {
        revision: first.revision(),
        target: input_id,
        action: DocumentA11yAction::SetValue,
        data: Some(DocumentA11yActionData::Value("birch".to_owned())),
    };
    assert!(session.dispatch_accessibility_action(&set_value));
    assert!(!session.dispatch_accessibility_action(&set_value));
    assert_eq!(session.attribute(input, "value"), Some("cedar"));
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(input)
            .unwrap()
            .value,
        "birch",
        "the accepted action changes the live value, preserving the authored default"
    );

    let tail = livery_node_with_id(session, "tail");
    let target = DocumentA11yNodeId::new(session.document().dom().opaque_id(tail));
    let scroller = livery_node_with_id(session, "scroller");
    // A point 5px inside the scroller's own top-left, not the page's: the
    // `#query` input above it is no longer a zero-extent box once it has the
    // HTML rendering section's intrinsic size, so it pushes `#scroller` down
    // by roughly a line height and a literal `(5.0, 5.0)` would land on the
    // input instead.
    let [scroller_x, scroller_y, ..] = session
        .document()
        .fragment_rect(scroller)
        .expect("scroller has retained geometry");
    let scroll_point = (scroller_x + 5.0, scroller_y + 5.0);
    let _ = session
        .doc
        .scroll_at(scroll_point.0, scroll_point.1, 0.0, 20.0);
    let scrolled = session
        .accessibility_projection()
        .expect("scrolled projection remains available");
    let scroll_revision = scrolled.revision();
    let scroll_into_view = DocumentA11yActionRequest {
        revision: scroll_revision,
        target,
        action: DocumentA11yAction::ScrollIntoView,
        data: None,
    };
    assert!(
        scrolled
            .node(target)
            .is_some_and(|node| node.actions.contains(&DocumentA11yAction::ScrollIntoView))
    );
    let _ = session
        .doc
        .scroll_at(scroll_point.0, scroll_point.1, 0.0, 30.0);
    assert!(
        session
            .doc
            .element_scroll()
            .get(&scroller)
            .is_some_and(|&(_, y)| y > 0.0)
    );
    assert!(!session.dispatch_accessibility_action(&scroll_into_view));

    let current = session
        .accessibility_projection()
        .expect("changed scroll publishes a current projection");
    assert!(
        session.dispatch_accessibility_action(&DocumentA11yActionRequest {
            revision: current.revision(),
            target,
            action: DocumentA11yAction::ScrollIntoView,
            data: None,
        })
    );
    let revealed = session
        .accessibility_projection()
        .expect("revealed target republishes its actions");
    assert!(
        revealed
            .node(target)
            .is_some_and(|node| node.actions.contains(&DocumentA11yAction::Click)),
        "a clip-aware Livery pointer target restores Click at the engine boundary"
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_drag_selects_a_textarea_without_creating_a_page_clip() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("fixtures/form/index.html")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                textarea { display: block; width: 220px; min-height: 40px; }
            </style></head><body><p>page selection</p><form>
                <textarea id="note" name="note">cedar</textarea>
            </form></body></html>"#,
        )
        .with_viewport(400, 160);
    let mut boxed = engine.spawn(&request).expect("form session spawns");
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("Livery engine retains its concrete session");
    let initial = session.frame(400, 160);
    let page = session
        .text_target("page selection")
        .expect("ordinary page text has retained pointer endpoints");
    assert_eq!(
        session.pointer_down(page.anchor[0], page.anchor[1]),
        SessionClick::Handled
    );
    assert!(session.pointer_move(page.focus[0], page.focus[1]));
    assert_eq!(
        session.pointer_up(page.focus[0], page.focus[1]),
        SessionClick::Handled
    );
    assert!(
        session.clip().is_some(),
        "the page selection supplies a clip"
    );
    let target = session
        .text_target("cedar")
        .expect("the textarea text has retained pointer endpoints");

    assert_eq!(
        session.pointer_down(target.focus[0], target.focus[1]),
        SessionClick::Handled
    );
    assert!(session.pointer_move(target.anchor[0], target.anchor[1]));
    assert_eq!(session.pointer_up(390.0, 150.0), SessionClick::Handled);
    let note = livery_node_with_id(session, "note");
    let selection = session
        .document()
        .dom()
        .form_control_state(note)
        .expect("textarea editor state");
    assert!(
        selection.selection_start < selection.selection_end,
        "the reverse drag retains the ordered UTF-16 range"
    );
    assert_eq!(
        selection.selection_direction,
        layout_dom_api::SelectionDirection::Backward
    );
    assert!(session.document().text_selection().is_none());
    assert!(
        session.clip().is_none(),
        "editor selection never becomes a page clip"
    );
    let selected = session.frame(400, 160);
    assert!(
        selected
            .ops
            .iter()
            .filter(|operation| matches!(operation, netrender::SceneOp::Rect(_)))
            .count()
            > initial
                .ops
                .iter()
                .filter(|operation| matches!(operation, netrender::SceneOp::Rect(_)))
                .count(),
        "the local range produces retained selection overlay geometry; initial rectangles: {:?}; selected rectangles: {:?}; retained range: {:?}",
        initial
            .ops
            .iter()
            .filter_map(|operation| scene_rect_color_and_bounds(&initial, operation))
            .collect::<Vec<_>>(),
        selected
            .ops
            .iter()
            .filter_map(|operation| scene_rect_color_and_bounds(&selected, operation))
            .collect::<Vec<_>>(),
        session
            .document()
            .selection_for_range(genet_livery::TextRange {
                anchor_node: note,
                anchor_offset: 0,
                focus_node: note,
                focus_offset: 5,
            })
    );

    assert!(session.ime_input(SessionIme::Commit("oak".to_owned())));
    let note = livery_node_with_id(session, "note");
    assert_eq!(
        session.text_content(note),
        "cedar",
        "author children remain unchanged"
    );
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(note)
            .unwrap()
            .value,
        "oak"
    );
    assert_eq!(
        session.form_submission("fallback.html").fields,
        [("note".to_owned(), "oak".to_owned())]
    );
    let state = session.document().dom().form_control_state(note).unwrap();
    assert_eq!(state.selection_start, Some(3));
    assert_eq!(state.selection_end, Some(3));
    assert!(
        matches!(
            session.pointer_down(target.anchor[0], target.anchor[1]),
            SessionClick::Handled | SessionClick::Miss
        ),
        "a stale pre-mutation text point is inert rather than querying dead text"
    );
    assert!(session.document().text_selection().is_none());
    assert!(session.clip().is_none());
    assert!(matches!(
        session.pointer_up(target.anchor[0], target.anchor[1]),
        SessionClick::Handled | SessionClick::Miss
    ));
    let _scene = session.frame(400, 160);
    let caret_target = session
        .text_target("oak")
        .expect("the replacement keeps retained pointer endpoints");
    assert_eq!(
        session.pointer_down(caret_target.anchor[0], caret_target.anchor[1]),
        SessionClick::Handled
    );
    assert_eq!(
        session.pointer_up(caret_target.anchor[0], caret_target.anchor[1]),
        SessionClick::Handled
    );
    let state = session.document().dom().form_control_state(note).unwrap();
    assert_eq!(state.selection_start, state.selection_end);
    assert!(
        state.selection_start.is_some(),
        "a collapsed editor gesture preserves its local caret"
    );

    let full = session
        .text_target("oak")
        .expect("the replacement keeps retained pointer endpoints");
    assert_eq!(
        session.pointer_down(full.focus[0], full.focus[1]),
        SessionClick::Handled
    );
    assert!(session.pointer_move(full.anchor[0], full.anchor[1]));
    assert_eq!(
        session.pointer_up(full.anchor[0], full.anchor[1]),
        SessionClick::Handled
    );
    assert!(session.delete_backward());
    assert_eq!(
        session.text_content(note),
        "cedar",
        "author children remain unchanged"
    );
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(note)
            .unwrap()
            .value,
        ""
    );
    let empty = session.frame(400, 160);
    let empty_rects = empty
        .ops
        .iter()
        .filter(|operation| matches!(operation, netrender::SceneOp::Rect(_)))
        .count();
    session.focus_input(false);
    let unfocused = session.frame(400, 160);
    assert!(
        empty_rects
            > unfocused
                .ops
                .iter()
                .filter(|operation| matches!(operation, netrender::SceneOp::Rect(_)))
                .count(),
        "an empty focused textarea retains a caret overlay"
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_edits_and_submits_a_retained_get_form() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("fixtures/form/index.html")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                textarea, button { display: block; width: 220px; min-height: 40px; margin: 8px; }
            </style></head><body><form action="result.html" method="get">
                <textarea id="note" name="note">cedar</textarea>
                <button id="submit" type="submit">send</button>
            </form></body></html>"#,
        )
        .with_viewport(400, 240);
    let mut boxed = engine.spawn(&request).expect("form session spawns");
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("Livery engine retains its concrete session");
    let initial = session.frame(400, 240);
    let initial_glyphs = initial
        .ops
        .iter()
        .filter_map(|operation| match operation {
            netrender::SceneOp::GlyphRun(run) => Some(run.glyphs.len()),
            _ => None,
        })
        .sum::<usize>();
    let target = session
        .text_target("cedar")
        .expect("the textarea value has a retained text target");
    let point = (target.anchor[0] + 2.0, target.anchor[1]);
    let pointer = |state| document_session_api::SessionInput::PointerButton {
        x: point.0,
        y: point.1,
        button: document_session_api::SessionPointerButton::Primary,
        state,
        modifiers: SessionModifiers::default(),
    };
    assert!(
        session
            .input(pointer(SessionButtonState::Pressed))
            .effect
            .is_handled()
    );
    let released = session.input(pointer(SessionButtonState::Released));
    assert!(released.editable);
    assert_eq!(released.cursor, Some(SessionCursor::Text));

    // The pointer target identifies the start caret. Select the end explicitly
    // because this test exercises appending and submission, not hit-test bias.
    assert_eq!(
        session
            .input(document_session_api::SessionInput::Key {
                key: SessionKey::End,
                state: SessionButtonState::Pressed,
                modifiers: SessionModifiers::default(),
                repeat: false,
            })
            .effect,
        SessionEffect::Handled,
    );

    let edited = session.input(document_session_api::SessionInput::Text(
        " and ash".to_owned(),
    ));
    assert_eq!(edited.effect, SessionEffect::Handled);
    let edited_scene = session.frame(400, 240);
    let edited_glyphs = edited_scene
        .ops
        .iter()
        .filter_map(|operation| match operation {
            netrender::SceneOp::GlyphRun(run) => Some(run.glyphs.len()),
            _ => None,
        })
        .sum::<usize>();
    assert!(
        edited_glyphs > initial_glyphs,
        "the textarea edit reaches paint"
    );
    let note = livery_node_with_id(session, "note");
    let note_id = DocumentA11yNodeId::new(session.document().dom().opaque_id(note));
    let projection = session
        .accessibility_projection()
        .expect("the edited form remains accessible");
    assert_eq!(
        projection
            .node(note_id)
            .expect("the textarea is projected")
            .value
            .as_deref(),
        Some("cedar and ash")
    );
    assert_eq!(session.text_content(note), "cedar");
    assert!(
        session
            .inspect()
            .expect("form remains inspectable")
            .outline
            .iter()
            .any(|entry| entry.role == "textbox" && entry.name == "cedar"),
        "the structural inspection retains the authored default text"
    );

    let tabbed = session.input(document_session_api::SessionInput::Key {
        key: SessionKey::Tab,
        state: SessionButtonState::Pressed,
        modifiers: SessionModifiers::default(),
        repeat: false,
    });
    assert_eq!(tabbed.effect, SessionEffect::Handled);
    assert!(!tabbed.editable, "Tab moves focus to the submit button");
    let submitted = session.input(document_session_api::SessionInput::Key {
        key: SessionKey::Enter,
        state: SessionButtonState::Pressed,
        modifiers: SessionModifiers::default(),
        repeat: false,
    });
    let SessionEffect::Submit(submission) = submitted.effect else {
        panic!("Enter on the focused submit button must submit: {submitted:?}");
    };
    assert_eq!(submission.action, "result.html");
    assert_eq!(submission.method, SessionFormMethod::Get);
    assert_eq!(
        submission.fields,
        [("note".to_owned(), "cedar and ash".to_owned())]
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_fetches_remote_image_resources_through_the_host() {
    let image = image::RgbaImage::from_pixel(2, 3, image::Rgba([0, 0, 255, 255]));
    let mut bytes = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encode test PNG");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let engine = LiverySessionEngine::new(ImageFetch {
        bytes,
        requests: requests.clone(),
    });
    let request = SessionSpawnRequest::new("https://example.test/docs/index.html")
        .with_body(
            r#"<html><head><style>
                .card { display: block; width: 80px; height: 40px;
                        background-repeat: no-repeat;
                        background-image: url(hero.png); }
            </style></head><body><div class="card"></div></body></html>"#,
        )
        .with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("Livery lane spawns");

    let scene = session.frame(320, 240);
    assert!(
        scene
            .ops
            .iter()
            .any(|operation| matches!(operation, netrender::SceneOp::Image(_))),
        "host-fetched image reaches the scene"
    );
    assert_eq!(
        requests.lock().unwrap().as_slice(),
        ["https://example.test/docs/hero.png"]
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_uses_linked_sheet_identity_and_sheet_relative_resources() {
    let image = image::RgbaImage::from_pixel(2, 3, image::Rgba([0, 0, 255, 255]));
    let mut image_bytes = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut image_bytes),
            image::ImageFormat::Png,
        )
        .expect("encode test PNG");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let engine = LiverySessionEngine::new(LinkedResourceFetch {
        image: image_bytes,
        // The retained text system accepts host-provided bytes; rendering
        // the fake fixture font is outside this source-attribution test.
        font: b"not-a-real-font".to_vec(),
        requests: requests.clone(),
    });
    let request = SessionSpawnRequest::new("https://example.test/docs/index.html")
        .with_body(
            r#"<html><head><link rel="stylesheet" href="styles/site.css" media="screen"></head>
<body><div class="card">linked resource</div></body></html>"#,
        )
        .with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("linked Livery route spawns");
    let _ = session.frame(320, 240);
    let concrete = session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("session keeps its resource ledger");
    assert_eq!(concrete.resources.stylesheets.len(), 1);
    let sheet = &concrete.resources.stylesheets[0];
    assert_eq!(sheet.media.as_deref(), Some("screen"));
    assert_eq!(
        sheet.source_url.as_deref(),
        Some("https://example.test/docs/styles/site.css")
    );
    assert!(concrete.resources.resources.iter().any(|resource| {
        resource.kind == ResourceKind::Image
            && resource.resolved_url == "https://example.test/docs/styles/images/hero.png"
    }));
    assert!(concrete.resources.resources.iter().any(|resource| {
        resource.kind == ResourceKind::Font
            && resource.resolved_url == "https://example.test/docs/fonts/text.woff2"
    }));
    assert!(concrete.resource_diagnostics().is_empty());
    assert_eq!(
        requests.lock().unwrap().as_slice(),
        [
            "https://example.test/docs/styles/site.css",
            "https://example.test/docs/styles/images/hero.png",
            "https://example.test/docs/fonts/text.woff2",
        ]
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_applies_imports_before_their_redirected_parent_sheet() {
    let engine = LiverySessionEngine::new(ImportedSheetFetch);
    let request = SessionSpawnRequest::new("https://example.test/docs/index.html")
        .with_body(
            r#"<html><head><link rel="stylesheet" href="styles/root.css"></head>
<body><p class="card">cascade</p></body></html>"#,
        )
        .with_viewport(320, 240);
    let mut session = engine
        .spawn(&request)
        .expect("imported Livery route spawns");
    let scene = session.frame(320, 240);
    assert!(
        scene.ops.iter().any(|operation| {
            matches!(operation, netrender::SceneOp::GlyphRun(run) if run.color == [1.0, 0.0, 0.0, 1.0])
        }),
        "the parent sheet follows the imported sheet in the author cascade"
    );
    let concrete = session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("session keeps its resource ledger");
    assert!(concrete.resource_diagnostics().is_empty());
    assert_eq!(concrete.resources.stylesheets.len(), 2);
    assert_eq!(
        concrete.resources.stylesheets[0].owner,
        StylesheetOwner::Imported
    );
    assert_eq!(
        concrete.resources.stylesheets[1].source_url.as_deref(),
        Some("https://cdn.example.test/styles/root.css")
    );
    assert_eq!(
        concrete.resources.stylesheets[1].requested_url.as_deref(),
        Some("https://example.test/docs/styles/root.css")
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_applies_host_selected_import_limits() {
    let engine =
        LiverySessionEngine::new(ImportedSheetFetch).with_resource_limits(ResourceLimits {
            max_import_depth: 0,
            max_stylesheet_bytes: 2 * 1024 * 1024,
        });
    let request = SessionSpawnRequest::new("https://example.test/docs/index.html").with_body(
        r#"<html><head><link rel="stylesheet" href="styles/root.css"></head>
<body><p class="card">bounded</p></body></html>"#,
    );
    let session = engine.spawn(&request).expect("bounded Livery route spawns");
    let concrete = session
        .as_any_ref()
        .downcast_ref::<LiveryDocumentSession>()
        .expect("session keeps its resource ledger");
    assert_eq!(concrete.resource_set().stylesheets.len(), 1);
    assert!(matches!(
        concrete.resource_diagnostics(),
        [genet_document_resources::ResourceDiagnostic::ImportRuleDepthLimit { max_depth: 0, .. }]
    ));
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_resolves_links_against_a_redirected_document_identity() {
    let engine = LiverySessionEngine::new(RedirectedDocumentFetch);
    let request = SessionSpawnRequest::new("https://example.test/start").with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("redirected document spawns");
    let scene = session.frame(320, 240);
    assert!(
        scene.ops.iter().any(|operation| {
            matches!(operation, netrender::SceneOp::GlyphRun(run) if run.color == [0.0, 128.0 / 255.0, 0.0, 1.0])
        }),
        "the final document identity supplies the linked stylesheet base"
    );
    let clip = session.clip().expect("redirected document supplies a clip");
    assert_eq!(
        clip.artifacts[0].canonical_uri,
        "https://cdn.example.test/final/index.html"
    );
    assert_eq!(clip.artifacts[0].media_type, "text/html");
    let concrete = session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("session keeps its resource ledger");
    assert_eq!(
        concrete.resources.document_url.as_deref(),
        Some("https://cdn.example.test/final/index.html")
    );
    assert_eq!(
        concrete.resources.stylesheets[0].source_url.as_deref(),
        Some("https://cdn.example.test/final/site.css")
    );
}

#[cfg(feature = "livery")]
#[test]
fn prepared_livery_resources_cannot_cross_navigation_boundaries() {
    let engine = LiverySessionEngine::new(NoFetch);
    let first = SessionSpawnRequest::new("https://example.test/first");
    let preparation = LiveryResourcePreparation::new(
        &first,
        ResourceResponse::new(
            "https://cdn.example.test/final/first.html",
            b"<p>first</p>".to_vec(),
        )
        .with_content_type("text/html"),
        ResourceLimits::default(),
    );
    let second = SessionSpawnRequest::new("https://example.test/second");
    let error = match engine.spawn_prepared(&second, preparation) {
        Err(error) => error,
        Ok(_) => panic!("a preparation is pinned to its navigation request"),
    };
    assert!(error.to_string().contains("different navigation"));
}

#[cfg(feature = "livery")]
#[test]
fn prepared_livery_session_uses_redirect_final_identity_and_requested_fragment() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/start#proof");
    let preparation = LiveryResourcePreparation::new(
        &request,
        ResourceResponse::new(
            "https://cdn.example.test/final/index.html",
            b"<h1 id=proof>proof</h1>".to_vec(),
        )
        .with_content_type("text/html"),
        ResourceLimits::default(),
    );
    let mut session = engine
        .spawn_prepared(&request, preparation)
        .expect("prepared session spawns");
    let clip = session.clip().expect("prepared session supplies a clip");
    assert_eq!(
        clip.artifacts[0].canonical_uri,
        "https://cdn.example.test/final/index.html"
    );
    let concrete = session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("prepared session retains the Livery identity");
    assert_eq!(
        concrete.address(),
        "https://cdn.example.test/final/index.html#proof"
    );
}

// ---------------------------------------------------------------------------
// Child browsing contexts on the Livery route (the iframes plan, phases 1-3)
// ---------------------------------------------------------------------------

/// A fetcher over a small in-memory site, so a frame's `src` travels the same
/// route as the parent's stylesheets and images.
#[cfg(feature = "livery")]
#[derive(Clone)]
struct SiteFetch;

#[cfg(feature = "livery")]
impl ResourceFetcher for SiteFetch {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        match url {
            "https://example.test/child.html" => Some(
                br#"<body style="margin:0"><div id="mark" style="width:40px;height:40px;background:rgb(0,128,0)"></div></body>"#
                    .to_vec(),
            ),
            "https://example.test/outer.html" => Some(
                br#"<body style="margin:0"><iframe src="child.html" style="width:120px;height:80px;border:0;padding:0;display:block"></iframe></body>"#
                    .to_vec(),
            ),
            "https://example.test/self.html" => {
                Some(br#"<body><iframe src="self.html"></iframe></body>"#.to_vec())
            },
            "https://example.test/child.css" => Some(b"div { background: rgb(0,0,255) }".to_vec()),
            _ => None,
        }
    }
}

#[cfg(feature = "livery")]
fn spawn_site(address: &str, body: Option<&str>) -> Box<dyn DocumentSession<Scene>> {
    let engine = LiverySessionEngine::new(SiteFetch);
    let mut request = SessionSpawnRequest::new(address).with_viewport(400, 300);
    if let Some(body) = body {
        request = request.with_body(body);
    }
    engine.spawn(&request).expect("livery session spawns")
}

#[cfg(feature = "livery")]
fn livery(session: &mut Box<dyn DocumentSession<Scene>>) -> &mut LiveryDocumentSession {
    session
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .expect("a Livery session")
}

/// A frame's `src` is fetched through the parent's own route, becomes a child
/// browsing context in the tree, and reports `load`.
#[cfg(feature = "livery")]
#[test]
fn a_frame_src_becomes_a_child_context_through_the_parents_resource_route() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(
            r#"<body style="margin:0"><iframe src="child.html" style="width:120px;height:80px;border:0"></iframe></body>"#,
        ),
    );
    let session = livery(&mut session);
    let reports = session.frame_load_reports();
    assert_eq!(reports.len(), 1, "one child context: {reports:?}");
    assert_eq!(
        reports[0].outcome,
        crate::engines::frames::FrameOutcome::Load
    );
    assert_eq!(reports[0].url, "https://example.test/child.html");

    let tree = session.browsing_contexts();
    let top = tree.top();
    assert_eq!(tree.frames_of(top).len(), 1);
    let child = tree.frames_of(top)[0];
    assert_eq!(tree.parent_of(child), Some(top));
    assert_eq!(tree.top_of(child), Some(top));
    // Same-origin, so the scripted route would get full access.
    assert!(tree.is_same_origin(top, child));
    assert_eq!(tree.get(child).unwrap().history().len(), 1);
}

/// The child's scene is composited into the parent's replaced box: its content
/// appears in the parent's frame, offset by the frame's position.
#[cfg(feature = "livery")]
#[test]
fn the_childs_scene_is_composited_into_the_parents_replaced_box() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(
            r#"<body style="margin:0"><div style="height:30px"></div><iframe src="child.html" style="width:120px;height:80px;border:0;padding:0;display:block"></iframe></body>"#,
        ),
    );
    let session = livery(&mut session);
    let scene = session.frame(400, 300);
    let green = scene
        .ops
        .iter()
        .filter_map(|op| scene_rect_color_and_bounds(&scene, op))
        .find(|(color, _)| *color == [0.0, 128.0 / 255.0, 0.0, 1.0]);
    let (_, bounds) = green.expect("the child's green square reaches the parent's scene");
    // The child's div is at its own (0, 0); the frame starts 30px down.
    assert!(
        (bounds[1] - 30.0).abs() < 1.5,
        "the child is translated to the frame's content origin: {bounds:?}"
    );
    assert!(bounds[0].abs() < 1.5, "and to its x: {bounds:?}");
}

/// A child larger than its frame is cut off at the frame's edge.
#[cfg(feature = "livery")]
#[test]
fn the_child_is_clipped_to_the_frames_content_box() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(
            r#"<body style="margin:0"><iframe src="child.html" style="width:20px;height:20px;border:0;padding:0;display:block"></iframe></body>"#,
        ),
    );
    let session = livery(&mut session);
    let scene = session.frame(400, 300);
    assert!(
        scene
            .ops
            .iter()
            .filter_map(|op| scene_rect_color_and_bounds(&scene, op))
            .any(|(color, _)| color == [0.0, 128.0 / 255.0, 0.0, 1.0]),
        "the child still paints"
    );
    assert!(
        scene_has_layer_clip_of_size(&scene, 20.0, 20.0),
        "a layer clipped to the frame's 20x20 content box wraps the child"
    );
}

/// A `srcdoc` frame needs no fetch and resolves its own relative URLs against
/// the *parent's* base URL, not `about:srcdoc`.
#[cfg(feature = "livery")]
#[test]
fn a_srcdoc_frame_loads_without_a_fetch_and_keeps_the_parents_base_url() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(
            r#"<iframe style="border:2px solid" srcdoc="<link rel=stylesheet href=child.css><div style='width:20px;height:20px'></div>"></iframe>"#,
        ),
    );
    let session = livery(&mut session);
    let reports = session.frame_load_reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(
        reports[0].outcome,
        crate::engines::frames::FrameOutcome::Load
    );
    assert_eq!(reports[0].url, "about:srcdoc");
    // `child.css` resolved against the parent, so the child's div is blue.
    let scene = session.frame(400, 300);
    assert!(
        scene
            .ops
            .iter()
            .filter_map(|op| scene_rect_color_and_bounds(&scene, op))
            .any(|(color, _)| color == [0.0, 0.0, 1.0, 1.0]),
        "the srcdoc child's parent-relative stylesheet applied"
    );
}

/// A `src` that cannot be fetched reports `error` and leaves the box empty
/// rather than failing the parent's frame.
#[cfg(feature = "livery")]
#[test]
fn an_unfetchable_frame_reports_error_and_leaves_an_empty_box() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(r#"<iframe style="border:2px solid" src="missing.html"></iframe>"#),
    );
    let session = livery(&mut session);
    let reports = session.frame_load_reports();
    assert_eq!(
        reports[0].outcome,
        crate::engines::frames::FrameOutcome::Error
    );
    let scene = session.frame(400, 300);
    assert!(!scene.ops.is_empty(), "the parent still renders");
}

/// An empty `src` leaves the initial `about:blank`, which is a `load`.
#[cfg(feature = "livery")]
#[test]
fn an_about_blank_frame_is_a_context_that_loaded() {
    let mut session = spawn_site("https://example.test/index.html", Some("<iframe></iframe>"));
    let session = livery(&mut session);
    let reports = session.frame_load_reports();
    assert_eq!(
        reports[0].outcome,
        crate::engines::frames::FrameOutcome::Load
    );
    assert_eq!(reports[0].url, "about:blank");
    // The initial about:blank inherits the container's origin.
    let tree = session.browsing_contexts();
    assert!(tree.is_same_origin(tree.top(), reports[0].context));
}

/// A nested frame is a grandchild context, and its scene reaches the top
/// document through two composites.
#[cfg(feature = "livery")]
#[test]
fn a_nested_frame_is_a_grandchild_context_composited_through_both_levels() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(
            r#"<body style="margin:0"><iframe src="outer.html" style="width:200px;height:150px;border:0;padding:0;display:block"></iframe></body>"#,
        ),
    );
    let session = livery(&mut session);
    let reports = session.frame_load_reports();
    assert_eq!(reports.len(), 2, "parent then child: {reports:?}");
    assert_eq!(reports[0].url, "https://example.test/outer.html");
    assert_eq!(reports[1].url, "https://example.test/child.html");
    let tree = session.browsing_contexts();
    assert_eq!(tree.top_of(reports[1].context), Some(tree.top()));
    assert_eq!(tree.parent_of(reports[1].context), Some(reports[0].context));

    let scene = session.frame(400, 300);
    assert!(
        scene
            .ops
            .iter()
            .filter_map(|op| scene_rect_color_and_bounds(&scene, op))
            .any(|(color, _)| color == [0.0, 128.0 / 255.0, 0.0, 1.0]),
        "the grandchild's content reaches the top document"
    );
}

/// A frame whose `src` is already open in an ancestor loads `about:blank`
/// instead of recursing.
#[cfg(feature = "livery")]
#[test]
fn a_self_referencing_frame_stops_rather_than_recursing() {
    let mut session = spawn_site("https://example.test/self.html", None);
    let session = livery(&mut session);
    let reports = session.frame_load_reports();
    assert_eq!(reports.len(), 1, "the recursion stops at one: {reports:?}");
    assert_eq!(
        reports[0].outcome,
        crate::engines::frames::FrameOutcome::Load
    );
    let _ = session.frame(400, 300);
}

/// Sandbox flags are stored on the context, and a sandbox without
/// `allow-same-origin` takes the child's origin away.
#[cfg(feature = "livery")]
#[test]
fn a_sandboxed_frame_loses_its_origin_and_its_script_permission() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(r#"<iframe src="child.html" sandbox="allow-forms"></iframe>"#),
    );
    let session = livery(&mut session);
    let reports = session.frame_load_reports();
    let tree = session.browsing_contexts();
    assert!(!tree.is_same_origin(tree.top(), reports[0].context));
    assert!(
        tree.get(reports[0].context)
            .unwrap()
            .document()
            .origin
            .is_opaque()
    );
    assert!(!crate::frame_policy::scripts_allowed(reports[0].sandbox));
    assert!(crate::frame_policy::forms_allowed(reports[0].sandbox));
}

/// A `loading="lazy"` frame is a real context that has not loaded, so it
/// fires neither event.
#[cfg(feature = "livery")]
#[test]
fn a_lazy_frame_is_a_context_that_has_not_loaded() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(r#"<iframe src="child.html" loading="lazy"></iframe>"#),
    );
    let session = livery(&mut session);
    let reports = session.frame_load_reports();
    assert_eq!(
        reports[0].outcome,
        crate::engines::frames::FrameOutcome::Deferred
    );
    let tree = session.browsing_contexts();
    assert_eq!(
        tree.frames_of(tree.top()).len(),
        1,
        "the context exists even though the load is deferred"
    );
}

/// Hit testing descends into a child context and answers with the node *and*
/// the context that node belongs to.
#[cfg(feature = "livery")]
#[test]
fn hit_testing_descends_into_the_child_context() {
    let mut session = spawn_site(
        "https://example.test/index.html",
        Some(
            r#"<body style="margin:0"><iframe src="child.html" style="width:120px;height:80px;border:0;padding:0;display:block"></iframe></body>"#,
        ),
    );
    let session = livery(&mut session);
    let _ = session.frame(400, 300);
    let top = session.browsing_contexts().top();
    let child_context = session.browsing_contexts().frames_of(top)[0];
    let (context, _node) = session
        .hit_test_frames(10.0, 10.0)
        .expect("a point inside the frame hits something");
    assert_eq!(
        context, child_context,
        "the point lands in the child browsing context, not the parent"
    );
    // A point outside the frame stays in the top-level context.
    if let Some((outer, _)) = session.hit_test_frames(300.0, 200.0) {
        assert_eq!(outer, top);
    }
}

#[cfg(feature = "livery")]
fn scene_rect_color_and_bounds(
    scene: &Scene,
    op: &netrender::SceneOp,
) -> Option<([f32; 4], [f32; 4])> {
    let netrender::SceneOp::Rect(rect) = op else {
        return None;
    };
    let (tx, ty) = scene_translation(scene, rect.transform_id);
    Some((
        rect.color,
        [rect.x0 + tx, rect.y0 + ty, rect.x1 + tx, rect.y1 + ty],
    ))
}

/// Whether some layer in the scene is clipped to a `width` x `height` rect.
///
/// The paint-list translator lowers `PushClip` to a netrender **layer** with a
/// `SceneClip::Rect`, not to a per-primitive `clip_rect`, so the frame's clip
/// is proved by finding that layer.
#[cfg(feature = "livery")]
fn scene_has_layer_clip_of_size(scene: &Scene, width: f32, height: f32) -> bool {
    scene.ops.iter().any(|op| match op {
        netrender::SceneOp::PushLayer(layer) => match &layer.clip {
            netrender::SceneClip::Rect { rect, .. } => {
                (rect[2] - rect[0] - width).abs() < 1.5 && (rect[3] - rect[1] - height).abs() < 1.5
            },
            _ => false,
        },
        _ => false,
    })
}

#[cfg(feature = "livery")]
fn scene_translation(scene: &Scene, transform_id: u32) -> (f32, f32) {
    scene
        .transforms
        .get(transform_id as usize)
        .map_or((0.0, 0.0), |transform| (transform.m[12], transform.m[13]))
}

// ── T3 host mutation seam ──────────────────────────────────────────────────
//
// The instrument under `design_docs/2026-09-12_css_3d_transforms_and_first_frame_plan.md`
// T3: a Rust host changes the loaded document with no script engine present,
// and the next frame shows it.

/// One bounded document in the Bench B shape: a host-content viewport and a
/// handful of ordinary controls, each control painting one solid rect.
#[cfg(feature = "livery")]
fn host_mutation_fixture() -> Box<dyn DocumentSession<Scene>> {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/bench")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                custom-leaf { display: block; width: 120px; height: 90px; }
                .ctl { display: block; width: 40px; height: 20px; background: #334455; }
                .tick { display: block; width: 8px; height: 8px; background: #aa3322; }
                .warm { background: #cc8844; }
            </style></head><body>
            <custom-leaf id="view" key="7"></custom-leaf>
            <div class="ctl" id="ctl0"></div>
            <div class="ctl" id="ctl1"></div>
            <div class="ctl" id="ctl2"></div>
            </body></html>"#,
        )
        .with_viewport(320, 240);
    engine.spawn(&request).expect("livery session spawns")
}

#[cfg(feature = "livery")]
fn rect_count(scene: &Scene) -> usize {
    scene
        .ops
        .iter()
        .filter(|operation| matches!(operation, netrender::SceneOp::Rect(_)))
        .count()
}

/// The host names the controls without having counted them, and gets them in
/// document order.
#[cfg(feature = "livery")]
#[test]
fn host_mutation_targets_are_listed_by_id_prefix_in_document_order() {
    let session = host_mutation_fixture();
    assert_eq!(
        session.element_ids_with_prefix("ctl"),
        vec!["ctl0".to_owned(), "ctl1".to_owned(), "ctl2".to_owned()]
    );
    assert_eq!(session.element_ids_with_prefix("view"), vec!["view"]);
    assert!(session.element_ids_with_prefix("absent").is_empty());
}

/// An attribute change reaches the retained style plane and the next frame,
/// with no script anywhere in the session.
#[cfg(feature = "livery")]
#[test]
fn a_host_attribute_change_restyles_and_the_next_frame_shows_it() {
    use document_session_api::session_engine::{HostMutation, HostMutationOp};

    let mut session = host_mutation_fixture();
    let before = session.frame(320, 240);
    let before_rects = rect_count(&before);

    let report = session
        .apply_host_mutations(&[
            HostMutation::new(
                "ctl0",
                HostMutationOp::SetAttribute {
                    name: "class".to_owned(),
                    value: "ctl warm".to_owned(),
                },
            ),
            HostMutation::new(
                "view",
                HostMutationOp::SetAttribute {
                    name: "style".to_owned(),
                    value: "width: 160px; height: 120px;".to_owned(),
                },
            ),
        ])
        .expect("the livery lane wires host mutation");
    assert_eq!((report.applied, report.missed), (2, 0));
    assert!(
        report.restyled_elements > 0,
        "an attribute change must recompute at least the changed element's cascade"
    );

    let after = session.frame(320, 240);
    assert_eq!(
        rect_count(&after),
        before_rects,
        "a pure attribute change adds no boxes"
    );
    assert_ne!(
        before.ops.len() + before.transforms.len(),
        0,
        "the fixture paints something to compare against"
    );
    let concrete = session
        .as_any()
        .downcast_ref::<LiveryDocumentSession>()
        .expect("retained livery session");
    assert_eq!(
        concrete.document().dom().attribute(
            super::livery::element_with_id(concrete.document().dom(), "ctl0")
                .expect("ctl0 is live"),
            &Namespace::default(),
            &LocalName::from("class"),
        ),
        Some("ctl warm"),
        "the change is visible in the live DOM the next frame reads"
    );
}

/// Structure: an appended child paints, and removing it takes the paint away.
#[cfg(feature = "livery")]
#[test]
fn a_host_append_paints_and_its_removal_repaints_without_it() {
    use document_session_api::session_engine::{HostMutation, HostMutationOp};

    let mut session = host_mutation_fixture();
    let baseline = rect_count(&session.frame(320, 240));

    let report = session
        .apply_host_mutations(&[HostMutation::new(
            "ctl1",
            HostMutationOp::AppendChild {
                tag: "div".to_owned(),
                class: Some("tick".to_owned()),
                text: None,
            },
        )])
        .expect("append is wired");
    assert_eq!((report.applied, report.missed), (1, 0));
    let appended = rect_count(&session.frame(320, 240));
    assert_eq!(
        appended,
        baseline + 1,
        "the appended box paints in the frame after the mutation"
    );

    let report = session
        .apply_host_mutations(&[HostMutation::new("ctl1", HostMutationOp::RemoveLastChild)])
        .expect("removal is wired");
    assert_eq!((report.applied, report.missed), (1, 0));
    assert_eq!(
        rect_count(&session.frame(320, 240)),
        baseline,
        "removal repaints the document without the removed box"
    );

    // A second removal has nothing to remove: a miss, not an error and not a
    // silent success.
    let report = session
        .apply_host_mutations(&[HostMutation::new("ctl1", HostMutationOp::RemoveLastChild)])
        .expect("an empty removal is still a well-formed batch");
    assert_eq!((report.applied, report.missed), (0, 1));
}

/// Removing the target itself drops its box; inserting before a target adds one
/// as its previous sibling. Both go through the engine's restyle path.
#[cfg(feature = "livery")]
#[test]
fn a_host_remove_and_insert_before_restyle_and_repaint() {
    use document_session_api::session_engine::{HostMutation, HostMutationOp};

    let mut session = host_mutation_fixture();
    let baseline = rect_count(&session.frame(320, 240));

    let report = session
        .apply_host_mutations(&[HostMutation::new(
            "ctl1",
            HostMutationOp::InsertBefore {
                node: document_session_api::session_engine::HostNewNode::Element {
                    tag: "div".to_owned(),
                    class: Some("tick".to_owned()),
                    text: Some("x".to_owned()),
                },
            },
        )])
        .expect("insert-before is wired");
    assert_eq!((report.applied, report.missed), (1, 0));
    assert!(
        report.restyled_elements > 0,
        "an inserted element is styled by the engine, not just parented"
    );
    assert_eq!(rect_count(&session.frame(320, 240)), baseline + 1);
    {
        let concrete = session
            .as_any()
            .downcast_ref::<LiveryDocumentSession>()
            .expect("retained livery session");
        let dom = concrete.document().dom();
        let ctl1 = super::livery::element_with_id(dom, "ctl1").expect("ctl1 is live");
        let before = dom.prev_sibling(ctl1).expect("a sibling now precedes ctl1");
        assert_eq!(dom.attribute(before, &Namespace::default(), &LocalName::from("class")), Some("tick"));
    }

    let report = session
        .apply_host_mutations(&[HostMutation::new("ctl1", HostMutationOp::Remove)])
        .expect("remove is wired");
    assert_eq!((report.applied, report.missed), (1, 0));
    assert_eq!(
        rect_count(&session.frame(320, 240)),
        baseline,
        "the inserted box stays, the removed control's box goes"
    );

    // The removed element is gone: a second remove misses on the unresolved id.
    let report = session
        .apply_host_mutations(&[HostMutation::new("ctl1", HostMutationOp::Remove)])
        .expect("a stale target is still a well-formed batch");
    assert_eq!((report.applied, report.missed), (0, 1));
}

/// A removal restyles what depended on the removed element: with an adjacent-
/// sibling rule, removing the first box restyles the second. (Where nothing
/// depends on it, the engine recomputes nothing and reports zero.)
#[cfg(feature = "livery")]
#[test]
fn a_host_remove_restyles_the_siblings_that_depended_on_it() {
    use document_session_api::session_engine::{HostMutation, HostMutationOp};

    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/sibling")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                div { display: block; width: 40px; height: 20px; background: #334455; }
                .first + .second { background: #cc8844; }
            </style></head><body>
            <div class="first" id="a"></div><div class="second" id="b"></div>
            </body></html>"#,
        )
        .with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("livery session spawns");
    let _ = session.frame(320, 240);
    let report = session
        .apply_host_mutations(&[HostMutation::new("a", HostMutationOp::Remove)])
        .expect("remove is wired");
    assert_eq!((report.applied, report.missed), (1, 0));
    assert!(
        report.restyled_elements > 0,
        "the sibling rule no longer matches, so the engine restyles the second box"
    );
}

/// Targets by node identity reach nodes with no `id`: text and comments can be
/// set, inserted before and removed, and a stale or foreign identity is a miss.
#[cfg(feature = "livery")]
#[test]
fn a_host_targets_text_and_comment_nodes_by_identity() {
    use document_session_api::session_engine::{HostMutation, HostMutationOp, HostNewNode};

    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("https://example.test/text")
        .with_body(
            r#"<html><head><style>
                html, body { margin: 0; padding: 0; }
                p { display: block; margin: 0; font-size: 16px; }
            </style></head><body><p id="p">Hello</p></body></html>"#,
        )
        .with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("livery session spawns");
    let before = session.frame(320, 240);

    let (text, para) = {
        let concrete = session
            .as_any()
            .downcast_ref::<LiveryDocumentSession>()
            .expect("retained livery session");
        let dom = concrete.document().dom();
        let para = super::livery::element_with_id(dom, "p").expect("p is live");
        let text = dom.dom_children(para).next().expect("p holds a text node");
        (dom.opaque_id(text), dom.opaque_id(para))
    };

    let report = session
        .apply_host_mutations(&[HostMutation::node(
            text,
            HostMutationOp::SetText {
                text: "Hello, mod".to_owned(),
            },
        )])
        .expect("set-text is wired");
    assert_eq!((report.applied, report.missed), (1, 0));
    let after = session.frame(320, 240);
    assert_ne!(
        format!("{:?}", before.ops),
        format!("{:?}", after.ops),
        "the new text shapes and paints differently"
    );

    // A comment before the text, then a text node before the comment; both
    // reached by identity, neither carrying an id.
    let report = session
        .apply_host_mutations(&[HostMutation::node(
            text,
            HostMutationOp::InsertBefore {
                node: HostNewNode::Comment("note".to_owned()),
            },
        )])
        .expect("insert-before takes a comment");
    assert_eq!((report.applied, report.missed), (1, 0));
    let comment = {
        let concrete = session.as_any().downcast_ref::<LiveryDocumentSession>().unwrap();
        let dom = concrete.document().dom();
        let node = genet_scripted_dom::NodeId::from_raw(text);
        dom.opaque_id(dom.prev_sibling(node).expect("the comment precedes the text"))
    };
    let report = session
        .apply_host_mutations(&[
            HostMutation::node(
                comment,
                HostMutationOp::InsertBefore {
                    node: HostNewNode::Text("Say: ".to_owned()),
                },
            ),
            HostMutation::node(comment, HostMutationOp::Remove),
        ])
        .expect("a text node is inserted and a comment removed");
    assert_eq!((report.applied, report.missed), (2, 0));
    let concrete = session.as_any().downcast_ref::<LiveryDocumentSession>().unwrap();
    let dom = concrete.document().dom();
    let para_node = genet_scripted_dom::NodeId::from_raw(para);
    let data: Vec<_> = dom
        .dom_children(para_node)
        .map(|child| dom.text(child).unwrap_or("").to_owned())
        .collect();
    assert_eq!(data, ["Say: ", "Hello, mod"]);

    // Set-text on an element, a removed node and a foreign identity all miss.
    let report = session
        .apply_host_mutations(&[
            HostMutation::node(para, HostMutationOp::SetText { text: "x".to_owned() }),
            HostMutation::node(comment, HostMutationOp::Remove),
            HostMutation::node(u64::MAX, HostMutationOp::Remove),
        ])
        .expect("misses are not errors");
    assert_eq!((report.applied, report.missed), (0, 3));
}

/// MP5b (c) measurement: the DOM mutation count (`mutation_base` plus pending)
/// a page-moved gate would read. Image loads, hover and focus are engine-side
/// changes; this records whether each one advances it.
#[cfg(feature = "livery")]
#[test]
fn engine_side_changes_do_not_advance_the_dom_mutation_count() {
    use document_session_api::session_engine::{
        SessionFocusDirection, SessionInput, SessionModifiers,
    };

    fn count(session: &dyn DocumentSession<Scene>) -> u64 {
        let concrete = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .expect("retained livery session");
        let (base, pending) = concrete.document().dom().pending_mutations();
        base + pending.len() as u64
    }

    let image = image::RgbaImage::from_pixel(2, 3, image::Rgba([0, 0, 255, 255]));
    let mut bytes = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("encode test PNG");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let engine = LiverySessionEngine::new(ImageFetch { bytes, requests });
    let request = SessionSpawnRequest::new("https://example.test/docs/index.html")
        .with_body(
            r##"<html><head><style>
                html, body { margin: 0; padding: 0; }
                .card { display: block; width: 80px; height: 40px; background-image: url(hero.png); }
                .hov { display: block; width: 80px; height: 40px; background: #334455; }
                .hov:hover { background: #cc8844; }
                a:focus, input:focus { outline: 2px solid red; }
            </style></head><body>
            <div class="card"></div><img src="hero.png" width="20" height="20">
            <div class="hov"></div><a href="#x">link</a> <input type="text">
            </body></html>"##,
        )
        .with_viewport(320, 240);
    let mut session = engine.spawn(&request).expect("Livery lane spawns");
    let spawned = count(session.as_ref());
    let first = session.frame(320, 240);
    let images = first
        .ops
        .iter()
        .filter(|op| matches!(op, netrender::SceneOp::Image(_)))
        .count();
    assert!(images >= 1, "positive control: the image loaded and painted");
    let framed = count(session.as_ref());
    let dump = |scene: &Scene| format!("{:?}", scene.ops);
    let still = dump(&first);
    session.input(SessionInput::PointerMoved {
        x: 10.0,
        y: 70.0,
        modifiers: SessionModifiers::default(),
    });
    let hover_scene = session.frame(320, 240);
    // The Livery session wires no :hover state today, so hover also paints
    // nothing new; the count claim below holds either way.
    let _ = (&hover_scene, &still);
    let hovered = count(session.as_ref());
    session.input(SessionInput::PointerMoved {
        x: 300.0,
        y: 230.0,
        modifiers: SessionModifiers::default(),
    });
    let _ = session.frame(320, 240);
    let unhovered = count(session.as_ref());
    session.input(SessionInput::FocusMove(SessionFocusDirection::Forward));
    session.input(SessionInput::FocusMove(SessionFocusDirection::Forward));
    let _ = session.frame(320, 240);
    let focus_held = session
        .as_any_ref()
        .downcast_ref::<LiveryDocumentSession>()
        .expect("retained livery session")
        .focused_node
        .is_some();
    assert!(focus_held, "positive control: focus moved onto a control");
    let focused = count(session.as_ref());
    session.input(SessionInput::Text("ab".into()));
    let _ = session.frame(320, 240);
    let typed = count(session.as_ref());
    let probe = session
        .apply_host_mutations(&[document_session_api::session_engine::HostMutation::node(
            {
                let c = session.as_any_ref().downcast_ref::<LiveryDocumentSession>().unwrap();
                c.document().dom().opaque_id(c.document().dom().document())
            },
            document_session_api::session_engine::HostMutationOp::SetAttribute {
                name: "data-x".into(),
                value: "1".into(),
            },
        )])
        .unwrap();
    assert_eq!(probe.applied, 1);
    let after_host = count(session.as_ref());
    assert_eq!(after_host, typed + 1, "positive control: a host mutation advances the count");
    for (what, value) in [
        ("first frame (image load)", framed),
        ("hover", hovered),
        ("pointer leave", unhovered),
        ("focus moves", focused),
        ("typed text", typed),
    ] {
        assert_eq!(value, spawned, "{what} must not advance the DOM mutation count");
    }
}

/// Appending any node kind by identity or id: an element, a text node and a
/// comment land last under their parent, and the element restyles and paints.
#[cfg(feature = "livery")]
#[test]
fn a_host_appends_elements_text_and_comments() {
    use document_session_api::session_engine::{HostMutation, HostMutationOp, HostNewNode};

    let mut session = host_mutation_fixture();
    let baseline = rect_count(&session.frame(320, 240));

    let report = session
        .apply_host_mutations(&[HostMutation::new(
            "ctl1",
            HostMutationOp::AppendNode {
                node: HostNewNode::Element {
                    tag: "div".to_owned(),
                    class: Some("tick".to_owned()),
                    text: Some("x".to_owned()),
                },
            },
        )])
        .expect("append-node is wired");
    assert_eq!((report.applied, report.missed), (1, 0));
    assert!(
        report.restyled_elements > 0,
        "an appended element is styled by the engine"
    );
    assert_eq!(rect_count(&session.frame(320, 240)), baseline + 1);

    let ctl1 = {
        let concrete = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .expect("retained livery session");
        let dom = concrete.document().dom();
        dom.opaque_id(super::livery::element_with_id(dom, "ctl1").expect("ctl1 is live"))
    };
    let report = session
        .apply_host_mutations(&[
            HostMutation::node(
                ctl1,
                HostMutationOp::AppendNode {
                    node: HostNewNode::Text("tail".to_owned()),
                },
            ),
            HostMutation::node(
                ctl1,
                HostMutationOp::AppendNode {
                    node: HostNewNode::Comment("note".to_owned()),
                },
            ),
        ])
        .expect("text and comment append");
    assert_eq!((report.applied, report.missed), (2, 0));
    let concrete = session
        .as_any_ref()
        .downcast_ref::<LiveryDocumentSession>()
        .expect("retained livery session");
    let dom = concrete.document().dom();
    let parent = genet_scripted_dom::NodeId::from_raw(ctl1);
    let kinds: Vec<_> = dom.dom_children(parent).map(|c| dom.kind(c)).collect();
    assert_eq!(
        kinds,
        [NodeKind::Element, NodeKind::Text, NodeKind::Comment],
        "appended in order, last"
    );
    let texts: Vec<_> = dom
        .dom_children(parent)
        .skip(1)
        .map(|c| dom.text(c).unwrap_or("").to_owned())
        .collect();
    assert_eq!(texts, ["tail", "note"]);
}

/// An unresolved id is reported, not fatal: a sweep over a fixture whose ids
/// run out must say so rather than fail the run.
#[cfg(feature = "livery")]
#[test]
fn an_unresolved_host_mutation_target_is_reported_as_a_miss() {
    use document_session_api::session_engine::{HostMutation, HostMutationOp};

    let mut session = host_mutation_fixture();
    let _ = session.frame(320, 240);
    let report = session
        .apply_host_mutations(&[
            HostMutation::new(
                "ctl9",
                HostMutationOp::SetAttribute {
                    name: "class".to_owned(),
                    value: "ctl warm".to_owned(),
                },
            ),
            HostMutation::new(
                "ctl2",
                HostMutationOp::RemoveAttribute {
                    name: "class".to_owned(),
                },
            ),
        ])
        .expect("a partially-resolving batch still applies");
    assert_eq!((report.applied, report.missed), (1, 1));
    assert_eq!(
        session.apply_host_mutations(&[]).expect("empty is legal"),
        document_session_api::session_engine::HostMutationReport::default()
    );
}

#[cfg(feature = "livery")]
#[test]
fn livery_editor_uses_shared_grapheme_boundaries_for_keys() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("fixtures/form/graphemes.html")
        .with_body("<html><body><input id='query'></body></html>")
        .with_viewport(400, 240);
    let mut boxed = engine.spawn(&request).expect("form session spawns");
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .unwrap();
    let query = livery_node_with_id(session, "query");
    let query_id = session.document().dom().opaque_id(query);
    assert!(session.replace_accessible_text_value(query_id, "🇺🇸🇨🇦a\u{301}"));
    for (key, expected_caret) in [
        (SessionKey::ArrowLeft, 8),
        (SessionKey::ArrowLeft, 4),
        (SessionKey::ArrowRight, 8),
    ] {
        assert_eq!(
            session.key_input(
                key,
                SessionButtonState::Pressed,
                SessionModifiers::default(),
                false
            ),
            SessionEffect::Handled
        );
        assert_eq!(
            session
                .document()
                .dom()
                .form_control_state(query)
                .unwrap()
                .selection_start,
            Some(expected_caret)
        );
    }
    assert_eq!(
        session.key_input(
            SessionKey::Delete,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false
        ),
        SessionEffect::Handled
    );
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(query)
            .unwrap()
            .value,
        "🇺🇸🇨🇦"
    );
    assert_eq!(
        session.key_input(
            SessionKey::Backspace,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false
        ),
        SessionEffect::Handled
    );
    let state = session.document().dom().form_control_state(query).unwrap();
    assert_eq!(state.value, "🇺🇸");
    assert_eq!(state.selection_start, Some(4));
}

#[cfg(feature = "livery")]
#[test]
fn email_and_number_editing_keep_a_native_cursor_without_selection_idl() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("fixtures/form/internal-caret.html")
        .with_body(
            "<html><head><style>input{display:block;width:180px;height:24px}</style></head><body style='margin:0'><input id=email type=email><input id=number type=number value=12345></body></html>",
        )
        .with_viewport(400, 120);
    let mut boxed = engine.spawn(&request).expect("form session spawns");
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .unwrap();
    let email = livery_node_with_id(session, "email");
    let email_id = session.document().dom().opaque_id(email);
    assert!(session.replace_accessible_text_value(email_id, "person@example.test"));
    assert_eq!(
        session.key_input(
            SessionKey::ArrowLeft,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false,
        ),
        SessionEffect::Handled
    );
    assert!(session.text_input("X"));
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(email)
            .unwrap()
            .value,
        "person@example.tesXt"
    );

    let number = livery_node_with_id(session, "number");
    let _ = session.frame(400, 120);
    assert_eq!(session.click_at(80.0, 40.0), SessionClick::Handled);
    assert_eq!(
        session.key_input(
            SessionKey::End,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false,
        ),
        SessionEffect::Handled
    );
    assert_eq!(
        session.key_input(
            SessionKey::ArrowLeft,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false,
        ),
        SessionEffect::Handled
    );
    assert!(session.text_input("9"));
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(number)
            .unwrap()
            .value,
        "123495"
    );
}

#[cfg(feature = "livery")]
#[test]
fn incomplete_number_edit_retains_raw_draft_through_blur() {
    let engine = LiverySessionEngine::new(NoFetch);
    let request = SessionSpawnRequest::new("fixtures/form/raw-number-draft.html")
        .with_body("<html><head><style>input{display:block;width:180px;height:24px}</style></head><body style='margin:0'><input id=number type=number></body></html>")
        .with_viewport(320, 100);
    let mut boxed = engine.spawn(&request).expect("form session spawns");
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .unwrap();
    let number = livery_node_with_id(session, "number");
    let _ = session.frame(320, 100);
    assert_eq!(session.click_at(80.0, 12.0), SessionClick::Handled);
    assert!(session.text_input("1e"));
    let state = session.document().dom().form_control_state(number).unwrap();
    assert_eq!(
        state.value, "",
        "script-facing number value stays sanitized"
    );
    let editing = session
        .document()
        .dom()
        .form_control_editing_value(number)
        .unwrap();
    assert_eq!(
        editing.value, "1e",
        "the editor keeps the raw incomplete draft"
    );
    assert_eq!(editing.selection_start, Some(2));
    assert_eq!(
        session.key_input(
            SessionKey::ArrowLeft,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false,
        ),
        SessionEffect::Handled,
        "caret movement uses the displayed draft rather than sanitized .value"
    );
    assert_eq!(
        session.key_input(
            SessionKey::Backspace,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false,
        ),
        SessionEffect::Handled
    );
    assert!(session.text_input("2"));
    let editing = session
        .document()
        .dom()
        .form_control_editing_value(number)
        .unwrap();
    assert_eq!(editing.value, "2e");
    assert_eq!(editing.selection_start, Some(1));
    assert_eq!(
        session
            .document()
            .dom()
            .form_control_state(number)
            .unwrap()
            .value,
        "",
        "script-facing number value stays sanitized during raw-draft edits"
    );

    let blurred = session.input(document_session_api::SessionInput::Focus(false));
    assert_eq!(blurred.effect, SessionEffect::Handled);
    let interaction = session
        .document()
        .dom()
        .form_control_interaction_state(number)
        .unwrap();
    assert!(
        interaction.user_validity,
        "a changed value becomes user-validity true on blur"
    );
    assert!(
        interaction.bad_input,
        "blur does not discard the parse failure"
    );
    assert_eq!(interaction.draft_value.as_deref(), Some("2e"));
}

#[cfg(feature = "scripted")]
fn check_scripted_generated_names<E: script_engine_api::ScriptEngine + 'static>() {
    let document = genet_scripted::LiveryScriptedDocument::<E>::parse(
        r#"<style>button::before, p::before { content: attr(data-prefix); }
        button::after, p::after { content: "]"; }</style>
        <button id="save" data-prefix="[">Save</button><p id="select" data-prefix="[">Selectable</p>"#,
    )
    .expect("scripted document");
    let mut session = ScriptedDocumentSession::new(document);
    assert!(
        session.accessibility_projection().is_none(),
        "no pre-frame semantics"
    );
    session.frame(320, 160);
    let first = session.accessibility_projection().expect("retained names");
    let button = |projection: &document_session_api::DocumentA11yProjection| {
        projection
            .nodes()
            .iter()
            .find(|node| node.role == document_session_api::DocumentA11yRole::Button)
            .expect("button projected")
            .name
            .clone()
    };
    assert_eq!(button(&first).as_deref(), Some("[Save]"));
    session
        .document_mut()
        .evaluate("document.getElementById('save').setAttribute('data-prefix', '<'); document.getElementById('select').setAttribute('data-prefix', '<')")
        .unwrap();
    session.frame(320, 160);
    let changed = session.accessibility_projection().unwrap();
    assert_eq!(button(&changed).as_deref(), Some("<Save]"));
    assert!(
        changed.revision() > first.revision(),
        "names change the semantic revision"
    );
    assert!(session.document_mut().text_target("Selectable").is_some());
    assert!(
        session.document_mut().text_target("<Selectable]").is_none(),
        "generated text stays outside DOM selection"
    );
    session
        .document_mut()
        .evaluate("document.getElementById('save').setAttribute('aria-label', 'Author name')")
        .unwrap();
    session.frame(320, 160);
    assert_eq!(
        button(&session.accessibility_projection().unwrap()).as_deref(),
        Some("Author name")
    );
    session.document_mut().with_dom(|dom| {
        fn source<D: LayoutDom>(dom: &D, node: D::NodeId) -> String {
            dom.text(node).unwrap_or_default().to_owned()
                + &dom
                    .dom_children(node)
                    .map(|child| source(dom, child))
                    .collect::<String>()
        }
        assert!(source(dom, dom.document()).ends_with("SaveSelectable"));
    });
}

#[cfg(feature = "scripted")]
#[test]
fn scripted_generated_names_follow_retained_styles_on_boa() {
    check_scripted_generated_names::<script_engine_boa::BoaEngine>();
}

#[cfg(feature = "scripted-nova")]
#[test]
fn scripted_generated_names_follow_retained_styles_on_vano() {
    check_scripted_generated_names::<script_engine_nova::NovaEngine>();
}

#[cfg(feature = "scripted")]
fn check_scripted_validation_alert<E: script_engine_api::ScriptEngine + 'static>() {
    use document_session_api::{DocumentA11yLive, DocumentA11yRole};

    let document = genet_scripted::LiveryScriptedDocument::<E>::parse(
        r#"<body><input id="field" required><script>
        globalThis.field = document.getElementById('field');
        field.setCustomValidity('Exact <native> message');
        </script></body>"#,
    )
    .expect("validation document");
    let mut session = ScriptedDocumentSession::new(document);
    session.frame(320, 160);
    let before = session.document_mut().dom_snapshot();
    let before_projection = session.accessibility_projection().unwrap();
    assert!(
        before_projection
            .nodes()
            .iter()
            .all(|node| node.role != DocumentA11yRole::Alert)
    );

    session
        .document_mut()
        .evaluate("field.reportValidity()")
        .unwrap();
    session.pump(0.0);
    session.frame(320, 160);
    let first = session.accessibility_projection().unwrap();
    let first_alert = first
        .nodes()
        .iter()
        .find(|node| node.role == DocumentA11yRole::Alert)
        .unwrap();
    assert_eq!(first_alert.name.as_deref(), Some("Exact <native> message"));
    assert_eq!(first_alert.state.live, Some(DocumentA11yLive::Assertive));
    assert_eq!(first_alert.parent, Some(first.root()));
    assert!(
        first
            .node(first.root())
            .unwrap()
            .children
            .contains(&first_alert.id)
    );
    let bounds = first_alert.bounds.unwrap();
    assert!(bounds.width > 0.0 && bounds.height > 0.0);
    assert_eq!(
        session.document_mut().dom_snapshot(),
        before,
        "native notice leaves author DOM unchanged"
    );
    assert_eq!(
        session.accessibility_projection().unwrap().revision(),
        first.revision(),
        "unchanged alert retains semantic revision"
    );

    session
        .document_mut()
        .evaluate("field.reportValidity()")
        .unwrap();
    session.pump(1.0);
    session.frame(320, 160);
    let repeated = session.accessibility_projection().unwrap();
    let repeated_alert = repeated
        .nodes()
        .iter()
        .find(|node| node.role == DocumentA11yRole::Alert)
        .unwrap();
    assert_ne!(
        repeated_alert.id, first_alert.id,
        "repeated report can announce the same message again"
    );
    assert!(repeated.revision() > first.revision());
    assert_eq!(
        session.key_input(
            SessionKey::Escape,
            SessionButtonState::Pressed,
            SessionModifiers::default(),
            false
        ),
        SessionEffect::Cancelled
    );
    assert!(
        session
            .accessibility_projection()
            .unwrap()
            .nodes()
            .iter()
            .all(|node| node.role != DocumentA11yRole::Alert)
    );

    session.document_mut().evaluate("field.addEventListener('invalid', event => event.preventDefault()); field.reportValidity()").unwrap();
    session.pump(2.0);
    session.frame(320, 160);
    assert!(
        session
            .accessibility_projection()
            .unwrap()
            .nodes()
            .iter()
            .all(|node| node.role != DocumentA11yRole::Alert),
        "canceled invalid has no native alert"
    );
}

#[cfg(feature = "scripted")]
#[test]
fn scripted_validation_notice_and_alert_on_boa() {
    check_scripted_validation_alert::<script_engine_boa::BoaEngine>();
}

#[cfg(feature = "scripted-nova")]
#[test]
fn scripted_validation_notice_and_alert_on_vano() {
    check_scripted_validation_alert::<script_engine_nova::NovaEngine>();
}

#[cfg(feature = "scripted")]
fn check_scripted_child_validation_alert<E: script_engine_api::ScriptEngine + 'static>() {
    use document_session_api::DocumentA11yRole;
    let document = genet_scripted::LiveryScriptedDocument::<E>::parse(
        r#"<body><iframe id="child" srcdoc='<body><input id="field" required></body>'></iframe></body>"#,
    ).expect("frame validation document");
    let mut session = ScriptedDocumentSession::new(document);
    session.frame(320, 160);
    session.pump(0.0);
    session.document_mut().evaluate(
        "const child = document.getElementById('child').contentWindow; const field = child.document.getElementById('field'); field.setCustomValidity('Child field message'); child.setTimeout(() => field.reportValidity(), 0);"
    ).unwrap();
    session.pump(1.0);
    session.frame(320, 160);
    let projection = session.accessibility_projection().unwrap();
    let alert = projection
        .nodes()
        .iter()
        .find(|node| node.role == DocumentA11yRole::Alert)
        .expect("child notice reaches host alert");
    assert_eq!(alert.name.as_deref(), Some("Child field message"));
    assert!(alert.bounds.is_some());
    session
        .document_mut()
        .evaluate("document.getElementById('child').remove()")
        .unwrap();
    session.pump(2.0);
    session.frame(320, 160);
    assert!(
        session
            .accessibility_projection()
            .unwrap()
            .nodes()
            .iter()
            .all(|node| node.role != DocumentA11yRole::Alert),
        "destroyed child cannot retain host feedback"
    );
}

#[cfg(feature = "scripted")]
#[test]
fn scripted_child_validation_alert_on_boa() {
    check_scripted_child_validation_alert::<script_engine_boa::BoaEngine>();
}

#[cfg(feature = "scripted-nova")]
#[test]
fn scripted_child_validation_alert_on_vano() {
    check_scripted_child_validation_alert::<script_engine_nova::NovaEngine>();
}

// TASK5 DRAFT NATIVE FIXTURES BEGIN. Missing seams have absence-only adapters.
#[cfg(feature = "livery")]
#[derive(Clone, Debug)]
struct T5NativeEncoded { request: genet_host_api::ResourceRequest, target: String }
#[cfg(feature = "livery")]
fn t5_native_take_absent(_s: &mut dyn DocumentSession<Scene>) -> Option<T5NativeEncoded> {
    _s.take_encoded_form_submission().map(|e| T5NativeEncoded { target:e.target,
        request:genet_host_api::ResourceRequest {url:e.request.url,method:e.request.method,headers:e.request.headers,
            body:e.request.body,cache:e.request.cache,redirect:e.request.redirect,mode:e.request.mode,
            referrer:e.request.referrer,referrer_policy:e.request.referrer_policy,credentials:e.request.credentials,integrity:e.request.integrity,
            upgrade_insecure_requests:false,block_all_mixed_content:false} })
}
#[cfg(any(feature = "livery", feature = "scripted"))]
fn t5_address_absent(_s: &dyn DocumentSession<Scene>) -> Option<String> { _s.current_address() }
#[cfg(feature = "livery")]
fn t5_native_rich_spawn_absent<Fetch: ResourceFetcher>(
    _engine: &LiverySessionEngine<Fetch>, _spawn: &SessionSpawnRequest,
    _request: &genet_host_api::ResourceRequest,
) -> Result<Box<dyn DocumentSession<Scene>>, SessionError> {
    _engine.spawn_document_request(_spawn, &document_session_api::SessionDocumentRequest {
        url:_request.url.clone(),method:_request.method.clone(),headers:_request.headers.clone(),body:_request.body.clone(),
        cache:_request.cache.clone(),redirect:_request.redirect.clone(),mode:_request.mode.clone(),referrer:_request.referrer.clone(),
        referrer_policy:_request.referrer_policy.clone(),credentials:_request.credentials.clone(),integrity:_request.integrity.clone(),
    }).map(|loaded|loaded.session)
}
#[cfg(feature = "livery")]
fn t5_native(html: &str) -> Box<dyn DocumentSession<Scene>> {
    LiverySessionEngine::new(NoFetch).spawn(&SessionSpawnRequest::new("https://forms.test/source#initiator")
        .with_body(format!("<style>body{{margin:0}}input,button,textarea{{display:block;width:180px;height:32px;margin:6px}}</style>{html}"))
        .with_viewport(480,480)).unwrap()
}
#[cfg(feature = "livery")]
fn t5_native_point(s: &mut Box<dyn DocumentSession<Scene>>, id: &str, local: [f32;2]) -> [f32;2] {
    s.frame(480,480);
    let concrete=livery(s); let node=livery_node_with_id(concrete,id);
    let [x,y,w,h]=concrete.document().fragment_rect(node).expect("real retained control geometry");
    assert!(w>0.0 && h>0.0,"fixture control is visible");
    let z=concrete.page_zoom(); [(x+local[0])*z,(y+local[1])*z]
}
#[cfg(feature = "livery")]
fn t5_pointer(s: &mut dyn DocumentSession<Scene>, p:[f32;2],state:SessionButtonState)->SessionEffect {
    s.input(document_session_api::SessionInput::PointerButton{x:p[0],y:p[1],
        button:document_session_api::SessionPointerButton::Primary,state,modifiers:SessionModifiers::default()}).effect
}
#[cfg(feature = "livery")]
fn t5_native_click(s: &mut Box<dyn DocumentSession<Scene>>, id:&str)->SessionEffect {
    let p=t5_native_point(s,id,[5.0,5.0]); t5_pointer(&mut **s,p,SessionButtonState::Pressed);
    t5_pointer(&mut **s,p,SessionButtonState::Released)
}
#[cfg(feature = "livery")]
fn t5_key(s:&mut dyn DocumentSession<Scene>,key:SessionKey,state:SessionButtonState,modifiers:SessionModifiers,repeat:bool)->SessionEffect {
    s.input(document_session_api::SessionInput::Key{key,state,modifiers,repeat}).effect
}
#[cfg(feature = "livery")]
fn t5_native_enter(s:&mut Box<dyn DocumentSession<Scene>>,id:&str)->SessionEffect {
    t5_native_click(s,id); t5_key(&mut **s,SessionKey::Enter,SessionButtonState::Pressed,SessionModifiers::default(),false)
}
#[cfg(feature = "livery")]
fn t5_submitted(effect:SessionEffect)->SessionFormSubmission {
    match effect { SessionEffect::Submit(s)=>s,other=>panic!("real host input must submit: {other:?}") }
}
#[cfg(feature = "livery")]
fn t5_set_native(s:&mut Box<dyn DocumentSession<Scene>>,id:&str,value:&str) {
    let concrete=livery(s); let node=livery_node_with_id(concrete,id);
    concrete.doc.mutate_dom(|dom|dom.set_form_control_value(node,value).unwrap());
}
#[cfg(feature = "livery")]
fn t5_native_attr(s:&mut Box<dyn DocumentSession<Scene>>,id:&str,name:&str,value:Option<&str>) {
    let concrete=livery(s);let node=livery_node_with_id(concrete,id);
    concrete.doc.mutate_dom(|dom| {let name=QualName::new(None,Namespace::default(),LocalName::from(name));
        match value {Some(v)=>dom.set_attribute(node,name,v),None=>dom.remove_attribute(node,name)};});
}
#[cfg(feature = "livery")]
fn t5_encoded(s:&mut Box<dyn DocumentSession<Scene>>)->T5NativeEncoded {
    t5_native_take_absent(&mut **s).expect("missing capability: consuming native encoded request accessor")
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_enter_first_external_default() {
    let mut s=t5_native("<button id='first' form='f' name='go' value='external'>first</button><form id='f' action='/send'><input id='q' name='q' value='a'><button name='go' value='later'>later</button></form>");
    let f=t5_submitted(t5_native_enter(&mut s,"q"));
    assert_eq!(f.fields,vec![("go".into(),"external".into()),("q".into(),"a".into())]);
    assert_eq!(t5_encoded(&mut s).request.url,"https://forms.test/send?go=external&q=a");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_enter_disabled_first_blocks() {
    let mut s=t5_native("<form action='/send'><input id='q' name='q'><button id='b' disabled>first</button><button>later</button></form>");
    assert!(!matches!(t5_native_enter(&mut s,"q"),SessionEffect::Submit(_)));
    assert!(t5_native_take_absent(&mut *s).is_none());
    t5_native_attr(&mut s,"b","disabled",None);
    assert!(matches!(t5_native_enter(&mut s,"q"),SessionEffect::Submit(_)),"live enabled default must activate");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_enter_two_blockers_block() {
    let mut s=t5_native("<form action='/send'><input id='q' name='q'><input name='second' type='number'></form>");
    assert!(!matches!(t5_native_enter(&mut s,"q"),SessionEffect::Submit(_)));
    assert!(t5_native_take_absent(&mut *s).is_none());
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_enter_single_text_form() {
    let mut s=t5_native("<form action='/send'><input id='q' name='q' value='solo'></form>");
    assert_eq!(t5_submitted(t5_native_enter(&mut s,"q")).fields,[("q".into(),"solo".into())]);
    assert_eq!(t5_encoded(&mut s).request.url,"https://forms.test/send?q=solo");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_textarea_enter_is_newline() {
    let mut s=t5_native("<form action='/send' method='post'><textarea id='q' name='q'>a</textarea><button id='b'>send</button></form>");
    t5_native_click(&mut s,"q");t5_key(&mut *s,SessionKey::End,SessionButtonState::Pressed,SessionModifiers::default(),false);
    assert_eq!(t5_key(&mut *s,SessionKey::Enter,SessionButtonState::Pressed,SessionModifiers::default(),false),SessionEffect::Handled);
    assert!(t5_native_take_absent(&mut *s).is_none());
    s.input(document_session_api::SessionInput::Text("b".into()));
    assert_eq!(t5_submitted(t5_native_click(&mut s,"b")).fields,[("q".into(),"a\nb".into())]);
    assert_eq!(t5_encoded(&mut s).request.body,Some(b"q=a%0D%0Ab".to_vec()));
}
#[cfg(feature = "livery")]
#[test]
fn i1_native_readonly_focus_becomes_editable() {
    let mut s=t5_native("<input id='q' value='old' readonly><button id='next'>next</button>");
    t5_native_click(&mut s,"q");
    t5_native_attr(&mut s,"q","readonly",None);
    assert_eq!(t5_key(&mut *s,SessionKey::Character("x".into()),SessionButtonState::Pressed,Default::default(),false),SessionEffect::Ignored);
    assert_eq!(s.input(document_session_api::SessionInput::KeyboardText("x".into())).effect,SessionEffect::Handled);
    let node=livery_node_with_id(livery(&mut s),"q");
    assert_eq!(livery(&mut s).document().dom().form_control_editing_value(node).unwrap().value,"xold");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_click_external_submitter_owner() {
    let mut s=t5_native("<form id='f' action='/correct'><input name='q' value='owned'></form><form action='/wrong'><button id='b' form='f' name='go' value='yes'>send</button></form>");
    assert_eq!(t5_submitted(t5_native_click(&mut s,"b")).fields,[("q".into(),"owned".into()),("go".into(),"yes".into())]);
    assert_eq!(t5_encoded(&mut s).request.url,"https://forms.test/correct?q=owned&go=yes");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_live_disabled_fieldset_legend() {
    let mut s=t5_native("<form action='/send'><fieldset id='fs' disabled><legend><button id='legend' name='go' value='legend'>legend</button></legend><button id='b' name='go' value='ordinary'>ordinary</button></fieldset></form>");
    assert!(!matches!(t5_native_click(&mut s,"b"),SessionEffect::Submit(_)));
    assert_eq!(t5_submitted(t5_native_click(&mut s,"legend")).fields,[("go".into(),"legend".into())]);
    t5_native_attr(&mut s,"fs","disabled",None);
    assert_eq!(t5_submitted(t5_native_click(&mut s,"b")).fields,[("go".into(),"ordinary".into())]);
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_pointer_matching_release_only() {
    let mut s=t5_native("<form action='/send'><button id='a'>a</button><button id='b'>b</button></form>");
    let a=t5_native_point(&mut s,"a",[4.0,4.0]);let b=t5_native_point(&mut s,"b",[4.0,4.0]);
    assert!(!matches!(t5_pointer(&mut *s,a,SessionButtonState::Released),SessionEffect::Submit(_)));
    t5_pointer(&mut *s,a,SessionButtonState::Pressed);
    assert!(!matches!(t5_pointer(&mut *s,b,SessionButtonState::Released),SessionEffect::Submit(_)));
    assert!(matches!(t5_native_click(&mut s,"a"),SessionEffect::Submit(_)));
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_image_local_position_zoom() {
    let mut s=t5_native("<form action='/send'><input id='img' type='image' name='map' style='width:100px;height:60px'></form>");
    s.set_page_zoom(1.5).unwrap();let p=t5_native_point(&mut s,"img",[7.8,9.2]);
    t5_pointer(&mut *s,p,SessionButtonState::Pressed);
    assert_eq!(t5_submitted(t5_pointer(&mut *s,p,SessionButtonState::Released)).fields,[("map.x".into(),"7".into()),("map.y".into(),"9".into())]);
    assert_eq!(t5_encoded(&mut s).request.url,"https://forms.test/send?map.x=7&map.y=9");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_native_validity_and_novalidate() {
    let mut s=t5_native("<form id='f' action='/send'><input id='q' name='q' required><button id='b'>send</button></form>");
    assert!(!matches!(t5_native_click(&mut s,"b"),SessionEffect::Submit(_)));
    assert!(t5_native_take_absent(&mut *s).is_none());t5_native_attr(&mut s,"f","novalidate",Some(""));
    assert_eq!(t5_submitted(t5_native_click(&mut s,"b")).fields,[("q".into(),"".into())]);
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_get_legacy_charset_query_replace() {
    let bytes=b"<form id='f' action='/send?old=1#f'><input name='q' value='\xe9'><input type='hidden' name='_charset_'><button id='b'>send</button></form>".to_vec();
    let fetch=T5DocumentFetch::new(Some(t5_reply("https://forms.test/source",200,"basic",bytes,"text/html; charset=windows-1252")));
    let mut s=LiverySessionEngine::new(fetch).spawn(&SessionSpawnRequest::new("https://forms.test/source").with_viewport(480,480)).unwrap();
    assert_eq!(t5_submitted(t5_native_click(&mut s,"b")).fields,[("q".into(),"é".into()),("_charset_".into(),"windows-1252".into())]);
    assert_eq!(t5_encoded(&mut s).request.url,"https://forms.test/send?q=%E9&_charset_=windows-1252#f");
    t5_native_attr(&mut s,"f","accept-charset",Some("made-up-encoding"));
    assert_eq!(t5_submitted(t5_native_click(&mut s,"b")).fields,[("q".into(),"é".into()),("_charset_".into(),"UTF-8".into())]);
    assert_eq!(t5_encoded(&mut s).request.url,"https://forms.test/send?q=%C3%A9&_charset_=UTF-8#f");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_post_urlencoded_current_value() {
    let mut s=t5_native("<form action='/send?kept=1' method='post'><input id='q' name='q' value=''><button id='b' name='go' value='yes'>send</button></form>");
    t5_native_click(&mut s,"q");
    assert_eq!(s.input(document_session_api::SessionInput::Text("a b+é".into())).effect,SessionEffect::Handled);
    assert_eq!(t5_submitted(t5_native_click(&mut s,"b")).fields,[("q".into(),"a b+é".into()),("go".into(),"yes".into())]);
    let e=t5_encoded(&mut s);assert_eq!(e.request.url,"https://forms.test/send?kept=1");
    assert_eq!(e.request.method,"POST");assert_eq!(e.request.body,Some(b"q=a+b%2B%C3%A9&go=yes".to_vec()));
    assert_eq!(e.request.headers,[("Content-Type".into(),"application/x-www-form-urlencoded".into())]);
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_post_plain_exact_bytes() {
    let fetch=T5DocumentFetch::new(Some(t5_reply("https://forms.test/source",200,"basic",b"<form action='/send' method='post' enctype='text/plain'><input id='q' name='q'><button id='b'>send</button></form>".to_vec(),"text/html; charset=windows-1252")));
    let mut s=LiverySessionEngine::new(fetch).spawn(&SessionSpawnRequest::new("https://forms.test/source").with_viewport(480,480)).unwrap();
    t5_set_native(&mut s,"q","\0€ÿ");t5_submitted(t5_native_click(&mut s,"b"));let e=t5_encoded(&mut s);
    assert_eq!(e.request.body,Some(b"q=\x00\x80\xff\r\n".to_vec()));
    assert_eq!(e.request.headers,[("Content-Type".into(),"text/plain".into())]);
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_post_multipart_selected_binary() {
    let mut s=t5_native("<form action='/send' method='post' enctype='multipart/form-data'><input id='file' type='file' name='upload'><button id='b'>send</button></form>");
    let file=genet_scripted_dom::FormFile::new("f.bin".into(),"application/octet-stream".into(),Arc::from([0u8,128,255])).unwrap();
    let concrete=livery(&mut s);let node=livery_node_with_id(concrete,"file");
    assert!(concrete.doc.mutate_dom(|dom|dom.set_selected_files(node,vec![file])).0);
    t5_submitted(t5_native_click(&mut s,"b"));let e=t5_encoded(&mut s);let body=e.request.body.unwrap();
    let ct=&e.request.headers[0].1;let boundary=ct.strip_prefix("multipart/form-data; boundary=").expect("wire content type boundary");
    let mut literal=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"upload\"; filename=\"f.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
    literal.extend_from_slice(&[0,128,255]);literal.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());assert_eq!(body,literal);
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_overrides_base_and_top_policy() {
    for target in ["","_self","_parent","_top"] {
        let mut s=t5_native(&format!("<base href='https://assets.test/root/'><form action='wrong' method='get' rel='noreferrer'><input name='q' value='v'><button id='b' formaction='send' formmethod='post' formenctype='text/plain' formtarget='{target}'>send</button></form>"));
        t5_submitted(t5_native_click(&mut s,"b"));let e=t5_encoded(&mut s);
        assert_eq!(e.request.url,"https://assets.test/root/send");assert_eq!(e.request.method,"POST");assert_eq!(e.request.body,Some(b"q=v\r\n".to_vec()));
        assert_eq!(e.request.referrer,"https://forms.test/source#initiator");assert_eq!(e.request.referrer_policy,"no-referrer");assert_eq!(e.target,target);
    }
    for target in ["child","_blank"] {let mut s=t5_native(&format!("<form action='/send' target='{target}'><button id='b'>send</button></form>"));
        t5_native_click(&mut s,"b");assert!(t5_native_take_absent(&mut *s).is_none(),"unsupported native target must not fabricate replacement");}
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_consumed_then_observation() {
    let mut s=t5_native("<form action='/send' method='post'><input name='q' value='live'><button id='b'>send</button></form>");
    let legacy=t5_submitted(t5_native_click(&mut s,"b"));assert_eq!(legacy.fields,[("q".into(),"live".into())]);
    assert_eq!(t5_encoded(&mut s).request.body,Some(b"q=live".to_vec()));
    s.frame(480,480);s.links();s.clip();s.inspect();s.form_submission(&legacy.action);
    assert!(t5_native_take_absent(&mut *s).is_none(),"observations do not resurrect consumed request");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_next_input_clears_same_action() {
    let mut s=t5_native("<form action='/send' method='post' enctype='multipart/form-data'><input id='file' type='file' name='upload'><button id='b'>send</button></form>");
    let mut bodies=vec![];let mut shapes=vec![];
    for bytes in [vec![0,128,255],vec![0,128,254]] {
        let file=genet_scripted_dom::FormFile::new("same.bin".into(),"application/octet-stream".into(),Arc::from(bytes.clone())).unwrap();
        let concrete=livery(&mut s);let id=livery_node_with_id(concrete,"file");concrete.doc.mutate_dom(|dom|assert!(dom.set_selected_files(id,vec![file])));
        shapes.push(t5_submitted(t5_native_click(&mut s,"b")));let body=t5_encoded(&mut s).request.body.unwrap();
        assert!(body.windows(3).any(|w|w==bytes.as_slice()),"actual selected entity bytes reach native encoder");bodies.push(body);
    }
    assert_eq!(shapes[0],shapes[1]);assert_ne!(bodies[0],bodies[1]);
    for next in [
        document_session_api::SessionInput::PointerMoved{x:470.0,y:470.0,modifiers:Default::default()},
        document_session_api::SessionInput::PointerButton{x:470.0,y:470.0,button:document_session_api::SessionPointerButton::Secondary,state:SessionButtonState::Pressed,modifiers:Default::default()},
        document_session_api::SessionInput::Key{key:SessionKey::Escape,state:SessionButtonState::Released,modifiers:Default::default(),repeat:false},
        document_session_api::SessionInput::Text("ignored".into()),
        document_session_api::SessionInput::Ime(SessionIme::Enabled),
        document_session_api::SessionInput::Focus(false),
        document_session_api::SessionInput::FocusMove(SessionFocusDirection::Backward),
        document_session_api::SessionInput::Cancel,
    ] {
        t5_submitted(t5_native_click(&mut s,"b"));s.input(next);
        assert!(t5_native_take_absent(&mut *s).is_none(),"every next actual input invalidates unconsumed request before dispatch");
    }
}
#[cfg(any(feature = "livery",feature = "scripted"))]
#[derive(Clone)]
struct T5DocumentFetch { reply:Option<genet_host_api::ResourceFetchResponse>, requests:std::sync::Arc<std::sync::Mutex<Vec<genet_host_api::ResourceRequest>>> }
#[cfg(any(feature = "livery",feature = "scripted"))]
impl T5DocumentFetch {fn new(reply:Option<genet_host_api::ResourceFetchResponse>)->Self {Self{reply,requests:Default::default()}}}
#[cfg(any(feature = "livery",feature = "scripted"))]
impl ResourceFetcher for T5DocumentFetch {
    fn fetch(&self,_url:&str)->Option<Vec<u8>> {None}
    fn fetch_response(&self,url:&str)->Option<genet_host_api::ResourceResponse> {
        if url.contains(".css")||url.contains(".png") {return None;}self.reply.clone().map(genet_host_api::ResourceFetchResponse::into_legacy_response)
    }
    fn fetch_request(&self,r:&genet_host_api::ResourceRequest)->Option<genet_host_api::ResourceFetchResponse> {
        self.requests.lock().unwrap().push(r.clone());self.reply.clone()
    }
}
#[cfg(any(feature = "livery",feature = "scripted"))]
fn t5_reply(url:&str,status:u16,kind:&str,bytes:Vec<u8>,content_type:&str)->genet_host_api::ResourceFetchResponse {
    genet_host_api::ResourceFetchResponse{final_url:url.into(),status,status_text:"fixture".into(),response_type:kind.into(),bytes,
        content_type:Some(content_type.into()),headers:vec![("content-type".into(),content_type.into())],redirected:true}
}
#[cfg(feature = "livery")]
fn t5_rich_request()->genet_host_api::ResourceRequest {
    genet_host_api::ResourceRequest{url:"https://forms.test/send#done".into(),method:"POST".into(),
        headers:vec![("Content-Type".into(),"text/plain".into())],body:Some(vec![0,128,255]),cache:"no-store".into(),redirect:"follow".into(),
        mode:"navigate".into(),referrer:"https://foreign.test/source#initiator".into(),referrer_policy:"no-referrer".into(),credentials:"include".into(),integrity:"".into(),
        upgrade_insecure_requests:false,block_all_mixed_content:false}
}
#[cfg(feature = "livery")]
fn t5_rich_outcome(reply:Option<genet_host_api::ResourceFetchResponse>)->(Result<Box<dyn DocumentSession<Scene>>,SessionError>,Vec<genet_host_api::ResourceRequest>) {
    let fetch=T5DocumentFetch::new(reply);let seen=fetch.requests.clone();
    let engine=LiverySessionEngine::with_author_css(fetch,["p{color:rgb(11,22,33)}"]);
    let request=t5_rich_request();let result=t5_native_rich_spawn_absent(&engine,&SessionSpawnRequest::new(&request.url).with_viewport(480,480),&request);
    let captured=seen.lock().unwrap().clone();(result,captured)
}
#[cfg(feature = "livery")]
fn t5_require_rich_request(seen:&[genet_host_api::ResourceRequest]) {assert_eq!(seen,&[t5_rich_request()],"missing capability: chosen native factory must forward exact rich request before outcome classification");}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_rich_spawn_policy_exact() {
    let (result,seen)=t5_rich_outcome(Some(t5_reply("https://forms.test/final",200,"basic",b"<p>FINAL</p>".to_vec(),"text/html")));
    t5_require_rich_request(&seen);assert!(result.is_ok());assert_eq!(seen[0].referrer,"https://foreign.test/source#initiator");assert_eq!(seen[0].referrer_policy,"no-referrer");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_rich_spawn_final1252_factory() {
    let (result,seen)=t5_rich_outcome(Some(t5_reply("https://forms.test/final#other",200,"basic",b"<p>\x80\xff FINAL</p><a href='next'>next</a>".to_vec(),"text/html; charset=windows-1252")));
    t5_require_rich_request(&seen);let mut s=result.unwrap();assert_eq!(t5_address_absent(&*s),Some("https://forms.test/final#other".into()));
    let scene=s.frame(480,480);
    assert!(scene.ops.iter().any(|op|matches!(op,netrender::SceneOp::GlyphRun(run) if run.color==[11.0/255.0,22.0/255.0,33.0/255.0,1.0])),"request spawn retains this chosen factory author CSS");
    let clip=s.clip().unwrap();assert!(clip.text.contains("€ÿ FINAL"));assert_eq!(s.links()[0].url,"https://forms.test/next");
    assert_eq!(clip.artifacts[0].bytes,b"<p>\x80\xff FINAL</p><a href='next'>next</a>");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_rich_spawn_http404_document() {
    let (result,seen)=t5_rich_outcome(Some(t5_reply("https://forms.test/missing",404,"basic",b"<p>404 DOCUMENT</p>".to_vec(),"text/html")));
    t5_require_rich_request(&seen);assert!(result.unwrap().clip().unwrap().text.contains("404 DOCUMENT"));
}
#[cfg(feature = "livery")]
fn t5_preserve(reply:Option<genet_host_api::ResourceFetchResponse>) {
    let old=t5_native("<p>OLD</p>");let before=old.clip().unwrap();let (result,seen)=t5_rich_outcome(reply);
    t5_require_rich_request(&seen);assert!(result.is_err());assert_eq!(old.clip().unwrap(),before);
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_rich_spawn204_preserves() {t5_preserve(Some(t5_reply("https://forms.test/final",204,"basic",vec![],"text/html")));}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_rich_spawn205_preserves() {t5_preserve(Some(t5_reply("https://forms.test/final",205,"basic",vec![],"text/html")));}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_rich_spawn_network_preserves() {t5_preserve(None);}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_rich_spawn_unreadable_vs_empty200() {
    for kind in ["opaque","opaqueredirect","error"] {t5_preserve(Some(t5_reply("https://forms.test/final",200,kind,vec![],"text/html")));}
    let (result,seen)=t5_rich_outcome(Some(t5_reply("https://forms.test/final",200,"basic",vec![],"text/html")));
    t5_require_rich_request(&seen);assert!(result.is_ok(),"readable empty 200 is a real empty document");
}
#[cfg(feature = "livery")]
#[test]
fn phase_c_t5_native_initial_redirect_current_address() {
    let fetch=T5DocumentFetch::new(Some(t5_reply("https://forms.test/final/index.html",200,"basic",b"<p>FINAL</p><a href='next'>next</a>".to_vec(),"text/html")));
    let mut s=LiverySessionEngine::new(fetch).spawn(&SessionSpawnRequest::new("https://forms.test/start#done").with_viewport(480,480)).unwrap();
    s.frame(480,480);assert_eq!(s.links()[0].url,"https://forms.test/final/next");
    assert_eq!(s.clip().unwrap().artifacts[0].canonical_uri,"https://forms.test/final/index.html");
    assert_eq!(livery(&mut s).address(),"https://forms.test/final/index.html#done");
    assert_eq!(t5_address_absent(&*s),Some("https://forms.test/final/index.html#done".into()));
}
// TASK5 DRAFT NATIVE FIXTURES END.


// TASK5 DRAFT SCRIPTED FIXTURES BEGIN. All key/pointer effects use actual session input.
#[cfg(feature="scripted")]
#[derive(Clone)]
struct T5ScriptFetch {
    initial:String,final_url:String,final_body:String,
    requests:std::sync::Arc<std::sync::Mutex<Vec<genet_host_api::ResourceRequest>>>,
}
#[cfg(feature="scripted")]
impl ResourceFetcher for T5ScriptFetch {
    fn fetch(&self,_url:&str)->Option<Vec<u8>> {None}
    fn fetch_response(&self,url:&str)->Option<genet_host_api::ResourceResponse> {
        if url=="https://forms.test/source#initiator"||url=="https://forms.test/source" {
            Some(genet_host_api::ResourceResponse::new(url,self.initial.as_bytes().to_vec()).with_content_type("text/html; charset=utf-8"))
        } else {None}
    }
    fn fetch_request(&self,r:&genet_host_api::ResourceRequest)->Option<genet_host_api::ResourceFetchResponse> {
        self.requests.lock().unwrap().push(r.clone());
        Some(t5_reply(&self.final_url,200,"basic",self.final_body.as_bytes().to_vec(),"text/html; charset=utf-8"))
    }
}
#[cfg(feature="scripted")]
fn t5_script_session<E:script_engine_api::ScriptEngine+'static>(html:&str)->(Box<dyn DocumentSession<Scene>>,T5ScriptFetch) {
    let fetch=T5ScriptFetch{initial:format!("<style>body{{margin:0}}input,button,textarea{{display:block;width:180px;height:32px;margin:6px}}</style>{html}"),
        final_url:"https://forms.test/final/index.html".into(),final_body:"<p>FINAL</p><a href='next'>next</a>".into(),requests:Default::default()};
    let engine=ScriptedSessionEngine::<E,_>::new("chosen.scripted.fixture",fetch.clone());
    let mut s=engine.spawn(&SessionSpawnRequest::new("https://forms.test/source#initiator").with_body(&fetch.initial).with_viewport(480,480)).unwrap();
    t5_script_drain(&mut *s);fetch.requests.lock().unwrap().clear();(s,fetch)
}
#[cfg(feature="scripted")]
fn t5_script<E:script_engine_api::ScriptEngine+'static>(s:&mut Box<dyn DocumentSession<Scene>>)->&mut ScriptedDocumentSession<E> {
    s.as_any().downcast_mut::<ScriptedDocumentSession<E>>().expect("chosen engine concrete session retained")
}
#[cfg(feature="scripted")]
fn t5_script_eval<E:script_engine_api::ScriptEngine+'static>(s:&mut Box<dyn DocumentSession<Scene>>,js:&str) {
    t5_script::<E>(s).document_mut().evaluate(js).expect("authored fixture setup/assertion through actual realm");
}
#[cfg(feature="scripted")]
fn t5_script_drain(s:&mut dyn DocumentSession<Scene>) {
    // Bounded real pumps, not synthetic queued navigation or state installation.
    for n in 0..8 {s.pump(n as f64);s.frame(480,480);}
}
#[cfg(feature="scripted")]
fn t5_script_point<E:script_engine_api::ScriptEngine+'static>(s:&mut Box<dyn DocumentSession<Scene>>,id:&str,local:[f32;2])->[f32;2] {
    s.frame(480,480);
    let raw=t5_script::<E>(s).document_mut().with_dom(|dom| {
        fn find(dom:&genet_scripted_dom::ScriptedDom,n:genet_scripted_dom::NodeId,id:&str)->Option<genet_scripted_dom::NodeId> {
            if dom.attribute(n,&Namespace::default(),&LocalName::from("id"))==Some(id){return Some(n);}
            dom.dom_children(n).find_map(|child|find(dom,child,id))
        }
        dom.opaque_id(find(dom,dom.document(),id).expect("real top retained control"))
    });
    let projection=s.accessibility_projection().unwrap();let node=projection.node(document_session_api::DocumentA11yNodeId::new(raw)).unwrap();
    let bounds=node.bounds.as_ref().expect("actual presented top geometry");assert!(bounds.width>0.0&&bounds.height>0.0);
    [bounds.x+local[0],bounds.y+local[1]]
}
#[cfg(feature="scripted")]
fn t5_script_click<E:script_engine_api::ScriptEngine+'static>(s:&mut Box<dyn DocumentSession<Scene>>,id:&str,local:[f32;2]) {
    let p=t5_script_point::<E>(s,id,local);
    for state in [SessionButtonState::Pressed,SessionButtonState::Released] {
        s.input(document_session_api::SessionInput::PointerButton{x:p[0],y:p[1],button:document_session_api::SessionPointerButton::Primary,state,modifiers:Default::default()});
    }
}
#[cfg(feature="scripted")]
fn t5_script_key(s:&mut dyn DocumentSession<Scene>,state:SessionButtonState,modifiers:SessionModifiers,repeat:bool) {
    s.input(document_session_api::SessionInput::Key{key:SessionKey::Enter,state,modifiers,repeat});
}
#[cfg(feature="scripted")]
fn t5_script_focus<E:script_engine_api::ScriptEngine+'static>(s:&mut Box<dyn DocumentSession<Scene>>) {
    // Host focus path, not authored input.focus() substituting for native integration.
    s.input(document_session_api::SessionInput::Focus(true));
    s.input(document_session_api::SessionInput::FocusMove(SessionFocusDirection::Forward));
    t5_script_eval::<E>(s,"if(document.activeElement!==document.getElementById('q'))throw Error('host focus route missing');");
}
#[cfg(feature="scripted")]
fn t5_script_post(fetch:&T5ScriptFetch,body:&[u8]) {
    let requests=fetch.requests.lock().unwrap();assert_eq!(requests.len(),1,"one actual queued document transport");let r=&requests[0];
    assert_eq!(r.method,"POST");assert_eq!(r.body.as_deref(),Some(body));assert_eq!(r.url,"https://forms.test/send");
    assert_eq!(r.referrer,"https://forms.test/source#initiator");
    assert_eq!((r.mode.as_str(),r.credentials.as_str(),r.redirect.as_str()),("navigate","include","follow"));
    assert!(r.headers.iter().any(|(k,v)|k.eq_ignore_ascii_case("content-type")&&v=="application/x-www-form-urlencoded"));
}
#[cfg(feature="scripted")]
const T5_SCRIPT_FORM:&str="<form id='f' action='/send' method='post'><input id='q' name='q' value='a b'><button id='b' name='go' value='first'>first</button><button name='go' value='later'>later</button></form><script>var events=[];var f=document.getElementById('f');var q=document.getElementById('q');var b=document.getElementById('b');f.addEventListener('submit',function(e){events.push('submit:'+e.isTrusted+':'+e.submitter.value)});f.addEventListener('formdata',function(){events.push('formdata')});q.addEventListener('keydown',function(e){events.push('key:'+e.isTrusted)});</script>";
#[cfg(feature="scripted")]
fn t5_scripted_focused_enter_first_submitter<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_SCRIPT_FORM);t5_script_focus::<E>(&mut s);
    t5_script_key(&mut *s,SessionButtonState::Pressed,Default::default(),false);
    t5_script_eval::<E>(&mut s,"if(events.join(',')!=='key:true,submit:true:first,formdata')throw Error('native key/default event order');");
    assert!(fetch.requests.lock().unwrap().is_empty(),"document navigation remains queued");t5_script_drain(&mut *s);t5_script_post(&fetch,b"q=a+b&go=first");
}
#[cfg(feature="scripted")]
fn t5_scripted_focused_enter_disabled_default<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_SCRIPT_FORM);t5_script_eval::<E>(&mut s,"b.disabled=true");t5_script_focus::<E>(&mut s);
    t5_script_key(&mut *s,SessionButtonState::Pressed,Default::default(),false);t5_script_drain(&mut *s);
    assert!(fetch.requests.lock().unwrap().is_empty());t5_script_eval::<E>(&mut s,"if(events.join(',')!=='key:true')throw Error('disabled first default must block');b.disabled=false;events=[]");
    t5_script_key(&mut *s,SessionButtonState::Pressed,Default::default(),false);t5_script_drain(&mut *s);t5_script_post(&fetch,b"q=a+b&go=first");
}
#[cfg(feature="scripted")]
fn t5_scripted_focused_enter_blocker_decision<E:script_engine_api::ScriptEngine+'static>() {
    for (second,expected) in [("<input name='other' type='number'>",false),("",true)] {
        let (mut s,fetch)=t5_script_session::<E>(&format!("<form action='/send' method='post'><input id='q' name='q' value='solo'>{second}</form>"));
        t5_script_focus::<E>(&mut s);t5_script_key(&mut *s,SessionButtonState::Pressed,Default::default(),false);t5_script_drain(&mut *s);
        if expected {t5_script_post(&fetch,b"q=solo");}else {assert!(fetch.requests.lock().unwrap().is_empty());}
    }
}
#[cfg(feature="scripted")]
fn t5_scripted_enter_modifiers_exact<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_SCRIPT_FORM);t5_script_focus::<E>(&mut s);
    t5_script_eval::<E>(&mut s,"q.addEventListener('keydown',function(e){events.push([e.altKey,e.ctrlKey,e.metaKey,e.shiftKey].join(':'))})");
    for modifiers in [SessionModifiers{alt:true,..Default::default()},SessionModifiers{control:true,..Default::default()},SessionModifiers{meta:true,..Default::default()},SessionModifiers{shift:true,..Default::default()}] {
        t5_script_key(&mut *s,SessionButtonState::Pressed,modifiers,false);
    }
    t5_script_eval::<E>(&mut s,"if(events.join(',')!=='key:true,true:false:false:false,key:true,false:true:false:false,key:true,false:false:true:false,key:true,false:false:false:true')throw Error('native modifiers exact, no implicit activation');");
    t5_script_drain(&mut *s);assert!(fetch.requests.lock().unwrap().is_empty());
}
#[cfg(feature="scripted")]
fn t5_scripted_key_release_and_no_repeat_fabrication<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_SCRIPT_FORM);t5_script_focus::<E>(&mut s);
    t5_script_key(&mut *s,SessionButtonState::Released,Default::default(),false);
    t5_script_eval::<E>(&mut s,"if(events.length)throw Error('release cannot synthesize keydown');");
    t5_script_key(&mut *s,SessionButtonState::Pressed,Default::default(),true);
    t5_script_eval::<E>(&mut s,"if(events.join(',')!=='key:true,submit:true:first,formdata')throw Error('one actual repeat input produces one key activation');");
    t5_script_drain(&mut *s);t5_script_post(&fetch,b"q=a+b&go=first");
}
#[cfg(feature="scripted")]
fn t5_scripted_key_cancel_suppresses_default<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_SCRIPT_FORM);t5_script_eval::<E>(&mut s,"q.addEventListener('keydown',function(e){e.preventDefault()})");t5_script_focus::<E>(&mut s);
    t5_script_key(&mut *s,SessionButtonState::Pressed,Default::default(),false);t5_script_eval::<E>(&mut s,"if(events.join(',')!=='key:true')throw Error('canceled native key default');");
    t5_script_drain(&mut *s);assert!(fetch.requests.lock().unwrap().is_empty());
}
#[cfg(feature="scripted")]
fn t5_scripted_click_cancel_and_order<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_SCRIPT_FORM);
    t5_script_eval::<E>(&mut s,"var cancel=function(e){events.push('click:'+e.isTrusted);e.preventDefault()};b.addEventListener('click',cancel)");
    t5_script_click::<E>(&mut s,"b",[6.0,6.0]);t5_script_eval::<E>(&mut s,"if(events.join(',')!=='click:true')throw Error('canceled host click');b.removeEventListener('click',cancel);events=[];b.addEventListener('click',function(e){events.push('click:'+e.isTrusted)})");
    t5_script_drain(&mut *s);assert!(fetch.requests.lock().unwrap().is_empty());
    t5_script_click::<E>(&mut s,"b",[6.0,6.0]);t5_script_eval::<E>(&mut s,"if(events.join(',')!=='click:true,submit:true:first,formdata')throw Error('actual click/default order');");
    t5_script_drain(&mut *s);t5_script_post(&fetch,b"q=a+b&go=first");
}
#[cfg(feature="scripted")]
fn t5_scripted_private_click_tamper_and_error<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_SCRIPT_FORM);
    t5_script_eval::<E>(&mut s,"b.dispatchEvent=function(){throw Error('public dispatch used')};HTMLButtonElement.prototype.click=function(){throw Error('public click used')};Event=function(){throw Error('public Event used')};MouseEvent=function(){throw Error('public MouseEvent used')};b.addEventListener('click',function(){throw Error('authored listener failure')})");
    t5_script_click::<E>(&mut s,"b",[6.0,6.0]);t5_script_eval::<E>(&mut s,"if(events.join(',')!=='submit:true:first,formdata')throw Error('private activation survives authored hooks/listener errors');");
    t5_script_drain(&mut *s);t5_script_post(&fetch,b"q=a+b&go=first");
}
#[cfg(feature="scripted")]
fn t5_scripted_image_position<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>("<form action='/send' method='post'><input id='img' type='image' name='map' style='width:100px;height:60px'></form>");
    t5_script_click::<E>(&mut s,"img",[7.8,9.2]);t5_script_drain(&mut *s);t5_script_post(&fetch,b"map.x=7&map.y=9");
}
#[cfg(feature="scripted")]
const T5_CHILD_FORM:&str="<iframe id='child' name='receiver' srcdoc='<p>CHILD OLD</p>'></iframe><form id='f' action='/send' method='post' target='receiver'><input name='q' value='parent'><button id='b'>send</button></form><p>TOP OLD</p><script>var held=document.getElementById('child').contentWindow;</script>";
#[cfg(feature="scripted")]
fn t5_scripted_top_form_named_child_post<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_CHILD_FORM);t5_script_click::<E>(&mut s,"b",[6.0,6.0]);t5_script_drain(&mut *s);
    t5_script_post(&fetch,b"q=parent");t5_script_eval::<E>(&mut s,"if(held!==document.getElementById('child').contentWindow||held.document.body.textContent.indexOf('FINAL')<0||document.body.textContent.indexOf('TOP OLD')<0)throw Error('actual child replacement and parent preservation');");
    assert_eq!(t5_address_absent(&*s),Some("https://forms.test/source#initiator".into()));
    // The click was in the top form. This makes no claim of child-frame physical hit mapping.
}
#[cfg(feature="scripted")]
fn t5_scripted_child_target_removed_before_task<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_CHILD_FORM);t5_script_click::<E>(&mut s,"b",[6.0,6.0]);
    t5_script_eval::<E>(&mut s,"document.getElementById('child').remove()");t5_script_drain(&mut *s);
    assert!(fetch.requests.lock().unwrap().is_empty(),"queued destination is revalidated before transport");assert!(s.clip().unwrap().text.contains("TOP OLD"));
}
#[cfg(feature="scripted")]
fn t5_scripted_existing_target_and_missing_decline<E:script_engine_api::ScriptEngine+'static>() {
    for target in ["missing","_blank"] {
        let (mut s,fetch)=t5_script_session::<E>(&format!("<form action='/send' method='post' target='{target}'><button id='b'>send</button></form><p>OLD</p>"));
        t5_script_click::<E>(&mut s,"b",[6.0,6.0]);t5_script_drain(&mut *s);assert!(fetch.requests.lock().unwrap().is_empty());assert!(s.clip().unwrap().text.contains("OLD"));
    }
    t5_scripted_top_form_named_child_post::<E>();
}
#[cfg(feature="scripted")]
fn t5_scripted_focus_blur_detach_revalidation<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>(T5_SCRIPT_FORM);t5_script_focus::<E>(&mut s);
    s.input(document_session_api::SessionInput::Focus(false));t5_script_key(&mut *s,SessionButtonState::Pressed,Default::default(),false);
    t5_script_eval::<E>(&mut s,"if(events.length)throw Error('host blur clears key target');");
    t5_script_focus::<E>(&mut s);t5_script_eval::<E>(&mut s,"q.remove()");
    t5_script_key(&mut *s,SessionButtonState::Pressed,Default::default(),false);t5_script_drain(&mut *s);assert!(fetch.requests.lock().unwrap().is_empty());
}
#[cfg(feature="scripted")]
fn t5_scripted_textarea_live_edit<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>("<form action='/send' method='post'><textarea id='q' name='q'>original</textarea><button id='b'>send</button></form><script>var events=[];var q=document.getElementById('q');['keydown','keyup','beforeinput','input','change','compositionstart','compositionupdate','compositionend'].forEach(function(type){q.addEventListener(type,function(e){events.push(type+':'+e.isTrusted+(e.inputType?':'+e.inputType:''))})})</script>");
    t5_script_focus::<E>(&mut s);
    assert_eq!(t5_key(&mut *s,SessionKey::End,SessionButtonState::Pressed,Default::default(),false),SessionEffect::Handled);
    assert_eq!(t5_key(&mut *s,SessionKey::Enter,SessionButtonState::Pressed,Default::default(),false),SessionEffect::Handled);
    assert_eq!(s.input(document_session_api::SessionInput::Text("new".into())).effect,SessionEffect::Handled);
    assert_eq!(s.input(document_session_api::SessionInput::Ime(document_session_api::SessionIme::Enabled)).effect,SessionEffect::Handled);
    assert_eq!(s.input(document_session_api::SessionInput::Ime(document_session_api::SessionIme::Preedit{text:"仮".into(),selection:None})).effect,SessionEffect::Handled);
    t5_script_eval::<E>(&mut s,"if(q.value!=='original\\nnew')throw Error('preedit must not commit DOM value');");
    assert_eq!(s.input(document_session_api::SessionInput::Ime(document_session_api::SessionIme::Commit("界".into()))).effect,SessionEffect::Handled);
    t5_script_eval::<E>(&mut s,"if(q.value!=='original\\nnew界')throw Error('host edit did not reach live textarea');if(events.join(',').indexOf('beforeinput:true:insertLineBreak,input:true:insertLineBreak')<0||events.join(',').indexOf('compositionstart:true')<0||events.join(',').indexOf('compositionend:true')<0)throw Error('trusted input/composition order');");
    s.input(document_session_api::SessionInput::FocusMove(SessionFocusDirection::Forward));
    t5_script_eval::<E>(&mut s,"if(events[events.length-1]!=='change:true')throw Error('change on edit commit');");
    t5_script_drain(&mut *s);assert!(fetch.requests.lock().unwrap().is_empty(),"textarea Enter does not submit");
}
#[cfg(feature="scripted")]
const T5_SHARED_INPUT_FIXTURE:&str="<label for='q'>Edit</label><input id='q' value='A😀B'><button id='next'>next</button><script>var q=document.getElementById('q');var edits=[];['beforeinput','input','change'].forEach(function(kind){q.addEventListener(kind,function(e){edits.push(kind+':'+e.isTrusted)})})</script>";
#[cfg(feature="scripted")]
fn t5_shared_input_actions(s:&mut dyn DocumentSession<Scene>) {
    assert_eq!(t5_key(s,SessionKey::End,SessionButtonState::Pressed,Default::default(),false),SessionEffect::Handled);
    assert_eq!(t5_key(s,SessionKey::ArrowLeft,SessionButtonState::Pressed,Default::default(),false),SessionEffect::Handled);
    assert_eq!(t5_key(s,SessionKey::Character("界".into()),SessionButtonState::Pressed,Default::default(),false),SessionEffect::Ignored);
    assert_eq!(s.input(document_session_api::SessionInput::KeyboardText("界".into())).effect,SessionEffect::Handled);
    assert_eq!(s.input(document_session_api::SessionInput::Ime(document_session_api::SessionIme::Enabled)).effect,SessionEffect::Handled);
    assert_eq!(s.input(document_session_api::SessionInput::Ime(document_session_api::SessionIme::Preedit{text:"仮".into(),selection:None})).effect,SessionEffect::Handled);
    // Winit can deliver a character key and an IME commit for one gesture.
    t5_key(s,SessionKey::Character("字".into()),SessionButtonState::Pressed,Default::default(),false);
    assert_eq!(s.input(document_session_api::SessionInput::Ime(document_session_api::SessionIme::Commit("字".into()))).effect,SessionEffect::Handled);
}
#[cfg(feature="scripted")]
fn t5_shared_native_scripted_input_fixture<E:script_engine_api::ScriptEngine+'static>() {
    let mut native=t5_native(T5_SHARED_INPUT_FIXTURE);
    t5_native_click(&mut native,"q");
    t5_shared_input_actions(&mut *native);
    let node=livery_node_with_id(livery(&mut native),"q");
    let editing=livery(&mut native).document().dom().form_control_editing_value(node).unwrap();
    assert_eq!(editing.value,"A😀界字B");
    assert_eq!(editing.selection_start,Some(5),"native caret is in UTF-16 units");
    native.frame(480,480);
    assert!(native.accessibility_projection().unwrap().nodes().iter().any(|n|n.value.as_deref()==Some("A😀界字B") && n.bounds.is_some()),"native retained layout projects the edited value");

    let (mut scripted,_fetch)=t5_script_session::<E>(T5_SHARED_INPUT_FIXTURE);
    t5_script_focus::<E>(&mut scripted);
    t5_shared_input_actions(&mut *scripted);
    t5_script_eval::<E>(&mut scripted,"if(q.value!=='A😀界字B'||q.selectionStart!==5||q.selectionEnd!==5)throw Error('scripted shared DOM edit/UTF16 selection');if(edits.join(',')!=='beforeinput:true,input:true,beforeinput:true,input:true')throw Error('scripted trusted input ordering');");
    scripted.frame(480,480);
    assert!(scripted.accessibility_projection().unwrap().nodes().iter().any(|n|n.value.as_deref()==Some("A😀界字B") && n.bounds.is_some()),"scripted retained layout projects the edited value");
    scripted.input(document_session_api::SessionInput::FocusMove(SessionFocusDirection::Forward));
    t5_script_eval::<E>(&mut scripted,"if(edits[edits.length-1]!=='change:true')throw Error('scripted change on blur');");
}
#[cfg(feature="scripted")]
fn t5_scripted_input_mutation_and_cancel<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,_)=t5_script_session::<E>("<input id='q' value='old'><input id='other'><script>var q=document.getElementById('q');var seen=[];q.addEventListener('keydown',function(e){seen.push('key:'+e.type+':'+e.repeat);if(e.key==='Tab'||e.key==='z')e.preventDefault()});q.addEventListener('keyup',function(e){seen.push('key:'+e.type+':'+e.repeat)});q.addEventListener('beforeinput',function(e){seen.push('before:'+e.isTrusted);q.disabled=true});q.addEventListener('input',function(){seen.push('input')})</script>");
    t5_script_focus::<E>(&mut s);
    assert_eq!(t5_key(&mut *s,SessionKey::Tab,SessionButtonState::Pressed,Default::default(),false),SessionEffect::Cancelled);
    t5_script_eval::<E>(&mut s,"if(document.activeElement!==q)throw Error('canceled Tab moved focus');");
    assert_eq!(t5_key(&mut *s,SessionKey::Character("z".into()),SessionButtonState::Pressed,Default::default(),false),SessionEffect::Cancelled);
    assert_eq!(s.input(document_session_api::SessionInput::KeyboardText("z".into())).effect,SessionEffect::Ignored);
    t5_script_eval::<E>(&mut s,"if(q.value!=='old'||seen.indexOf('before:true')!==-1)throw Error('canceled key admitted paired text');");
    t5_key(&mut *s,SessionKey::Character("x".into()),SessionButtonState::Released,Default::default(),true);
    t5_key(&mut *s,SessionKey::Character("x".into()),SessionButtonState::Pressed,Default::default(),true);
    s.input(document_session_api::SessionInput::KeyboardText("x".into()));
    t5_script_eval::<E>(&mut s,"if(q.value!=='old'||seen.indexOf('input')!==-1||seen.indexOf('before:true')===-1||seen.indexOf('key:keyup:true')===-1||seen.indexOf('key:keydown:true')===-1)throw Error('key release/repeat or disabled-after-beforeinput revalidation');");
    for mutation in ["q.type='checkbox'", "q.remove()"] {
        let (mut s,_)=t5_script_session::<E>("<input id='q' value='old'><input id='other'><script>var q=document.getElementById('q');var inputs=0;q.addEventListener('input',function(){inputs++})</script>");
        t5_script_focus::<E>(&mut s);
        t5_script_eval::<E>(&mut s,&format!("q.addEventListener('beforeinput',function(){{{mutation}}})"));
        assert_eq!(s.input(document_session_api::SessionInput::Text("X".into())).effect,SessionEffect::Ignored);
        t5_script_eval::<E>(&mut s,"if(inputs!==0||q.value==='oldX')throw Error('stale target accepted after author mutation');");
    }
    let (mut s,_)=t5_script_session::<E>("<input id='q'><script>var q=document.getElementById('q');var order=[];q.addEventListener('keydown',function(e){if(e.key==='z')e.preventDefault();if(e.key==='a'){order.push('key');Promise.resolve().then(function(){order.push('micro')})}});q.addEventListener('beforeinput',function(){order.push('before')});q.addEventListener('input',function(){order.push('input')})</script>");
    t5_script_focus::<E>(&mut s);
    assert_eq!(t5_key(&mut *s,SessionKey::Character("z".into()),SessionButtonState::Pressed,Default::default(),false),SessionEffect::Cancelled);
    assert_eq!(s.input(document_session_api::SessionInput::Text("paste".into())).effect,SessionEffect::Handled);
    t5_script_eval::<E>(&mut s,"if(q.value!=='paste')throw Error('canceled key suppressed independent text');order=[]");
    assert_eq!(t5_key(&mut *s,SessionKey::Character("a".into()),SessionButtonState::Pressed,Default::default(),false),SessionEffect::Ignored);
    assert_eq!(s.input(document_session_api::SessionInput::KeyboardText("a".into())).effect,SessionEffect::Handled);
    t5_script_eval::<E>(&mut s,"if(order.join(',')!=='key,micro,before,input')throw Error('keydown microtask must precede paired text events');");

    let (mut s,_)=t5_script_session::<E>("<input id='q' value='old'><button id='other'>other</button><script>var q=document.getElementById('q');var changes=0;q.addEventListener('change',function(){changes++})</script>");
    t5_script_focus::<E>(&mut s);
    t5_script_eval::<E>(&mut s,"q.value='scripted'");
    s.input(document_session_api::SessionInput::FocusMove(SessionFocusDirection::Forward));
    t5_script_eval::<E>(&mut s,"if(changes!==0)throw Error('script setter forged trusted change');");

    let (mut s,_)=t5_script_session::<E>("<input id='q' value='old' readonly><button id='other'>other</button><script>var q=document.getElementById('q');var changes=0;q.addEventListener('change',function(){changes++})</script>");
    t5_script_focus::<E>(&mut s);
    t5_script_eval::<E>(&mut s,"q.removeAttribute('readonly')");
    assert_eq!(t5_key(&mut *s,SessionKey::Character("r".into()),SessionButtonState::Pressed,Default::default(),false),SessionEffect::Ignored);
    assert_eq!(s.input(document_session_api::SessionInput::KeyboardText("r".into())).effect,SessionEffect::Handled);
    assert_eq!(t5_key(&mut *s,SessionKey::Character("r".into()),SessionButtonState::Pressed,Default::default(),true),SessionEffect::Ignored);
    assert_eq!(s.input(document_session_api::SessionInput::KeyboardText("r".into())).effect,SessionEffect::Handled);
    t5_script_eval::<E>(&mut s,"if(q.value!=='rrold')throw Error('identical repeated key and Text pair inserted incorrectly');");
    s.input(document_session_api::SessionInput::FocusMove(SessionFocusDirection::Forward));
    t5_script_eval::<E>(&mut s,"if(changes!==1)throw Error('readonly-then-edit change missing on blur');");
}
#[cfg(feature="scripted")]
fn t5_scripted_initial_redirect_current_address<E:script_engine_api::ScriptEngine+'static>() {
    let fetch=T5DocumentFetch::new(Some(t5_reply("https://forms.test/final/index.html",200,"basic",b"<p>FINAL</p><a href='next'>next</a>".to_vec(),"text/html")));
    let mut s=ScriptedSessionEngine::<E,_>::new("chosen.scripted.fixture",fetch).spawn(&SessionSpawnRequest::new("https://forms.test/start#done").with_viewport(480,480)).unwrap();
    t5_script_drain(&mut *s);assert_eq!(s.links()[0].url,"https://forms.test/final/next");
    assert_eq!(t5_address_absent(&*s),Some("https://forms.test/final/index.html#done".into()));
    assert_eq!(s.clip().unwrap().source_url,"https://forms.test/final/index.html#done");
}
#[cfg(feature="scripted")]
fn t5_scripted_top_form_current_address_clip_links<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,mut fetch)=t5_script_session::<E>("<form action='/send' method='post'><button id='b'>send</button></form><p>OLD</p>");
    // A response base differs from its visible URL. Engine retains this fetcher clone.
    // Set through a fresh actual factory rather than mutate an unused clone.
    fetch.final_body="<base href='https://assets.test/root/'><p>FINAL</p><a href='next'>next</a>".into();
    let engine=ScriptedSessionEngine::<E,_>::new("chosen.scripted.fixture",fetch.clone());
    s=engine.spawn(&SessionSpawnRequest::new("https://forms.test/source#initiator").with_body(&fetch.initial).with_viewport(480,480)).unwrap();
    t5_script_drain(&mut *s);t5_script_click::<E>(&mut s,"b",[6.0,6.0]);t5_script_drain(&mut *s);
    t5_script_post(&fetch,b"");assert!(s.clip().unwrap().text.contains("FINAL"));
    assert_eq!(t5_address_absent(&*s),Some("https://forms.test/final/index.html".into()));
    let clip=s.clip().unwrap();assert_eq!(clip.source_url,"https://forms.test/final/index.html");assert_eq!(clip.links,["https://assets.test/root/next"]);
    assert_eq!(s.links()[0].url,"https://assets.test/root/next");
}
#[cfg(feature="scripted")]
fn t5_scripted_form_fragment_current_address<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>("<form id='f' action='#done'><button id='b'>send</button></form><p id='done'>SAME DOCUMENT</p>");
    // GET serialization gives ? before #. Use a real POST target to keep the exact fragment address.
    t5_script_eval::<E>(&mut s,"document.getElementById('f').method='post'");
    t5_script_click::<E>(&mut s,"b",[6.0,6.0]);t5_script_drain(&mut *s);
    let requests=fetch.requests.lock().unwrap();assert_eq!(requests.len(),1);assert_eq!(requests[0].url,"https://forms.test/source#done");assert_eq!(requests[0].method,"POST");drop(requests);
    // Supplied final URL has no fragment; native response contract inherits #done.
    assert_eq!(t5_address_absent(&*s),Some("https://forms.test/final/index.html#done".into()));
    assert_eq!(s.clip().unwrap().source_url,"https://forms.test/final/index.html#done");
}
#[cfg(feature="scripted")]
fn t5_scripted_about_visible_address_not_fallback<E:script_engine_api::ScriptEngine+'static>() {
    let (mut s,fetch)=t5_script_session::<E>("<base href='https://assets.test/root/'><p>ORIGINAL</p>");
    t5_script_eval::<E>(&mut s,"location.href='about:blank'");t5_script_drain(&mut *s);
    assert!(fetch.requests.lock().unwrap().is_empty(),"real about lifecycle does not fabricate network response");
    t5_script_eval::<E>(&mut s,"document.body.innerHTML='<p>ABOUT</p><a href=next>next</a>'");t5_script_drain(&mut *s);
    assert_eq!(s.links()[0].url,"https://assets.test/root/next");assert_eq!(t5_address_absent(&*s),Some("about:blank".into()));
    let clip=s.clip().unwrap();assert_eq!(clip.source_url,"about:blank");assert_eq!(clip.links,["https://assets.test/root/next"]);
}
// F12: subresources of a document installed by a top-level submission resolve
// against that document's own URL, not the initiating document's.
#[cfg(feature="scripted")]
#[derive(Clone)]
struct T5SubresourceFetch { inner:T5ScriptFetch, seen:std::sync::Arc<std::sync::Mutex<Vec<String>>> }
#[cfg(feature="scripted")]
impl ResourceFetcher for T5SubresourceFetch {
    fn fetch(&self,url:&str)->Option<Vec<u8>> {self.fetch_response(url).map(|r|r.bytes)}
    fn fetch_response(&self,url:&str)->Option<genet_host_api::ResourceResponse> {
        self.seen.lock().unwrap().push(url.to_owned());
        match url {
            "https://forms.test/final/proof.css"=>Some(genet_host_api::ResourceResponse::new(url,b"p{color:rgb(11,22,33)}".to_vec()).with_content_type("text/css")),
            _=>self.inner.fetch_response(url),
        }
    }
    fn fetch_request(&self,r:&genet_host_api::ResourceRequest)->Option<genet_host_api::ResourceFetchResponse> {self.inner.fetch_request(r)}
}
#[cfg(feature="scripted")]
fn t5_scripted_redirected_subresource_base<E:script_engine_api::ScriptEngine+'static>() {
    let inner=T5ScriptFetch{initial:"<form action='/send' method='post'><button id='b' style='display:block;width:180px;height:32px'>send</button></form><p>OLD</p>".into(),
        final_url:"https://forms.test/final/index.html".into(),
        final_body:"<link rel=stylesheet href='proof.css'><p>FINAL</p><img src='proof.png' style='width:24px;height:24px'>".into(),requests:Default::default()};
    let fetch=T5SubresourceFetch{inner,seen:Default::default()};
    let engine=ScriptedSessionEngine::<E,_>::new("chosen.scripted.fixture",fetch.clone());
    let mut s=engine.spawn(&SessionSpawnRequest::new("https://forms.test/source").with_body(&fetch.inner.initial).with_viewport(480,480)).unwrap();
    t5_script_drain(&mut *s);fetch.seen.lock().unwrap().clear();
    t5_script_click::<E>(&mut s,"b",[6.0,6.0]);t5_script_drain(&mut *s);
    assert_eq!(fetch.inner.requests.lock().unwrap().len(),1,"one submission transport");
    assert!(s.clip().unwrap().text.contains("FINAL"));
    assert_eq!(t5_address_absent(&*s),Some("https://forms.test/final/index.html".into()));
    let seen=fetch.seen.lock().unwrap().clone();
    for wrong in ["https://forms.test/proof.png","https://forms.test/proof.css"] {
        assert!(!seen.iter().any(|u|u==wrong),"subresource resolved against the initiating document: {seen:?}");
    }
    for right in ["https://forms.test/final/proof.png","https://forms.test/final/proof.css"] {
        assert!(seen.iter().any(|u|u==right),"subresource not requested from the installed document's URL: {seen:?}");
    }
    let scene=s.frame(480,480);
    assert!(scene.ops.iter().any(|op|matches!(op,netrender::SceneOp::GlyphRun(run) if run.color==[11.0/255.0,22.0/255.0,33.0/255.0,1.0])),
        "the installed document's own stylesheet styles its text");
}
// Both-engine wrappers are generated as literal Rust test functions below.

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_redirected_subresource_base() {t5_scripted_redirected_subresource_base::<script_engine_boa::BoaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_redirected_subresource_base() {t5_scripted_redirected_subresource_base::<script_engine_nova::NovaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_focused_enter_first_submitter() {t5_scripted_focused_enter_first_submitter::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_focused_enter_disabled_default() {t5_scripted_focused_enter_disabled_default::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_focused_enter_blocker_decision() {t5_scripted_focused_enter_blocker_decision::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_enter_modifiers_exact() {t5_scripted_enter_modifiers_exact::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_key_release_and_no_repeat_fabrication() {t5_scripted_key_release_and_no_repeat_fabrication::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_key_cancel_suppresses_default() {t5_scripted_key_cancel_suppresses_default::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_click_cancel_and_order() {t5_scripted_click_cancel_and_order::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_private_click_tamper_and_error() {t5_scripted_private_click_tamper_and_error::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_image_position() {t5_scripted_image_position::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_top_form_named_child_post() {t5_scripted_top_form_named_child_post::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_child_target_removed_before_task() {t5_scripted_child_target_removed_before_task::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_existing_target_and_missing_decline() {t5_scripted_existing_target_and_missing_decline::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_focus_blur_detach_revalidation() {t5_scripted_focus_blur_detach_revalidation::<script_engine_boa::BoaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_textarea_live_edit() {t5_scripted_textarea_live_edit::<script_engine_boa::BoaEngine>();}
#[cfg(feature="scripted")]
#[test]
fn boa_i1_shared_native_scripted_input_fixture() {t5_shared_native_scripted_input_fixture::<script_engine_boa::BoaEngine>();}
#[cfg(feature="scripted")]
#[test]
fn boa_i1_input_mutation_and_cancel() {t5_scripted_input_mutation_and_cancel::<script_engine_boa::BoaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_focused_enter_first_submitter() {t5_scripted_focused_enter_first_submitter::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_focused_enter_disabled_default() {t5_scripted_focused_enter_disabled_default::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_focused_enter_blocker_decision() {t5_scripted_focused_enter_blocker_decision::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_enter_modifiers_exact() {t5_scripted_enter_modifiers_exact::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_key_release_and_no_repeat_fabrication() {t5_scripted_key_release_and_no_repeat_fabrication::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_key_cancel_suppresses_default() {t5_scripted_key_cancel_suppresses_default::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_click_cancel_and_order() {t5_scripted_click_cancel_and_order::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_private_click_tamper_and_error() {t5_scripted_private_click_tamper_and_error::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_image_position() {t5_scripted_image_position::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_top_form_named_child_post() {t5_scripted_top_form_named_child_post::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_child_target_removed_before_task() {t5_scripted_child_target_removed_before_task::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_existing_target_and_missing_decline() {t5_scripted_existing_target_and_missing_decline::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_focus_blur_detach_revalidation() {t5_scripted_focus_blur_detach_revalidation::<script_engine_nova::NovaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_textarea_live_edit() {t5_scripted_textarea_live_edit::<script_engine_nova::NovaEngine>();}
#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_i1_shared_native_scripted_input_fixture() {t5_shared_native_scripted_input_fixture::<script_engine_nova::NovaEngine>();}
#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_i1_input_mutation_and_cancel() {t5_scripted_input_mutation_and_cancel::<script_engine_nova::NovaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_initial_redirect_current_address() {t5_scripted_initial_redirect_current_address::<script_engine_boa::BoaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_initial_redirect_current_address() {t5_scripted_initial_redirect_current_address::<script_engine_nova::NovaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_top_form_current_address_clip_links() {t5_scripted_top_form_current_address_clip_links::<script_engine_boa::BoaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_top_form_current_address_clip_links() {t5_scripted_top_form_current_address_clip_links::<script_engine_nova::NovaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_form_fragment_current_address() {t5_scripted_form_fragment_current_address::<script_engine_boa::BoaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_form_fragment_current_address() {t5_scripted_form_fragment_current_address::<script_engine_nova::NovaEngine>();}

#[cfg(feature="scripted")]
#[test]
fn boa_phase_c_t5_scripted_about_visible_address_not_fallback() {t5_scripted_about_visible_address_not_fallback::<script_engine_boa::BoaEngine>();}

#[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
#[test]
fn nova_phase_c_t5_scripted_about_visible_address_not_fallback() {t5_scripted_about_visible_address_not_fallback::<script_engine_nova::NovaEngine>();}

// TASK5 DRAFT SCRIPTED FIXTURES END.

// TASK5 F2 INDEPENDENT NATIVE DECLINE FIXTURES BEGIN.
#[cfg(feature = "livery")]
#[test]
fn phase_c_f2_native_child_target_explicit_decline_intent() {
    let mut s = t5_native("<form action='/send' method='post'><input name='q' value='ok'><button id='b' formtarget='child' name='go' value='yes'>send</button></form>");
    let effect = t5_native_click(&mut s, "b");
    assert!(t5_native_take_absent(&mut *s).is_none(), "unsupported child must not fabricate an encoded request");
    let legacy = t5_submitted(effect);
    assert_eq!(legacy.action, "/send");
    assert_eq!(legacy.method, SessionFormMethod::Post);
    assert_eq!(legacy.fields, [("q".into(), "ok".into()), ("go".into(), "yes".into())]);
}

#[cfg(feature = "livery")]
#[test]
fn phase_c_f2_native_blank_target_explicit_decline_intent() {
    let mut s = t5_native("<form action='/send' method='post'><input name='q' value='ok'><button id='b' formtarget='_blank' name='go' value='yes'>send</button></form>");
    let effect = t5_native_click(&mut s, "b");
    assert!(t5_native_take_absent(&mut *s).is_none(), "unsupported _blank must not fabricate an encoded request");
    let legacy = t5_submitted(effect);
    assert_eq!(legacy.action, "/send");
    assert_eq!(legacy.method, SessionFormMethod::Post);
    assert_eq!(legacy.fields, [("q".into(), "ok".into()), ("go".into(), "yes".into())]);
}
// TASK5 F2 INDEPENDENT NATIVE DECLINE FIXTURES END.

#[cfg(feature = "livery")]
#[test]
fn phase_c_review_native_submission_user_validity() {
    for novalidate in [false,true] {
        let html=if novalidate {"<form id=f novalidate action='/send'><input id=q name=q required><button id=s>go</button></form>"} else {"<form id=f action='/send'><input id=q name=q required><button id=s>go</button></form>"};
        let mut s=t5_native(html);
        let before={let c=livery(&mut s);let q=livery_node_with_id(c,"q");c.document().dom().form_control_interaction_state(q).unwrap().user_validity};
        assert!(!before,"untouched control begins neutral");
        let effect=t5_native_click(&mut s,"s");
        let marked={let c=livery(&mut s);let q=livery_node_with_id(c,"q");c.document().dom().form_control_interaction_state(q).unwrap().user_validity};
        assert!(marked,"attempted native submission marks user validity, novalidate={novalidate}");
        assert_eq!(matches!(effect,SessionEffect::Submit(_)),novalidate);
    }
}

#[cfg(feature = "livery")]
#[test]
fn phase_c_review_native_invalid_submission_feedback() {
    use document_session_api::{DocumentA11yLive,DocumentA11yRole};
    for enter in [false,true] {
        let mut s=t5_native("<form id=f action='/send'><input id=q name=q required><button id=s>go</button></form>");
        s.frame(480,480);
        assert!(s.accessibility_projection().unwrap().nodes().iter().all(|n|n.role!=DocumentA11yRole::Alert));
        let effect=if enter {t5_native_enter(&mut s,"q")} else {t5_native_click(&mut s,"s")};
        assert!(!matches!(effect,SessionEffect::Submit(_)),"invalid submission stays on page");
        assert!(s.take_encoded_form_submission().is_none());
        s.frame(480,480);
        let first=s.accessibility_projection().unwrap();
        let alert=first.nodes().iter().find(|n|n.role==DocumentA11yRole::Alert).expect("native interactive validation exposes visible accessible feedback");
        assert_eq!(alert.name.as_deref(),Some("Please fill out this field."));
        assert_eq!(alert.state.live,Some(DocumentA11yLive::Assertive));
        let bounds=alert.bounds.unwrap();assert!(bounds.width>0.0 && bounds.height>0.0);
        let first_id=alert.id;
        t5_native_click(&mut s,"s");s.frame(480,480);
        let repeated=s.accessibility_projection().unwrap();
        let repeated_alert=repeated.nodes().iter().find(|n|n.role==DocumentA11yRole::Alert).unwrap();
        assert_ne!(repeated_alert.id,first_id,"repeated submission can announce the same message");
        assert_eq!(t5_key(&mut *s,SessionKey::Escape,SessionButtonState::Pressed,SessionModifiers::default(),false),SessionEffect::Cancelled);
        assert!(s.accessibility_projection().unwrap().nodes().iter().all(|n|n.role!=DocumentA11yRole::Alert));
        t5_native_click(&mut s,"s");s.frame(480,480);
        t5_set_native(&mut s,"q","valid");s.frame(480,480);
        assert!(s.accessibility_projection().unwrap().nodes().iter().all(|n|n.role!=DocumentA11yRole::Alert),"valid control retires old feedback");
    }
}

/// Drag across `selected`, read it back for Copy, then click `collapse` once
/// and expect nothing selected; repeat inside the textarea for its own range.
fn selected_text_follows_document_and_control_selection(engine: &dyn SessionEngine<Scene>) {
    let request = SessionSpawnRequest::new("https://example.test/copy")
        .with_body(
            "<html><head><style>html, body, p { margin: 0; padding: 0; } \
             textarea { display: block; margin-top: 20px; width: 200px; height: 40px; \
             font: 20px monospace; }</style></head><body>\
             <p>before <a href=\"/chosen\">selected link</a> after</p>\
             <textarea id=\"note\">cedar</textarea></body></html>",
        )
        .with_viewport(400, 200);
    let mut session = engine.spawn(&request).expect("session spawns");
    session.frame(400, 200);
    assert_eq!(session.selected_text(), None, "nothing is selected at load");

    let target = session.text_target("selected link").expect("link text endpoints");
    assert_eq!(session.pointer_down(target.anchor[0], target.anchor[1]), SessionClick::Handled);
    assert!(session.pointer_move(target.focus[0], target.focus[1]));
    assert_eq!(session.pointer_up(target.focus[0], target.focus[1]), SessionClick::Handled);
    assert_eq!(session.selected_text().as_deref(), Some("selected link"));
    assert_eq!(session.selected_text().as_deref(), Some("selected link"), "reading is idempotent");

    let before = session.text_target("before").expect("plain text endpoints");
    session.pointer_down(before.anchor[0], before.anchor[1]);
    session.pointer_up(before.anchor[0], before.anchor[1]);
    session.frame(400, 200);
    assert_eq!(session.selected_text(), None, "a click collapses the document range");

    let cedar = session.text_target("cedar").expect("textarea text endpoints");
    assert_eq!(session.pointer_down(cedar.anchor[0], cedar.anchor[1]), SessionClick::Handled);
    assert!(session.pointer_move(cedar.focus[0], cedar.focus[1]));
    session.pointer_up(cedar.focus[0], cedar.focus[1]);
    assert_eq!(session.selected_text().as_deref(), Some("cedar"));

    session.frame(400, 200);
    let cedar = session.text_target("cedar").expect("textarea text endpoints");
    session.pointer_down(cedar.anchor[0], cedar.anchor[1]);
    session.pointer_up(cedar.anchor[0], cedar.anchor[1]);
    assert_eq!(session.selected_text(), None, "a click collapses the control range");
}

#[cfg(feature = "livery")]
#[test]
fn livery_session_selected_text_serves_copy() {
    selected_text_follows_document_and_control_selection(&LiverySessionEngine::new(NoFetch));
}

#[cfg(feature = "scripted")]
#[test]
fn scripted_session_selected_text_serves_copy() {
    selected_text_follows_document_and_control_selection(
        &ScriptedSessionEngine::<script_engine_boa::BoaEngine, _>::new("genet.scripted", NoFetch),
    );
}
