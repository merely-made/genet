//! Boxes out of the flow while the page and the boxes around them scroll.

#[allow(dead_code)]
mod picture;

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use picture::{BLUE, Picture, RED, SIDE, WHITE};

type Page = LiveryDocument<StaticDocument>;

const SHEET: &str = "html { background: white } body { margin: 0; height: 1000px }
    #box { width: 20px; height: 20px; background: red }
    #area { width: 40px; height: 40px; overflow: auto }
    #long { height: 400px; background: blue }";

fn page(body: &str, css: &str) -> Page {
    let side = SIDE as f32;
    let mut page = LiveryDocument::new(
        StaticDocument::parse(&format!("<!DOCTYPE html><body>{body}</body>")),
        StyleSet::cambium(&[SHEET, css]),
        Device::screen(side, side),
    );
    page.frame(SIDE, SIDE).expect("frame");
    page
}

fn seen(page: &mut Page) -> Picture {
    Picture::of(&page.frame(SIDE, SIDE).expect("frame"))
}

fn by_id(page: &Page, wanted: &str) -> <StaticDocument as LayoutDom>::NodeId {
    let dom = page.dom();
    let mut open = vec![dom.document()];
    while let Some(id) = open.pop() {
        if dom.attribute(id, &Namespace::from(""), &LocalName::from("id")) == Some(wanted) {
            return id;
        }
        open.extend(dom.dom_children(id));
    }
    panic!("no {wanted}");
}

/// The box is red at `x`, `y`, and there a pointer finds it and a script measures it.
#[track_caller]
fn stands_at(page: &mut Page, x: f32, y: f32) {
    let picture = seen(page);
    let node = by_id(page, "box");
    assert_eq!(page.fragment_rect(node), Some([x, y, 20.0, 20.0]));
    assert_eq!(page.hit_test(x + 10.0, y + 10.0), Some(node));
    assert_eq!(picture.at(x as u32 + 10, y as u32 + 10), RED);
    assert_eq!(
        page.accessible_pointer_target(node),
        Some((x + 10.0, y + 10.0))
    );
}

#[test]
fn a_fixed_box_stays_while_the_page_scrolls() {
    let mut page = page(
        "<div id=box></div>",
        "#box { position: fixed; left: 50px; top: 60px }",
    );
    stands_at(&mut page, 50.0, 60.0);
    assert!(page.scroll_by(0.0, 300.0));
    stands_at(&mut page, 50.0, 60.0);
    assert!(page.scroll_by(0.0, -120.0));
    stands_at(&mut page, 50.0, 60.0);
}

#[test]
fn an_absolute_box_moves_with_the_page() {
    let mut page = page(
        "<div id=box></div>",
        "#box { position: absolute; left: 50px; top: 60px }",
    );
    stands_at(&mut page, 50.0, 60.0);
    assert!(page.scroll_by(0.0, 30.0));
    stands_at(&mut page, 50.0, 30.0);
}

#[test]
fn a_share_of_a_box_out_of_the_flow_is_one_of_what_holds_it() {
    let sheet = "#narrow { width: 30px } #inner { height: 5px } #box { left: 0; top: 0 }
        #holds { position: relative; width: 80px; height: 60px }";
    let side = SIDE as f32;
    for (css, width, height) in [
        (
            "#box { position: fixed; width: 100%; height: 100% }",
            side,
            side,
        ),
        (
            "#box { position: absolute; width: 50%; height: 50% }",
            40.0,
            30.0,
        ),
        (
            "#box { position: absolute; width: calc(50% + 4px) }",
            44.0,
            20.0,
        ),
        (
            "#box { position: absolute; width: 90px; max-width: 75% }",
            60.0,
            20.0,
        ),
    ] {
        let body =
            "<div id=holds><div id=narrow><div id=box><div id=inner></div></div></div></div>";
        let page = page(body, &format!("{sheet} {css}"));
        let place = |id| page.fragment_rect(by_id(&page, id));
        assert_eq!(place("box"), Some([0.0, 0.0, width, height]), "{css}");
        assert_eq!(place("inner"), Some([0.0, 0.0, width, 5.0]), "{css}");
    }
    let body = "<div id=holds><div id=narrow><div id=box><div id=long></div></div></div></div>";
    for (css, width) in [
        (
            "#box { position: absolute; width: auto; max-width: 75% }",
            60.0,
        ),
        (
            "#box { position: absolute; width: auto; min-width: 75% } #long { width: 5px }",
            60.0,
        ),
    ] {
        let page = page(body, &format!("{sheet} #long {{ width: 200px }} {css}"));
        let width_of = |id| page.fragment_rect(by_id(&page, id)).map(|rect| rect[2]);
        assert_eq!(width_of("box"), Some(width), "{css}");
    }
}

#[test]
fn a_fixed_box_leaves_the_area_it_is_written_in() {
    let body = "<div id=area><div id=box></div><div id=long></div></div>";
    let mut page = page(body, "#box { position: fixed; left: 80px; top: 60px }");
    stands_at(&mut page, 80.0, 60.0);
    assert!(page.scroll_at(10.0, 10.0, 0.0, 50.0));
    assert_eq!(page.scroll(), (0.0, 0.0), "the area scrolled");
    stands_at(&mut page, 80.0, 60.0);
    assert!(page.scroll_by(0.0, 25.0));
    stands_at(&mut page, 80.0, 60.0);
}

