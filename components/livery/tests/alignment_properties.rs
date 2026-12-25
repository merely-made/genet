use livery::cascade::{DeclaredValue, parse_declaration_block};
use livery::{ComputedValues, PropertyId, canonicalize_specified_value, computed_shorthand};

const BASELINES: [(&str, &str); 3] = [
    ("baseline", "baseline"),
    ("first baseline", "baseline"),
    ("last baseline", "last baseline"),
];

const POSITIONS: [(&str, &str); 7] = [
    ("center", "center"),
    ("start", "start"),
    ("end", "end"),
    ("flow-start", "flow-start"),
    ("flow-end", "flow-end"),
    ("flex-start", "flow-start"),
    ("flex-end", "flow-end"),
];

fn style(css: &str, parent: Option<&ComputedValues>) -> ComputedValues {
    let block = parse_declaration_block(css);
    assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
    let mut style = ComputedValues::default();
    for declaration in block.declarations {
        let DeclaredValue::Value(value) = declaration.value else {
            panic!("{css}");
        };
        style.set(declaration.property, value).unwrap();
    }
    style.compute_alignment(parent);
    style
}

fn computed(property: &str, css: &str) -> String {
    let style = style(&format!("{property}: {css}"), None);
    match PropertyId::from_css_name(property) {
        Some(id) => style.get(id).to_css_string(),
        None => computed_shorthand(property, &style).unwrap(),
    }
}

fn reads(property: &str, css: &str, specified: &str, wanted: &str) {
    assert_eq!(
        canonicalize_specified_value(property, css).as_deref(),
        Some(specified),
        "{property}: {css}"
    );
    assert_eq!(computed(property, css), wanted, "{property}: {css}");
}

fn refuses(property: &str, cases: &[&str]) {
    for css in cases {
        assert_eq!(
            canonicalize_specified_value(property, css),
            None,
            "{property}: {css}"
        );
        assert!(
            !parse_declaration_block(&format!("{property}: {css}"))
                .errors
                .is_empty(),
            "{property}: {css}"
        );
    }
}

fn reads_with_overflow(property: &str, positions: &[(&str, &str)]) {
    for (css, wanted) in positions {
        reads(property, css, css, wanted);
        for overflow in ["safe", "unsafe"] {
            let css = format!("{overflow} {css}");
            reads(property, &css, &css, &format!("{overflow} {wanted}"));
        }
    }
}

#[test]
fn self_alignments_read_and_compute_as_specified() {
    for property in ["align-self", "justify-self", "align-items", "justify-items"] {
        reads(property, "stretch", "stretch", "stretch");
        for (css, wanted) in BASELINES {
            reads(property, css, wanted, wanted);
        }
        reads_with_overflow(property, &POSITIONS);
        reads_with_overflow(
            property,
            &[
                ("normal", "normal"),
                ("self-start", "self-start"),
                ("self-end", "self-end"),
            ],
        );
    }
    for property in ["align-self", "justify-self"] {
        reads(property, "auto", "auto", "auto");
        reads_with_overflow(property, &[("anchor-center", "anchor-center")]);
    }
    for property in ["justify-self", "justify-items"] {
        reads_with_overflow(property, &[("left", "left"), ("right", "right")]);
    }
}

#[test]
fn content_alignments_read_and_compute_as_specified() {
    for property in ["align-content", "justify-content"] {
        for css in [
            "normal",
            "stretch",
            "space-between",
            "space-around",
            "space-evenly",
        ] {
            reads(property, css, css, css);
        }
        reads_with_overflow(property, &POSITIONS);
    }
    for (css, wanted) in BASELINES {
        reads("align-content", css, wanted, wanted);
    }
    reads_with_overflow("justify-content", &[("left", "left"), ("right", "right")]);
}

#[test]
fn a_property_refuses_the_keywords_of_the_others() {
    for property in [
        "align-self",
        "justify-self",
        "align-items",
        "justify-items",
        "align-content",
        "justify-content",
    ] {
        refuses(
            property,
            &[
                "baseline last",
                "center baseline",
                "first",
                "last",
                "flow",
                "flex-start flex-end",
                "flow-start safe",
                "normal baseline",
                "normal safe",
                "safe",
                "unsafe",
                "safe auto",
                "safe stretch",
                "safe baseline",
                "start safe",
                "end unsafe",
                r"last\ baseline",
            ],
        );
    }
    for property in ["align-self", "justify-self", "align-items", "justify-items"] {
        refuses(
            property,
            &["space-around", "space-between", "space-evenly"],
        );
    }
    for property in ["align-self", "align-items", "align-content"] {
        refuses(
            property,
            &[
                "left",
                "right",
                "safe right",
                "legacy",
                "legacy left",
                "right legacy",
            ],
        );
    }
    for property in ["align-items", "justify-items", "align-content", "justify-content"] {
        refuses(property, &["auto", "anchor-center"]);
    }
    for property in ["align-content", "justify-content"] {
        refuses(
            property,
            &[
                "self-start",
                "safe self-end",
                "safe normal",
                "normal space-between",
                "space-around stretch",
                "space-between flow-end",
            ],
        );
    }
    refuses(
        "justify-content",
        &["baseline", "first baseline", "last baseline", "legacy", "right safe left"],
    );
    refuses(
        "justify-items",
        &["legacy start", "legacy safe left", "legacy left right", "left legacy right"],
    );
    refuses("justify-self", &["legacy", "legacy left"]);
}

