use livery::media::ViewportSizes;
use livery::values::RelativeLengthEnvironment;
use livery::{PropertyId, PropertyValue};

const PAGE: RelativeLengthEnvironment =
    RelativeLengthEnvironment::viewport(ViewportSizes::uniform(800.0, 600.0));

fn read(property: &str, css: &str) -> PropertyValue {
    let id = PropertyId::from_css_name(property).expect(property);
    PropertyValue::parse(id, css)
        .unwrap_or_else(|error| panic!("{property}: {css}: {error}"))
        .resolve_relative_lengths(PAGE)
}

fn moves(property: &str, from: &str, to: &str, expected: &[(f64, &str)]) {
    let (start, end) = (read(property, from), read(property, to));
    assert!(
        start.interpolates_with(&end),
        "{property}: {from} to {to} should interpolate"
    );
    for (progress, css) in expected {
        assert_eq!(
            start.interpolate(&end, *progress).to_css_string(),
            read(property, css).to_css_string(),
            "{property}: {from} to {to} at {progress}"
        );
    }
}

fn flips(property: &str, from: &str, to: &str) {
    let (start, end) = (read(property, from), read(property, to));
    assert!(
        !start.interpolates_with(&end),
        "{property}: {from} to {to} should not interpolate"
    );
    for (progress, expected) in [(-1.0, &start), (0.4, &start), (0.5, &end), (2.0, &end)] {
        assert_eq!(
            start.interpolate(&end, progress),
            *expected,
            "{property}: {from} to {to} at {progress}"
        );
    }
}

#[test]
fn sizes_and_paddings_stop_at_zero() {
    for property in [
        "width",
        "height",
        "min-width",
        "max-height",
        "padding-left",
        "flex-basis",
        "column-gap",
    ] {
        moves(
            property,
            "20px",
            "40px",
            &[
                (-2.0, "0px"),
                (-0.5, "10px"),
                (0.0, "20px"),
                (0.3, "26px"),
                (0.6, "32px"),
                (1.0, "40px"),
                (1.5, "50px"),
            ],
        );
    }
    moves("width", "4px", "10%", &[(0.5, "calc(2px + 5%)")]);
    moves(
        "width",
        "calc(50% - 25px)",
        "calc(100% - 10px)",
        &[(0.25, "calc(62.5% - 21.25px)")],
    );
    flips("width", "auto", "20px");
    flips("max-width", "none", "20px");
    flips("height", "min-content", "20px");
    flips("flex-basis", "content", "20px");
    flips("column-gap", "normal", "20px");
}

#[test]
fn margins_insets_and_spacing_go_below_zero() {
    for property in [
        "margin-top",
        "left",
        "text-indent",
        "letter-spacing",
        "word-spacing",
        "vertical-align",
    ] {
        moves(
            property,
            "20px",
            "40px",
            &[(-2.0, "-20px"), (0.3, "26px"), (1.5, "50px")],
        );
    }
    for property in ["margin-left", "right"] {
        flips(property, "auto", "20px");
    }
    moves(
        "letter-spacing",
        "normal",
        "10px",
        &[(-0.5, "-5px"), (0.0, "0px"), (0.3, "3px"), (1.0, "10px")],
    );
    moves(
        "text-indent",
        "0px hanging",
        "50px hanging",
        &[(0.3, "15px hanging")],
    );
    flips("text-indent", "0px", "50px hanging");
}

#[test]
fn counts_round_to_the_nearest_integer() {
    moves(
        "z-index",
        "2",
        "4",
        &[(-0.5, "1"), (0.3, "3"), (0.6, "3"), (1.5, "5")],
    );
    moves("z-index", "-2", "-1", &[(0.4, "-2"), (0.5, "-1")]);
    flips("z-index", "auto", "4");
    moves(
        "order",
        "10",
        "20",
        &[(-0.3, "7"), (0.3, "13"), (1.5, "25")],
    );
    for property in ["orphans", "widows", "column-count"] {
        moves(
            property,
            "2",
            "5",
            &[(-2.0, "1"), (0.3, "3"), (0.6, "4"), (1.5, "7")],
        );
    }
    flips("column-count", "auto", "5");
    moves(
        "flex-grow",
        "1",
        "2",
        &[(-5.0, "0"), (0.3, "1.3"), (1.5, "2.5")],
    );
    moves("tab-size", "10", "20", &[(-2.0, "0"), (0.3, "13")]);
    moves("tab-size", "10px", "20px", &[(-2.0, "0px"), (0.3, "13px")]);
    flips("tab-size", "10", "20px");
}

