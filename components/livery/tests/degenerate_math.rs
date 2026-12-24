use livery::media::ViewportSizes;
use livery::values::{LengthPercentage, RelativeLengthEnvironment};
use livery::{PropertyId, PropertyValue, canonicalize_specified_value};

const PAGE: RelativeLengthEnvironment =
    RelativeLengthEnvironment::viewport(ViewportSizes::uniform(800.0, 600.0));

const PLENTY: f32 = 1e6;

fn reads(name: &str, cases: &[(&str, &str)]) {
    for (value, expected) in cases {
        assert_eq!(
            canonicalize_specified_value(name, value).as_deref(),
            Some(*expected),
            "{name}: {value}"
        );
    }
}

fn computed(name: &str, value: &str) -> String {
    let property = PropertyId::from_css_name(name).expect(name);
    PropertyValue::parse(property, value)
        .unwrap_or_else(|error| panic!("{name}: {value}: {error}"))
        .resolve_relative_lengths(PAGE)
        .to_css_string()
}

fn computes(name: &str, cases: &[(&str, &str)]) {
    for (value, expected) in cases {
        assert_eq!(computed(name, value), *expected, "{name}: {value}");
    }
}

fn used(value: &str) -> f32 {
    value
        .parse::<LengthPercentage>()
        .unwrap_or_else(|error| panic!("{value}: {error}"))
        .resolve_relative(PAGE)
        .to_px(16.0, 16.0, 800.0)
}

const RESULTS: &[(&str, &str)] = &[
    ("1UNIT * NaN", "NaN"),
    ("1UNIT * nan", "NaN"),
    ("1UNIT * infinity / infinity", "NaN"),
    ("1UNIT * 0 * infinity", "NaN"),
    ("1UNIT * (infinity + -infinity)", "NaN"),
    ("1UNIT * (infinity - infinity)", "NaN"),
    ("1UNIT * infinity", "infinity"),
    ("1UNIT * -infinity", "-infinity"),
    ("1UNIT * iNFinIty", "infinity"),
    ("1UNIT * (-infinity + -infinity)", "-infinity"),
    ("1UNIT * 1/infinity", "0"),
    ("1UNIT * -infinity * -infinity", "infinity"),
    ("1 * max(INFinity*3UNIT, 0UNIT)", "infinity"),
    ("1 * min(inFInity*4UNIT, 0UNIT)", "0"),
    ("1 * max(nAn*2UNIT, 0UNIT)", "NaN"),
    ("1 * clamp(-INFINITY*20UNIT, 0UNIT, infiniTY*10UNIT)", "0"),
    ("1UNIT * max(NaN, min(0,10))", "NaN"),
    ("1UNIT * max(0, min(NaN, 10))", "NaN"),
    ("1UNIT * clamp(0, 10, NaN)", "NaN"),
    ("1UNIT * clamp(-inFinity, infinity, 10)", "10"),
    ("10UNIT * 0 / 0", "NaN"),
    ("10UNIT / 0", "infinity"),
    ("10UNIT / (2 - (-62 + 64))", "infinity"),
    ("10UNIT * (1 / (2 - 2))", "infinity"),
    ("1UNIT * min(1/0, 0)", "0"),
    ("1UNIT * clamp(-1/0, 1/0, 10)", "10"),
];

fn result_in(result: &str, unit: &str) -> String {
    match result.parse::<i32>() {
        Ok(number) => format!("calc({number}{unit})"),
        Err(_) if unit.is_empty() => format!("calc({result})"),
        Err(_) => format!("calc({result} * 1{unit})"),
    }
}

#[test]
fn infinite_and_undefined_results_are_kept_as_written() {
    for (name, unit, around) in [
        ("width", "px", ["", ""]),
        ("opacity", "", ["", ""]),
        ("transform", "deg", ["rotate(", ")"]),
        ("transition-delay", "s", ["", ""]),
    ] {
        for (expression, result) in RESULTS {
            let value = |inner: &str| format!("{}{inner}{}", around[0], around[1]);
            let written = value(&format!("calc({})", expression.replace("UNIT", unit)));
            let expected = value(&result_in(result, unit));
            reads(name, &[(&written, &expected)]);
        }
    }
    reads(
        "width",
        &[
            ("calc(1in * NaN)", "calc(NaN * 1px)"),
            ("calc(1% * NaN)", "calc(NaN * 1%)"),
            ("calc(1% * -infinity)", "calc(-infinity * 1%)"),
            ("calc(NaN * 1px)", "calc(NaN * 1px)"),
            ("abs(-12px)", "calc(12px)"),
            ("abs(10% - 1em)", "abs(calc(10% - 1em))"),
        ],
    );
}

