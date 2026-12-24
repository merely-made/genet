use livery::cascade::{DeclaredValue, parse_declaration_block};
use livery::media::ViewportSizes;
use livery::values::{
    Interpolate, RelativeLengthEnvironment, ResolveViewport, Rotate, Scale, Transform, Translate,
};
use livery::{PropertyId, canonicalize_specified_value};

const PAGE: RelativeLengthEnvironment =
    RelativeLengthEnvironment::viewport(ViewportSizes::uniform(800.0, 600.0));

fn reads(name: &str, cases: &[(&str, &str)]) {
    for (value, expected) in cases {
        assert_eq!(
            canonicalize_specified_value(name, value).as_deref(),
            Some(*expected),
            "{name}: {value}"
        );
    }
}

fn keeps(name: &str, values: &[&str]) {
    for value in values {
        reads(name, &[(value, value)]);
    }
}

fn refuses(name: &str, values: &[&str]) {
    for value in values {
        assert_eq!(
            canonicalize_specified_value(name, value),
            None,
            "{name}: {value}"
        );
    }
}

fn computes(name: &str, cases: &[(&str, &str)]) {
    let property = PropertyId::from_css_name(name).expect(name);
    for (value, expected) in cases {
        let block = parse_declaration_block(&format!("{name}: {value}"));
        let [declaration] = block.declarations.as_slice() else {
            panic!("{name}: {value} was refused");
        };
        let DeclaredValue::Value(value) = &declaration.value else {
            panic!("{name}: {value} has no value");
        };
        assert_eq!(declaration.property, property);
        assert_eq!(
            value.resolve_relative_lengths(PAGE).to_css_string(),
            *expected,
            "{name}: {value:?}"
        );
    }
}

fn halfway<T>(from: &str, to: &str, progress: f64) -> String
where
    T: std::str::FromStr<Err = livery::values::ParseError>
        + std::fmt::Display
        + Interpolate
        + ResolveViewport,
{
    let read = |css: &str| {
        css.parse::<T>()
            .unwrap_or_else(|error| panic!("{css}: {error}"))
            .resolve_relative_lengths(PAGE)
    };
    read(from).interpolate(&read(to), progress).to_string()
}

#[test]
fn rotate_keeps_its_axis_and_unit() {
    keeps(
        "rotate",
        &[
            "none",
            "0deg",
            "30deg",
            "100 200 300 400grad",
            "0 0 0 400grad",
            "x 400grad",
            "y 400grad",
            "400grad",
            "0.25turn",
            "1rad",
        ],
    );
    reads(
        "rotate",
        &[
            ("400grad 100 200 300", "100 200 300 400grad"),
            ("400grad x", "x 400grad"),
            ("0.5 0 0 400grad", "x 400grad"),
            ("0 1 0 400grad", "y 400grad"),
            ("-0.5 0 0 400grad", "x -400grad"),
            ("0 -1 0 400grad", "y -400grad"),
            ("400grad z", "400grad"),
            ("0 0 0.5 400grad", "400grad"),
            ("0 0 -1 400grad", "-400grad"),
        ],
    );
    refuses(
        "rotate",
        &[
            "100px",
            "0",
            "100 400deg",
            "100 200 400deg",
            "100 200 300 500 400deg",
            "x y 45deg",
            "45deg x y",
            "z",
            "1 2",
            "1 2 3",
        ],
    );
    computes(
        "rotate",
        &[
            ("none", "none"),
            ("400grad 100 200 300", "100 200 300 360deg"),
            ("0 0 0 400grad", "0 0 0 360deg"),
            ("400grad x", "x 360deg"),
            ("0 -0.5 0 400grad", "y -360deg"),
            ("0 0 -1 400grad", "-360deg"),
            ("calc(10deg + 0.25turn)", "100deg"),
        ],
    );
}

#[test]
fn scale_takes_numbers_and_percentages() {
    keeps(
        "scale",
        &[
            "none",
            "1",
            "-100",
            "100 200",
            "100 200 300",
            "100 100 2",
            "calc(200%)",
            "calc(2)",
            "calc(200%) calc(3)",
            "calc(-100%)",
        ],
    );
    reads(
        "scale",
        &[
            ("1%", "0.01"),
            ("100%", "1"),
            ("100 100", "100"),
            ("100% 100% 1", "1"),
            ("-100% -100%", "-1"),
            ("100% 200%", "1 2"),
            ("100 200 1", "100 200"),
            ("100% 200% 300%", "1 2 3"),
            ("calc(2 * 1) 3 calc(4 * 100%)", "calc(2) 3 calc(400%)"),
        ],
    );
    refuses(
        "scale",
        &[
            "100px",
            "100 200 300 400",
            "1 junk",
            "1 2 3 junk",
            "calc(100px)",
            "calc(1s) 2",
            "calc(180deg) 2 3",
        ],
    );
    computes(
        "scale",
        &[
            ("calc(200%)", "2"),
            ("calc(1 + 1)", "2"),
            ("calc(200%) calc(300%) calc(400%)", "2 3 4"),
            ("2 calc(300%)", "2 3"),
        ],
    );
}