#[test]
fn an_aspect_ratio_moves_by_its_logarithm() {
    moves(
        "aspect-ratio",
        "0.5",
        "2",
        &[(-0.5, "0.25"), (0.5, "1"), (1.5, "4")],
    );
    moves(
        "aspect-ratio",
        "auto 1 / 2",
        "auto 2 / 1",
        &[(0.5, "auto 1")],
    );
    flips("aspect-ratio", "auto", "2 / 1");
    flips("aspect-ratio", "auto 1 / 1", "2 / 1");
    flips("aspect-ratio", "1 / 0", "1 / 1");
    flips("aspect-ratio", "0 / 1", "1 / 1");
}

#[test]
fn colors_mix_with_their_alpha() {
    moves(
        "color",
        "black",
        "orange",
        &[
            (-0.3, "rgb(0, 0, 0)"),
            (0.3, "rgb(77, 50, 0)"),
            (0.6, "rgb(153, 99, 0)"),
            (1.5, "rgb(255, 248, 0)"),
        ],
    );
    moves(
        "background-color",
        "transparent",
        "green",
        &[(0.3, "rgba(0, 128, 0, 0.3)"), (1.5, "rgb(0, 192, 0)")],
    );
    moves(
        "background-color",
        "rgb(0 0 0)",
        "color(srgb 1 1 1)",
        &[
            (0.0, "oklab(0 0 0)"),
            (0.3, "oklab(0.3 0 0)"),
            (1.0, "oklab(1 0 0)"),
            (1.5, "oklab(1 0 0)"),
        ],
    );
    moves(
        "background-color",
        "hsl(0 100% 50%)",
        "hsl(120 100% 50%)",
        &[
            (0.0, "rgb(255, 0, 0)"),
            (0.5, "rgb(128, 128, 0)"),
            (1.0, "rgb(0, 255, 0)"),
        ],
    );
    flips("background-color", "currentcolor", "green");
}

#[test]
fn visibility_shows_the_box_in_between() {
    for (from, to) in [("hidden", "visible"), ("visible", "collapse")] {
        moves(
            "visibility",
            from,
            to,
            &[
                (-1.0, from),
                (0.0, from),
                (0.1, "visible"),
                (0.9, "visible"),
                (1.0, to),
                (1.5, to),
            ],
        );
    }
    flips("visibility", "hidden", "collapse");
}

#[test]
fn display_shows_the_box_while_it_changes() {
    let (none, block, flex) = (
        read("display", "none"),
        read("display", "block"),
        read("display", "flex"),
    );
    assert!(!none.interpolates_with(&block));
    assert!(!block.interpolates_with(&flex));
    for (from, to, progress, expected) in [
        (&none, &block, 0.0, &none),
        (&none, &block, 0.01, &block),
        (&block, &none, 0.99, &block),
        (&block, &none, 1.0, &none),
        (&block, &flex, 0.4, &block),
        (&block, &flex, 0.5, &flex),
    ] {
        assert_eq!(from.interpolate(to, progress), *expected);
    }
}

