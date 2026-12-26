//! Outlines (CSS Basic User Interface 4), drawn to pixels.

use genet_livery::{
    Device, InteractionStates, LiveryDocument, StyleSet, emit_paint_list, layout, resolve_styles,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName};
use netrender::vello_backends::{CpuSession, SparseResourceLimits};
use paint_list_api::{
    BorderDetails, BorderItem, BorderStyle, DeviceIntSize, NormalBorder, PaintCmd, PaintList,
};
use paint_list_render::translate_paint_list;

const SIDE: u32 = 120;
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

fn painted(body: &str, css: &str) -> genet_livery::LiveryPaintList {
    let document = StaticDocument::parse(&format!("<html><body>{body}</body></html>"));
    let side = SIDE as f32;
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&["html { background: white; } body { margin: 0; }", css]),
        &Device::screen(side, side),
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, side, side).expect("layout");
    let size = DeviceIntSize::new(SIDE as i32, SIDE as i32);
    emit_paint_list(&document, &styles, &fragments, size, 1)
}

struct Picture(Vec<u8>);

impl Picture {
    fn of(list: &genet_livery::LiveryPaintList) -> Self {
        let scene = translate_paint_list(list).expect("a scene");
        let mut cpu = CpuSession::new(SparseResourceLimits::default());
        Self(
            cpu.render(&scene)
                .expect("a picture")
                .data_as_u8_slice()
                .to_vec(),
        )
    }

    fn drawn(body: &str, css: &str) -> Self {
        Self::of(&painted(body, css))
    }

    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let start = ((y * SIDE + x) * 4) as usize;
        self.0[start..start + 4].try_into().unwrap()
    }

    /// The colors along a row, each named once.
    fn row(&self, y: u32) -> Vec<([u8; 4], u32)> {
        let mut runs: Vec<([u8; 4], u32)> = Vec::new();
        for x in 0..SIDE {
            let color = self.at(x, y);
            match runs.last_mut() {
                Some((last, length)) if *last == color => *length += 1,
                _ => runs.push((color, 1)),
            }
        }
        runs
    }
}

