mod picture;

use picture::{BLUE, Picture, RED, WHITE};

const HALF_BLUE: [u8; 4] = [127, 127, 255, 255];

fn colors(picture: &Picture, y: u32) -> Vec<([u8; 4], u32)> {
    let mut row = picture.row(y);
    if row.last().is_some_and(|(color, _)| *color == WHITE) {
        row.pop();
    }
    row
}

#[test]
fn a_table_draws_its_own_box_once() {
    let css = "div { display: table; box-sizing: content-box; width: 60px; height: 40px; \
               border: 10px solid red; background: rgb(0 0 255 / 50%); color: transparent }";
    for body in [
        "<div>x</div>",
        "<div><p style='display: table-cell'>x</p></div>",
        "<div><p style='display: table-row'>x</p></div>",
        "<div></div>",
    ] {
        let picture = Picture::drawn(body, css);
        assert_eq!(colors(&picture, 5), [(RED, 80)], "{body}");
        assert_eq!(
            colors(&picture, 30),
            [(RED, 10), (HALF_BLUE, 60), (RED, 10)],
            "{body}"
        );
        assert_eq!(picture.at(40, 61), WHITE, "{body}");
    }
}

#[test]
fn collapsed_borders_lie_half_inside_their_cells() {
    let picture = Picture::drawn(
        "<table><tr><td></td><td></td></tr></table>",
        "table { border-collapse: collapse; background: blue } \
         td { padding: 0; width: 20px; height: 20px; border: 10px solid red }",
    );
    assert_eq!(
        colors(&picture, 20),
        [(RED, 10), (BLUE, 20), (RED, 10), (BLUE, 20), (RED, 10)]
    );
    assert_eq!(colors(&picture, 35), [(RED, 70)]);
    assert_eq!(picture.at(10, 41), WHITE);
}

#[test]
fn a_column_group_draws_its_background_once() {
    let css = "table { border-spacing: 0 } td { padding: 0; width: 20px; height: 20px } \
               .g { background: rgb(0 0 255 / 50%) }";
    for columns in [
        "<colgroup class=g span=2></colgroup>",
        "<colgroup class=g><col><col></colgroup>",
        "<colgroup><col class=g span=2></colgroup>",
        "<col class=g span=2>",
    ] {
        let body = format!("<table>{columns}<tr><td></td><td></td><td></td></tr></table>");
        assert_eq!(
            colors(&Picture::drawn(&body, css), 10),
            [(HALF_BLUE, 40)],
            "{columns}"
        );
    }
}

#[test]
fn rows_and_columns_draw_their_backgrounds_inside_their_cells() {
    let css = "table { border-spacing: 10px } td { padding: 0; width: 20px; height: 20px } \
               .r { background: red } .b { background: blue }";
    let cells = "<tr><td></td><td></td></tr><tr><td></td><td></td></tr>";
    let gap = |length| (WHITE, length);
    for (body, at_10, at_30) in [
        (
            format!("<table><tbody class=r>{cells}</tbody></table>"),
            vec![gap(10), (RED, 20), gap(10), (RED, 20)],
            vec![],
        ),
        (
            format!("<table><col><col class=r>{cells}</table>"),
            vec![gap(40), (RED, 20)],
            vec![],
        ),
        (
            "<table><tr class=r><td><td rowspan=2></td></tr><tr class=b><td></td></tr></table>"
                .to_owned(),
            vec![gap(10), (RED, 20), gap(10), (RED, 20)],
            vec![gap(40), (RED, 20)],
        ),
        (
            "<table><tr class=r><td><td style='visibility: hidden'></td><td></td></tr></table>"
                .to_owned(),
            vec![gap(10), (RED, 20), gap(40), (RED, 20)],
            vec![],
        ),
        (
            "<table><tr class=r><td></td></tr><tr><td></td><td></td></tr></table>".to_owned(),
            vec![gap(10), (RED, 20)],
            vec![],
        ),
    ] {
        let picture = Picture::drawn(&body, css);
        assert_eq!(colors(&picture, 15), at_10, "{body}");
        assert_eq!(colors(&picture, 35), at_30, "{body}");
    }
}

#[test]
fn an_image_on_a_row_runs_on_from_cell_to_cell() {
    let picture = Picture::drawn(
        "<table><tr><td></td><td></td><td></td></tr></table>",
        "table { border-spacing: 10px } td { padding: 0; width: 20px; height: 20px } \
         tr { background: linear-gradient(90deg, red 45px, blue 45px) }",
    );
    assert_eq!(
        colors(&picture, 15),
        [
            (WHITE, 10),
            (RED, 20),
            (WHITE, 10),
            (RED, 15),
            (BLUE, 5),
            (WHITE, 10),
            (BLUE, 20)
        ]
    );
}

#[test]
fn a_collapsed_column_takes_its_background_along() {
    let picture = Picture::drawn(
        "<table><col style='visibility: collapse; background: red'><col>\
         <tr><td></td><td class=b></td></tr></table>",
        "table { border-spacing: 0 } td { padding: 0; width: 20px; height: 20px } \
         .b { background: blue }",
    );
    assert_eq!(colors(&picture, 10), [(BLUE, 20)]);
}
