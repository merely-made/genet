use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::ScriptedDom;
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName};

mod insets;

const AHEM: &[u8] = include_bytes!("../../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");

fn named<D: LayoutDom>(dom: &D, at: D::NodeId, id: &str) -> Option<D::NodeId>
where
    D::NodeId: Copy,
{
    let matches = dom.kind(at) == NodeKind::Element
        && dom.attribute(at, &Namespace::default(), &LocalName::from("id")) == Some(id);
    matches
        .then_some(at)
        .or_else(|| dom.dom_children(at).find_map(|child| named(dom, child, id)))
}

struct Page<D: LayoutDom>(LiveryDocument<D>);

fn page(css: &str, body: &str) -> Page<StaticDocument> {
    let html = format!("<!DOCTYPE html><html id=root><body id=body>{body}</body></html>");
    let css = format!(
        "@font-face {{ font-family: ahem; src: url(ahem.ttf) }} body {{ margin: 0 }} {css}"
    );
    let mut document = LiveryDocument::new(
        StaticDocument::parse(&html),
        StyleSet::cambium(&[&css]),
        Device::screen(800.0, 600.0),
    );
    document.set_font_resource("ahem.ttf", AHEM.to_vec());
    document.frame(800, 600).expect("frame");
    Page(document)
}

impl<D> Page<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + std::hash::Hash,
{
    fn computed(&self, id: &str, property: &str) -> String {
        let dom = self.0.dom();
        let node = named(dom, dom.document(), id).expect("a node with that id");
        self.0
            .computed_style(node, property)
            .unwrap_or_else(|| panic!("no computed {property}"))
    }

    #[track_caller]
    fn holds(&self, expected: &[(&str, &str, &str)]) {
        for (id, property, value) in expected {
            assert_eq!(self.computed(id, property), *value, "{property} of #{id}");
        }
    }
}

#[test]
fn rem_is_the_font_size_of_the_root() {
    let page = page(
        "html { font-size: 10px } #a { font-size: 2rem; width: 10rem; margin-left: 1em; \
         line-height: 1.5rem; text-indent: calc(1rem + 1em) }",
        "<div id=a>text</div>",
    );
    page.holds(&[
        ("a", "font-size", "20px"),
        ("a", "width", "100px"),
        ("a", "margin-left", "20px"),
        ("a", "line-height", "15px"),
        ("a", "text-indent", "30px"),
    ]);
}

#[test]
fn the_root_measures_its_own_font_against_the_initial_one() {
    page(
        "html { font-size: 2rem; line-height: 2rem; padding-left: 1rem; padding-right: 2rlh }",
        "",
    )
    .holds(&[
        ("root", "font-size", "32px"),
        ("root", "line-height", "64px"),
        ("root", "padding-left", "32px"),
        ("root", "padding-right", "128px"),
    ]);
    page("html { line-height: 73px; padding-left: 2rlh }", "").holds(&[(
        "root",
        "padding-left",
        "146px",
    )]);
}

#[test]
fn inherited_lengths_are_absolute() {
    page(
        "#outer { font-size: 10px; text-indent: 2em; letter-spacing: 0.1em; \
         border-spacing: 1em 2em; line-height: 2em } #inner { font-size: 40px }",
        "<div id=outer><div id=inner>text</div></div>",
    )
    .holds(&[
        ("inner", "text-indent", "20px"),
        ("inner", "letter-spacing", "1px"),
        ("inner", "border-spacing", "10px 20px"),
        ("inner", "line-height", "20px"),
    ]);
}

#[test]
fn font_units_measure_the_used_font() {
    page(
        "html { font: 10px/30px ahem } \
         #a { font: 20px/50px ahem; width: 3ch; height: 2ex; margin-top: 1cap; margin-left: 1ic; \
              padding-left: 1lh } \
         #b { width: 3rch; height: 2rex; margin-top: 1rcap; margin-left: 1ric; padding-left: 1rlh }",
        "<div id=a></div><div id=b></div>",
    )
    .holds(&[
        ("a", "width", "60px"),
        ("a", "height", "32px"),
        ("a", "margin-top", "16px"),
        ("a", "margin-left", "20px"),
        ("a", "padding-left", "50px"),
        ("b", "width", "30px"),
        ("b", "height", "16px"),
        ("b", "margin-top", "8px"),
        ("b", "margin-left", "10px"),
        ("b", "padding-left", "30px"),
    ]);
}