#[test]
fn an_absolute_box_leaves_an_area_that_does_not_hold_it() {
    let body = "<div id=area><div id=box></div><div id=long></div></div>";
    let mut page = page(body, "#box { position: absolute; left: 80px; top: 60px }");
    stands_at(&mut page, 80.0, 60.0);
    assert!(page.scroll_at(10.0, 10.0, 0.0, 50.0));
    stands_at(&mut page, 80.0, 60.0);
    assert!(page.scroll_by(0.0, 25.0));
    stands_at(&mut page, 80.0, 35.0);
}

#[test]
fn an_absolute_box_stays_in_an_area_that_holds_it() {
    let body = "<div id=area><div id=box></div><div id=long></div></div>";
    let css = "#area { position: relative } #box { position: absolute; left: 10px; top: 60px }";
    let mut page = page(body, css);
    assert_eq!(seen(&mut page).at(20, 70), WHITE, "cut off by the area");
    assert!(page.scroll_at(10.0, 10.0, 0.0, 50.0));
    stands_at(&mut page, 10.0, 10.0);
}

#[test]
fn words_move_with_the_area_that_they_are_in() {
    let body = "<div id=area><div id=words>Words</div><div id=long></div></div>";
    let mut page = page(body, "");
    let around = by_id(&page, "words");
    let words = page.dom().dom_children(around).next().expect("a text");
    let before = page.caret_rect(words, 0).expect("a caret");
    assert!(page.scroll_at(10.0, 10.0, 0.0, 12.0));
    let after = page.caret_rect(words, 0).expect("a caret");
    assert_eq!((after.x, after.y), (before.x, before.y - 12.0));
}

#[test]
fn what_lies_between_a_box_and_its_containing_block_does_not_cut_it() {
    let body = "<div id=outer><div id=area><div id=box></div><div id=long></div></div></div>";
    let css = "#outer { position: relative; left: 5px; top: 5px; width: 110px; height: 100px;
            overflow: hidden }
        #box { position: absolute; left: 70px; top: 85px }";
    let mut page = page(body, css);
    let picture = seen(&mut page);
    assert_eq!(picture.at(85, 97), RED, "outside of the area");
    assert_eq!(
        picture.at(85, 107),
        WHITE,
        "outside of the containing block"
    );
}

#[test]
fn a_fixed_box_moves_with_a_transformed_ancestor() {
    let body = "<div id=outer><div id=box></div></div>";
    let css = "#outer { transform: translate(10px, 20px); height: 50px }
        #box { position: fixed; left: 50px; top: 40px }";
    let mut page = page(body, css);
    let picture = seen(&mut page);
    assert_eq!(picture.at(70, 70), RED);
    assert!(page.scroll_by(0.0, 30.0));
    let picture = seen(&mut page);
    assert_eq!(picture.at(70, 40), RED);
    assert_eq!(picture.at(70, 70), WHITE);
}

#[test]
fn a_fixed_box_holds_boxes_of_its_own() {
    let body = "<div id=bar><div id=area><div id=long></div></div><div id=box></div></div>";
    let css = "#bar { position: fixed; left: 10px; top: 10px; width: 80px; height: 40px }
        #box { position: absolute; left: 60px; top: 10px }";
    let mut page = page(body, css);
    assert!(page.scroll_by(0.0, 300.0));
    stands_at(&mut page, 70.0, 20.0);
    assert_eq!(seen(&mut page).at(20, 20), BLUE);
    assert!(
        page.scroll_at(20.0, 20.0, 0.0, 30.0),
        "a wheel over the bar"
    );
    assert_eq!(page.scroll(), (0.0, 300.0), "scrolls the area in it");
    stands_at(&mut page, 70.0, 20.0);
}

#[test]
fn a_fixed_box_lies_in_its_place_in_the_order() {
    let body = "<div id=box></div><div id=above></div>";
    let css = "#box { position: fixed; left: 50px; top: 60px; z-index: 1 }
        #above { position: absolute; z-index: 2; left: 0; top: 100px; width: 120px; height: 30px;
            background: blue }";
    let mut page = page(body, css);
    stands_at(&mut page, 50.0, 60.0);
    assert!(page.scroll_by(0.0, 40.0));
    let above = by_id(&page, "above");
    assert_eq!(seen(&mut page).at(60, 70), BLUE);
    assert_eq!(page.hit_test(60.0, 70.0), Some(above));
}

#[test]
fn a_fixed_box_is_in_view_wherever_the_page_is() {
    let mut page = page(
        "<div id=box></div>",
        "#box { position: fixed; left: 50px; top: 60px }",
    );
    assert!(page.scroll_by(0.0, 300.0));
    let node = by_id(&page, "box");
    page.scroll_accessible_node_into_view(node);
    assert_eq!(page.scroll(), (0.0, 300.0));
}

#[test]
fn a_box_out_of_the_flow_is_as_wide_as_an_empty_box_in_it() {
    let sheet = "#narrow { width: 30px } #box { position: absolute; width: auto; height: auto }
        #long { width: 55px; margin-left: 5px; height: 5px }";
    let page = page(
        "<div id=narrow><div id=box><div id=long></div></div></div>",
        sheet,
    );
    let place = page.fragment_rect(by_id(&page, "box"));
    assert_eq!(place, Some([0.0, 0.0, 60.0, 5.0]));
}
