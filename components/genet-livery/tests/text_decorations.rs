//! Where `text-decoration` draws its lines, and what a changed line costs.

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use paint_list_api::{ColorF, PaintCmd, PaintList, PathCommand};

type Page = LiveryDocument<StaticDocument>;

const RED: ColorF = ColorF::new(1.0, 0.0, 0.0, 1.0);
const BLUE: ColorF = ColorF::new(0.0, 0.0, 1.0, 1.0);

fn page_of(html: &str, css: &str) -> Page {
    let base = "html, body, p { margin: 0; font: 20px/40px monospace; }";
    LiveryDocument::new(
        StaticDocument::parse(html),
        StyleSet::cambium(&[base, css]),
        Device::screen(400.0, 200.0),
    )
}

fn page(body: &str, css: &str) -> Page {
    page_of(
        &format!("<!doctype html><html><body>{body}</body></html>"),
        css,
    )
}

fn painted(page: &mut Page) -> Vec<PaintCmd> {
    page.frame(400, 200).unwrap().commands().to_vec()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    from: f32,
    to: f32,
    top: f32,
    thick: f32,
}

fn lines_in(commands: &[PaintCmd], color: ColorF) -> Vec<Line> {
    commands
        .iter()
        .filter_map(|command| match command {
            PaintCmd::DrawRect(rect) if rect.color == color => Some(rect.placement.bounds),
            _ => None,
        })
        .map(|bounds| Line {
            from: bounds.min.x,
            to: bounds.max.x,
            top: bounds.min.y,
            thick: bounds.max.y - bounds.min.y,
        })
        .collect()
}

fn red_lines(body: &str, css: &str) -> Vec<Line> {
    lines_in(&painted(&mut page(body, css)), RED)
}

fn letter() -> f32 {
    let [line] = red_lines("<p>mmmmmmmmmm</p>", "p { text-decoration: underline red; }")[..] else {
        panic!("one line under one run");
    };
    (line.to - line.from) / 10.0
}

fn covers(lines: &[Line], letters: std::ops::Range<usize>) -> bool {
    let letter = letter();
    let from = lines.iter().map(|line| line.from).fold(f32::MAX, f32::min);
    let to = lines.iter().map(|line| line.to).fold(f32::MIN, f32::max);
    (from - letter * letters.start as f32).abs() <= 1.0
        && (to - letter * letters.end as f32).abs() <= 1.0
}

#[test]
fn a_line_runs_under_everything_inside_the_box_that_asks() {
    let lines = red_lines(
        "<p>one <b>two</b> <span>thr</span></p>",
        "p { text-decoration: underline red; } span { font-size: 40px; vertical-align: 5px; }",
    );
    assert!(lines.len() >= 3);
    assert!(
        lines
            .iter()
            .all(|line| line.thick == 2.0 && line.top == lines[0].top)
    );
    let mut ends = lines.clone();
    ends.sort_by(|one, other| one.from.total_cmp(&other.from));
    assert_eq!(ends[0].from, 0.0);
    assert!(ends.windows(2).all(|pair| pair[0].to == pair[1].from));
}

#[test]
fn lines_lie_under_the_letters_and_a_line_through_lies_on_them() {
    let commands = painted(&mut page(
        "<p>word</p>",
        "p { text-decoration: underline overline line-through red; }",
    ));
    let text = commands
        .iter()
        .position(|command| matches!(command, PaintCmd::DrawText(_)))
        .unwrap();
    let (below, above) = commands.split_at(text);
    let [under, over] = lines_in(below, RED)[..] else {
        panic!("two lines below the letters");
    };
    let [through] = lines_in(above, RED)[..] else {
        panic!("one line on the letters");
    };
    assert!(over.top < through.top && through.top < under.top);
}

#[test]
fn boxes_of_their_own_take_no_lines_from_outside() {
    for css in [
        "span { display: inline-block; }",
        "span { float: right; }",
        "span { position: absolute; }",
    ] {
        let css = format!("p {{ text-decoration: underline red; }} {css}");
        let lines = red_lines("<p>one<span>two</span></p>", &css);
        assert!(covers(&lines, 0..3), "{css}: {lines:?}");
    }
    let lines = red_lines(
        "<div><span>two</span></div>",
        "div { display: flex; text-decoration: underline red; } span { display: inline-block; }",
    );
    assert!(covers(&lines, 0..3), "{lines:?}");
}

#[test]
fn a_box_that_is_not_there_draws_nothing_but_hands_lines_on() {
    let handed = "p { text-decoration: underline red; } span { display: contents; }";
    assert!(covers(
        &red_lines("<p>one<span>two</span></p>", handed),
        0..6
    ));
    let own = "span { display: contents; text-decoration: underline red; }";
    assert!(red_lines("<p>one<span>two</span></p>", own).is_empty());
}

#[test]
fn hidden_text_and_spaces_at_the_ends_of_a_line_get_no_line() {
    let hidden = "p { text-decoration: underline red; } span { visibility: hidden; }";
    assert!(covers(
        &red_lines("<p>one<span>two</span></p>", hidden),
        0..3
    ));
    let spaces = "p { text-decoration: underline red; white-space: pre; }";
    assert!(covers(&red_lines("<p>  one two  </p>", spaces), 2..9));
}

