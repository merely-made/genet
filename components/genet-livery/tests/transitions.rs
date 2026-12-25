use genet_livery::{Device, LiveryDocument, StatePseudoClass, StyleSet};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName};
use paint_list_api::{PaintCmd, PaintList};

type Id = <ScriptedDom as LayoutDom>::NodeId;

struct Page(LiveryDocument<ScriptedDom>);

fn find(dom: &ScriptedDom, at: Id, id: &str) -> Option<Id> {
    let matches = dom.kind(at) == NodeKind::Element
        && dom.attribute(at, &Namespace::default(), &LocalName::from("id")) == Some(id);
    matches
        .then_some(at)
        .or_else(|| dom.dom_children(at).find_map(|child| find(dom, child, id)))
}

impl Page {
    fn new(css: &str, body: &str) -> Self {
        let mut dom = ScriptedDom::from_serialized_document(&format!(
            "<!DOCTYPE html><html><body>{body}</body></html>"
        ));
        dom.drain_mutations(&mut Vec::new());
        let mut page = Self(LiveryDocument::new(
            dom,
            StyleSet::cambium(&[&format!("body {{ margin: 0 }} {css}")]),
            Device::screen(400.0, 300.0),
        ));
        page.frame();
        page
    }

    fn frame(&mut self) {
        self.0.frame(400, 300).expect("frame");
    }

    fn at(&mut self, now_ms: f64) -> bool {
        let moved = self.0.pump(now_ms);
        self.frame();
        moved
    }

    fn node(&self, id: &str) -> Id {
        find(self.0.dom(), self.0.dom().document(), id).expect(id)
    }

    fn hover(&mut self, id: &str, over: bool) {
        let node = self.node(id);
        self.0
            .interactions_mut()
            .set(node, StatePseudoClass::Hover, over);
        self.frame();
    }

    fn set(&mut self, id: &str, name: &str, value: &str) {
        let node = self.node(id);
        let name = QualName::new(None, Namespace::default(), LocalName::from(name));
        self.0
            .mutate_dom(|dom| dom.set_attribute(node, name, value));
        self.frame();
    }

    #[track_caller]
    fn holds(&self, expected: &[(&str, &str, &str)]) {
        for (id, property, value) in expected {
            assert_eq!(
                self.0.computed_style(self.node(id), property).as_deref(),
                Some(*value),
                "{property} of #{id}"
            );
        }
    }
}

const TWO: &str = "div { width: 100px; height: 20px; transition: width 100ms linear } \
                   div:hover, .wide { width: 200px }";

#[test]
fn elements_move_at_the_same_time_and_layout_follows() {
    let mut page = Page::new(TWO, "<div id=a></div><div id=b></div>");
    page.hover("a", true);
    page.at(50.0);
    page.hover("b", true);
    page.holds(&[("a", "width", "150px"), ("b", "width", "100px")]);
    page.at(80.0);
    page.holds(&[("a", "width", "180px"), ("b", "width", "130px")]);
    let node = page.node("b");
    let width = page.0.retained_layout().unwrap().get(node).unwrap().width;
    assert_eq!(width, 130.0);
    page.at(150.0);
    page.holds(&[("a", "width", "200px"), ("b", "width", "200px")]);
    assert!(page.0.settled());
}

#[test]
fn the_clock_runs_while_nothing_moves() {
    let mut page = Page::new(TWO, "<div id=a></div>");
    assert!(!page.at(5_000.0));
    page.hover("a", true);
    page.holds(&[("a", "width", "100px")]);
    assert!(page.at(5_050.0));
    page.holds(&[("a", "width", "150px")]);
    page.at(5_100.0);
    page.holds(&[("a", "width", "200px")]);
    assert!(!page.at(6_000.0));
}

#[test]
fn a_change_to_the_document_does_not_restart_a_transition() {
    let mut page = Page::new(TWO, "<div id=a></div><div id=b></div><p id=c>text</p>");
    page.set("a", "class", "wide");
    page.at(40.0);
    page.holds(&[("a", "width", "140px")]);
    page.set("c", "title", "x");
    page.set("b", "class", "wide");
    page.holds(&[("a", "width", "140px"), ("b", "width", "100px")]);
    page.at(60.0);
    page.holds(&[("a", "width", "160px"), ("b", "width", "120px")]);
    page.at(100.0);
    page.holds(&[("a", "width", "200px"), ("b", "width", "160px")]);
}

#[test]
fn an_element_that_leaves_takes_its_transition_along() {
    let mut page = Page::new(TWO, "<div id=a></div><div id=b></div>");
    page.hover("a", true);
    page.at(50.0);
    let node = page.node("a");
    page.0.mutate_dom(|dom| dom.remove_child(node));
    page.frame();
    assert!(page.0.settled());
}

