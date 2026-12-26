//! Several shadows on one box, and the shadows of text.

use genet_livery::{Device, LiveryDocument, LiveryPaintList, StyleSet};
use genet_static_dom::StaticDocument;
use paint_list_api::{
    BoxShadowClipMode, ClipKind, ColorF, ImageItem, LayoutPoint, LayoutRect, PaintCmd, PaintList,
};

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

/// The clips and the corners of the shadows drawn inside them.
fn pieces(list: &LiveryPaintList) -> Vec<([f32; 4], f32)> {
    let mut clip = [0.0; 4];
    let mut pieces = Vec::new();
    for command in list.commands() {
        match command {
            PaintCmd::PushClip(spec) => {
                if let ClipKind::Rect(LayoutRect { min, max }) = spec.kind {
                    clip = [min.x, min.y, max.x, max.y];
                }
            },
            PaintCmd::DrawShadow(shadow) => {
                pieces.push((clip, shadow.border_radius.top_left.width))
            },
            _ => {},
        }
    }
    pieces
}

#[test]
fn a_blurred_shadow_is_drawn_apart_for_each_kind_of_corner() {
    let shadows = |radius: &str| {
        let css = format!(
            "div {{ width: 100px; height: 80px; margin: 20px; border-radius: {radius}; \
             box-shadow: 0 2px 8px red }}"
        );
        pieces(&painted("<div></div>", &css))
    };
    assert_eq!(shadows("10px"), [([0.0; 4], 10.0)]);
    let halves = shadows("10px 10px 0 0");
    assert_eq!(
        halves.iter().map(|half| half.1).collect::<Vec<_>>(),
        [10.0, 0.0]
    );
    assert_eq!(halves[0].0[3], halves[1].0[1]);
    let sides = shadows("0 10px 10px 0");
    assert_eq!(
        sides.iter().map(|side| side.1).collect::<Vec<_>>(),
        [0.0, 10.0]
    );
    assert_eq!(sides[0].0[2], sides[1].0[0]);
    let quarters = shadows("1px 2px 3px 4px");
    let radii: Vec<_> = quarters.iter().map(|quarter| quarter.1).collect();
    assert_eq!(radii, [1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn a_shadow_with_corners_that_reach_one_another_is_a_picture() {
    let css = "div { width: 60px; height: 40px; margin: 20px; border-radius: 50%; \
               box-shadow: 0 3px 8px red } .in { box-shadow: inset 0 3px 8px red }";
    let list = painted("<div></div><div></div><div class=in></div>", css);
    assert_eq!(pictures(&list).len(), 3);
    assert_eq!(list.images().len(), 2);
    let alpha = |picture: usize, x: f32, y: f32| {
        let item = pictures(&list)[picture];
        let resources = list.images();
        let image = resources.iter().find(|one| one.key == item.image_key);
        let image = image.expect("its resource");
        let LayoutRect { min, max } = item.placement.bounds;
        let across = (x - min.x) / (max.x - min.x) * image.width as f32;
        let down = (y - min.y) / (max.y - min.y) * image.height as f32;
        image.data[(down as usize * image.width as usize + across as usize) * 4 + 3]
    };
    assert!(alpha(0, 50.0, 43.0) > 250);
    assert!((90..=150).contains(&alpha(0, 50.0, 63.0)));
    assert!(
        alpha(0, 21.0, 23.0) < 12,
        "nothing in the corner of the box"
    );
    let middle = 160.0;
    assert!(alpha(2, 50.0, middle) < 5);
    assert!(alpha(2, 50.0, middle - 18.0) > 128);
    assert!(alpha(2, 50.0, middle + 15.0) < 128);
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
