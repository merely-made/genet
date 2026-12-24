use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::ScriptedDom;
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};
use paint_list_api::{PaintCmd, PaintList};

type Document = LiveryDocument<StaticDocument>;

fn document(body: &str, css: &str) -> Document {
    LiveryDocument::new(
        StaticDocument::parse(&format!("<html><body>{body}</body></html>")),
        StyleSet::cambium(&[
            "html, body, ol, ul, li { margin: 0 } ol, ul { padding: 0 0 0 100px }",
            css,
        ]),
        Device::screen(400.0, 300.0),
    )
}

fn runs(doc: &mut Document) -> Vec<Vec<(u32, f32, f32)>> {
    doc.frame(400, 300)
        .unwrap()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCmd::DrawText(run) => Some(
                run.glyphs
                    .iter()
                    .map(|glyph| (glyph.index, glyph.point.x, glyph.point.y))
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

fn markers(body: &str, css: &str) -> Vec<String> {
    let mut doc = document(body, css);
    doc.frame(400, 300).unwrap();
    let mut found = Vec::new();
    collect(&doc, doc.dom().document(), &mut found);
    found
}

fn collect(doc: &Document, node: <StaticDocument as LayoutDom>::NodeId, found: &mut Vec<String>) {
    if let Some(marker) = doc.marker_text(node) {
        found.push(marker);
    }
    for child in doc.dom().dom_children(node) {
        collect(doc, child, found);
    }
}

#[test]
fn html_list_attributes_number_the_items() {
    assert_eq!(
        markers(
            "<ol start=3><li>a<li>b<li value=9>c<li>d</ol><ol type=A><li>a<li>b</ol>\
             <ol type=i start=4><li>a<li type=1>b</ol>",
            ""
        ),
        ["3. ", "4. ", "9. ", "10. ", "A. ", "B. ", "iv. ", "5. "]
    );
    assert_eq!(
        markers(
            "<ol reversed><li>a<li>b<ol><li>x</ol><li>c</ol><ol reversed start=10><li>a<li>b</ol>",
            ""
        ),
        ["3. ", "2. ", "1. ", "1. ", "10. ", "9. "]
    );
}

#[test]
fn unordered_lists_change_bullet_with_depth() {
    assert_eq!(
        markers("<ul><li>a<ul><li>b<ul><li>c</ul></ul></ul>", ""),
        ["\u{2022} ", "\u{25e6} ", "\u{25aa} "]
    );
}

#[test]
fn author_counter_styles_reach_markers() {
    assert_eq!(
        markers(
            "<ol><li>a<li>b<li>c</ol>",
            "@counter-style box { system: fixed; symbols: '[a]' '[b]'; suffix: ' '; } \
             ol { list-style: box }"
        ),
        ["[a] ", "[b] ", "3 "]
    );
}

#[test]
fn an_outside_marker_hangs_beside_the_first_line() {
    let mut inside = document("<ul><li>text</li></ul>", "li { list-style: none }");
    let text = runs(&mut inside);
    let mut outside = document("<ul><li>text</li></ul>", "");
    let with_marker = runs(&mut outside);
    assert_eq!(with_marker.len(), text.len() + 1);
    let content = &text[0];
    let marker = with_marker
        .iter()
        .find(|run| *run != content)
        .expect("marker run");
    assert!(with_marker.contains(content));
    assert!(marker.iter().all(|glyph| glyph.1 < 100.0));
    assert_eq!(marker[0].2, content[0].2);

    let mut rtl = document("<ul dir=rtl><li>text</li></ul>", "ul { padding: 0 100px 0 0 }");
    assert!(runs(&mut rtl)
        .iter()
        .any(|run| run.iter().all(|glyph| glyph.1 >= 300.0)));
}

#[test]
fn an_outside_marker_keeps_the_first_line_when_the_item_also_holds_a_block() {
    let first_line = |body: &str| {
        let found = runs(&mut document(body, ""));
        let lines = found.iter().map(|run| run[0].2).collect::<Vec<_>>();
        assert_eq!(lines[0], lines[1], "{body}: {lines:?}");
    };
    first_line("<ol><li>text</ol>");
    first_line("<ol><li>text<div></div></ol>");
    first_line("<ol><li>text<div>more</div></ol>");
    first_line("<ol><li><div>text</div>more</ol>");
    first_line("<ol><li><p>text</p></ol>");
}

#[test]
fn a_reversed_counter_starts_from_the_last_step_even_when_a_value_is_set() {
    let text = |body: &str| {
        let mut doc = document(body, "ol {counter-reset:reversed(n)} li::before {counter-increment:n -1; content:counter(n)} .set {counter-set:n 10}");
        doc.frame(400, 300).unwrap();
        let mut found = Vec::new();
        let mut stack = vec![doc.dom().document()];
        while let Some(node) = stack.pop() {
            let before = doc.generated_text(node).0;
            if !before.is_empty() {
                found.push(before);
            }
            let children = doc.dom().dom_children(node).collect::<Vec<_>>();
            stack.extend(children.into_iter().rev());
        }
        found
    };
    assert_eq!(text("<ol><li>a<li>b<li>c</ol>"), ["3", "2", "1"]);
    assert_eq!(text("<ol><li>a<li class=set>b<li>c</ol>"), ["11", "9", "8"]);
}

#[test]
fn a_hidden_item_hides_its_outside_marker() {
    let count = |css: &str| runs(&mut document("<ol><li>a<li class=x>b</ol>", css)).len();
    assert_eq!(count(""), 4);
    assert_eq!(count(".x { visibility: hidden }"), 2);
}

#[test]
fn an_empty_item_with_an_outside_marker_is_one_line_tall() {
    let lines = |body: &str| {
        runs(&mut document(body, ""))
            .iter()
            .map(|run| run[0].2)
            .collect::<Vec<_>>()
    };
    let filled = lines("<ol><li>a<li>b<li>c</ol>");
    let mut empty = lines("<ol><li><li><li></ol>");
    empty = empty.iter().flat_map(|line| [*line, *line]).collect();
    assert_eq!(empty, filled);
    let nested = lines("<ol><li><ol><li>a</ol></ol>");
    assert_eq!(nested[0], nested[1]);
}

#[test]
fn changing_one_item_renumbers_and_repaints_the_ones_after_it() {
    let page = |value: &str| {
        format!("<html><body><ol><li {value} id=a>a</li><li id=b>b</li></ol></body></html>")
    };
    let open = |value: &str| {
        LiveryDocument::new(
            ScriptedDom::from_serialized_document(&page(value)),
            StyleSet::cambium(&["ol { padding-left: 100px }"]),
            Device::screen(400.0, 300.0),
        )
    };
    let mut retained = open("");
    retained.frame(400, 300).unwrap();
    let first = find(retained.dom(), retained.dom().document(), "a").expect("first item");
    let second = find(retained.dom(), retained.dom().document(), "b").expect("second item");
    assert_eq!(retained.marker_text(second).as_deref(), Some("2. "));
    retained.mutate_dom(|dom| {
        dom.set_attribute(
            first,
            QualName::new(None, Namespace::default(), LocalName::from("value")),
            "7",
        )
    });
    let updated = format!("{:?}", retained.frame(400, 300).unwrap().commands());
    assert_eq!(retained.marker_text(second).as_deref(), Some("8. "));
    let mut fresh = open("value=7");
    assert_eq!(
        updated,
        format!("{:?}", fresh.frame(400, 300).unwrap().commands())
    );
}

fn find<D: LayoutDom>(dom: &D, node: D::NodeId, id: &str) -> Option<D::NodeId> {
    if dom.attribute(node, &Namespace::default(), &LocalName::from("id")) == Some(id) {
        return Some(node);
    }
    dom.dom_children(node).find_map(|child| find(dom, child, id))
}