#[test]
fn undefined_lengths_are_zero_and_infinite_ones_are_very_long() {
    for value in [
        "calc(NaN * 1px)",
        "calc(NaN * 1rem)",
        "calc(10.135262721212548pc - 199pt / NaN)",
        "max(15px, NaN * 1px)",
        "min(NaN * 1px, -15px)",
        "min(50%, NaN * 1px)",
        "max(NaN * 1px, 50%)",
        "clamp(50%, NaN * 1px, 100px)",
        "clamp(10px, 50%, NaN * 1px)",
        "calc(min(50%, NaN * 1px) + 10px)",
        "calc(infinity * 1px - infinity * 1%)",
        "calc(infinity * 1px - max(infinity * 1%, 0%))",
        "calc(NaN * 1%)",
    ] {
        assert_eq!(used(value), 0.0, "{value}");
    }
    for value in [
        "calc(infinity * 1px)",
        "calc(infinity * 1%)",
        "calc(infinity * 1cm)",
        "calc(infinity * 1px + infinity * 1%)",
        "calc(max(infinity * 1px, 10px))",
        "calc(1px / 0)",
        "calc(1vw / 0)",
        "1e39px",
        "1e39%",
        "3e38em",
        "calc(3e38px + 3e38px)",
        "calc(3e38px * 10 + 1%)",
    ] {
        assert!(used(value) > PLENTY && used(value).is_finite(), "{value}");
    }
    for value in [
        "calc(-infinity * 1px)",
        "calc(min(1px, -infinity * 1%))",
        "calc(max(10000px, 0px) + min(-infinity * 1px, infinity * 1px))",
        "calc(-infinity * 1px - infinity * 1px)",
        "calc(-1px / 0)",
        "-1e39px",
    ] {
        assert!(used(value) < -PLENTY && used(value).is_finite(), "{value}");
    }
    computes(
        "width",
        &[
            ("calc(NaN * 1px)", "0px"),
            ("calc(1px / 0)", "33554432px"),
            ("min(10px, NaN * 1px)", "0px"),
        ],
    );
}

#[test]
fn undefined_and_infinite_results_end_at_the_range() {
    computes(
        "opacity",
        &[
            ("calc(NaN)", "0"),
            ("calc(1 / 0)", "1"),
            ("calc(-1 / 0)", "0"),
            ("1e39", "1"),
        ],
    );
    computes(
        "z-index",
        &[
            ("calc(NaN)", "0"),
            ("calc(1 / 0)", "2147483647"),
            ("calc(-infinity)", "-2147483648"),
        ],
    );
    computes(
        "transform",
        &[
            ("rotate(calc(infinity * 1deg))", "rotate(0deg)"),
            ("rotate(calc(-infinity * 1turn))", "rotate(0deg)"),
            ("rotate(calc(NaN * 1rad))", "rotate(0deg)"),
        ],
    );
    computes(
        "rotate",
        &[("calc(1deg / 0)", "0deg"), ("calc(NaN * 1grad)", "0deg")],
    );
    computes("transition-duration", &[("calc(NaN * 1s)", "0s")]);
    for (name, value, positive) in [
        ("transition-duration", "calc(infinity * 1s)", true),
        ("transition-delay", "calc(-infinity * 1s)", false),
        ("scale", "calc(infinity)", true),
        ("scale", "calc(-infinity * 10)", false),
        ("scale", "calc(infinity * 100%)", true),
        ("scale", "1e39", true),
    ] {
        let text = computed(name, value);
        let number = text.trim_end_matches('s').parse::<f32>().expect(&text);
        assert!(number.is_finite(), "{name}: {value}: {text}");
        assert!(
            if positive {
                number > PLENTY
            } else {
                number < -PLENTY
            },
            "{name}: {value}: {text}"
        );
    }
    computes(
        "color",
        &[
            ("rgb(calc(infinity), 0, 0)", "rgb(255, 0, 0)"),
            ("rgb(0, 0, calc(-infinity))", "rgb(0, 0, 0)"),
            ("rgb(calc(0 / 0), 0, 0)", "rgb(0, 0, 0)"),
            ("rgba(0, 0, 0, calc(infinity))", "rgb(0, 0, 0)"),
            ("rgba(0, 0, 0, calc(NaN))", "rgba(0, 0, 0, 0)"),
            ("rgb(1e39 0 0)", "rgb(255, 0, 0)"),
            ("hsl(calc(infinity) 100% 50%)", "rgb(255, 0, 0)"),
            ("hsl(calc(NaN) 100% 50%)", "rgb(255, 0, 0)"),
            ("lch(calc(infinity) 0 0)", "lch(100 0 0)"),
            ("lch(50 calc(infinity) 0)", "lch(50 calc(infinity) 0)"),
            ("lch(50 calc(-infinity) 0)", "lch(50 0 0)"),
            ("lch(50 10 calc(infinity))", "lch(50 10 0)"),
            ("oklch(0.5 0.1 calc(NaN))", "oklch(0.5 0.1 0)"),
            ("color(srgb calc(NaN) 0 0)", "color(srgb 0 0 0)"),
        ],
    );
}

#[test]
fn math_is_worked_out_however_many_operands_wait() {
    let nested = |function: &str, operand: &str, last: &str, depth: usize| {
        let opening = format!("{function}({operand}, ").repeat(depth);
        format!("{opening}{last}{}", ")".repeat(depth))
    };
    for depth in 1..=11 {
        assert_eq!(used(&nested("max", "1%", "1px", depth)), 8.0, "{depth}");
        assert_eq!(used(&nested("min", "1%", "1px", depth)), 1.0, "{depth}");
    }
    let sum = format!("min(1%, 1px * {}1{})", "(1 + ".repeat(9), ")".repeat(9));
    assert_eq!(used(&sum), 8.0);
}