#[test]
fn a_line_has_the_colour_of_the_box_that_asks() {
    let commands = painted(&mut page(
        "<p>one<span>two</span></p>",
        "p { color: red; text-decoration: underline; } span { color: blue; }",
    ));
    assert!(covers(&lines_in(&commands, RED), 0..6));
    assert!(lines_in(&commands, BLUE).is_empty());
}

#[test]
fn thickness_and_distance_follow_their_properties() {
    let css = |more: &str| format!("p {{ text-decoration: underline red; {more} }}");
    let plain = red_lines("<p>word</p>", &css(""))[0];
    let thick = red_lines("<p>word</p>", &css("text-decoration-thickness: 5.9px;"))[0];
    assert_eq!((plain.thick, thick.thick), (2.0, 5.0));
    let part = red_lines("<p>word</p>", &css("text-decoration-thickness: 20%;"))[0];
    assert_eq!(part.thick, 4.0);
    let hair = red_lines("<p>word</p>", &css("text-decoration-thickness: 0;"))[0];
    assert_eq!(hair.thick, 1.0);
    let near = red_lines("<p>word</p>", &css("text-underline-offset: 0;"))[0];
    let far = red_lines("<p>word</p>", &css("text-underline-offset: 7px;"))[0];
    assert_eq!(far.top - near.top, 7.0);
    assert!(plain.top > near.top);
}

#[test]
fn a_line_is_as_thick_as_the_text_around_it_asks() {
    let css = "div { font-size: 80px; text-decoration: underline red; } p { font-size: 20px; }";
    assert_eq!(red_lines("<div><p>word</p></div>", css)[0].thick, 2.0);
    let css = "p { text-decoration: underline red; } span { font-size: 60px; }";
    assert_eq!(red_lines("<p><span>word</span></p>", css)[0].thick, 2.0);
}

#[test]
fn every_kind_of_line_is_drawn_its_own_way() {
    let double = red_lines(
        "<p>word</p>",
        "p { text-decoration: underline double red; }",
    );
    assert_eq!(double.len(), 2);
    assert_eq!(double[1].top - double[0].top, double[0].thick + 1.0);

    for (kind, dashed, waved) in [
        ("dotted", true, false),
        ("dashed", true, false),
        ("wavy", false, true),
    ] {
        let css = format!("p {{ text-decoration: underline {kind} red; }}");
        let commands = painted(&mut page("<p>word</p>", &css));
        let strokes: Vec<_> = commands
            .iter()
            .filter_map(|command| match command {
                PaintCmd::DrawStroke(stroke) if stroke.color == RED => Some(stroke),
                _ => None,
            })
            .collect();
        let [stroke] = strokes[..] else {
            panic!("one stroke for {kind}");
        };
        assert_eq!(stroke.dash.is_some(), dashed, "{kind}");
        let curves = (stroke.path.commands.iter())
            .any(|command| matches!(command, PathCommand::CurveTo { .. }));
        assert_eq!(curves, waved, "{kind}");
        let clips = commands
            .iter()
            .filter(|command| matches!(command, PaintCmd::PushClip(_)));
        let ends = commands
            .iter()
            .filter(|command| matches!(command, PaintCmd::PopClip));
        assert_eq!(clips.count(), ends.count());
    }
}

#[test]
fn generated_text_takes_the_lines_of_its_element_and_its_own() {
    let inside = "p { text-decoration: underline red; } p::before { content: 'ab'; }";
    assert!(covers(&red_lines("<p>one</p>", inside), 0..5));
    let own = "p::before { content: 'ab'; text-decoration: underline red; }";
    assert!(covers(&red_lines("<p>one</p>", own), 0..2));
}

#[test]
fn a_table_in_an_old_page_takes_no_lines() {
    let body = "<div>one<table><tr><td>two</td></tr></table></div>";
    let css = "div { text-decoration: underline red; }";
    let count = |html: String| {
        let commands = painted(&mut page_of(&html, css));
        lines_in(&commands, RED).len()
    };
    assert_eq!(count(format!("<!doctype html><body>{body}</body>")), 2);
    assert_eq!(count(format!("<body>{body}</body>")), 1);
}

#[test]
fn lines_turn_with_vertical_text() {
    let css = "p { writing-mode: vertical-rl; text-decoration: underline red; }";
    let commands = painted(&mut page("<p>word</p>", css));
    let line = commands
        .iter()
        .position(|command| matches!(command, PaintCmd::DrawRect(rect) if rect.color == RED))
        .unwrap();
    let turned = commands[..line]
        .iter()
        .fold(0, |depth, command| match command {
            PaintCmd::PushTransform(_) => depth + 1,
            PaintCmd::PopTransform => depth - 1,
            _ => depth,
        });
    assert_eq!(turned, 1);
}

#[test]
fn a_new_colour_or_line_is_painted_without_laying_out_again() {
    let mut page = page(
        "<p>one <a class='link'>two</a></p>",
        "a:hover { color: red; text-decoration: underline; }",
    );
    let link = page
        .dom()
        .first_with_class(page.dom().document(), "link")
        .unwrap();
    assert!(lines_in(&painted(&mut page), RED).is_empty());
    let laid_out = page.layout_generation();
    assert!(page.set_pointer(Some(link), None));
    let commands = painted(&mut page);
    assert_eq!(lines_in(&commands, RED).len(), 1);
    assert!(
        commands
            .iter()
            .any(|command| { matches!(command, PaintCmd::DrawText(run) if run.color == RED) })
    );
    assert_eq!(page.layout_generation(), laid_out);
}
