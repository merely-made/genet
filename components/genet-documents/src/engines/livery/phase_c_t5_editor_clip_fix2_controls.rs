use super::*;

#[derive(Clone)]
struct NoFetch;
impl ResourceFetcher for NoFetch {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
}

fn editor_owns_clip_context(page: &str, expected_page_text: &str) {
    let body = format!(
        r#"<html><head><style>
        html, body {{ margin: 0; padding: 0; }}
        textarea {{ display: block; width: 220px; min-height: 40px; }}
        </style></head><body>{page}<textarea>cedar</textarea></body></html>"#
    );
    let request = SessionSpawnRequest::new("https://clip.test/page")
        .with_body(&body)
        .with_viewport(400, 240);
    let mut boxed = LiverySessionEngine::new(NoFetch).spawn(&request).unwrap();
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .unwrap();
    session.frame(400, 240);
    let initial = session.clip().expect("whole page clip before editor focus");
    assert!(
        initial.text.contains(expected_page_text),
        "initial page clip: {:?}",
        initial.text
    );
    assert_eq!(initial.artifacts[0].bytes, body.as_bytes());
    assert!(session.focus_move(SessionFocusDirection::Forward));
    let node = session.focused_node.expect("focus reaches textarea");
    let caret = session.doc.dom().form_control_editing_value(node).unwrap();
    assert!(caret.selection_start.is_some());
    assert_eq!(caret.selection_start, caret.selection_end);
    assert!(session.doc.text_selection().is_none());
    assert!(
        session.clip().is_none(),
        "collapsed editor caret remains control local"
    );
    session.frame(400, 240);
    let target = session
        .text_target("cedar")
        .expect("focused editor has refreshed retained text endpoints");
    assert_eq!(
        session.pointer_down(target.focus[0], target.focus[1]),
        SessionClick::Handled
    );
    assert!(session.pointer_move(target.anchor[0], target.anchor[1]));
    assert_eq!(
        session.pointer_up(target.anchor[0], target.anchor[1]),
        SessionClick::Handled
    );
    let selected = session.doc.dom().form_control_editing_value(node).unwrap();
    assert!(selected.selection_start < selected.selection_end);
    assert!(session.doc.text_selection().is_none());
    assert!(
        session.clip().is_none(),
        "editor selection remains control local"
    );
    session.focus_input(false);
    let after_blur = session.clip().expect("whole page clip returns after blur");
    assert_eq!(after_blur.text, initial.text);
    assert_eq!(after_blur.links, initial.links);
    assert_eq!(after_blur.artifacts[0].bytes, body.as_bytes());
}

use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
struct Counted(Mutex<usize>);

impl genet_livery::VectorImage for Counted {
    fn intrinsic_size(&self) -> (f32, f32) {
        (16.0, 16.0)
    }

    fn paint(&self, _: paint_list_api::LayoutRect) -> Vec<paint_list_api::PaintCmd> {
        *self.0.lock().unwrap() += 1;
        Vec::new()
    }
}

#[test]
fn a_host_layer_puts_a_face_before_a_link_without_touching_the_guest_dom() {
    let body = r#"<!doctype html><html><body><p><a href="notes">Same words</a></p><p><a href="other">Same words</a></p></body></html>"#;
    let face = Arc::new(Counted::default());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let layer: LiveryHostLayerFn = {
        let (face, seen) = (face.clone(), seen.clone());
        Arc::new(move |dom, base| {
            seen.lock().unwrap().push(base.map(str::to_owned));
            LiveryHostLayer {
                css: vec![r#"a[href="notes"]::before { content: url("face:6e") !important; height: round(nearest, max(8px, 1cap), 1px); width: auto; vertical-align: baseline; }"#.into()],
                vectors: vec![("face:6e".into(), face.clone() as Arc<dyn genet_livery::VectorImage>)],
            }
        })
    };
    let request = SessionSpawnRequest::new("https://clip.test/page")
        .with_body(body)
        .with_viewport(400, 240);
    let mut boxed = LiverySessionEngine::new(NoFetch)
        .with_host_layer(layer)
        .spawn(&request)
        .unwrap();
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .unwrap();
    session.frame(400, 240);
    assert_eq!(
        *face.0.lock().unwrap(),
        1,
        "the face paints once, beside one link"
    );
    assert_eq!(
        seen.lock().unwrap()[0].as_deref(),
        Some("https://clip.test/page")
    );
    let dom = session.doc.dom();
    assert!(
        dom.first_tag(dom.document(), "img").is_none(),
        "the guest DOM gains nothing"
    );
    let links = session.links();
    let notes = links
        .iter()
        .find(|link| link.url.ends_with("/notes"))
        .unwrap();
    let other = links
        .iter()
        .find(|link| link.url.ends_with("/other"))
        .unwrap();
    assert!(
        notes.rect[2] > other.rect[2],
        "the faced link is wider: {notes:?} {other:?}"
    );
}

#[test]
fn phase_c_t5_editor_clip_fix2_short_page_and_blur() {
    editor_owns_clip_context("<p>useful page</p>", "useful page");
}

#[test]
fn phase_c_t5_editor_clip_fix2_article_page_and_blur() {
    editor_owns_clip_context(
        "<article><h1>Finding</h1><p>useful page</p></article>",
        "Finding",
    );
}

fn assert_visible_mark(scene: &Scene, alpha: f32) {
    use netrender::scene::SceneOp;
    use netrender::vello_backends::{VelloBackend, validate_scene_for_backend};

    let rect = scene
        .ops
        .iter()
        .find_map(|op| match op {
            SceneOp::Rect(rect) if rect.color[3] == alpha => Some(rect),
            _ => None,
        })
        .expect("the frame contains the selection or caret");
    assert!(rect.x1 > rect.x0 && rect.y1 > rect.y0);
    assert_eq!(
        rect.color,
        [0.18 * alpha, 0.46 * alpha, 0.95 * alpha, alpha]
    );
    // Check the actual primitive against the WebGL contract. Other page
    // operations (e.g. text) may still require backend resource preparation.
    let mut overlay = Scene::new(400, 240);
    overlay.push_rect(rect.x0, rect.y0, rect.x1, rect.y1, rect.color);
    validate_scene_for_backend(VelloBackend::WebGl2, &overlay).unwrap();
}

#[test]
fn text_selection_and_editor_marks_are_premultiplied_for_webgl() {
    let request = SessionSpawnRequest::new("https://selection.test/")
        .with_body("<html><body><p>lilies</p><textarea>cedar</textarea></body></html>")
        .with_viewport(400, 240);
    let mut boxed = LiverySessionEngine::new(NoFetch).spawn(&request).unwrap();
    let session = boxed
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .unwrap();
    session.frame(400, 240);
    let range = session
        .doc
        .find_text_ranges("lilies", true)
        .into_iter()
        .next()
        .unwrap();
    session.doc.select_text_range(Some(range));
    assert_visible_mark(&session.frame(400, 240), 0.34);
    session.doc.select_text_range(None);

    assert!(session.focus_move(SessionFocusDirection::Forward));
    assert_visible_mark(&session.frame(400, 240), 0.85);
    let target = session.text_target("cedar").unwrap();
    assert_eq!(
        session.pointer_down(target.focus[0], target.focus[1]),
        SessionClick::Handled
    );
    assert!(session.pointer_move(target.anchor[0], target.anchor[1]));
    assert_eq!(
        session.pointer_up(target.anchor[0], target.anchor[1]),
        SessionClick::Handled
    );
    assert_visible_mark(&session.frame(400, 240), 0.34);
}
