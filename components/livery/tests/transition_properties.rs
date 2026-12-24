use livery::cascade::{DeclaredValue, parse_declaration_block};
use livery::media::ViewportSizes;
use livery::values::{
    CssValue, Direction, RelativeLengthEnvironment, ResolveViewport, TimingFunction,
    TransitionProperty, TreeCounts, WritingMode,
};
use livery::{
    PropertyId, PropertyValue, canonicalize_specified_value, reconstruct_specified_shorthand,
};

const LONGHANDS: [&str; 5] = [
    "transition-property",
    "transition-duration",
    "transition-timing-function",
    "transition-delay",
    "transition-behavior",
];

fn page() -> RelativeLengthEnvironment<'static> {
    RelativeLengthEnvironment::viewport(ViewportSizes::uniform(800.0, 600.0))
        .with_tree_counts(TreeCounts::new(2, 2))
}

fn specified(property: &str, css: &str) -> Option<String> {
    canonicalize_specified_value(property, css)
}

fn computed(property: &str, css: &str) -> String {
    let id = PropertyId::from_css_name(property).unwrap();
    PropertyValue::parse(id, css)
        .unwrap_or_else(|error| panic!("{property}: {css}: {error}"))
        .resolve_relative_lengths(page())
        .to_css_string()
}

fn accepts(property: &str, cases: &[(&str, &str)]) {
    for (css, expected) in cases {
        assert_eq!(
            specified(property, css).as_deref(),
            Some(*expected),
            "{property}: {css}"
        );
    }
}

fn refuses(property: &str, cases: &[&str]) {
    for css in cases {
        assert_eq!(specified(property, css), None, "{property}: {css}");
        assert!(
            !parse_declaration_block(&format!("{property}: {css}"))
                .errors
                .is_empty(),
            "{property}: {css}"
        );
    }
}

fn same<'a>(cases: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    cases.iter().map(|css| (*css, *css)).collect()
}

#[test]
fn a_transition_property_is_any_list_of_names() {
    accepts(
        "transition-property",
        &same(&[
            "none",
            "all",
            "one",
            "one-two-three",
            "one, two, three",
            "width, all",
            "width, top, width",
            "all, top, all",
            "left, top, right, bottom",
        ]),
    );
    accepts(
        "transition-property",
        &[("ALL, INVALID, SYNTAX, SRC", "all, INVALID, SYNTAX, SRC")],
    );
    refuses(
        "transition-property",
        &["one two three", "1, 2, 3", "none, one", ""],
    );
    for keyword in [
        "initial",
        "inherit",
        "unset",
        "revert",
        "revert-layer",
        "default",
        "none",
    ] {
        refuses(
            "transition-property",
            &[&format!("top, {keyword}"), &format!("{keyword}, top")],
        );
    }
}

#[test]
fn times_keep_their_unit_until_they_are_computed() {
    accepts(
        "transition-duration",
        &same(&["0s", "500ms", "1s, 2s", "calc(6s)"]),
    );
    refuses(
        "transition-duration",
        &["infinite", "-500ms", "1s 2s", "1s, initial", "initial, 1s"],
    );
    assert_eq!(computed("transition-duration", "500ms"), "0.5s");
    assert_eq!(computed("transition-duration", "calc(2 * 3s)"), "6s");
    assert_eq!(computed("transition-duration", "20s, 10s"), "20s, 10s");
    assert_eq!(computed("transition-duration", "calc(1s - 3s)"), "0s");

    accepts(
        "transition-delay",
        &same(&["0s", "500ms", "1s, 2s", "-1s, -2s"]),
    );
    refuses(
        "transition-delay",
        &[
            "infinite",
            "0",
            "500ms 0.5s",
            "-3s, initial",
            "initial, -3s",
        ],
    );
    assert_eq!(
        computed("transition-delay", "-500ms, calc(2 * 3s)"),
        "-0.5s, 6s"
    );
}

