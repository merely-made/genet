//! Dialogs and popovers above the page, with what lies between them and the page.

#[allow(dead_code)]
mod picture;

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::{LayerKind, NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};
use picture::{BLUE, Picture, RED, SIDE, WHITE};

type Page = LiveryDocument<ScriptedDom>;

const GREEN: [u8; 4] = [0, 128, 0, 255];

const SHEET: &str = "html { background: white } body { margin: 0; height: 1000px }
    dialog, [popover] { box-sizing: border-box; width: 40px; height: 40px; margin: 0; padding: 0;
        border: 0; left: 50px; top: 50px; right: auto; bottom: auto; background: red }
    #outer { position: relative; overflow: hidden; width: 30px; height: 30px; opacity: 0.99;
        transform: translate(3px, 4px) }
    #cover { position: absolute; z-index: 1000; left: 0; top: 0; width: 120px; height: 120px;
        background: blue }";

fn page(body: &str, css: &str) -> Page {
    let side = SIDE as f32;
    let html = format!("<!DOCTYPE html><body>{body}</body>");
    let mut page = LiveryDocument::new(
        ScriptedDom::from_serialized_document(&html),
        StyleSet::page(&[SHEET, css]),
        Device::screen(side, side),
    );
    page.frame(SIDE, SIDE).expect("frame");
    page
}

fn seen(page: &mut Page) -> Picture {
    Picture::of(&page.frame(SIDE, SIDE).expect("frame"))
}

