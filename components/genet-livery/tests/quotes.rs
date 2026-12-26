//! Quotation marks in a page: how deep they are, whose language they follow, what stays inside.

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName};

type Page = LiveryDocument<ScriptedDom>;

fn page(body: &str, css: &str) -> Page {
    let html = format!("<!doctype html><html lang=en><body>{body}</body></html>");
    let dom = ScriptedDom::from_serialized_document(&html);
    let mut page = LiveryDocument::new(dom, StyleSet::page(&[css]), Device::screen(400.0, 300.0));
    page.frame(400, 300).unwrap();
    page
}

fn walk(page: &Page, id: <ScriptedDom as LayoutDom>::NodeId, text: &mut String) {
    let dom = page.dom();
    if dom.kind(id) == NodeKind::Text
        && let Some(own) = dom.text(id)
    {
        text.push_str(own.trim());
    }
    let (before, after) = page.generated_text(id);
    text.push_str(&before);
    for child in dom.flat_children(id) {
        walk(page, child, text);
    }
    text.push_str(&after);
}

fn read(page: &Page) -> String {
    let mut text = String::new();
    walk(page, page.dom().document(), &mut text);
    text
}

fn reads(body: &str, css: &str) -> String {
    read(&page(body, css))
}

fn find(page: &Page, tag: &str) -> <ScriptedDom as LayoutDom>::NodeId {
    let dom = page.dom();
    let mut open = vec![dom.document()];
    while let Some(id) = open.pop() {
        if dom.element_name(id).is_some_and(|name| &*name.local == tag) {
            return id;
        }
        open.extend(dom.dom_children(id));
    }
    panic!("no {tag}");
}

#[test]
fn quotes_inside_quotes_have_their_own_marks() {
    assert_eq!(
        reads("<q>a<q>b</q>c</q><q>d</q>", ""),
        "\u{201c}a\u{2018}b\u{2019}c\u{201d}\u{201c}d\u{201d}"
    );
    let css = "body { quotes: '1' '2' '3' '4'; }";
    assert_eq!(reads("<p><q>a<q>b<q>c</q></q></q></p>", css), "1a3b3c442");
}

#[test]
fn marks_follow_the_language_around_the_quote() {
    assert_eq!(
        reads("<q>a<q lang=ja>b<q lang=fr>c</q></q></q>", ""),
        "\u{201c}a\u{2018}b\u{300e}c\u{300f}\u{2019}\u{201d}"
    );
}

#[test]
fn an_element_without_marks_still_counts() {
    let css =
        "body { quotes: '1' '2' '3' '4'; } i { quotes: none; } b::before { content: open-quote; }
        b::after { content: no-close-quote; } u::before { content: close-quote; }";
    assert_eq!(
        reads("<i><b>a</b><q>b</q></i><q>c</q><b>d</b>", css),
        "ab1c21d"
    );
    assert_eq!(reads("<u>a</u><q>b</q>", css), "a1b2");
}

#[test]
fn contained_quotes_leave_the_depth_outside_alone() {
    let css = "div { quotes: 'A' 'Z' '1' '9'; } div::before, span::before { content: open-quote; }
        div::after { content: close-quote; } span { contain: style; }";
    assert_eq!(reads("<div><span></span></div>", css), "A1Z");
    assert_eq!(
        reads(
            "<div><span></span></div>",
            &css.replace("contain: style", "")
        ),
        "A19"
    );
}

#[test]
fn a_new_language_or_an_earlier_quote_changes_the_marks() {
    let mut page = page("<p><q>a</q></p>", "");
    let lang = QualName::new(None, Namespace::default(), LocalName::from("lang"));
    let paragraph = find(&page, "p");
    page.mutate_dom(|dom| dom.set_attribute(paragraph, lang, "fr"));
    page.frame(400, 300).unwrap();
    assert_eq!(read(&page), "\u{ab}a\u{bb}");

    let html = QualName::new(
        None,
        Namespace::from("http://www.w3.org/1999/xhtml"),
        LocalName::from("s"),
    );
    let quote = find(&page, "q");
    page.mutate_dom(|dom| {
        let struck = dom.create_element(html);
        dom.insert_before(paragraph, struck, Some(quote));
    });
    page.frame(400, 300).unwrap();
    assert_eq!(read(&page), "\u{ab}a\u{bb}");
}

#[test]
fn a_reader_hears_the_words_meant_for_it() {
    let css = "b::before { content: '*' / 'new '; } b::after { content: '!' / ''; }";
    assert_eq!(reads("<b>word</b>", css), "new word");
}
