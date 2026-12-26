//! Several shadows on one box, and the shadows of text.

use genet_livery::{Device, LiveryDocument, LiveryPaintList, StyleSet};
use genet_static_dom::StaticDocument;
use paint_list_api::{BoxShadowClipMode, ColorF, ImageItem, LayoutPoint, PaintCmd, PaintList};

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
const RED: ColorF = ColorF::new(1.0, 0.0, 0.0, 1.0);
const BLUE: ColorF = ColorF::new(0.0, 0.0, 1.0, 1.0);

type Page = LiveryDocument<StaticDocument>;

/// Text in black squares of 20 pixels.
fn page(body: &str, css: &str) -> Page {
    let sheet = format!(
        "@font-face {{ font-family: Ahem; src: url(ahem.ttf) }} \
         html, body, p {{ margin: 0; font: 20px/20px Ahem; }} {css}"
    );
    let mut page = LiveryDocument::new(
        StaticDocument::parse(&format!("<!DOCTYPE html><body>{body}</body>")),
        StyleSet::cambium(&[&sheet]),
        Device::screen(400.0, 200.0),
    );
    page.set_font_resource("ahem.ttf", AHEM.to_vec());
    page
}

fn painted(body: &str, css: &str) -> LiveryPaintList {
    page(body, css).frame(400, 200).expect("frame")
}

/// The colour and the place of every letter run, in the order they are painted.
fn runs(list: &LiveryPaintList) -> Vec<(ColorF, [f32; 2])> {
    let mut moved = vec![[0.0; 2]];
    let mut runs = Vec::new();
    for command in list.commands() {
        match command {
            PaintCmd::PushTransform(spec) => {
                moved.push([spec.transform.m41, spec.transform.m42]);
            },
            PaintCmd::PopTransform => {
                moved.pop();
            },
            PaintCmd::DrawText(run) => {
                let by = moved
                    .iter()
                    .fold([0.0; 2], |a, b| [a[0] + b[0], a[1] + b[1]]);
                let LayoutPoint { x, y, .. } = run.glyphs[0].point;
                runs.push((run.color, [x + by[0], y + by[1]]));
            },
            _ => {},
        }
    }
    runs
}

fn pictures(list: &LiveryPaintList) -> Vec<&ImageItem> {
    let commands = list.commands().iter();
    commands
        .filter_map(|command| match command {
            PaintCmd::DrawImage(item) => Some(item),
            _ => None,
        })
        .collect()
}

/// How dark a picture is at a point of the page, from 0 to 255.
fn shade_at(list: &LiveryPaintList, item: &ImageItem, x: f32, y: f32) -> u8 {
    let images = list.images();
    let image = images.iter().find(|image| image.key == item.image_key);
    let image = image.expect("a picture in the list");
    let area = item.placement.bounds;
    let column = (x - area.min.x) / area.width() * image.width as f32;
    let row = (y - area.min.y) / area.height() * image.height as f32;
    image.data[(row as usize * image.width as usize + column as usize) * 4 + 3]
}

#[test]
fn a_box_has_all_its_shadows_and_the_first_lies_on_top() {
    let css = "div { width: 40px; height: 40px; box-shadow: \
               1px 1px red, inset 2px 2px blue, 3px 3px 4px 5px blue, inset 4px 4px red }";
    let list = painted("<div></div>", css);
    let shadow = |command: &PaintCmd| match command {
        PaintCmd::DrawShadow(item) => Some((item.clip_mode, item.offset.x, item.color)),
        _ => None,
    };
    let drawn: Vec<_> = list.commands().iter().filter_map(shadow).collect();
    assert_eq!(
        drawn,
        [
            (BoxShadowClipMode::Outset, 3.0, BLUE),
            (BoxShadowClipMode::Outset, 1.0, RED),
            (BoxShadowClipMode::Inset, 4.0, RED),
            (BoxShadowClipMode::Inset, 2.0, BLUE),
        ]
    );
}

#[test]
fn rows_and_cells_have_shadows_unless_their_borders_collapse() {
    let table = "<table><tr><td></table>";
    let css = "table { border-spacing: 0 } td { width: 40px; height: 40px } \
               tr { box-shadow: 1px 1px red } td { box-shadow: 2px 2px blue }";
    let colors = |css: &str| -> Vec<_> {
        let shadow = |command: &PaintCmd| match command {
            PaintCmd::DrawShadow(item) => Some(item.color),
            _ => None,
        };
        let list = painted(table, css);
        list.commands().iter().filter_map(shadow).collect()
    };
    assert_eq!(colors(css), [RED, BLUE]);
    assert!(colors(&format!("{css} table {{ border-collapse: collapse }}")).is_empty());
}

