//! What form controls show by themselves, and how large that makes them.

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::LayoutDom;
use paint_list_api::{PaintCmd, PaintList};

type Page = LiveryDocument<ScriptedDom>;

fn page(body: &str, css: &str) -> Page {
    let html = format!("<!doctype html><html><body>{body}</body></html>");
    let dom = ScriptedDom::from_serialized_document(&html);
    let base = "body { margin: 0; font: 20px/30px monospace; }
        input, button, select { font: inherit; padding: 5px; border: 1px solid; margin: 0; }";
    let sheet = StyleSet::page(&[base, css]);
    let mut page = LiveryDocument::new(dom, sheet, Device::screen(400.0, 300.0));
    page.frame(400, 300).unwrap();
    page
}

fn control(page: &Page) -> <ScriptedDom as LayoutDom>::NodeId {
    let dom = page.dom();
    let mut open = vec![dom.document()];
    while let Some(id) = open.pop() {
        let is_control = |name: &str| matches!(name, "input" | "button" | "select" | "textarea");
        if dom
            .element_name(id)
            .is_some_and(|name| is_control(&name.local))
        {
            return id;
        }
        open.extend(dom.dom_children(id));
    }
    panic!("no control");
}

/// The width and height of a control, how far from its left edge its text begins and ends, and
/// how many letters it has.
fn shape(body: &str, css: &str) -> (f32, f32, f32, f32, usize) {
    let mut page = page(body, css);
    let id = control(&page);
    let area = page.retained_layout().unwrap().get(id).unwrap().clone();
    let glyphs: Vec<f32> = (page.frame(400, 300).unwrap().commands().iter())
        .filter_map(|command| match command {
            PaintCmd::DrawText(run) => Some(run.glyphs.iter().map(|glyph| glyph.point.x)),
            _ => None,
        })
        .flatten()
        .collect();
    let from = glyphs.iter().copied().fold(f32::MAX, f32::min) - area.x;
    let to = glyphs.iter().copied().fold(f32::MIN, f32::max) - area.x;
    (area.width, area.height, from, to, glyphs.len())
}

#[test]
fn a_text_area_wraps_unless_its_style_says_no() {
    let field = "<textarea cols=5 rows=3>one two three</textarea>";
    let bare = "textarea { font: inherit; padding: 0; border: 0 }";
    let (width, _, _, wrapped, _) = shape(field, bare);
    let (.., straight, letters) =
        shape(field, &format!("{bare} textarea {{ white-space: nowrap }}"));
    assert!(wrapped < width);
    assert!(straight > width * 2.0);
    assert!(letters >= 11);
    let off = field.replace("cols", "wrap=off cols");
    assert_eq!(shape(&off, bare).3, straight);
}

#[test]
fn a_select_that_contains_its_size_ignores_its_options() {
    let long = "<select><option>a rather long option</option></select>";
    let (free, ..) = shape(long, "");
    let (contained, height, ..) = shape(long, "select { contain: size }");
    let (empty, empty_height, ..) = shape("<select></select>", "");
    assert!(free > contained);
    assert_eq!((contained, height), (empty, empty_height));
}

#[test]
fn a_drop_down_keeps_room_for_its_longest_option_and_its_arrow() {
    let list = "<select><option>m</option><option>mmmmm</option></select>";
    let (automatic, height, ..) = shape(list, "");
    for keyword in ["max-content", "min-content", "fit-content"] {
        let sized = format!("select {{ width: {keyword}; height: {keyword} }}");
        assert_eq!(shape(list, &sized).0, automatic, "{keyword}");
        assert_eq!(shape(list, &sized).1, height, "{keyword}");
        let limited = format!("select {{ width: 5px; min-width: {keyword} }}");
        assert_eq!(shape(list, &limited).0, automatic, "{keyword}");
    }
}

fn letter() -> f32 {
    let (.., from, to, count) = shape("<button>mmmmm</button>", "");
    (to - from) / (count - 1) as f32
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0
}