#[test]
fn timing_functions_follow_the_grammar() {
    accepts(
        "transition-timing-function",
        &same(&[
            "linear",
            "ease",
            "ease-in",
            "ease-out",
            "ease-in-out",
            "cubic-bezier(0.1, 0.2, 0.8, 0.9)",
            "cubic-bezier(0, -2, 1, 3)",
            "cubic-bezier(0, 0.7, 1, 1.3)",
            "steps(4)",
            "steps(4, start)",
            "steps(2, jump-start)",
            "steps(2, jump-both)",
            "steps(2, jump-none)",
            "steps(calc(-10), start)",
            "steps(calc(1), jump-none)",
            "linear, ease, linear",
            "linear(0 0%, 0.5 50%, 1 100%)",
            "linear(0, 1)",
            "linear(-10 -10%, -5 -5%, 0, 5, 10)",
            "linear(0 calc(0%), 0 calc(100%))",
            "linear(0 0% 50%, 1 50% 100%)",
            "linear(0, 0.5 25% 75%, 1 100% 100%)",
        ]),
    );
    accepts(
        "transition-timing-function",
        &[
            ("step-start", "steps(1, start)"),
            ("step-end", "steps(1)"),
            ("steps(2, end)", "steps(2)"),
            ("steps(2, jump-end)", "steps(2)"),
            ("steps(calc(5 / 2), start)", "steps(calc(2.5), start)"),
            (
                "cubic-bezier(calc(-2), calc(0.7 / 2), calc(1.5), calc(0))",
                "cubic-bezier(calc(-2), calc(0.35), calc(1.5), calc(0))",
            ),
            ("linear( 0% 0, 100% 1 )", "linear(0 0%, 1 100%)"),
        ],
    );
    refuses(
        "transition-timing-function",
        &[
            "auto",
            "ease-in ease-out",
            "cubic-bezier(foobar)",
            "cubic-bezier(1, 2, 3)",
            "cubic-bezier(1, 2, 3, infinite)",
            "cubic-bezier(1, 2, 3, 4, 5)",
            "cubic-bezier(-0.1, 0.1, 0.5, 0.9)",
            "cubic-bezier(0.5, 0.1, 1.1, 0.9)",
            "steps(foobar)",
            "steps(3.3, end)",
            "steps(3, top)",
            "steps(-3, top)",
            "steps(0, jump-start)",
            "steps(0, jump-end)",
            "steps(0, jump-both)",
            "steps(1, jump-none)",
            "steps(2,()start)",
            "steps(2, ()start)",
            "steps(2())",
            "steps(2,())",
            "initial, cubic-bezier(0, -2, 1, 3)",
            "cubic-bezier(0, -2, 1, 3), initial",
            "linear()",
            "linear(0)",
            "linear(100%)",
            "linear(0% 1 50%)",
            "linear(0 0% 100%)",
            "linear(0% 50% 100% 0, 1)",
            "linear(0%, 100%)",
            "linear(0 calc(50px - 50%), 0 100%)",
            "linear(0 calc(50%, 50%), 0 100%)",
        ],
    );
    for (css, expected) in [
        ("steps(calc(-10), start)", "steps(1, start)"),
        ("steps(calc(5 / 2), start)", "steps(3, start)"),
        ("steps(calc(1), jump-none)", "steps(2, jump-none)"),
        (
            "cubic-bezier(calc(-2), calc(0.7 / 2), calc(1.5), calc(0))",
            "cubic-bezier(0, 0.35, 1, 0)",
        ),
        ("linear(0, 1)", "linear(0 0%, 1 100%)"),
        (
            "linear(-10 -10%, -5 -5%, 0, 5, 10)",
            "linear(-10 -10%, -5 -5%, 0 30%, 5 65%, 10 100%)",
        ),
        (
            "linear(0, 0.5 25% 75%, 1 100% 100%)",
            "linear(0 0%, 0.5 25%, 0.5 75%, 1 100%, 1 100%)",
        ),
        (
            "linear(0, 0 40%, 1, 0.5, 1)",
            "linear(0 0%, 0 40%, 1 60%, 0.5 80%, 1 100%)",
        ),
        (
            "linear(0 20%, 0.5 10%, 1)",
            "linear(0 20%, 0.5 20%, 1 100%)",
        ),
    ] {
        assert_eq!(
            computed("transition-timing-function", css),
            expected,
            "{css}"
        );
    }
}

#[test]
fn a_line_through_points_is_followed_and_extended() {
    let sample = |css: &str, progress: f64| {
        css.parse::<TimingFunction>()
            .unwrap()
            .computed()
            .sample(progress)
    };
    for (css, expected) in [
        ("linear(0, 1.5, 1)", [0.0, 0.75, 1.5, 1.25, 1.0]),
        ("linear(1, -0.5, 0)", [1.0, 0.25, -0.5, -0.25, 0.0]),
        (
            "linear(0.2 0% 25%, 0.4 25% 50%, 0.6 50% 75%, 0.8 75%)",
            [0.2, 0.4, 0.6, 0.8, 0.8],
        ),
        ("linear(0, 1 50%, 1 40%)", [0.0, 0.5, 1.0, 1.0, 1.0]),
        ("linear(0 25%, 1 75%)", [-0.5, 0.0, 0.5, 1.0, 1.5]),
        ("linear(0, 0.9 200%, 1)", [0.0, 0.1125, 0.225, 0.3375, 0.45]),
    ] {
        for (index, expected) in expected.into_iter().enumerate() {
            let progress = index as f64 / 4.0;
            let output = sample(css, progress);
            assert!(
                (output - expected).abs() < 1e-5,
                "{css} at {progress}: {output} instead of {expected}"
            );
        }
    }
}