fn by_id(page: &Page, wanted: &str) -> NodeId {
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

fn open(page: &mut Page, id: &str, kind: LayerKind) -> NodeId {
    let node = by_id(page, id);
    page.mutate_dom(|dom| {
        if kind == LayerKind::Modal {
            let name = QualName::new(None, Namespace::from(""), LocalName::from("open"));
            dom.set_attribute(node, name, "");
        }
        assert!(dom.enter_top_layer(node, kind));
    });
    node
}

fn close(page: &mut Page, node: NodeId) {
    page.mutate_dom(|dom| {
        let name = QualName::new(None, Namespace::from(""), LocalName::from("open"));
        dom.remove_attribute(node, name);
        assert!(dom.leave_top_layer(node));
    });
}

const COVERED: &str = "<div id=outer><dialog id=dialog></dialog><p id=tip popover></p></div>
    <div id=cover></div>";

#[test]
fn a_dialog_lies_above_everything_and_nothing_cuts_it() {
    let mut page = page(COVERED, "dialog::backdrop { background: green }");
    assert_eq!(seen(&mut page).at(70, 70), BLUE);
    let dialog = open(&mut page, "dialog", LayerKind::Modal);
    let picture = seen(&mut page);
    assert_eq!(picture.at(70, 70), RED);
    assert_eq!(picture.at(20, 20), GREEN);
    assert_eq!(picture.at(119, 119), GREEN);
    assert_eq!(page.fragment_rect(dialog), Some([50.0, 50.0, 40.0, 40.0]));

    close(&mut page, dialog);
    let picture = seen(&mut page);
    assert_eq!(picture.at(70, 70), BLUE);
    assert_eq!(picture.at(20, 20), BLUE);
    assert_eq!(page.hit_test(70.0, 70.0), Some(by_id(&page, "cover")));
}

#[test]
fn the_page_behind_a_dialog_gets_no_clicks() {
    let mut page = page(COVERED, "");
    let dialog = open(&mut page, "dialog", LayerKind::Modal);
    seen(&mut page);
    assert_eq!(page.hit_test(70.0, 70.0), Some(dialog));
    assert_eq!(page.hit_test(20.0, 20.0), Some(dialog), "its backdrop");
}

#[test]
fn inert_boxes_let_clicks_through() {
    let html = "<div id=under style='width: 100px; height: 100px'></div>
        <div id=over inert style='position: absolute; left: 0; top: 0; width: 100px; height: 60px'><p id=in>text</p></div>
        <div inert><dialog id=dialog></dialog></div>";
    let mut page = page(html, "");
    seen(&mut page);
    assert_eq!(page.hit_test(10.0, 10.0), Some(by_id(&page, "under")));
    let dialog = open(&mut page, "dialog", LayerKind::Modal);
    seen(&mut page);
    assert_eq!(
        page.hit_test(70.0, 70.0),
        Some(dialog),
        "it escapes the inert box around it"
    );
}

#[test]
fn a_dialog_and_its_backdrop_stay_while_the_page_scrolls() {
    let mut page = page(COVERED, "dialog::backdrop { background: green }");
    let dialog = open(&mut page, "dialog", LayerKind::Modal);
    seen(&mut page);
    assert!(page.scroll_by(0.0, 500.0));
    let picture = seen(&mut page);
    assert_eq!(picture.at(70, 70), RED);
    assert_eq!(picture.at(20, 20), GREEN);
    assert_eq!(page.hit_test(70.0, 70.0), Some(dialog));
    assert_eq!(page.fragment_rect(dialog), Some([50.0, 50.0, 40.0, 40.0]));
}

#[test]
fn the_page_around_a_popover_can_be_used() {
    let mut page = page(COVERED, "");
    let tip = open(&mut page, "tip", LayerKind::Popover);
    let picture = seen(&mut page);
    assert_eq!(picture.at(70, 70), RED);
    assert_eq!(picture.at(20, 20), BLUE);
    assert_eq!(page.hit_test(70.0, 70.0), Some(tip));
    assert_eq!(page.hit_test(20.0, 20.0), Some(by_id(&page, "cover")));
}

#[test]
fn what_opened_last_lies_on_top() {
    let mut page = page(COVERED, "#tip { background: green; left: 70px }");
    let dialog = open(&mut page, "dialog", LayerKind::Modal);
    let tip = open(&mut page, "tip", LayerKind::Popover);
    let picture = seen(&mut page);
    assert_eq!((picture.at(60, 60), picture.at(80, 60)), (RED, GREEN));
    assert_eq!(
        page.hit_test(80.0, 60.0),
        Some(dialog),
        "a popover outside of the dialog that is open cannot be used"
    );

    close(&mut page, tip);
    close(&mut page, dialog);
    open(&mut page, "tip", LayerKind::Popover);
    open(&mut page, "dialog", LayerKind::Modal);
    assert_eq!(seen(&mut page).at(80, 60), RED);
}

#[test]
fn a_popover_in_a_dialog_can_be_used() {
    let body = "<dialog id=dialog><p id=tip popover></p></dialog>";
    let mut page = page(body, "#tip { background: green; left: 70px }");
    open(&mut page, "dialog", LayerKind::Modal);
    let tip = open(&mut page, "tip", LayerKind::Popover);
    assert_eq!(seen(&mut page).at(80, 60), GREEN);
    assert_eq!(page.hit_test(80.0, 60.0), Some(tip));
}

#[test]
fn a_dialog_stays_in_the_order_when_it_is_in_the_page() {
    let mut page = page(COVERED, "");
    let dialog = by_id(&page, "dialog");
    page.mutate_dom(|dom| {
        let name = QualName::new(None, Namespace::from(""), LocalName::from("open"));
        dom.set_attribute(dialog, name, "");
    });
    assert_eq!(seen(&mut page).at(70, 70), BLUE);
}

#[test]
fn a_box_in_a_dialog_measures_itself_from_the_dialog() {
    let body = "<div id=outer><dialog id=dialog><i id=mark></i></dialog></div>";
    let css = "dialog { max-width: none; max-height: none }
        #mark { position: absolute; right: 0; bottom: 0; width: 10px; height: 10px;
            background: green }";
    let mut page = page(body, css);
    open(&mut page, "dialog", LayerKind::Modal);
    let picture = seen(&mut page);
    assert_eq!((picture.at(85, 85), picture.at(75, 75)), (GREEN, RED));
    assert_eq!(page.hit_test(85.0, 85.0), Some(by_id(&page, "mark")));
}

#[test]
fn a_change_in_an_open_dialog_is_painted() {
    let mut page = page(COVERED, "#dialog.wide { width: 60px }");
    let dialog = open(&mut page, "dialog", LayerKind::Modal);
    assert_ne!(seen(&mut page).at(100, 70), RED);
    page.mutate_dom(|dom| {
        let name = QualName::new(None, Namespace::from(""), LocalName::from("class"));
        dom.set_attribute(dialog, name, "wide");
    });
    assert_eq!(seen(&mut page).at(100, 70), RED);
    assert_ne!(seen(&mut page).at(115, 70), WHITE);
}
