use super::*;

const BOX: &str = "display: inline-block; padding: 2px; border: 1px solid";

fn row(index: usize) -> String {
    let inside = match index % 5 {
        0 => format!(
            "row {index} <span style=\"{BOX}; width: 60px\"><p id=n{index}>one</p></span> end"
        ),
        1 => format!(
            "row {index} <b style=\"{BOX}\">a <i style=\"{BOX}\"><u id=n{index}>one</u></i> b</b> end"
        ),
        2 => format!(
            "<span style=\"{BOX}; width: 50%\"><i style=\"float: left; width: 20px\">f</i>\
             <span id=n{index}>row {index}</span></span><span style=\"{BOX}\">end</span>"
        ),
        3 => format!(
            "<div class=flex><div class=grow>row {index}</div>\
             <div><span style=\"{BOX}; height: 20px\"><b id=n{index}>one</b></span></div></div>"
        ),
        _ => format!(
            "<div style=\"text-align: right\">row {index} \
             <span style=\"{BOX}; aspect-ratio: 2; height: 10px\"></span>\
             <span id=n{index}>one</span> end</div>"
        ),
    };
    format!("<div class=row id=r{index}>{inside}</div>")
}

fn page(rows: usize) -> Page {
    let rows = (0..rows).map(row).collect::<String>();
    Page::new(&format!(
        "<html><body><div id=head>title</div><div id=body><div id=rows>{rows}</div></div><div id=foot>foot</div></body></html>"
    ))
}

const LONG: &str = "a longer text that has to go on several lines in a narrow box";

#[test]
fn a_change_away_from_inline_blocks_keeps_them() {
    let mut page = page(100);
    page.holds(40, |dom| set_text(dom, "r42", "abcde "));
    page.holds(40, |dom| set_text(dom, "r42", LONG));
    page.holds(40, |dom| add_row(dom, "added", Some("r41")));
    page.holds(40, |dom| {
        let row = by_id(dom, "r40");
        dom.remove(row);
    });
}

#[test]
fn a_change_inside_an_inline_block_moves_its_line() {
    let mut page = page(100);
    for row in 40..45 {
        let id = format!("n{row}");
        page.holds(40, |dom| set_text(dom, &id, LONG));
        page.holds(40, |dom| set_text(dom, &id, "x"));
    }
}

#[test]
fn a_new_style_of_an_inline_block_moves_what_stands_beside_it() {
    let mut page = page(100);
    for style in [
        "display: inline-block; width: 200px; height: 30px",
        "display: inline-block; vertical-align: top; margin: 5px",
        "display: block",
        "",
    ] {
        for id in ["n41", "n43", "n44"] {
            page.holds(40, |dom| {
                dom.set_attribute(by_id(dom, id), attr("style"), style)
            });
        }
    }
}