#[test]
fn font_size_and_line_height_measure_the_parents_font() {
    page(
        "#outer { font: 10px/30px ahem } \
         #size { font-size: 2ch } #lines { font-size: 20px; line-height: 2lh } \
         #both { font-size: 1lh; line-height: 1em }",
        "<div id=outer><p id=size></p><p id=lines></p><p id=both></p></div>",
    )
    .holds(&[
        ("size", "font-size", "20px"),
        ("lines", "line-height", "60px"),
        ("both", "font-size", "30px"),
        ("both", "line-height", "30px"),
    ]);
}

#[test]
fn container_units_reach_the_font() {
    page(
        "#box { width: 400px; container-type: inline-size } \
         #a { font-size: clamp(1rem, 5cqi, 2rem); width: 10cqw; line-height: 10cqi } \
         #b { font-size: 10cqi; width: 2em }",
        "<div id=box><div id=a>text</div></div><div id=b>text</div>",
    )
    .holds(&[
        ("a", "font-size", "20px"),
        ("a", "width", "40px"),
        ("a", "line-height", "40px"),
        ("b", "font-size", "80px"),
        ("b", "width", "160px"),
    ]);
}

#[test]
fn a_container_condition_uses_the_containers_font() {
    page(
        "#box { width: 400px; container-type: inline-size; font-size: 20px } \
         #a { font-size: 10px; width: 1px } \
         @container (min-width: 20em) { #a { width: 2px } } \
         @container (min-width: 21em) { #a { width: 3px } }",
        "<div id=box><div id=a></div></div>",
    )
    .holds(&[("a", "width", "2px")]);
}

#[test]
fn a_new_root_font_size_reaches_every_element() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html id=root><body id=body><div id=a>text</div></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let root = named(&dom, dom.document(), "root").unwrap();
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html { font-size: 10px } #a { width: 10rem }"]),
        Device::screen(800.0, 600.0),
    );
    document.frame(800, 600).unwrap();
    let mut page = Page(document);
    page.holds(&[("a", "width", "100px")]);
    page.0.mutate_dom(|dom| {
        let style = QualName::new(None, Namespace::default(), LocalName::from("style"));
        dom.set_attribute(root, style, "font-size: 20px");
    });
    page.0.frame(800, 600).unwrap();
    page.holds(&[("a", "width", "200px")]);
}

#[test]
fn keyframes_measure_their_own_element() {
    let mut page = page(
        "html { font-size: 20px } @keyframes grow { from { width: 10em } to { width: 20rem } } \
         #a { font-size: 10px; animation: grow 1000ms linear }",
        "<div id=a></div>",
    );
    page.0.pump(500.0);
    page.0.frame(800, 600).unwrap();
    page.holds(&[("a", "width", "250px")]);
}

#[test]
fn percentage_padding_is_a_share_of_the_containing_block() {
    page(
        "#outer { width: 200px } #a { width: 50px; padding: 5% 10% } \
         #b { display: inline-block; width: 50px; padding-left: 20% } \
         #flex { display: flex; width: 300px } #c { width: 50px; padding-left: 10% } \
         #grid { display: grid; width: 300px; grid-template-columns: 100px 200px } \
         #d { padding-left: 10% }",
        "<div id=outer><div id=a></div><span id=b></span></div>\
         <div id=flex><div id=c></div></div><div id=grid><div></div><div id=d></div></div>",
    )
    .holds(&[
        ("a", "padding-top", "10px"),
        ("a", "padding-right", "20px"),
        ("a", "padding-bottom", "10px"),
        ("a", "padding-left", "20px"),
        ("a", "width", "50px"),
        ("b", "padding-left", "40px"),
        ("b", "width", "50px"),
        ("c", "padding-left", "30px"),
        ("c", "width", "50px"),
        ("d", "padding-left", "20px"),
        ("d", "width", "180px"),
    ]);
}

