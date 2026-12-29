use super::*;

fn above_a_table(borders: &str, class: &str) -> Page {
    let rows = (0..60)
        .map(|index| format!("<div class=row id=r{index}>row {index}</div>"))
        .collect::<String>();
    let cells = (0..8)
        .map(|index| {
            format!(
                "<tr id=t{index}><td id=c{index}>cell {index} <span>one</span></td>\
                 <td><p id=p{index}>a line</p><div class=flex><div class=grow>two</div>\
                 <div>three</div></div></td></tr>"
            )
        })
        .collect::<String>();
    Page::new(&format!(
        "<html><body><div id=body><div id=rows class={class}>{rows}</div>\
         <table id=table style=\"border-collapse: {borders}; border: 2px solid black\">\
         <caption>Cells</caption><tr><th>First<th>Second</tr>{cells}</table>\
         <p id=after>after</p></div></body></html>"
    ))
}

#[test]
fn a_table_that_moves_by_whole_pixels_is_reused() {
    for borders in ["separate", "collapse"] {
        let mut page = above_a_table(borders, "row");
        page.holds(10, |dom| set_class(dom, "r52", "row tall"));
        page.holds(10, |dom| add_row(dom, "added", Some("r50")));
    }
}

#[test]
fn a_table_moves_by_part_of_a_pixel_with_what_is_above_it() {
    for borders in ["separate", "collapse"] {
        let mut page = above_a_table(borders, "loose");
        page.holds(230, |dom| add_row(dom, "added", Some("r50")));
        page.holds(230, |dom| set_class(dom, "r52", "row tall"));
        page.holds(230, |dom| {
            let row = by_id(dom, "r55");
            dom.remove(row);
        });
    }
}

#[test]
fn a_change_in_a_table_lays_out_that_table() {
    for borders in ["separate", "collapse"] {
        let mut page = above_a_table(borders, "loose");
        page.holds(180, |dom| set_text(dom, "c5", "wider than it was "));
        page.holds(180, |dom| {
            set_text(dom, "p2", "a line that wraps ".repeat(4).as_str())
        });
        page.holds(180, |dom| set_class(dom, "t3", "gone"));
        page.holds(180, |dom| {
            let row = by_id(dom, "t6");
            dom.remove(row);
        });
        page.holds(180, |dom| set_class(dom, "table", "gone"));
        page.holds(180, |dom| set_class(dom, "table", ""));
    }
}