#[test]
fn a_button_is_as_wide_as_its_label() {
    let letter = letter();
    for body in [
        "<button>abcdef</button>",
        "<input type=submit value=abcdef>",
        "<input type=submit>",
        "<input type=button value=abcdef>",
    ] {
        let (width, height, from, _, count) = shape(body, "");
        assert_eq!(count, 6, "{body}");
        assert!(near(width, 6.0 * letter + 12.0), "{body}: {width}");
        assert!(near(height, 42.0), "{body}: {height}");
        assert!(near(from, 6.0), "{body}: {from}");
    }
    let (_, _, from, to, _) = shape("<button>ab</button>", "button { width: 200px; }");
    assert!(near(from, 100.0 - letter) && near(to, 100.0), "{from} {to}");
}

#[test]
fn a_drop_down_shows_its_chosen_option_and_has_room_for_every_other() {
    let letter = letter();
    let body = "<select><option>ab<option selected>c d<option>efghij</select>";
    let (width, height, from, _, count) = shape(body, "select { appearance: none; }");
    assert_eq!(count, 3);
    assert!(near(width, 6.0 * letter + 12.0), "{width}");
    assert!(near(height, 42.0), "{height}");
    assert!(near(from, 6.0), "{from}");
    assert_eq!(shape("<select disabled><option>ab</select>", "").4, 2);
    assert_eq!(
        shape("<select><option disabled>ab<option>cde</select>", "").4,
        3
    );
    let (arrowed, ..) = shape(body, "");
    assert!(near(arrowed, width + 14.0), "{arrowed}");
}

#[test]
fn a_date_and_a_file_say_what_is_chosen() {
    assert_eq!(shape("<input type=date value=2026-12-25>", "").4, 10);
    assert_eq!(shape("<input type=month>", "").4, 7);
    assert!(shape("<input type=file>", "").4 > 10);
}

#[test]
fn an_empty_text_area_shows_its_placeholder() {
    assert_eq!(shape("<textarea placeholder=abc></textarea>", "").4, 3);
}

#[test]
fn a_text_area_has_its_rows_and_columns_with_or_without_text() {
    let css = "textarea { font: 20px/30px monospace; border: 0; padding: 0; }";
    for body in [
        "<textarea cols=10 rows=3></textarea>",
        "<textarea cols=10 rows=3>ab</textarea>",
    ] {
        let (width, height, ..) = shape(body, css);
        assert!(near(width, 100.0) && near(height, 90.0), "{width} {height}");
    }
}

/// The width and height of a control in a container of 200 by 100.
fn inside(container: &str, body: &str) -> (f32, f32) {
    let css = "div { width: 200px; height: 100px; font: 20px/30px monospace; }
        input, button, select, textarea { margin: 0; padding: 0; border: 0; font: inherit; }";
    let body = format!("<div style='{container}'>{body}</div>");
    let (width, height, ..) = shape(&body, css);
    (width.round(), height.round())
}

#[test]
fn flex_and_grid_containers_stretch_every_control() {
    for body in [
        "<input>",
        "<input type=checkbox>",
        "<input type=radio>",
        "<input type=range>",
        "<textarea></textarea>",
        "<select><option>a</select>",
        "<button>a</button>",
    ] {
        assert_eq!(inside("display: grid", body), (200.0, 100.0), "{body}");
        let (width, _) = inside("display: flex; flex-direction: column", body);
        assert_eq!(width, 200.0, "{body}");
        let (_, height) = inside("display: flex", body);
        assert_eq!(height, 100.0, "{body}");
    }
}

#[test]
fn a_control_with_a_percentage_can_become_smaller_than_it_is() {
    let row = |body: &str| {
        let wall = "<b style='flex: 0 0 140px'></b>";
        inside("display: flex", &format!("{wall}{body}")).0
    };
    for body in ["<input", "<input type=range", "<textarea", "<select"] {
        assert_eq!(row(&format!("{body} style='width: 100%'>")), 60.0, "{body}");
    }
    assert_eq!(row("<input style='width: calc(100% + 70px)'>"), 70.0);
    let button = row("<input type=button value=abcdefgh style='width: 100%'>");
    assert!(near(button, 8.0 * letter()), "{button}");
}

