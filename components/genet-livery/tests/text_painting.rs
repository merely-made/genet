use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use paint_list_api::{ColorF, PaintCmd, PaintList};

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
const CSS: &str = "@font-face { font-family: a; src: url(a.ttf); }
    body { margin: 0; font: 10px/10px a; width: 60px; color: black }
    ul { margin: 0; padding: 0 0 0 40px }
    i { font-style: normal; position: relative } b { font-weight: normal }
    .red { color: red } .blue { color: blue } p { margin: 0 }
    .around::before { content: 'x'; color: blue } .around::after { content: 'y'; color: aqua }
    .lime { background: lime } .aqua { background: aqua }";

fn commands(body: &str) -> Vec<PaintCmd> {
    let dom = StaticDocument::parse(&format!("<!DOCTYPE html><html><body>{body}</body></html>"));
    let mut document =
        LiveryDocument::new(dom, StyleSet::page(&[CSS]), Device::screen(400.0, 300.0));
    document.set_font_resource("a.ttf", AHEM.to_vec());
    document.frame(400, 300).unwrap().commands().to_vec()
}

fn name(color: ColorF) -> Option<&'static str> {
    match [color.r, color.g, color.b] {
        [0.0, 0.0, 0.0] => Some("black"),
        [1.0, 0.0, 0.0] => Some("red"),
        [0.0, 0.0, 1.0] => Some("blue"),
        [0.0, 1.0, 0.0] => Some("lime"),
        [0.0, 1.0, 1.0] => Some("aqua"),
        _ => None,
    }
}

fn painted(body: &str) -> String {
    let painted = commands(body)
        .into_iter()
        .filter_map(|command| match command {
            PaintCmd::DrawRect(rect) => name(rect.color).map(str::to_owned),
            PaintCmd::DrawText(run) => {
                let x = run.glyphs.first()?.point.x;
                name(run.color).map(|color| format!("{color}@{x}"))
            },
            _ => None,
        })
        .collect::<Vec<_>>();
    painted.join(" ")
}

#[test]
fn a_block_inside_a_positioned_inline_element_is_painted() {
    assert_eq!(
        painted("a<i class=red>b<div class=blue>c</div>d</i>"),
        "black@0 red@10 blue@0 red@0"
    );
    assert_eq!(
        painted("a<i class=red>b<span class=blue style='display: inline-block'>c</span></i>"),
        "black@0 red@10 blue@20"
    );
}

#[test]
fn an_inside_marker_is_painted_without_the_text_that_follows() {
    assert_eq!(
        painted("<ul><li style=\"list-style: 'x' inside\">a<b class='lime red'>b</b></ul>"),
        "black@40 lime black@50 red@60"
    );
}

#[test]
fn generated_text_is_painted_around_the_children() {
    assert_eq!(
        painted("<p class=around><b class='lime red'>b</b></p>"),
        "blue@0 lime red@10 aqua@20"
    );
    assert_eq!(
        painted("<div class=around><div class='lime red'>b</div></div>"),
        "blue@0 lime red@0 aqua@0"
    );
}

#[test]
fn text_of_later_lines_waits_for_the_backgrounds_before_it() {
    assert_eq!(
        painted("<b class='lime red'>aa</b> <b class='aqua blue'>bbbbbb cc</b> d"),
        "lime red@0 aqua aqua blue@0 blue@0 black@20"
    );
}

#[test]
fn a_positioned_inline_element_paints_its_own_text_last() {
    assert_eq!(
        painted("a<i class=red>b<i class=blue>c</i>d</i>e"),
        "black@0 black@40 red@10 red@30 blue@20"
    );
}

#[test]
fn every_text_of_a_long_paragraph_is_painted_once() {
    let words = "<b class=red>a</b> <i class=blue>b</i> ".repeat(200);
    let runs = commands(&words)
        .into_iter()
        .filter_map(|command| match command {
            PaintCmd::DrawText(run) => name(run.color).filter(|color| *color != "black"),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(runs.len(), 400);
    assert_eq!(runs.iter().filter(|color| **color == "red").count(), 200);
}

#[test]
fn shifts_of_nested_elements_add_up_for_their_text() {
    let place = |body| {
        let runs = commands(body);
        runs.into_iter()
            .filter_map(|command| match command {
                PaintCmd::DrawText(run) if name(run.color) == Some("blue") => {
                    Some([run.glyphs[0].point.x, run.glyphs[0].point.y])
                },
                _ => None,
            })
            .next()
            .unwrap()
    };
    let [x, y] = place("a<i>b<i class=blue>c</i></i>");
    let moved = place(
        "a<i style='left: 5px; top: 3px'>b<i class=blue style='left: 2px; top: -1px'>c</i></i>",
    );
    assert_eq!(moved, [x + 7.0, y + 2.0]);
}