#[test]
fn the_shorthand_takes_its_parts_in_any_order() {
    accepts(
        "transition",
        &same(&[
            "1s",
            "cubic-bezier(0, -2, 1, 3)",
            "1s -3s",
            "none",
            "top",
            "all",
            "all, all",
            "initial",
        ]),
    );
    accepts(
        "transition",
        &[
            ("all 1s", "1s"),
            (
                "1s -3s cubic-bezier(0, -2, 1, 3) top",
                "top 1s cubic-bezier(0, -2, 1, 3) -3s",
            ),
            (
                "1s -3s, cubic-bezier(0, -2, 1, 3) top",
                "1s -3s, top cubic-bezier(0, -2, 1, 3)",
            ),
            ("allow-discrete display", "display allow-discrete"),
            (
                "allow-discrete display 3s ease-in-out 1s",
                "display 3s ease-in-out 1s allow-discrete",
            ),
            (
                "display 3s allow-discrete ease-in-out 1s",
                "display 3s ease-in-out 1s allow-discrete",
            ),
            (
                "allow-discrete display, normal opacity, color",
                "display allow-discrete, opacity, color",
            ),
        ],
    );
    refuses(
        "transition",
        &[
            "1s 2s 3s",
            "-1s -2s",
            "steps(1) steps(2)",
            "none top",
            "none, top",
            "initial 1s",
            "asdf display",
            "display asdf",
        ],
    );
}

#[test]
fn the_shorthand_sets_five_lists_of_one_length() {
    for (css, expected) in [
        (
            "1s -3s cubic-bezier(0, -2, 1, 3) top",
            ["top", "1s", "cubic-bezier(0, -2, 1, 3)", "-3s", "normal"],
        ),
        (
            "1s -3s, cubic-bezier(0, -2, 1, 3) top",
            [
                "all, top",
                "1s, 0s",
                "ease, cubic-bezier(0, -2, 1, 3)",
                "-3s, 0s",
                "normal, normal",
            ],
        ),
        (
            "cubic-bezier(0, -2, 1, 3) top, 1s -3s",
            [
                "top, all",
                "0s, 1s",
                "cubic-bezier(0, -2, 1, 3), ease",
                "0s, -3s",
                "normal, normal",
            ],
        ),
        ("none", ["none", "0s", "ease", "0s", "normal"]),
    ] {
        let block = parse_declaration_block(&format!("transition: {css}"));
        assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
        let set = block
            .declarations
            .iter()
            .map(|declaration| {
                let DeclaredValue::Value(value) = &declaration.value else {
                    panic!("{css}: {:?}", declaration.value);
                };
                (declaration.property.metadata().name, value.to_css_string())
            })
            .collect::<Vec<_>>();
        let expected = LONGHANDS
            .into_iter()
            .zip(expected.map(str::to_owned))
            .collect::<Vec<_>>();
        assert_eq!(set, expected, "{css}");
    }
}

#[test]
fn lists_of_different_lengths_have_no_shorthand() {
    let text = |values: [&str; 5]| {
        let components = LONGHANDS
            .into_iter()
            .zip(values)
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect::<Vec<_>>();
        reconstruct_specified_shorthand("transition", &components)
    };
    assert_eq!(
        text(["all", "0s", "ease", "1s", "normal"]).as_deref(),
        Some("0s 1s")
    );
    assert_eq!(
        text(["all", "0s", "ease", "0s", "normal"]).as_deref(),
        Some("all")
    );
    assert_eq!(
        text([
            "top, left",
            "1s, 2s",
            "ease, linear",
            "0s, 0s",
            "normal, normal"
        ])
        .as_deref(),
        Some("top 1s, left 2s linear")
    );
    assert_eq!(text(["top, left", "1s", "ease", "0s", "normal"]), None);
}

#[test]
fn a_property_takes_the_last_item_that_names_it() {
    let position = |css: &str, property| {
        TransitionProperty::parse_css(css)
            .unwrap()
            .resolve_relative_lengths(page())
            .position(property, WritingMode::HorizontalTb, Direction::Ltr)
    };
    assert_eq!(position("all", PropertyId::Width), Some(0));
    assert_eq!(position("none", PropertyId::Width), None);
    assert_eq!(position("width, all, width", PropertyId::Width), Some(2));
    assert_eq!(position("width, all, width", PropertyId::Height), Some(1));
    assert_eq!(position("WIDTH", PropertyId::Width), Some(0));
    assert_eq!(position("margin, border", PropertyId::MarginLeft), Some(0));
    assert_eq!(
        position("margin, border", PropertyId::BorderTopColor),
        Some(1)
    );
    assert_eq!(position("something, else", PropertyId::Width), None);
    assert_eq!(position("inline-size", PropertyId::Width), Some(0));
    assert_eq!(position("inline-size", PropertyId::Height), None);
    assert_eq!(position("font-stretch", PropertyId::FontWidth), Some(0));

    let vertical = TransitionProperty::parse_css("inline-size").unwrap();
    assert_eq!(
        vertical.position(PropertyId::Height, WritingMode::VerticalRl, Direction::Ltr),
        Some(0)
    );
}
