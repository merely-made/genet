use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace};

type Id = <StaticDocument as LayoutDom>::NodeId;

fn find(dom: &StaticDocument, at: Id, id: &str) -> Option<Id> {
    (dom.attribute(at, &Namespace::default(), &LocalName::from("id")) == Some(id))
        .then_some(at)
        .or_else(|| dom.dom_children(at).find_map(|child| find(dom, child, id)))
}

fn document(css: &str, body: &str) -> LiveryDocument<StaticDocument> {
    let dom = StaticDocument::parse(&format!("<html><body>{body}</body></html>"));
    LiveryDocument::new(dom, StyleSet::cambium(&[css]), Device::screen(800.0, 600.0))
}

fn width(page: &mut LiveryDocument<StaticDocument>, now_ms: f64) -> f32 {
    page.pump(now_ms);
    page.frame(800, 600).unwrap();
    let node = find(page.dom(), page.dom().document(), "a").unwrap();
    let [_, _, width, _] = page.fragment_rect(node).unwrap();
    width
}

#[test]
fn an_endless_animation_asks_for_frames_and_moves_boxes() {
    let mut page = document(
        "@keyframes grow { from { width: 0 } to { width: 100px } } \
         #a { height: 10px; animation: grow 1s linear infinite alternate }",
        "<div id=a></div>",
    );
    assert_eq!(width(&mut page, 1.0), 0.0);
    assert!(!page.settled());
    assert_eq!(width(&mut page, 251.0), 25.0);
    assert_eq!(width(&mut page, 1_251.0), 75.0);
    assert!(!page.settled());
}

#[test]
fn a_script_reads_an_automatic_duration_as_none() {
    let mut page = document(
        "#a { height: 10px; animation-duration: auto, 2s }",
        "<div id=a></div>",
    );
    width(&mut page, 1.0);
    let node = find(page.dom(), page.dom().document(), "a").unwrap();
    let read = page.computed_style(node, "animation-duration");
    assert_eq!(read.as_deref(), Some("0s, 2s"));
}

#[test]
fn an_animation_that_is_over_lets_the_page_rest() {
    let mut page = document(
        "@keyframes grow { from { width: 0 } to { width: 100px } } \
         #a { height: 10px; width: 40px; animation: grow 100ms linear 2 }",
        "<div id=a></div>",
    );
    width(&mut page, 1.0);
    assert_eq!(width(&mut page, 151.0), 50.0);
    assert_eq!(width(&mut page, 201.0), 40.0);
    assert!(page.settled());
    assert!(!page.pump(300.0));
}
