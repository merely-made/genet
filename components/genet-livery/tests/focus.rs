//! Where the focus is, for a page's rules and for whoever looks at it.

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use paint_list_api::{PaintCmd, PaintList};

type Page = LiveryDocument<StaticDocument>;
type Node = <StaticDocument as LayoutDom>::NodeId;

const FORM: &str = r#"<div class="form"><button class="first">one</button><button class="second">two</button></div>"#;

fn page<const N: usize>(body: &str, css: &str, classes: [&str; N]) -> (Page, [Node; N]) {
    let dom = StaticDocument::parse(&format!("<html><body>{body}</body></html>"));
    let nodes = classes.map(|class| dom.first_with_class(dom.document(), class).unwrap());
    let sheet = StyleSet::cambium(&["html, body { margin: 0; }", css]);
    let mut page = LiveryDocument::new(dom, sheet, Device::screen(200.0, 100.0));
    page.frame(200, 100).unwrap();
    (page, nodes)
}

fn borders(page: &mut Page) -> usize {
    let frame = page.frame(200, 100).unwrap();
    let commands = frame.commands().iter();
    commands
        .filter(|command| matches!(command, PaintCmd::DrawBorder(_)))
        .count()
}

#[test]
fn rules_about_the_focus_follow_it() {
    let (mut page, [form, first, second]) = page(
        FORM,
        "button, .form { color: black; opacity: 1; }
        :focus { color: red; }
        :focus-visible { opacity: 0.5; }
        :focus-within { background-color: blue; }",
        ["form", "first", "second"],
    );
    let mut looks = |focus: Option<Node>, shows: bool| {
        page.set_focus(focus, shows);
        page.frame(200, 100).unwrap();
        [form, first, second].map(|node| {
            let is = |name, value: &str| page.computed_style(node, name).as_deref() == Some(value);
            [
                is("color", "rgb(255, 0, 0)"),
                is("opacity", "0.5"),
                is("background-color", "rgb(0, 0, 255)"),
            ]
        })
    };
    const NOT: [bool; 3] = [false; 3];
    const AROUND: [bool; 3] = [false, false, true];
    assert_eq!(looks(None, true), [NOT, NOT, NOT]);
    assert_eq!(
        looks(Some(first), false),
        [AROUND, [true, false, true], NOT]
    );
    assert_eq!(looks(Some(first), true), [AROUND, [true; 3], NOT]);
    assert_eq!(looks(Some(second), true), [AROUND, NOT, [true; 3]]);
    assert_eq!(looks(None, false), [NOT, NOT, NOT]);
}

#[test]
fn it_shows_without_a_rule_of_the_page_and_lays_nothing_out() {
    let (mut page, [first, second]) = page(FORM, "button { border: 0; }", ["first", "second"]);
    let laid_out = page.layout_generation();
    let plain = borders(&mut page);
    for (focus, shows, rings) in [
        (Some(first), true, 1),
        (Some(second), true, 1),
        (Some(second), false, 0),
        (None, true, 0),
    ] {
        assert!(page.set_focus(focus, shows) || rings == 0);
        assert!(!page.set_focus(focus, shows), "nothing changes twice");
        assert_eq!(borders(&mut page), plain + rings);
        assert_eq!(page.layout_generation(), laid_out);
    }
}

#[test]
fn a_rule_that_moves_things_is_laid_out() {
    let (mut page, [first, second]) = page(
        FORM,
        "button { display: block; height: 20px; } button:focus { height: 40px; }",
        ["first", "second"],
    );
    let top = |page: &Page| page.fragment_rect(second).unwrap()[1];
    let before = top(&page);
    page.set_focus(Some(first), false);
    page.frame(200, 100).unwrap();
    assert_eq!(top(&page), before + 20.0);
}

#[test]
fn a_press_on_a_control_takes_the_focus_and_one_beside_it_gives_it_up() {
    let (mut page, [first]) = page(
        FORM,
        "button { display: block; width: 80px; height: 20px; opacity: 1; }
        button:focus { opacity: 0.5; }",
        ["first"],
    );
    let mut press = |x: f32| {
        page.click_at(x, 10.0);
        page.frame(200, 100).unwrap();
        page.computed_style(first, "opacity").unwrap()
    };
    assert_eq!([press(10.0), press(150.0)], ["0.5", "1"]);
}

#[test]
fn everything_around_a_node_scrolls_no_further_than_it_takes() {
    let (mut page, [outer, inner, target, last]) = page(
        r#"<div class="gap"></div><div class="outer"><div class="gap"></div><div class="inner">
        <div class="gap"></div><div class="target"></div><div class="gap"></div><div class="last"></div>
        </div><div class="gap"></div></div><div class="gap"></div>"#,
        ".gap { height: 150px; } .outer, .inner { overflow: auto; border: 5px solid; }
        .outer { height: 60px; width: 100px; } .inner { height: 40px; width: 80px; }
        .target, .last { height: 20px; }",
        ["outer", "inner", "target", "last"],
    );
    let shown = |page: &Page, node: Node| {
        let [_, top, _, height] = page.fragment_rect(node).unwrap();
        let [_, around, _, room] = page.fragment_rect(outer).unwrap();
        let held = top >= around + 5.0 && top + height <= around + room - 5.0;
        held && top >= 0.0 && top + height <= 100.0
    };
    let offsets = |page: &Page| {
        let nested = page.element_scroll();
        [outer, inner].map(|node| nested.get(&node).map_or(0.0, |offset| offset.1))
    };
    assert!(!shown(&page, target));
    assert!(page.scroll_accessible_node_into_view(target));
    page.frame(200, 100).unwrap();
    assert!(shown(&page, target), "{:?}", page.fragment_rect(target));
    // Its lower edge meets the lower edge of what holds it.
    assert_eq!(offsets(&page)[1], 150.0 + 20.0 - 40.0);
    assert!(!page.scroll_accessible_node_into_view(target), "it shows");

    assert!(page.scroll_accessible_node_into_view(last));
    page.frame(200, 100).unwrap();
    assert!(shown(&page, last) && !shown(&page, target));
    let there = (offsets(&page), page.scroll());
    assert!(page.scroll_accessible_node_into_view(target));
    page.frame(200, 100).unwrap();
    assert!(shown(&page, target));
    // Coming from below, its upper edge does.
    assert_eq!(offsets(&page)[1], 150.0);
    assert_ne!((offsets(&page), page.scroll()), there);
}