#[test]
fn legacy_reaches_descendants_that_do_not_say_otherwise() {
    reads("justify-items", "legacy", "legacy", "normal");
    reads("justify-items", "legacy left", "legacy left", "legacy left");
    reads("justify-items", "right legacy", "legacy right", "legacy right");
    let centered = style("justify-items: center legacy", None);
    let below = style("", Some(&centered));
    let further = style("justify-items: legacy", Some(&below));
    assert_eq!(further.justify_items.to_string(), "legacy center");
    assert_eq!(further.used_justify_self(Some(&below)).to_string(), "center");
    let own = style("justify-items: normal", Some(&centered));
    assert_eq!(own.justify_items.to_string(), "normal");
    assert_eq!(style("", Some(&own)).justify_items.to_string(), "normal");
    let plain = style("justify-items: left", None);
    assert_eq!(style("", Some(&plain)).justify_items.to_string(), "normal");
}

#[test]
fn auto_takes_the_alignment_of_the_parent() {
    let parent = style("align-items: safe center; justify-items: last baseline", None);
    let child = style("", Some(&parent));
    assert_eq!(child.used_align_self(Some(&parent)).to_string(), "safe center");
    assert_eq!(child.used_justify_self(Some(&parent)).to_string(), "last baseline");
    assert_eq!(child.used_align_self(None).to_string(), "normal");
    assert_eq!(child.used_justify_self(None).to_string(), "normal");
    let own = style("place-self: end left", Some(&parent));
    assert_eq!(own.used_align_self(Some(&parent)).to_string(), "end");
    assert_eq!(own.used_justify_self(Some(&parent)).to_string(), "left");
}

#[test]
fn place_shorthands_repeat_the_first_value() {
    for (property, css, specified, wanted) in [
        ("place-content", "normal normal", "normal", "normal"),
        ("place-content", "first baseline", "baseline start", "baseline start"),
        ("place-content", "last baseline", "last baseline start", "last baseline start"),
        ("place-content", "first baseline stretch", "baseline stretch", "baseline stretch"),
        (
            "place-content",
            "last baseline flex-start",
            "last baseline flex-start",
            "last baseline flow-start",
        ),
        ("place-content", "flex-start flex-start", "flex-start", "flow-start"),
        ("place-content", "unsafe end unsafe end", "unsafe end", "unsafe end"),
        (
            "place-content",
            "safe flow-end unsafe flow-start",
            "safe flow-end unsafe flow-start",
            "safe flow-end unsafe flow-start",
        ),
        ("place-content", "space-evenly unsafe end", "space-evenly unsafe end", "space-evenly unsafe end"),
        ("place-content", "baseline unsafe left", "baseline unsafe left", "baseline unsafe left"),
        ("place-items", "last baseline last baseline", "last baseline", "last baseline"),
        ("place-items", "safe normal", "safe normal", "safe normal"),
        ("place-items", "normal safe normal", "normal safe normal", "normal safe normal"),
        ("place-items", "safe self-end normal", "safe self-end normal", "safe self-end normal"),
        ("place-items", "flex-end legacy", "flex-end legacy", "flow-end normal"),
        ("place-items", "first baseline right legacy", "baseline legacy right", "baseline legacy right"),
        ("place-self", "auto auto", "auto", "auto"),
        ("place-self", "auto last baseline", "auto last baseline", "auto last baseline"),
        ("place-self", "unsafe center stretch", "unsafe center stretch", "unsafe center stretch"),
        ("place-self", "normal right", "normal right", "normal right"),
        ("gap", "normal", "normal", "normal"),
        ("gap", "10px 10px", "10px", "10px"),
        ("gap", "10px 5%", "10px 5%", "10px 5%"),
    ] {
        reads(property, css, specified, wanted);
    }
    refuses(
        "place-content",
        &[
            "auto",
            "self-start",
            "left",
            "left normal",
            "unsafe right stretch",
            "normal flex-start baseline",
            "first baseline first baseline",
            "baseline safe",
        ],
    );
    refuses(
        "place-items",
        &["auto", "space-around", "left baseline", "legacy", "legacy right flex-start", "normal safe"],
    );
    refuses("place-self", &["space-around", "right", "right start", "normal unsafe"]);
    refuses("gap", &["10px 10px 10px", "-1px", "auto", ""]);
}

#[test]
fn the_old_names_of_the_gap_properties_still_work() {
    reads("grid-row-gap", "0", "0px", "0px");
    reads("grid-column-gap", "5%", "5%", "5%");
    reads("grid-gap", "10px 10px", "10px", "10px");
    reads("grid-gap", "normal 5%", "normal 5%", "normal 5%");
    refuses("grid-row-gap", &["auto", "-10px", "10px 20%"]);
    refuses("grid-gap", &["10px 20% 30px"]);
    assert_eq!(computed("row-gap", "0; grid-gap: 3px 4px"), "3px");
}