#[test]
fn translate_drops_only_zero_lengths() {
    keeps(
        "translate",
        &[
            "none",
            "0px",
            "100%",
            "100px 0.1px",
            "100px 0%",
            "100% 200px",
            "100px 0px 300px",
            "100% 0% 200px",
            "0em 0em 100px",
            "calc(10% + 10px) calc(20% + 20px) calc(30em + 30px)",
        ],
    );
    reads(
        "translate",
        &[
            ("0", "0px"),
            ("100px 0px", "100px"),
            ("100px 200px 0px", "100px 200px"),
            ("100px 0px 0px", "100px"),
            ("1px 2px 0", "1px 2px"),
            ("100px calc(10px - 10%)", "100px calc(-10% + 10px)"),
        ],
    );
    refuses(
        "translate",
        &[
            "100deg",
            "100px 200px 300%",
            "100px 200px calc(30px + 30%)",
            "100px junk",
            "100px 200px 300px junk",
        ],
    );
}

#[test]
fn a_transform_list_keeps_its_functions_as_written() {
    keeps(
        "transform",
        &[
            "none",
            "matrix(1, 2, 3, 4, 5, 6)",
            "matrix(-0.1, -0.2, -0.3, -0.4, -0.5, -0.6)",
            "translate(1px)",
            "translate(1px, 0%)",
            "translateX(-4px)",
            "translateY(5%)",
            "scale(2)",
            "scale(3, 4)",
            "scaleX(7)",
            "scaleZ(4)",
            "scale3d(-0.5, 2.5, -3)",
            "rotate(90deg)",
            "rotate(0.25turn)",
            "rotate3d(1, 0, 0, 45deg)",
            "skew(90deg)",
            "skewX(90deg)",
            "perspective(10px)",
            "perspective(none)",
            "translate(1px, 2%) scale(3, 4) rotate(-90deg)",
            "translate(calc(50% + 2px))",
            "rotate(calc(90deg))",
        ],
    );
    reads(
        "transform",
        &[
            ("scale(250%)", "scale(2.5)"),
            ("scale(-500%, -620%)", "scale(-5, -6.2)"),
            ("scale3d(1, 200%, 3)", "scale3d(1, 2, 3)"),
            ("rotate(0)", "rotate(0deg)"),
            ("skew(0, -90deg)", "skew(0deg, -90deg)"),
            ("skewY(0)", "skewY(0deg)"),
            (
                "translate(calc((10px + 5px) * 2), 0)",
                "translate(calc(30px), 0px)",
            ),
            ("TRANSLATEX(1PX)", "translateX(1px)"),
        ],
    );
    refuses(
        "transform",
        &[
            "none scale(2)",
            "translateX(3%) none",
            "matrix(1, 2)",
            "translate(1px, 2px, 3px)",
            "translate(1px 2px)",
            "translate()",
            "translateX(-4px, 5px)",
            "translateZ(5%)",
            "scale(6, 7, 8)",
            "scaleX(1, 2)",
            "rotate(0, 0)",
            "rotate(1)",
            "rotate(0, 0, 0, 0)",
            "skew(0, 0, 0)",
            "scaleX(2), scaleY(3)",
            "perspective(1000)",
            "perspective(-1px)",
        ],
    );
}

#[test]
fn origins_keep_their_keywords() {
    reads(
        "transform-origin",
        &[
            ("left", "left center"),
            ("top", "center top"),
            ("-4%", "-4% center"),
            ("calc(2em + 3ex)", "calc(2em + 3ex) center"),
            ("right -4%", "right -4%"),
            ("-1px bottom 5px", "-1px bottom 5px"),
            ("center left 6px", "left center 6px"),
            ("bottom right 7px", "right bottom 7px"),
            ("-1px -2px -3px", "-1px -2px -3px"),
        ],
    );
    refuses(
        "transform-origin",
        &[
            "1px 2px 3%",
            "1px 2px left",
            "1px 2px 3px 4px",
            "1px left",
            "top 1px",
            "right left",
            "top bottom",
            "bottom 10% right 20%",
        ],
    );
    reads(
        "perspective-origin",
        &[
            ("10%", "10% center"),
            ("20% 30px", "20% 30px"),
            ("bottom 10% right 20%", "right 20% bottom 10%"),
            ("bottom right", "right bottom"),
            ("center left", "left center"),
            ("right 30% top 60px", "right 30% top 60px"),
            ("top", "center top"),
        ],
    );
    refuses(
        "perspective-origin",
        &[
            "auto",
            "1px 2px 3px",
            "left right",
            "bottom 10% top 20%",
            "center left 1px",
            "right 3% center",
            "left 4px top",
            "bottom right 8%",
        ],
    );
    computes(
        "perspective-origin",
        &[
            ("bottom 10% right 20%", "80% 90%"),
            ("right 30% top -60px", "70% -60px"),
            (
                "right 20px bottom 30px",
                "calc(100% - 20px) calc(100% - 30px)",
            ),
        ],
    );
}