fn rings(list: &genet_livery::LiveryPaintList) -> Vec<(&BorderItem, &NormalBorder)> {
    let commands = list.commands().iter();
    commands
        .filter_map(|command| match command {
            PaintCmd::DrawBorder(item) => match &item.details {
                BorderDetails::Normal(sides) => Some((item, sides)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn an_outline_lies_around_the_box_and_takes_no_space() {
    let picture = Picture::drawn(
        "<div class=box></div><div class=next></div>",
        ".box { margin: 20px 20px 0; width: 40px; height: 20px; background: blue; outline: 4px solid red; } \
         .next { margin-left: 20px; width: 40px; height: 20px; background: blue; }",
    );
    let around = [(WHITE, 16), (RED, 4), (BLUE, 40), (RED, 4), (WHITE, 56)];
    assert_eq!(picture.row(30), around);
    assert_eq!(picture.row(17), [(WHITE, 16), (RED, 48), (WHITE, 56)]);
    assert_eq!(picture.at(40, 15), WHITE);
    // The neighbour stays where it was, and the outline lies over it.
    assert_eq!(picture.at(40, 42), RED);
    assert_eq!(picture.at(40, 45), BLUE);
    assert_eq!(picture.at(40, 59), BLUE);
    assert_eq!(picture.at(40, 60), WHITE);
}

#[test]
fn the_offset_moves_it_and_a_negative_one_stops_where_the_lines_meet() {
    let row = |offset: &str| {
        let css = format!(
            ".box {{ margin: 30px; width: 40px; height: 20px; outline: 2px solid red; outline-offset: {offset}; }}"
        );
        Picture::drawn("<div class=box></div>", &css).row(40)
    };
    assert_eq!(
        row("5px"),
        [(WHITE, 23), (RED, 2), (WHITE, 50), (RED, 2), (WHITE, 43)]
    );
    assert_eq!(
        row("inset"),
        [(WHITE, 30), (RED, 2), (WHITE, 36), (RED, 2), (WHITE, 50)]
    );
    assert_eq!(
        row("-6px"),
        [(WHITE, 34), (RED, 2), (WHITE, 28), (RED, 2), (WHITE, 54)]
    );
    // Twenty high: the lines above and below meet in the middle, those at the sides still move.
    assert_eq!(row("-14px"), [(WHITE, 42), (RED, 16), (WHITE, 62)]);
    assert_eq!(row("-100px"), [(WHITE, 48), (RED, 4), (WHITE, 68)]);
}

#[test]
fn lengths_are_settled_before_they_are_inherited_and_lines_are_whole_pixels() {
    let picture = Picture::drawn(
        "<div class=box><div class=inner></div></div>",
        ".box { font-size: 20px; outline: .2em solid transparent; outline-offset: .1em; } \
         .inner { position: absolute; left: 30px; top: 30px; width: 40px; height: 20px; font-size: 10px; \
                  outline: inherit; outline-offset: inherit; outline-color: red; }",
    );
    let around = [(WHITE, 24), (RED, 4), (WHITE, 44), (RED, 4), (WHITE, 44)];
    assert_eq!(picture.row(40), around);
    for (width, drawn) in [("0.3px", 1), ("1.9px", 1), ("3.9px", 3)] {
        let css = format!(
            ".box {{ margin: 30px; width: 40px; height: 20px; outline: {width} solid red; }}"
        );
        let row = Picture::drawn("<div class=box></div>", &css).row(40);
        assert_eq!(row[1], (RED, drawn), "{width}");
    }
}

#[test]
fn an_automatic_outline_has_the_accent_color() {
    let body = "<div class=box></div>";
    let at_ring = |css: &str| {
        let base =
            ".box { margin: 30px; width: 40px; height: 20px; color: blue; accent-color: red; }";
        Picture::drawn(body, &format!("{base} .box {{ {css} }}")).at(29, 40)
    };
    assert_eq!(at_ring("outline: auto"), RED);
    assert_eq!(at_ring("outline: 1px solid"), BLUE);
    assert_eq!(at_ring("outline: auto blue"), BLUE);

    let document = StaticDocument::parse(body);
    let printed = |css: &str, property: &str| {
        let sheet = format!(".box {{ color: blue; {css} }}");
        let styles = resolve_styles(
            &document,
            &StyleSet::cambium(&[&sheet]),
            &Device::screen(100.0, 100.0),
            &InteractionStates::default(),
        );
        let node = document
            .first_with_class(document.document(), "box")
            .unwrap();
        styles.computed_style(node, property).unwrap()
    };
    assert_eq!(printed("outline: auto", "outline-color"), "auto");
    assert_eq!(printed("outline: solid", "outline-color"), "rgb(0, 0, 255)");
    assert_eq!(printed("outline-width: 2.5px", "outline-width"), "2px");
    assert_eq!(
        printed("font-size: 40px; outline-width: 0.5em", "outline-width"),
        "20px"
    );
    assert_eq!(
        printed("font-size: 40px; outline-offset: -.5em", "outline-offset"),
        "-20px"
    );
}

#[test]
fn an_empty_box_has_an_outline_too() {
    let picture = Picture::drawn(
        "<div class=box></div>",
        ".box { margin: 30px; width: 0; height: 0; outline: 10px solid red; }",
    );
    assert_eq!(picture.row(30), [(WHITE, 20), (RED, 20), (WHITE, 80)]);
}

#[test]
fn columns_of_a_table_have_none() {
    let table = r#"<div class="table"><div class="columns"><div class="column"></div></div>
        <div class="row"><div class="cell"></div></div></div>"#;
    for (class, display, count) in [
        ("columns", "table-column-group", 0),
        ("column", "table-column", 0),
        ("row", "table-row", 1),
        ("cell", "table-cell", 1),
        ("table", "table", 1),
    ] {
        let css = format!(
            ".table {{ display: table }} .columns {{ display: table-column-group }} \
             .column {{ display: table-column }} .row {{ display: table-row }} \
             .cell {{ display: table-cell; width: 20px; height: 20px }} \
             .{class} {{ outline: 2px solid red }}"
        );
        assert_eq!(rings(&painted(table, &css)).len(), count, "{display}");
    }
}

#[test]
fn it_follows_round_corners() {
    let list = painted(
        "<div class='box round'></div><div class='box sharp'></div>",
        ".box { margin: 20px; width: 40px; height: 20px; outline: 2px solid red; outline-offset: 3px; } \
         .round { border-radius: 10px; }",
    );
    let corner = |index: usize| rings(&list)[index].1.radius.top_left.width;
    assert_eq!((corner(0), corner(1)), (15.0, 0.0));
    let picture = Picture::of(&list);
    assert_eq!(picture.at(15, 15), WHITE);
    let [red, green, ..] = picture.at(15, 30);
    assert!(red == 255 && green < 8, "{green}");
    assert_eq!(picture.at(15, 55), RED);
}

#[test]
fn each_line_of_an_inline_element_gets_a_closed_ring() {
    let list = painted(
        "<p>one <span>two three four five six seven</span> eight</p>",
        "p { margin: 10px; width: 90px; font-size: 16px; } span { outline: 1px solid red; }",
    );
    let found = rings(&list);
    assert!(
        found.len() >= 2,
        "one ring for each line, got {}",
        found.len()
    );
    for (item, _) in &found {
        let widths = item.widths;
        assert_eq!(
            [widths.top, widths.right, widths.bottom, widths.left],
            [1.0; 4]
        );
    }
    let tops: Vec<f32> = found
        .iter()
        .map(|(item, _)| item.placement.bounds.min.y)
        .collect();
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
}

#[test]
fn every_style_is_drawn_with_lines_both_renderers_know() {
    let styles = [
        ("auto", 1),
        ("solid", 1),
        ("dotted", 1),
        ("dashed", 1),
        ("double", 2),
        ("groove", 2),
        ("ridge", 2),
        ("inset", 1),
        ("outset", 1),
        ("none", 0),
    ];
    for (style, count) in styles {
        let css = format!(
            ".box {{ margin: 20px; width: 40px; height: 20px; border-radius: 6px 12px; outline: 6px {style} rgb(120, 60, 30); }}"
        );
        let list = painted("<div class=box></div>", &css);
        let found = rings(&list);
        assert_eq!(found.len(), count, "{style}");
        for (item, sides) in found {
            let all = [sides.top, sides.right, sides.bottom, sides.left];
            let pattern = matches!(all[0].style, BorderStyle::Dotted | BorderStyle::Dashed);
            assert!(
                pattern || all.iter().all(|side| side.style == BorderStyle::Solid),
                "{style}"
            );
            if pattern {
                assert!(all.iter().all(|side| *side == all[0]), "{style}");
                let corner = sides.radius.top_right;
                assert_eq!(corner.width, corner.height, "{style}");
            }
            assert!(item.widths.top > 0.0, "{style}");
        }
    }
}

#[test]
fn carved_styles_are_lit_from_the_top_left() {
    let top_and_bottom = |style: &str| {
        let css = format!(
            ".box {{ margin: 20px; width: 40px; height: 20px; outline: 6px {style} rgb(120, 120, 120); }}"
        );
        let picture = Picture::drawn("<div class=box></div>", &css);
        [15, 18, 41, 44].map(|y| picture.at(40, y)[0])
    };
    let [outer, inner, inner_below, outer_below] = top_and_bottom("inset");
    assert!(outer < 120 && outer == inner && inner_below > 120 && inner_below == outer_below);
    let [outer, inner, inner_below, outer_below] = top_and_bottom("groove");
    assert!(outer < 120 && inner > 120 && inner_below < 120 && outer_below > 120);
    let [outer, inner, inner_below, outer_below] = top_and_bottom("ridge");
    assert!(outer > 120 && inner < 120 && inner_below > 120 && outer_below < 120);
}

#[test]
fn a_clip_around_cuts_it_and_the_elements_own_does_not() {
    let picture = Picture::drawn(
        "<div class=clip><div class=box><div class=wide></div></div></div>",
        ".clip { margin: 20px; width: 60px; height: 60px; overflow: hidden; } \
         .box { width: 40px; height: 20px; overflow: hidden; outline: 4px solid red; } \
         .wide { width: 200px; height: 20px; background: blue; }",
    );
    assert_eq!(
        picture.row(30),
        [(WHITE, 20), (BLUE, 40), (RED, 4), (WHITE, 56)]
    );
    assert_eq!(picture.at(40, 18), WHITE);
    assert_eq!(picture.at(40, 42), RED);
}

#[test]
fn it_lies_over_what_follows_and_under_what_is_stacked_higher() {
    let css = ".box { margin: 20px 20px 0; width: 40px; height: 20px; outline: 6px solid red; } \
               .next { width: 120px; height: 20px; background: blue; } \
               .high { position: absolute; top: 36px; left: 20px; width: 10px; height: 20px; background: blue; }";
    let picture = Picture::drawn(
        "<div class=box></div><div class=next></div><div class=high></div>",
        css,
    );
    assert_eq!(picture.at(40, 43), RED);
    assert_eq!(picture.at(25, 43), BLUE);
    // The outline of a positioned element lies over its own content.
    let picture = Picture::drawn(
        "<div class=box style='position: relative'><div class=next></div></div>",
        css,
    );
    assert_eq!((picture.at(62, 30), picture.at(70, 30)), (RED, BLUE));
}

#[test]
fn it_fades_with_its_element_and_hides_with_it() {
    let drawn = |more: &str| {
        let css = format!(
            ".box {{ margin: 20px; width: 40px; height: 20px; outline: 4px solid red; {more} }}"
        );
        Picture::drawn("<div class=box></div>", &css).at(40, 18)
    };
    let [red, green, blue, _] = drawn("opacity: 0.5;");
    assert!(
        red == 255 && (120..=135).contains(&green) && green == blue,
        "{red} {green} {blue}"
    );
    assert_eq!(drawn("visibility: hidden;"), WHITE);
    assert_eq!(drawn("display: none;"), WHITE);
    assert_eq!(drawn("outline-color: transparent;"), WHITE);
}

#[test]
fn positioned_generated_boxes_have_outlines() {
    let picture = Picture::drawn(
        "<div class=box></div>",
        ".box { position: relative; margin: 20px; width: 40px; height: 40px; } \
         .box::after { content: ''; position: absolute; top: 10px; left: 10px; width: 10px; height: 10px; \
         outline: 3px solid red; }",
    );
    assert_eq!(
        picture.row(35),
        [(WHITE, 27), (RED, 3), (WHITE, 10), (RED, 3), (WHITE, 77)]
    );
}

fn target(dom: &ScriptedDom) -> NodeId {
    fn find(dom: &ScriptedDom, node: NodeId) -> Option<NodeId> {
        let id = (Namespace::from(""), LocalName::from("id"));
        if dom.kind(node) == NodeKind::Element
            && dom.attribute(node, &id.0, &id.1) == Some("target")
        {
            return Some(node);
        }
        dom.dom_children(node).find_map(|child| find(dom, child))
    }
    find(dom, dom.document()).expect("the target")
}

fn document(body: &str, css: &str) -> LiveryDocument<ScriptedDom> {
    let mut dom =
        ScriptedDom::from_serialized_document(&format!("<html><body>{body}</body></html>"));
    dom.drain_mutations(&mut Vec::new());
    let sheet = StyleSet::cambium(&["html { background: white; } body { margin: 0; }", css]);
    LiveryDocument::new(dom, sheet, Device::screen(SIDE as f32, SIDE as f32))
}

#[test]
fn an_outline_that_comes_goes_or_moves_lays_nothing_out() {
    let mut page = document(
        "<div id=target></div>",
        "#target { margin: 20px; width: 40px; height: 20px; background: blue; }",
    );
    let target = target(page.dom());
    let first = page.frame(SIDE, SIDE).expect("a frame");
    assert_eq!(Picture::of(&first).at(40, 18), WHITE);
    let laid_out = page.layout_generation();
    for (style, expected) in [
        ("outline: 4px solid red", RED),
        ("outline: 4px solid blue", BLUE),
        ("outline: 1px solid blue", WHITE),
        ("outline: 1px solid blue; outline-offset: 1px", BLUE),
        ("", WHITE),
    ] {
        page.mutate_dom(|dom| {
            let name = QualName::new(None, Namespace::from(""), LocalName::from("style"));
            dom.set_attribute(target, name, style);
        });
        let frame = page.frame(SIDE, SIDE).expect("a frame");
        assert_eq!(Picture::of(&frame).at(40, 18), expected, "{style}");
        assert_eq!(page.layout_generation(), laid_out, "{style}");
    }
}
