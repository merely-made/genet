use super::*;

const MODES: [(&str, &str, [bool; 4]); 6] = [
    ("horizontal-tb", "ltr", [true, false, false, true]),
    ("horizontal-tb", "rtl", [true, true, false, false]),
    ("vertical-lr", "ltr", [true, false, false, true]),
    ("vertical-lr", "rtl", [false, false, true, true]),
    ("vertical-rl", "ltr", [true, true, false, false]),
    ("vertical-rl", "rtl", [false, true, true, false]),
];

const FRAMES: &str = "\
    .inflow { height: 100px; width: 200px; padding: 1px 2px; border-width: 2px 4px; \
              margin: 4px 8px } \
    .abspos { height: 184px; width: 368px; padding: 8px 16px; border-width: 16px 32px; \
              margin: 32px 64px; position: relative } \
    .fixed { height: 172px; width: 344px; padding: 64px 128px; border-width: 128px 256px; \
             margin: 256px 512px; position: absolute; transform: scale(1) } \
    .inflow, .abspos, .fixed { border-style: solid }";

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

#[derive(Clone, Copy)]
struct Scheme {
    position: &'static str,
    container: &'static str,
    size: (f32, f32),
}

const RELATIVE: Scheme = Scheme {
    position: "position: relative",
    container: "inflow",
    size: (200.0, 100.0),
};
const STATIC: Scheme = Scheme {
    position: "position: static",
    ..RELATIVE
};
const ABSOLUTE: Scheme = Scheme {
    position: "position: absolute",
    container: "abspos",
    size: (400.0, 200.0),
};
const FIXED: Scheme = Scheme {
    position: "position: fixed",
    container: "fixed",
    size: (600.0, 300.0),
};