#[test]
fn perspective_takes_non_negative_lengths() {
    keeps(
        "perspective",
        &[
            "none",
            "0px",
            "10px",
            "10em",
            "calc(10px)",
            "calc(-10px)",
            "calc(10em)",
        ],
    );
    refuses("perspective", &["1000", "-1px", "80%", "-10"]);
    computes(
        "perspective",
        &[("calc(10px)", "10px"), ("calc(-10px)", "0px")],
    );
}

#[test]
fn transform_box_names_a_reference_box() {
    keeps(
        "transform-box",
        &[
            "content-box",
            "border-box",
            "fill-box",
            "stroke-box",
            "view-box",
        ],
    );
    refuses(
        "transform-box",
        &["margin-box", "padding-box", "fill-box view-box"],
    );
}

#[test]
fn individual_transforms_interpolate_past_their_ends() {
    assert_eq!(halfway::<Rotate>("100deg", "180deg", -1.0), "20deg");
    assert_eq!(halfway::<Rotate>("none", "90deg", 1.5), "135deg");
    assert_eq!(
        halfway::<Rotate>("1 0 0 0deg", "0 1 0 10deg", 0.5),
        "y 5deg"
    );
    assert_eq!(
        halfway::<Rotate>("none", "7 -8 9 400grad", 0.25),
        "0.502571 -0.574367 0.646162 90deg"
    );
    assert_eq!(halfway::<Scale>("none", "4 3 2", -1.0), "-2 -1 0");
    assert_eq!(halfway::<Scale>("26 17 9", "2 1", 0.5), "14 9 5");
    assert_eq!(
        halfway::<Translate>("none", "200px 100px 400px", 0.25),
        "50px 25px 100px"
    );
    assert_eq!(halfway::<Translate>("-100px", "100px", 2.0), "300px");
}

#[test]
fn transform_lists_interpolate_function_by_function() {
    for (from, to, progress, expected) in [
        ("rotateY(0deg)", "rotateY(90deg)", 0.5, "rotateY(45deg)"),
        (
            "translate(10px)",
            "translate(20px, 40px)",
            0.5,
            "translate(15px, 20px)",
        ),
        (
            "translateX(10px)",
            "translateY(20px)",
            0.5,
            "translate(5px, 10px)",
        ),
        (
            "translate(0px)",
            "translateZ(20px)",
            0.5,
            "translate3d(0px, 0px, 10px)",
        ),
        ("scaleX(3)", "scale(1, 5)", 0.5, "scale(2, 3)"),
        (
            "none",
            "rotate(90deg) scale(3)",
            0.5,
            "rotate(45deg) scale(2)",
        ),
        (
            "rotate(90deg)",
            "rotate(0deg) scale(3)",
            0.5,
            "rotate(45deg) scale(2)",
        ),
        (
            "perspective(400px)",
            "perspective(500px)",
            0.5,
            "perspective(444.44446px)",
        ),
        (
            "perspective(none)",
            "perspective(500px)",
            0.5,
            "perspective(1000px)",
        ),
        (
            "rotate3d(1, 1, 0, 0deg)",
            "rotate3d(0, 1, 0, 90deg)",
            0.4,
            "rotate3d(0, 1, 0, 36deg)",
        ),
        (
            "skew(10deg)",
            "skew(30deg, 20deg)",
            0.5,
            "skew(20deg, 10deg)",
        ),
    ] {
        assert_eq!(
            halfway::<Transform>(from, to, progress),
            expected,
            "{from} to {to}"
        );
    }
    let mixed = halfway::<Transform>(
        "rotate(0deg) skewX(0deg)",
        "rotate(90deg) translateX(10px)",
        0.5,
    );
    assert!(mixed.starts_with("rotate(45deg) matrix("), "{mixed}");
}

#[test]
fn a_turn_starts_as_it_was_written() {
    assert_eq!(halfway::<Rotate>("x 10deg", "y 370deg", 0.0), "x 10deg");
    assert_eq!(halfway::<Rotate>("x 10deg", "y 30deg", 1.0), "y 30deg");
}

#[test]
fn a_transform_may_turn_round_any_number_of_times() {
    let box_size = (200.0, 100.0);
    let read = |css: &str| css.parse::<Transform>().expect(css);
    let ends = [
        read("rotate(20deg) translateX(10%)"),
        read("translateX(50%) rotate(-40deg) scale(2)"),
    ];
    let whole = |transform: &Transform| transform.to_matrix_3d(16.0, box_size).expect("a matrix");
    let mut transform = ends[0].clone();
    let mut matrix = whole(&transform);
    for turn in 0..200 {
        let end = &ends[(turn + 1) % 2];
        transform = transform.between(end, 0.4).expect("a transform between");
        matrix = matrix
            .interpolate(&whole(end), 0.4)
            .expect("a matrix between");
        for (cell, expected) in whole(&transform).0.iter().zip(matrix.0) {
            assert!((cell - expected).abs() < 1e-2, "{turn}: {cell} {expected}");
        }
    }
}
