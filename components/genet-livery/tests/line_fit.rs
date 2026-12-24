use std::collections::HashMap;

use genet_livery::{
    InteractionStates, LiveryLayout, StylePlane, StyleSet, TextSystem, ViewportSizes, inline_boxes,
    layout_with_text_system, resolve_styles,
};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use livery::media::Device;

type Node = <StaticDocument as LayoutDom>::NodeId;

const VIEWPORT: (f32, f32) = (400.0, 300.0);

struct Page {
    dom: StaticDocument,
    styles: StylePlane<Node>,
    layout: LiveryLayout<Node>,
}

impl Page {
    fn new(text: &mut TextSystem, css: &str, body: &str) -> Self {
        let (width, height) = VIEWPORT;
        let dom =
            StaticDocument::parse(&format!("<!DOCTYPE html><html><body>{body}</body></html>"));
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[
                "html, body { margin: 0; padding: 0; font: 10px monospace; }",
                css,
            ]),
            &Device::screen(width, height),
            &InteractionStates::default(),
        );
        let (styles, layout) = layout_with_text_system(
            &dom,
            &styles,
            width,
            height,
            ViewportSizes::uniform(width, height),
            text,
            &HashMap::new(),
        )
        .expect("layout");
        Self {
            dom,
            styles,
            layout,
        }
    }

    fn node(&self, class: &str) -> Node {
        self.dom
            .first_with_class(self.dom.document(), class)
            .unwrap_or_else(|| panic!(".{class}"))
    }

    fn height(&self, class: &str) -> f32 {
        self.layout.get(self.node(class)).expect(class).height
    }

    fn inline_box(&self, class: &str) -> [f32; 4] {
        inline_boxes(&self.dom, &self.styles, &self.layout, self.node(class)).expect(class)[0]
    }
}

fn ahem_text_system() -> TextSystem {
    let ahem = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
    let mut text = TextSystem::new();
    for generic in ["serif", "sans-serif", "monospace", "system-ui"] {
        text.register_generic_font_bytes(ahem.to_vec(), generic)
            .unwrap();
    }
    text
}

#[test]
fn words_fit_a_box_that_was_sized_for_them() {
    let mut text = ahem_text_system();
    let mut wrapped = Vec::new();
    for step in 0_u8..120 {
        let size = 5.0 + f32::from(step) * 0.0137;
        let page = Page::new(
            &mut text,
            &format!(
                ".pill {{ padding: 4px 10px; border: 1px solid; font-size: {size}px }} \
                 .row {{ display: flex }} .floated {{ float: left }} .block {{ display: inline-block }}"
            ),
            "<div class=row><div class='pill flexed'>All sites</div><div class='pill one'>All</div></div>\
             <div class='pill floated'>All sites</div>\
             <div><span class='pill block'>All sites</span></div>",
        );
        for class in ["flexed", "floated", "block"] {
            if (page.height(class) - page.height("one")).abs() > 0.01 {
                wrapped.push((class, size));
            }
        }
    }
    assert!(wrapped.is_empty(), "{} wrapped: {wrapped:?}", wrapped.len());
}

#[test]
fn aligned_lines_reach_the_edge_and_stop_there() {
    let mut text = ahem_text_system();
    for (align, float, expected) in [
        ("right", "", [50.0, 100.0]),
        ("center", "", [25.0, 75.0]),
        ("justify", "", [0.0, 100.0]),
        ("left", "", [0.0, 50.0]),
        ("right", "<div class=float></div>", [50.0, 100.0]),
        ("center", "<div class=float></div>", [35.0, 85.0]),
        ("justify", "<div class=float></div>", [20.0, 100.0]),
    ] {
        let page = Page::new(
            &mut text,
            &format!(
                ".float {{ float: left; width: 20px; height: 20px }} \
                 .text {{ width: 100px; text-align: {align} }}"
            ),
            &format!(
                "<div class=text>{float}<span class=first>aa</span> \
                 <span class=last>bb</span> cccccccc</div>"
            ),
        );
        let [first, _, _, _] = page.inline_box("first");
        let [last, _, width, _] = page.inline_box("last");
        assert_eq!([first, last + width], expected, "{align} {float}");
    }
}

#[test]
fn an_empty_element_leaves_a_word_whole() {
    let mut text = ahem_text_system();
    for width in [0, 15, 50] {
        let page = Page::new(
            &mut text,
            &format!(".narrow {{ width: {width}px; line-height: 20px }}"),
            "<div class=narrow>un<i></i>bro<b class=last></b>ken</div>",
        );
        assert_eq!(page.height("narrow"), 20.0, "{width}");
        assert_eq!(page.inline_box("last")[..2], [50.0, 5.0], "{width}");
    }
    let page = Page::new(
        &mut text,
        ".narrow { width: 60px; line-height: 20px }",
        "<div class=narrow>a <span class=word>bro<b></b>ken</span></div>",
    );
    assert_eq!(page.height("narrow"), 40.0);
    assert_eq!(page.inline_box("word")[0], 0.0);
}

#[test]
fn what_takes_no_room_stays_beside_a_box_that_is_too_wide() {
    let mut text = ahem_text_system();
    for after in ["<br>", " "] {
        for width in [0, 30] {
            let page = Page::new(
                &mut text,
                &format!(
                    ".narrow {{ width: {width}px; line-height: 10px }} \
                     .wide {{ display: inline-block; width: 40px; height: 10px; \
                              vertical-align: top }}"
                ),
                &format!(
                    "<div class=narrow>a<br><i class=wide></i>{after}\
                     <span class=next>b</span></div>"
                ),
            );
            assert_eq!(page.height("narrow"), 30.0, "{after} in {width}");
            assert_eq!(
                page.inline_box("next")[..2],
                [0.0, 20.0],
                "{after} in {width}"
            );
        }
    }
}

#[test]
fn a_box_without_width_breaks_at_every_space() {
    let mut text = ahem_text_system();
    let page = Page::new(
        &mut text,
        ".none { width: 0 }",
        "<div class=none>a b c</div><div class=one>a</div>",
    );
    assert_eq!(page.height("none"), 3.0 * page.height("one"));
}
