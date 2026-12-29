use super::{grids::page, *};

fn menu_row(index: usize) -> String {
    format!(
        "<div class=\"row holds\" id=r{index}>row {index}\
         <div id=m{index} style=\"position: absolute; left: 5px; top: 3px\">\
         <div><div class=flex><div class=grow><p id=a{index}>the longest line</p></div></div></div>\
         <p id=b{index}>short</p></div></div>"
    )
}

#[test]
fn a_menu_is_as_wide_as_its_longest_line() {
    let mut page = page(100, menu_row);
    for (id, words) in [
        ("a41", "x"),
        ("b41", "longer than any other line"),
        ("b41", "y"),
        ("a41", "the longest again"),
    ] {
        page.holds(30, |dom| set_text(dom, id, words));
    }
}

#[test]
fn a_menu_takes_its_share_of_the_row_that_holds_it() {
    for size in ["width: 50%", "max-width: 25%", "width: 90%; max-width: 40%"] {
        let share = |index| {
            menu_row(index)
                .replace("left: 5px", &format!("left: 5px; {size}"))
                .replace("<div id=m", "<div style=\"width: 30px\"><div id=m")
                .replace("short</p></div>", "short</p></div></div>")
        };
        let mut page = page(100, share);
        page.holds(30, |dom| set_text(dom, "a41", "x"));
        page.holds(30, |dom| {
            set_text(dom, "b41", "words that need more than one line")
        });
        page.holds(8, |dom| set_text(dom, "r41", "another "));
    }
}

#[test]
fn a_menu_in_a_row_that_changes_is_reused() {
    let mut page = page(100, menu_row);
    page.holds(8, |dom| set_text(dom, "r41", "another "));
    page.holds(8, |dom| {
        set_text(dom, "r41", &"a line that wraps in its row ".repeat(3))
    });
    page.holds(8, |dom| set_class(dom, "r41", "row holds tall"));
}
