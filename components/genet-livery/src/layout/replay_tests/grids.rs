use super::*;

const TRACKS: &str = "display: grid; grid-template-columns: [a] 60px [b] 1fr [c]; gap: 2px 5px";

pub(super) fn page(rows: usize, row_html: impl Fn(usize) -> String) -> Page {
    let rows = (0..rows).map(row_html).collect::<String>();
    Page::new(&format!(
        "<html><body><div id=head>title</div><div id=body><div id=rows>{rows}</div></div><div id=foot>foot</div></body></html>"
    ))
}

fn grid_row(index: usize) -> String {
    match index % 4 {
        0 => format!("<div class=row id=r{index}>row {index} <span>one two</span></div>"),
        1 => format!(
            "<div class=\"row holds\" id=r{index} style=\"{TRACKS}\"><div>row {index}</div>\
             <div style=\"display: grid; grid-template-columns: repeat(3, minmax(10px, auto))\">\
             <i id=n{index}>one</i><i>end</i><i>three</i></div>\
             <div class=badge style=\"grid-column: b / c\"></div></div>"
        ),
        2 => format!(
            "<div class=row id=r{index}><div style=\"{TRACKS}; direction: rtl\"><p>row {index}</p>\
             <p id=n{index}>end</p></div><p>second line</p></div>"
        ),
        _ => format!(
            "<div class=row id=r{index}>row {index} \
             <span style=\"display: inline-grid; grid-template-columns: 20px 30px\">\
             <b id=n{index}>x</b><b>y</b></span></div>"
        ),
    }
}

#[test]
fn grids_away_from_a_change_keep_their_tracks() {
    let mut page = page(100, grid_row);
    for row in [0, 40, 41, 42, 43] {
        let id = format!("r{row}");
        page.holds(30, |dom| set_text(dom, &id, "abcde "));
        page.holds(30, |dom| {
            set_text(dom, &id, "a longer line that wraps onto a second one ")
        });
    }
    page.holds(30, |dom| add_row(dom, "added", Some("r41")));
    page.holds(30, |dom| {
        let row = by_id(dom, "r42");
        dom.remove(row);
    });
}

#[test]
fn a_change_inside_a_grid_moves_its_tracks() {
    let mut page = page(100, grid_row);
    for row in [41, 42, 43] {
        let id = format!("n{row}");
        page.holds(30, |dom| set_text(dom, &id, "wider"));
        page.holds(30, |dom| set_text(dom, &id, "x"));
    }
    for style in [
        "display: grid; grid-template-columns: 1fr 40px 1fr",
        "display: grid; grid-auto-flow: column",
        "display: block",
        TRACKS,
    ] {
        page.holds(30, |dom| {
            dom.set_attribute(by_id(dom, "r41"), attr("style"), style)
        });
    }
}

#[test]
fn a_ratio_box_deep_in_a_grid_item_is_still_seen() {
    let mut page = page(20, |index| {
        format!(
            "<div class=row id=r{index} style=\"display: grid\">\
             <div style=\"height: 40px; justify-self: start\">\
             <div><div style=\"height: 100%; aspect-ratio: 2\"></div><p>row {index}</p></div>\
             <p id=n{index}>end</p></div></div>"
        )
    });
    page.holds(30, |dom| set_text(dom, "n7", "a much wider line"));
    page.holds(30, |dom| set_text(dom, "n7", "x"));
}

fn turned_row(index: usize) -> String {
    match index % 4 {
        0 => format!("<div class=row id=r{index}>row {index} <span>one two</span></div>"),
        1 => format!(
            "<div class=row id=r{index} style=\"writing-mode: vertical-rl; height: 60px\">\
             <p>row {index}</p><p id=n{index}>second line</p></div>"
        ),
        2 => format!(
            "<div class=row id=r{index} style=\"writing-mode: vertical-lr; height: 60px\">\
             <div style=\"writing-mode: horizontal-tb; width: 70px\"><div><p>row {index}</p></div>\
             <p id=n{index}>end</p></div><p>second line</p></div>"
        ),
        _ => format!(
            "<div class=row id=r{index} style=\"{TRACKS}\">\
             <div style=\"writing-mode: vertical-rl\">row {index}</div>\
             <div><div><p>one</p></div><p id=n{index}>end</p></div></div>"
        ),
    }
}

#[test]
fn turned_text_is_laid_out_as_in_a_full_layout() {
    let mut page = page(60, turned_row);
    for row in [20, 21, 22, 23] {
        let id = format!("r{row}");
        page.holds(250, |dom| set_text(dom, &id, "abcde "));
    }
    for row in [21, 22, 23] {
        let id = format!("n{row}");
        page.holds(250, |dom| set_text(dom, &id, "a longer line than before"));
        page.holds(250, |dom| set_text(dom, &id, "x"));
    }
    for style in [
        "writing-mode: vertical-lr; height: 60px",
        "direction: rtl",
        "",
    ] {
        page.holds(250, |dom| {
            dom.set_attribute(by_id(dom, "r21"), attr("style"), style)
        });
    }
}
