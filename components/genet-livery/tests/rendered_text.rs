//! The text that a page shows, as `innerText` gives it to scripts.

use genet_livery::{Device, InteractionStates, StyleSet, rendered_text, resolve_styles};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

const SHEET: &str = ".table { display: table } .row { display: table-row }
    .cell { display: table-cell } .inline-table { display: inline-table }
    .atom { display: inline-block } .flex { display: flex } .hidden { visibility: hidden }
    .seen { visibility: visible } .pre { white-space: pre } .lines { white-space: pre-line }
    .upper { text-transform: uppercase }
    .before::before { content: 'made up' }";

fn target(dom: &ScriptedDom) -> NodeId {
    let mut open = vec![dom.document()];
    let mut body = None;
    while let Some(id) = open.pop() {
        if dom.attribute(id, &Namespace::from(""), &LocalName::from("id")) == Some("target") {
            return id;
        }
        if dom
            .element_name(id)
            .is_some_and(|name| name.local.as_str() == "body")
        {
            body = Some(id);
        }
        open.extend(dom.dom_children(id));
    }
    dom.dom_children(body.expect("a body"))
        .find(|&id| dom.kind(id) == NodeKind::Element)
        .expect("an element in the body")
}

fn shown(html: &str) -> Option<String> {
    let html = format!("<!DOCTYPE html><body>{html}");
    let dom = ScriptedDom::from_serialized_document(&html);
    let styles = resolve_styles(
        &dom,
        &StyleSet::page(&[SHEET]),
        &Device::screen(300.0, 300.0),
        &InteractionStates::default(),
    );
    rendered_text(&dom, &styles, target(&dom))
}

fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<_> = cases
        .iter()
        .map(|&(html, wanted)| (html, wanted, shown(html)))
        .filter(|(_, wanted, got)| got.as_deref() != Some(wanted))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn white_space_collapses_as_on_the_page() {
    check(&[
        ("<div> abc\n\t def ", "abc def"),
        ("<div>abc <br> def", "abc\ndef"),
        ("<div>abc<br>", "abc\n"),
        ("<div><span>abc </span><b></b> def", "abc def"),
        ("<div>&nbsp;", "\u{a0}"),
        ("<div class=pre> abc  def\n", " abc  def\n"),
        ("<div class=lines> abc  def \n ghi ", "abc def\nghi"),
        ("<div>abc <span class=pre> def</span>", "abc  def"),
    ]);
}

#[test]
fn a_box_in_a_line_keeps_the_spaces_around_it() {
    check(&[
        ("<div>abc <input value=x> def", "abc  def"),
        ("<div><img> abc", " abc"),
        ("<div>abc <img>", "abc "),
        ("<div>abc <span class=atom> def </span> ghi", "abc def ghi"),
        ("<div><input> <div>abc</div>", "abc"),
        (
            "<div>abc<div class=inline-table><span class=cell>def</span></div>ghi",
            "abcdefghi",
        ),
    ]);
}

#[test]
fn blocks_stand_on_lines_of_their_own() {
    check(&[
        ("<div>123<div>abc</div><div></div>def", "123\nabc\ndef"),
        ("<div><p>abc</p> <p></p><p>def", "abc\n\ndef"),
        ("<div>abc<div><p>123</p></div>def", "abc\n\n123\n\ndef"),
        ("<div>123<p class=atom>abc", "123\n\nabc"),
        (
            "<div>abc<span style='float: left'>123</span>def",
            "abc\n123\ndef",
        ),
        (
            "<div>abc<span style='position: absolute'>123</span>def",
            "abc\n123\ndef",
        ),
        (
            "<div class=flex><span>1</span> <span>2</span></div>",
            "1\n2",
        ),
        (
            "<div>abc<span>123<div>456</div>789</span>def",
            "abc123\n456\n789def",
        ),
    ]);
}

#[test]
fn tables_have_tabs_and_lines() {
    check(&[
        (
            "<div><table><tr><td>abc<td><td>def<tr><td>ghi</table>",
            "abc\t\tdef\nghi",
        ),
        ("<div><table><tr><td>abc<td><td></table>", "abc\t\t"),
        (
            "<div>abc<table class=pre>  <td>def</td>  </table>ghi",
            "abc\ndef\nghi",
        ),
        (
            "<div><table><tr><td>abc<caption>def</caption></table>",
            "abc\ndef",
        ),
        ("<table><tr><td id=target>abc</td><td>def</td>", "abc"),
        (
            "<table><tr id=target><td>abc</td><td>def</td></tr><tr><td>ghi",
            "abc\tdef",
        ),
        (
            "<div><div class=table><span class=cell>abc</span>\n<span class=cell>def</span></div>",
            "abc\tdef",
        ),
        (
            "<div class=table><span class=row><span class=cell>abc</span></span>
                <span class=row><span class=cell>def</span></span></div>",
            "abc\ndef",
        ),
        (
            "<table><tfoot><tr><td>foot</tfoot><thead><tr><td class=hidden>head</thead>\
                <tbody><tr><td>body</tbody></table>",
            "foot\n\nbody",
        ),
    ]);
}

#[test]
fn what_the_page_leaves_out_is_left_out() {
    check(&[
        ("<div>123<span style='display: none'>abc", "123"),
        ("<div>123<span style='display: contents'>abc", "123abc"),
        ("<div class=hidden>123<span class=seen>abc", "abc"),
        ("<div>abc<span class=hidden> x </span>def", "abcdef"),
        ("<div class=before>abc", "abc"),
        (
            "<div>a<textarea>abc</textarea><canvas>abc</canvas><video>abc</video>b",
            "ab",
        ),
        ("<div><details><summary>abc</summary>123", "abc"),
        ("<div><details open><summary>abc</summary>123", "abc\n123"),
        ("<div>abc<!-- comment -->def<script>1</script>", "abcdef"),
        (
            "<div><svg><defs><text>abc</text></defs><stop>abc</stop><text>def</text></svg>",
            "def",
        ),
    ]);
}

#[test]
fn choices_of_a_list_are_lines() {
    check(&[
        ("<select><option>abc</option><option>def", "abc\ndef"),
        ("<div>a<select></select>bc", "abc"),
        ("<div>a<select><option></select>bc", "a\nbc"),
        (
            "<select><optgroup label=group>x<option> abc  def </select>",
            "abc def",
        ),
        ("<select><option id=target> abc  def </select>", "abc def"),
    ]);
}

#[test]
fn letters_change_their_case_as_styled() {
    check(&[
        ("<div>abc <b class=upper>def</b>", "abc DEF"),
        ("<div style='hyphens: none'>abc&shy;def", "abc\u{ad}def"),
    ]);
}

#[test]
fn a_part_of_a_line_keeps_the_spaces_that_show_beside_it() {
    check(&[
        ("<div>abc<b id=target> def </b>ghi", " def "),
        ("<div>abc <b id=target> def </b>", "def"),
        ("<div> <b id=target> def </b> <i>ghi</i>", "def "),
    ]);
}

#[test]
fn an_element_that_does_not_show_has_no_rendered_text() {
    for html in [
        "<div style='display: none'> abc ",
        "<div style='display: none'><p id=target>abc",
        "<canvas><div id=target>abc</div></canvas>",
        "<svg><g><desc><p id=target>abc</p></desc></g></svg>",
    ] {
        assert_eq!(shown(html), None, "{html}");
    }
}