#[test]
fn auto_and_percentage_margins_are_the_ones_layout_found() {
    let page = page(
        "#wide { width: 400px } #centred { width: 100px; margin: 0 auto } \
         #share { margin: 10% 5% } #fixed { width: 100px; margin: 1.7px 20.7px } \
         #flex { display: flex; width: 300px } #pushed { width: 50px; margin-left: auto } \
         #positioned { position: relative; width: 200px; height: 100px } \
         #middle { position: absolute; inset: 0; width: 40px; height: 20px; margin: auto } \
         #grid { display: grid; width: 90px; grid-template-columns: 90px } \
         #cell { width: 30px; margin: 0 auto }",
        "<div id=wide><div id=centred></div><div id=share></div><div id=fixed></div></div>\
         <div id=flex><div id=pushed></div></div>\
         <div id=positioned><div id=middle></div></div><div id=grid><div id=cell></div></div>",
    );
    page.holds(&[
        ("centred", "margin-left", "150px"),
        ("centred", "margin-right", "150px"),
        ("centred", "margin-top", "0px"),
        ("share", "margin-top", "40px"),
        ("share", "margin-left", "20px"),
        ("fixed", "margin-left", "20.7px"),
        ("fixed", "margin-top", "1.7px"),
        ("pushed", "margin-left", "250px"),
        ("middle", "margin-left", "80px"),
        ("middle", "margin-top", "40px"),
        ("cell", "margin-left", "30px"),
    ]);
}

#[test]
fn inline_boxes_measure_their_margins_and_paddings_but_not_their_size() {
    page(
        "#outer { width: 200px; padding: 0 50px } \
         #a { margin: 10% auto; padding: 10% 1em; font-size: 10px; width: 50%; height: auto }",
        "<div id=outer><span id=a>text</span></div>",
    )
    .holds(&[
        ("a", "margin-top", "20px"),
        ("a", "margin-left", "0px"),
        ("a", "padding-top", "20px"),
        ("a", "padding-left", "10px"),
        ("a", "width", "50%"),
        ("a", "height", "auto"),
    ]);
}

#[test]
fn percentages_of_relative_offsets_leave_out_the_padding() {
    let page = page(
        "#outer { width: 200px; height: 100px; padding: 10px 50px; border: 5px solid } \
         #a { position: relative; left: 10%; top: 10%; height: 10px } \
         #tall { width: 200px; padding: 10px } \
         #b { position: relative; left: 50%; top: 50%; height: 10px }",
        "<div id=outer><div id=a></div></div><div id=tall><div id=b></div></div>",
    );
    let corner = |id: &str| {
        let dom = page.0.dom();
        let [x, y, ..] = page
            .0
            .fragment_rect(named(dom, dom.document(), id).unwrap())
            .unwrap();
        (x, y)
    };
    let (outer, tall) = (corner("outer"), corner("tall"));
    assert_eq!(corner("a"), (outer.0 + 55.0 + 20.0, outer.1 + 15.0 + 10.0));
    assert_eq!(corner("b"), (tall.0 + 10.0 + 100.0, tall.1 + 10.0));
}

#[test]
fn a_line_height_reads_in_pixels() {
    page(
        "#a { font-size: 20px; line-height: 1.5 } #b { font: 10px/2 serif } \
         #c { font-size: 10px; line-height: 50% }",
        "<div id=a></div><div id=b><p id=in style='font-size: 30px'></p></div><div id=c></div>",
    )
    .holds(&[
        ("root", "line-height", "normal"),
        ("a", "line-height", "30px"),
        ("b", "line-height", "20px"),
        ("b", "font", "10px / 20px serif"),
        ("in", "line-height", "60px"),
        ("c", "line-height", "5px"),
    ]);
}