#[test]
fn a_control_that_is_not_stretched_keeps_its_own_size() {
    for container in [
        "",
        "display: flex; align-items: start",
        "display: grid; place-items: start",
    ] {
        for (body, size) in [
            ("<input size=8>", (80.0, 30.0)),
            ("<input type=checkbox>", (13.0, 13.0)),
            ("<input type=range>", (129.0, 16.0)),
            ("<input type=range style=display:block>", (129.0, 16.0)),
            (
                "<input type=range style='height:50%;min-height:0'>",
                (129.0, 50.0),
            ),
        ] {
            assert_eq!(inside(container, body), size, "{body} in {container}");
        }
    }
    let sideways = "<input type=range style='writing-mode: vertical-lr'>";
    assert_eq!(inside("", sideways), (16.0, 129.0));
    let contained = "<input type=checkbox style='contain: size'>";
    assert_eq!(inside("", contained), (0.0, 0.0));
}

#[test]
fn a_control_between_two_edges_fills_the_space_between_them() {
    let placed = |control: &str, edges: &str| {
        let style = format!("position: absolute; {edges}");
        let body = control.replacen('>', &format!(" style='{style}'>"), 1);
        inside("position: relative; height: 100px", &body)
    };
    for control in [
        "<input size=8>",
        "<select></select>",
        "<textarea></textarea>",
        "<button>ab</button>",
        "<input type=submit>",
        "<input type=range>",
        "<input type=checkbox>",
    ] {
        assert_eq!(placed(control, "inset: 10px").1, 80.0, "{control}");
        assert_eq!(
            placed(control, "left: 0; right: 40px").0,
            160.0,
            "{control}"
        );
    }
    let one_axis = placed("<input size=8>", "left: 0; right: 0");
    assert_eq!(one_axis, (200.0, 30.0));
}

#[test]
fn a_colour_well_keeps_the_size_of_its_style_sheet() {
    let well = "<input type=color>";
    for container in ["display: grid", "display: flex", "position: relative"] {
        assert_eq!(inside(container, well), (50.0, 27.0), "{container}");
    }
    let automatic = "<input type=color style='width: auto; height: auto'>";
    assert_eq!(inside("display: grid", automatic), (200.0, 100.0));
}

#[test]
fn a_control_stays_whole_whatever_its_display() {
    let shown = |name: &str, display: &str| {
        let css = format!("{name} {{ box-sizing: border-box; width: 90px; display: {display} }}");
        let page = page(&format!("<{name}></{name}>"), &css);
        let id = control(&page);
        let area = page.retained_layout().unwrap().get(id).cloned();
        (
            area.map(|area| area.width),
            page.computed_style(id, "display"),
        )
    };
    let parts = [
        "table",
        "inline-table",
        "table-row",
        "table-cell",
        "table-column",
        "inline",
    ];
    for name in ["input", "button", "select", "textarea"] {
        for display in parts {
            let expected = (Some(90.0), Some(display.to_owned()));
            assert_eq!(shown(name, display), expected, "{name} {display}");
        }
    }
    assert_eq!(shown("input", "contents"), (None, Some("none".to_owned())));
    assert_eq!(shown("button", "contents").1.as_deref(), Some("contents"));
}

#[test]
fn generated_text_alone_fills_an_inline_block() {
    let css = "button::after { content: 'cd'; }";
    let (width, height, from, _, count) = shape("<button></button>", css);
    assert_eq!(count, 2);
    assert!(near(width, 2.0 * letter() + 12.0), "{width}");
    assert!(near(height, 42.0) && near(from, 6.0), "{height} {from}");
}