#[test]
fn a_page_at_rest_starts_nothing() {
    let css = "* { transition: all 1s allow-discrete } \
               ul { list-style-position: inside } li::before { content: 'x' } \
               #flex { display: flex; gap: 1em } #flex > * { flex: 1 } \
               #grid { display: grid; grid-template-columns: 1fr 2fr } \
               #box { container-type: inline-size } #box p { width: 50cqw } \
               @container (min-width: 100px) { #box p { color: green } } \
               table { border-collapse: collapse } td { border: 1px solid; padding: 5% } \
               #float { float: left; width: 50% } #out { position: absolute; left: 10% }";
    let mut page = Page::new(
        css,
        "<h1>Title</h1><p>Some <b>text</b> with <a href=x>a link</a>.</p>\
         <ul><li>one<li>two</ul><ol><li>three</ol>\
         <div id=flex><span>a</span><span>b</span></div>\
         <div id=grid><i>c</i><i>d</i></div>\
         <div id=box><p>contained</p></div>\
         <table><caption>e</caption><tr><th>f<td>g</table>\
         <div id=float>h</div><div id=out>i</div>\
         <img alt=j width=10 height=10><input><textarea>k</textarea>\
         <button>l</button><select><option>m</select><hr>",
    );
    for now_ms in [10.0, 20.0, 500.0] {
        assert!(!page.at(now_ms));
        assert!(page.0.settled(), "at {now_ms}ms");
        page.0.invalidate();
        page.frame();
        assert!(page.0.settled(), "after a new layout at {now_ms}ms");
    }
}

#[test]
fn frames_that_only_repaint_keep_the_layout() {
    let mut page = Page::new(
        "div { height: 20px; transition: 100ms linear; background-color: rgb(0, 0, 0) } \
         #a:hover { background-color: rgb(100, 0, 0); opacity: 0.5 } #b:hover { height: 40px }",
        "<div id=a></div><div id=b></div>",
    );
    page.hover("a", true);
    let laid_out = page.0.layout_generation();
    page.at(50.0);
    page.holds(&[
        ("a", "background-color", "rgb(50, 0, 0)"),
        ("a", "opacity", "0.75"),
    ]);
    page.at(100.0);
    page.holds(&[("a", "background-color", "rgb(100, 0, 0)")]);
    assert_eq!(page.0.layout_generation(), laid_out);
    page.hover("b", true);
    page.at(150.0);
    page.holds(&[("b", "height", "30px")]);
    assert!(page.0.layout_generation() > laid_out);
    page.at(200.0);
    page.hover("a", false);
    let laid_out = page.0.layout_generation();
    page.at(250.0);
    page.holds(&[("a", "opacity", "0.75"), ("b", "height", "40px")]);
    assert_eq!(page.0.layout_generation(), laid_out);
}

#[test]
fn a_played_opacity_leaves_the_clock_and_later_frames_alone() {
    let mut page = Page::new(TWO, "<div id=a></div><div id=b></div>");
    page.hover("a", true);
    page.at(50.0);
    let b = page.node("b");
    assert!(page.0.animate_opacity(b, 0.0, 1.0, 0.0, 100.0));
    page.frame();
    page.holds(&[("a", "width", "150px")]);
    assert!(page.at(60.0));
    page.holds(&[("a", "width", "160px")]);
    page.at(100.0);
    assert!(page.0.settled());
    let laid_out = page.0.layout_generation();
    page.set("a", "style", "background-color: red");
    page.set("b", "style", "opacity: 0.5");
    assert_eq!(page.0.layout_generation(), laid_out);
}

#[test]
fn a_change_elsewhere_does_not_freeze_what_moves() {
    let mut page = Page::new(
        &format!("{TWO} section {{ display: flex }} p {{ margin: 0; height: 10px }}"),
        "<section id=flex><p id=p>text</p></section><div id=a></div><div id=b></div>",
    );
    let place = |page: &Page, id: &str| {
        let layout = page.0.retained_layout().unwrap();
        let fragment = layout.get(page.node(id)).unwrap();
        (fragment.y, fragment.width, fragment.height)
    };
    page.set("a", "class", "wide");
    page.0.pump(50.0);
    page.set("flex", "style", "height: 60px");
    assert_eq!(place(&page, "a"), (60.0, 150.0, 20.0));
    assert_eq!(place(&page, "b"), (80.0, 100.0, 20.0));
    page.at(100.0);
    assert_eq!(place(&page, "a"), (60.0, 200.0, 20.0));
    page.set("flex", "style", "height: 30px");
    assert_eq!(place(&page, "a"), (30.0, 200.0, 20.0));
    assert_eq!(place(&page, "b"), (50.0, 100.0, 20.0));
}

#[test]
fn text_ends_in_its_last_color() {
    let mut page = Page::new(
        "p { color: rgb(0, 0, 0); transition: color 100ms linear } p:hover { color: rgb(255, 0, 0) }",
        "<p id=a>text</p>",
    );
    let reds = |page: &mut Page| {
        let frame = page.0.frame(400, 300).expect("frame");
        frame
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCmd::DrawText(run) => Some((run.color.r * 100.0).round()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    page.hover("a", true);
    assert_eq!(reds(&mut page), [0.0]);
    page.0.pump(50.0);
    assert_eq!(reds(&mut page), [50.0]);
    page.0.pump(100.0);
    assert_eq!(reds(&mut page), [100.0]);
    page.0.pump(150.0);
    assert_eq!(reds(&mut page), [100.0]);
    assert!(page.0.settled());
}
