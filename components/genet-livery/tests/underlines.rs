//! How underlines make room for letters, and where they lie.

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use paint_list_api::{ColorF, PaintCmd, PaintList};

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
const RED: ColorF = ColorF::new(1.0, 0.0, 0.0, 1.0);

/// From, to, top and bottom of every red line under `text`, which is set in squares of 20 pixels.
fn lines(tag: &str, text: &str, css: &str) -> Vec<[f32; 4]> {
    let sheet = format!(
        "@font-face {{ font-family: Ahem; src: url(ahem.ttf) }} \
         html, body, p {{ margin: 0; font: 20px/20px Ahem; }} \
         p {{ text-decoration: underline red; {css} }}"
    );
    let mut page = LiveryDocument::new(
        StaticDocument::parse(&format!("<!DOCTYPE html><html{tag}><p>{text}</p></html>")),
        StyleSet::cambium(&[&sheet]),
        Device::screen(400.0, 200.0),
    );
    page.set_font_resource("ahem.ttf", AHEM.to_vec());
    let list = page.frame(400, 200).expect("frame");
    let bounds = |command: &PaintCmd| match command {
        PaintCmd::DrawRect(rect) if rect.color == RED => Some(rect.placement.bounds),
        PaintCmd::DrawStroke(line) if line.color == RED => Some(line.placement.bounds),
        _ => None,
    };
    (list.commands().iter().filter_map(bounds))
        .map(|area| [area.min.x, area.max.x, area.min.y, area.max.y])
        .collect()
}

#[test]
fn a_line_keeps_its_own_thickness_away_from_letters_that_reach_into_it() {
    for (css, expected) in [
        (
            "text-underline-offset: -6px",
            vec![[42.0, 58.0, 10.0, 12.0]],
        ),
        (
            "text-underline-offset: -6px; text-decoration-skip-ink: none",
            vec![[0.0, 80.0, 10.0, 12.0]],
        ),
        ("text-underline-offset: 4px", vec![[0.0, 80.0, 20.0, 22.0]]),
        (
            "text-decoration-line: overline",
            vec![[0.0, 80.0, -2.0, 0.0]],
        ),
        (
            "text-decoration-line: line-through",
            vec![[0.0, 80.0, 10.0, 12.0]],
        ),
        (
            "text-underline-offset: -6px; text-decoration-style: double",
            vec![[42.0, 58.0, 10.0, 12.0], [42.0, 58.0, 13.0, 15.0]],
        ),
        (
            "text-underline-offset: -6px; text-decoration-style: dashed",
            vec![[42.0, 58.0, 10.0, 12.0]],
        ),
    ] {
        assert_eq!(lines("", "XXpX", css), expected, "{css}");
    }
    assert!(lines("", "XXXX", "").is_empty());
    let thick = "text-decoration-thickness: 16px; text-underline-offset: 0";
    assert_eq!(lines("", "XÉÉX", thick), [[33.0, 47.0, 16.0, 32.0]]);
}

#[test]
fn the_box_that_asks_for_a_line_says_whether_it_skips() {
    let text = "X<span style='text-decoration-skip-ink: all'>X</span>";
    let css = "text-decoration-skip-ink: none";
    let drawn = lines("", text, css);
    assert_eq!((drawn[0][0], drawn[drawn.len() - 1][1]), (0.0, 40.0));
}

#[test]
fn a_position_moves_the_line_to_the_edge_or_where_the_font_says() {
    let top = |css: &str| lines("", "ÉÉ", css)[0][2];
    assert_eq!(top(""), 17.0);
    assert_eq!(top("text-underline-position: under"), 20.0);
    assert_eq!(top("text-underline-position: from-font"), 19.0);
    assert_eq!(top("text-underline-position: left"), 17.0);
    let low = "text-underline-position: under; text-underline-offset: 3px";
    assert_eq!(top(low), 23.0);
}

#[test]
fn vertical_text_has_its_line_on_the_side_its_language_expects() {
    let top = |tag: &str, css: &str| {
        let css = format!("writing-mode: vertical-rl; {css}");
        lines(tag, "ÉÉ", &css)[0][2]
    };
    let (left, right) = (top("", ""), top(" lang=ja", ""));
    assert!(right < left);
    for (tag, position, expected) in [
        ("", "right", right),
        (" lang=en", "left", left),
        (" lang=ja", "under left", left),
        (" lang=zh-Hant", "auto", left),
        (" lang=ko-KR", "auto", right),
    ] {
        let css = format!("text-underline-position: {position}");
        assert_eq!(top(tag, &css), expected, "{tag} {position}");
    }
    let over = "text-decoration-line: overline";
    assert_eq!(top(" lang=ja", over), left);
    assert_eq!(top("", over), right);
}

#[test]
fn an_inset_moves_the_ends_of_a_line() {
    let ends = |tag: &str, text: &str, css: &str| {
        let drawn = lines(tag, text, css);
        let ends = drawn.iter().map(|line| [line[0], line[1]]);
        ends.collect::<Vec<_>>()
    };
    let narrow = "width: 60px; text-decoration-inset: 5px -10px";
    let clone = "width: 60px; text-decoration-inset: 5px; box-decoration-break: clone";
    let rtl = "direction: rtl; width: 100px; text-decoration-inset: 5px -10px";
    for (text, css, expected) in [
        ("ÉÉ", "text-decoration-inset: 0", vec![[0.0, 40.0]]),
        ("ÉÉ", "text-decoration-inset: 5px", vec![[5.0, 35.0]]),
        (
            "ÉÉ",
            "text-decoration-inset: -0.5em 1em",
            vec![[-10.0, 20.0]],
        ),
        (
            "ÉÉ",
            "text-decoration-inset: 50px -60px",
            vec![[50.0, 100.0]],
        ),
        ("ÉÉ", "text-decoration-inset: 20px", vec![]),
        ("ÉÉ", "text-decoration-inset: auto", vec![[2.0, 38.0]]),
        (
            "ÉÉ ÉÉÉ ÉÉ",
            narrow,
            vec![[5.0, 40.0], [0.0, 60.0], [0.0, 50.0]],
        ),
        ("ÉÉ ÉÉÉ", clone, vec![[5.0, 35.0], [5.0, 55.0]]),
        ("ÉÉ", rtl, vec![[50.0, 95.0]]),
    ] {
        assert_eq!(ends("", text, css), expected, "{text} {css}");
    }
    let inner = "É<b style='text-decoration-skip-ink: all'>É</b><i>É</i>";
    let css = "text-decoration-inset: 25px -5px";
    assert_eq!(ends("", inner, css), [[25.0, 40.0], [40.0, 65.0]]);
    let boxes = "ÉÉ<u style='text-decoration: underline red; text-decoration-inset: 5px'>ÉÉ</u>";
    assert_eq!(ends("", boxes, "text-decoration: none"), [[45.0, 75.0]]);
}