#[test]
fn boxes_with_several_lengths_move_each_one() {
    moves(
        "border-spacing",
        "0px",
        "10px 20px",
        &[(-0.3, "0px"), (0.3, "3px 6px"), (1.5, "15px 30px")],
    );
    moves(
        "background-size",
        "20px 40px",
        "40px 80px",
        &[(-1.5, "0px 0px"), (0.25, "25px 50px")],
    );
    moves(
        "background-size",
        "20px auto",
        "40px auto",
        &[(0.5, "30px auto")],
    );
    flips("background-size", "20px auto", "40px 80px");
    flips("background-size", "cover", "40px 80px");
    moves("background-position-x", "0px", "100%", &[(0.5, "50%")]);
    moves(
        "clip",
        "rect(0px, 100px, 100px, 0px)",
        "rect(25px, 75px, 75px, 25px)",
        &[
            (-1.0, "rect(-25px, 125px, 125px, -25px)"),
            (0.5, "rect(12.5px, 87.5px, 87.5px, 12.5px)"),
        ],
    );
    moves(
        "clip",
        "rect(auto, auto, auto, 10px)",
        "rect(auto, auto, auto, 20px)",
        &[(0.5, "rect(auto, auto, auto, 15px)")],
    );
    flips(
        "clip",
        "rect(auto, 0px, 0px, 10px)",
        "rect(20px, 0px, 0px, 20px)",
    );
    flips("clip", "auto", "rect(0px, 50px, 50px, 0px)");
    moves(
        "box-shadow",
        "10px 20px 5px 0px black",
        "none",
        &[(0.5, "5px 10px 2.5px 0px rgba(0, 0, 0, 0.5)")],
    );
    moves(
        "box-shadow",
        "10px 10px black, inset 0 0 4px 4px black",
        "20px 30px black",
        &[
            (0.5, "15px 20px black, inset 0 0 2px 2px rgba(0, 0, 0, 0.5)"),
            (1.0, "20px 30px black, inset 0 0 transparent"),
        ],
    );
    moves(
        "border-top-left-radius",
        "10px",
        "20px 50px",
        &[(-2.0, "0px 0px"), (0.5, "15px 30px")],
    );
    flips("box-shadow", "1px 1px black", "inset 1px 1px black");
    flips(
        "box-shadow",
        "1px 1px black, 1px 1px black",
        "1px 1px black, inset 1px 1px black",
    );
    moves(
        "text-shadow",
        "none",
        "10px 20px 5px black",
        &[(0.5, "5px 10px 2.5px rgba(0, 0, 0, 0.5)")],
    );
}

#[test]
fn grid_tracks_move_one_by_one() {
    let columns = "grid-template-columns";
    moves(columns, "20px", "40px", &[(-1.5, "0px"), (0.3, "26px")]);
    moves(columns, "20px 1fr", "40px 3fr", &[(0.5, "30px 2fr")]);
    moves(
        columns,
        "minmax(10px, 100px)",
        "minmax(20px, 200px)",
        &[(0.5, "minmax(15px, 150px)")],
    );
    moves(
        columns,
        "20px min-content",
        "40px max-content",
        &[(0.4, "28px min-content"), (0.6, "32px max-content")],
    );
    moves(
        columns,
        "repeat(2, 20px 30px)",
        "repeat(2, 40px 50px)",
        &[(0.5, "repeat(2, 30px 40px)")],
    );
    let joins = |name: &str, from: &str, to: &str| {
        let property = PropertyId::from_css_name(name).expect("property");
        let value = |css: &str| PropertyValue::parse(property, css).expect("value");
        value(from).interpolates_with(&value(to))
    };
    assert!(joins(columns, "10px 10px", "1fr fit-content(20px)"));
    assert!(joins("grid-auto-columns", "auto 10px", "10px 20px"));
    assert!(!joins("grid-auto-columns", "auto", "123px"));
    flips(columns, "20px", "40px 40px");
    flips(columns, "none", "40px");
    flips(
        columns,
        "repeat(auto-fill, 20px)",
        "repeat(auto-fill, 40px)",
    );
}

#[test]
fn values_from_a_list_of_words_flip_in_the_middle() {
    for (property, from, to) in [
        ("position", "static", "absolute"),
        ("border-top-style", "solid", "dotted"),
        ("background-repeat", "repeat-x", "round"),
        ("text-align", "left", "right"),
        ("font-family", "Arial", "serif"),
        ("background-image", "none", "url(\"a.png\")"),
    ] {
        flips(property, from, to);
    }
}