#[test]
fn a_sharp_text_shadow_is_the_text_again_below_itself() {
    let list = painted("<p>XX", "p { text-shadow: 2px 3px red, 4px 0 blue }");
    let [below, above, text] = runs(&list)[..] else {
        panic!("three runs");
    };
    let [x, y] = text.1;
    assert_eq!(text.0, ColorF::BLACK);
    assert_eq!(below, (BLUE, [x + 4.0, y]));
    assert_eq!(above, (RED, [x + 2.0, y + 3.0]));
    assert!(pictures(&list).is_empty());
}

#[test]
fn a_shadow_is_inherited_and_takes_the_color_of_the_text_it_reaches() {
    let css = "body { text-shadow: 1px 0 } b { color: blue; font-weight: inherit } \
               i { font-style: normal; text-shadow: none }";
    let list = painted("<p>X<b>X</b><i>X</i>", css);
    let colors: Vec<_> = runs(&list).into_iter().map(|(color, _)| color).collect();
    let black = ColorF::BLACK;
    assert_eq!(colors, [black, black, BLUE, BLUE, black]);
}

#[test]
fn a_shadow_takes_the_lines_of_its_text_along() {
    let css = "p { text-decoration: underline; text-decoration-skip-ink: none; \
               text-shadow: 0 5px red }";
    let list = painted("<p>XX", css);
    let line = |command: &PaintCmd| match command {
        PaintCmd::DrawRect(rect) => Some(rect.color),
        _ => None,
    };
    let lines: Vec<_> = list.commands().iter().filter_map(line).collect();
    assert_eq!(lines, [RED, ColorF::BLACK]);
}

#[test]
fn text_that_cannot_be_seen_leaves_only_its_shadow() {
    let list = painted("<p>XX", "p { color: transparent; text-shadow: 2px 0 red }");
    let colors: Vec<_> = runs(&list).into_iter().map(|(color, _)| color).collect();
    assert_eq!(colors, [RED]);
    assert!(runs(&painted("<p>XX", "p { color: transparent }")).is_empty());
}

#[test]
fn a_blurred_text_shadow_is_a_soft_picture_of_the_text() {
    let css = "p { margin: 40px; text-shadow: 10px 0 8px red }";
    let list = painted("<p>XXXX", css);
    let [item] = pictures(&list)[..] else {
        panic!("one picture");
    };
    let at = |x, y| shade_at(&list, item, x, y);
    let middle = at(90.0, 50.0);
    assert!((240..=255).contains(&middle), "{middle}");
    let edge = at(50.0, 50.0);
    assert!((100..=150).contains(&edge), "{edge}");
    assert_eq!(at(39.0, 50.0), 0);
    let drawn = runs(&list);
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].0, ColorF::BLACK);
}

#[test]
fn the_same_text_keeps_its_blurred_picture() {
    let css = "p { text-shadow: 1px 1px 3px red }";
    let mut page = page("<p>XX<p>XX<p>XXX", css);
    let first = page.frame(400, 200).expect("frame");
    assert_eq!(pictures(&first).len(), 3);
    assert_eq!(first.images().len(), 2);
    let again = page.frame(401, 200).expect("frame");
    for (one, other) in first.images().iter().zip(again.images()) {
        assert!(std::sync::Arc::ptr_eq(&one.data, &other.data));
    }
}

#[test]
fn a_clear_shadow_and_the_text_of_a_control_draw_nothing_more() {
    let clear = painted(
        "<p>X",
        "p { text-shadow: 1px 1px transparent, 0 0 9px #0000 }",
    );
    assert_eq!((runs(&clear).len(), pictures(&clear).len()), (1, 0));
    let mut page = LiveryDocument::new(
        StaticDocument::parse("<!DOCTYPE html><p>text <button>text</button>"),
        StyleSet::page(&["body { text-shadow: 1px 1px red }"]),
        Device::screen(400.0, 200.0),
    );
    let list = page.frame(400, 200).expect("frame");
    let red = runs(&list)
        .iter()
        .filter(|(color, _)| *color == RED)
        .count();
    assert_eq!(red, 1);
}