fn check(
    scheme: Scheme,
    more_css: &str,
    declarations: &str,
    expected: impl Fn([bool; 4]) -> [String; 4],
) {
    let mut body = String::new();
    let mut wanted = Vec::new();
    for (own, own_direction, _) in MODES {
        for (mode, direction, starts) in MODES {
            let id = format!("t{}", wanted.len());
            let style = |class: &str| {
                if class == scheme.container {
                    format!("writing-mode: {mode}; direction: {direction}")
                } else {
                    String::new()
                }
            };
            body.push_str(&format!(
                "<div class=fixed style='{}'><div class=abspos style='{}'>\
                 <div class=inflow style='{}'><div id={id} style='{}; {declarations}; \
                 writing-mode: {own}; direction: {own_direction}'></div></div></div></div>",
                style("fixed"),
                style("abspos"),
                style("inflow"),
                scheme.position,
            ));
            wanted.push((
                id,
                format!("{own} {own_direction} in {mode} {direction}"),
                expected(starts),
            ));
        }
    }
    let page = page(&format!("{FRAMES} {more_css}"), &body);
    let mut wrong = Vec::new();
    for (id, name, sides) in &wanted {
        let found = SIDES.map(|side| page.computed(id, side));
        if found != *sides {
            wrong.push(format!("{name}: {found:?} instead of {sides:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{}; {declarations}: {} of {} wrong\n{}",
        scheme.position,
        wrong.len(),
        wanted.len(),
        wrong.join("\n"),
    );
}

fn sides(values: [&str; 4]) -> impl Fn([bool; 4]) -> [String; 4] {
    let values = values.map(str::to_owned);
    move |_| values.clone()
}

fn px(value: f32) -> String {
    format!("{value}px")
}

fn check_values_are_absolute(scheme: Scheme, more_css: &str) {
    check(
        scheme,
        more_css,
        "top: 1px; right: 4px; bottom: 3px; left: 2px",
        sides(["1px", "4px", "3px", "2px"]),
    );
    check(
        scheme,
        more_css,
        "top: 1em; right: 4em; bottom: 3em; left: 2em; font-size: 10px",
        sides(["10px", "40px", "30px", "20px"]),
    );
    let (width, height) = scheme.size;
    check(
        scheme,
        more_css,
        "top: 10%; right: 75%; bottom: 50%; left: 25%",
        |_| {
            [
                px(height * 0.1),
                px(width * 0.75),
                px(height * 0.5),
                px(width * 0.25),
            ]
        },
    );
    check(
        scheme,
        more_css,
        "top: calc(10% - 1px); right: calc(75% - 4px); bottom: calc(50% - 3px); \
         left: calc(25% - 2px)",
        |_| {
            [
                px(height * 0.1 - 1.0),
                px(width * 0.75 - 4.0),
                px(height * 0.5 - 3.0),
                px(width * 0.25 - 2.0),
            ]
        },
    );
}

#[test]
fn insets_of_static_boxes_stay_as_they_are() {
    check(
        STATIC,
        "",
        "top: 10%; right: auto; bottom: 1em; left: 25%; font-size: 10px",
        sides(["10%", "auto", "10px", "25%"]),
    );
    page(
        "#none { display: none; position: absolute; top: 10%; left: auto }",
        "<div id=none></div>",
    )
    .holds(&[("none", "top", "10%"), ("none", "left", "auto")]);
}

#[test]
fn insets_of_relative_boxes_mirror_each_other() {
    check_values_are_absolute(RELATIVE, "");
    check(
        RELATIVE,
        "",
        "right: 4px; bottom: 3px",
        sides(["-3px", "4px", "3px", "-4px"]),
    );
    check(
        RELATIVE,
        "",
        "top: 1px; left: 2px",
        sides(["1px", "-2px", "-1px", "2px"]),
    );
    check(RELATIVE, "", "", sides(["0px"; 4]));
}

#[test]
fn insets_of_sticky_boxes_measure_the_scrollport() {
    let inner = Scheme {
        position: "position: sticky",
        ..RELATIVE
    };
    let outer = Scheme {
        container: "abspos",
        size: (400.0, 200.0),
        ..inner
    };
    for (scheme, css) in [
        (inner, ".inflow { overflow: hidden }"),
        (
            outer,
            ".abspos { height: 200px; width: 400px; overflow: hidden }",
        ),
    ] {
        check_values_are_absolute(scheme, css);
        check(
            scheme,
            css,
            "right: 4px; bottom: 3px",
            sides(["auto", "4px", "3px", "auto"]),
        );
        check(scheme, css, "", sides(["auto"; 4]));
    }
}

#[test]
fn insets_of_positioned_boxes_reach_from_the_containing_block_to_the_margin() {
    for (scheme, static_x, static_y) in [(ABSOLUTE, 30.0, 15.0), (FIXED, 254.0, 127.0)] {
        let (width, height) = scheme.size;
        check_values_are_absolute(scheme, "");
        check(
            scheme,
            "",
            "top: 1px; right: 4px; bottom: 3px; left: 2px; width: 0; height: 0",
            sides(["1px", "4px", "3px", "2px"]),
        );
        check(scheme, "", "inset: 100%", |_| {
            [px(height), px(width), px(height), px(width)]
        });
        check(scheme, "", "right: 4px; bottom: 3px", |_| {
            [px(height - 3.0), px(4.0), px(3.0), px(width - 4.0)]
        });
        check(scheme, "", "top: 1px; left: 2px", |_| {
            [px(1.0), px(width - 2.0), px(height - 1.0), px(2.0)]
        });
        check(scheme, "", "", |starts| {
            let along =
                |start: bool, from: f32, size: f32| px(if start { from } else { size - from });
            [
                along(starts[0], static_y, height),
                along(starts[1], static_x, width),
                along(starts[2], static_y, height),
                along(starts[3], static_x, width),
            ]
        });
    }
}

#[test]
fn insets_measure_the_box_that_contains() {
    page(
        "#outer { width: 100px; height: 100px; border: 3px solid } \
         #block, #inline { position: relative; top: 50%; left: 75% } \
         #grid { position: absolute; display: grid; grid-template: 100px 100px / 100px 100px } \
         #cell { position: absolute; grid-area: 2 / 2; width: 60px; height: 30px }",
        "<div id=outer><span><div id=block>A</div></span></div>\
         <div style='width: 100px; height: 100px'><span id=inline>X</span></div>\
         <div id=grid><i></i><b id=cell></b></div>",
    )
    .holds(&[
        ("block", "top", "50px"),
        ("block", "bottom", "-50px"),
        ("block", "left", "75px"),
        ("block", "right", "-75px"),
        ("inline", "top", "50px"),
        ("inline", "right", "-75px"),
        ("cell", "left", "0px"),
        ("cell", "right", "40px"),
        ("cell", "top", "0px"),
        ("cell", "bottom", "70px"),
    ]);
}

#[test]
fn margins_of_positioned_boxes_count_towards_their_insets() {
    page(
        "#box { position: relative; width: 200px; height: 100px } \
         .in { position: absolute; width: 40px; height: 20px } \
         #middle { inset: 0; margin: auto } #one { inset: 0; margin-left: auto } \
         #free { margin: 10% auto auto 5px; left: 20.7px; top: 0 }",
        "<div id=box><div id=middle class=in></div><div id=one class=in></div>\
         <div id=free class=in></div></div>",
    )
    .holds(&[
        ("middle", "margin-left", "80px"),
        ("middle", "margin-right", "80px"),
        ("middle", "margin-top", "40px"),
        ("middle", "left", "0px"),
        ("one", "margin-left", "160px"),
        ("one", "margin-right", "0px"),
        ("free", "margin-top", "20px"),
        ("free", "margin-right", "0px"),
        ("free", "margin-left", "5px"),
        ("free", "left", "20.7px"),
        ("free", "right", "134.3px"),
        ("free", "top", "0px"),
        ("free", "bottom", "60px"),
    ]);
}
