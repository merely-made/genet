use livery::cascade::{DeclaredValue, Origin, parse_declaration_block};
use livery::stylesheet::{CssRule, Stylesheet};
use livery::values::{AnimationIterationCount, AnimationName, TimingFunction};
use livery::{
    ComputedValues, InlineShorthandExpansion, PropertyId, canonicalize_specified_value,
    classify_specified_shorthand, computed_shorthand,
};

fn text(name: &str, value: &str) -> Option<String> {
    canonicalize_specified_value(name, value)
}

fn written(name: &str, values: &[(&str, &str)]) {
    for (value, expected) in values {
        assert_eq!(
            text(name, value).as_deref(),
            Some(*expected),
            "{name}: {value}"
        );
    }
}

fn same(name: &str, values: &[&str]) {
    for value in values {
        written(name, &[(value, value)]);
    }
}

fn refused(name: &str, values: &[&str]) {
    for value in values {
        assert_eq!(text(name, value), None, "{name}: {value}");
    }
}

fn parts(value: &str) -> Vec<String> {
    let InlineShorthandExpansion::Expanded(parts) =
        classify_specified_shorthand("animation", value)
    else {
        panic!("{value}");
    };
    parts.into_iter().map(|part| part.value).collect()
}

fn styled(css: &str) -> ComputedValues {
    let block = parse_declaration_block(css);
    assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
    let mut values = ComputedValues::default();
    for declaration in block.declarations {
        let DeclaredValue::Value(value) = declaration.value else {
            panic!("{css}");
        };
        values.set(declaration.property, value).unwrap();
    }
    values
}

#[test]
fn every_part_of_an_animation_is_a_list() {
    same("animation-delay", &["1s, -2s"]);
    same(
        "animation-direction",
        &["normal, reverse, alternate, alternate-reverse"],
    );
    same("animation-duration", &["auto", "1s, 2s, 3s"]);
    same("animation-fill-mode", &["none, backwards, forwards, both"]);
    same("animation-iteration-count", &["0", "4.5", "0, infinite, 3"]);
    same("animation-play-state", &["running, paused"]);
    refused(
        "animation-duration",
        &["-3s", "0", "infinite", "1s 2s", "initial, 1s"],
    );
    refused(
        "animation-iteration-count",
        &["auto", "-2", "3 4", "4, initial"],
    );
    refused(
        "animation-direction",
        &["auto", "normal reverse", "reverse, initial"],
    );
}

#[test]
fn names_are_words_or_strings() {
    same(
        "animation-name",
        &[
            "foo",
            "Both",
            "infinite",
            "first, second",
            "\"none\", both",
            "\"INITIAL\"",
        ],
    );
    written(
        "animation-name",
        &[
            ("NONE", "none"),
            ("\"something\"", "something"),
            ("\"multi word string\"", "multi\\ word\\ string"),
        ],
    );
    refused(
        "animation-name",
        &["12", "one two", "one, initial", "default, two", "\"\""],
    );
}

#[test]
fn the_shorthand_sorts_its_parts_and_writes_the_shortest_text() {
    same(
        "animation",
        &[
            "1s",
            "1s -3s",
            "4",
            "reverse",
            "both",
            "paused",
            "none",
            "anim",
            "none, none",
            "1s infinite spin",
            "ease ease",
            "infinite infinite",
            "none forwards",
            "normal normal",
            "running paused",
        ],
    );
    written(
        "animation",
        &[
            (
                "anim paused both reverse 4 1s -3s cubic-bezier(0, -2, 1, 3)",
                "1s cubic-bezier(0, -2, 1, 3) -3s 4 reverse both paused anim",
            ),
            (
                "anim paused both reverse, 4 1s -3s cubic-bezier(0, -2, 1, 3)",
                "reverse both paused anim, 1s cubic-bezier(0, -2, 1, 3) -3s 4",
            ),
            ("spin 1s ease 0s 1 normal none running", "1s spin"),
            ("\"none\" 1s", "1s \"none\""),
        ],
    );
    refused(
        "animation",
        &[
            "1s 2s 3s",
            "-1s -2s",
            "-1s 2s",
            "steps(1) steps(2)",
            "1 2",
            "a b",
            "1s,",
            "reverse alternate alternate-reverse anim",
            "paused running paused anim",
        ],
    );
    assert_eq!(
        parts("anim paused both reverse, 4 1s -3s linear"),
        [
            "auto, 1s",
            "ease, linear",
            "0s, -3s",
            "1, 4",
            "reverse, normal",
            "both, none",
            "paused, running",
            "anim, none",
        ]
    );
}

#[test]
fn a_style_writes_the_shorthand_only_for_lists_of_one_length() {
    let read = |css: &str| computed_shorthand("animation", &styled(css));
    assert_eq!(read("").as_deref(), Some("none"));
    assert_eq!(read("animation-delay: 1s").as_deref(), Some("0s 1s"));
    assert_eq!(read("animation: 1s a, 2s b").as_deref(), Some("1s a, 2s b"));
    assert_eq!(read("animation: 1s a; animation-name: a, b"), None);
    let twice = styled("animation: 1s a, 2s b; animation-iteration-count: infinite");
    assert_eq!(
        twice.animation_iteration_count.cycled(1),
        &AnimationIterationCount::Infinite
    );
    assert_eq!(
        twice.animation_name.cycled(1),
        &AnimationName::Name("b".into())
    );
}

#[test]
fn a_step_holds_back_before_the_animation_starts() {
    let steps = |css: &str, at: f64, before: bool| {
        css.parse::<TimingFunction>().unwrap().sample_in(at, before)
    };
    assert_eq!(steps("steps(1, jump-start)", 0.0, false), 1.0);
    assert_eq!(steps("steps(1, jump-start)", 0.0, true), 0.0);
    assert_eq!(steps("steps(4, jump-start)", 0.5, true), 0.5);
    assert_eq!(steps("steps(4)", 0.0, true), 0.0);
    assert_eq!(steps("steps(4)", 1.0, true), 0.75);
}

#[test]
fn keyframes_have_names_offsets_and_only_the_properties_that_animate() {
    let sheet = Stylesheet::parse(
        "@keyframes \"one two\" { \
           from, calc(20% + 5%) { margin-top: 1px !important; margin-left: 2px; \
             animation-name: other; animation-timing-function: linear } \
           10%, -1% { opacity: 0 } \
           to { opacity: 1 } } \
         @keyframes none { to { opacity: 1 } } \
         @keyframes initial { to { opacity: 1 } }",
        Origin::Author,
    );
    let names: Vec<_> = sheet
        .keyframes()
        .iter()
        .map(|entry| entry.rule().name())
        .collect();
    assert_eq!(names, ["one two"]);
    let keyframes = sheet.keyframes()[0].rule();
    let offsets: Vec<_> = keyframes
        .steps()
        .into_iter()
        .map(|(offset, _)| offset)
        .collect();
    assert_eq!(offsets, [0.0, 0.25, 1.0]);
    let properties: Vec<_> = keyframes.frames()[0]
        .declarations()
        .declarations
        .iter()
        .map(|declaration| declaration.property)
        .collect();
    assert_eq!(
        properties,
        [PropertyId::MarginLeft, PropertyId::AnimationTimingFunction]
    );
    assert!(matches!(sheet.items()[0], CssRule::Keyframes(_)));
}
