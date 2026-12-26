use livery::values::{
    LengthPercentage, TextDecorationLine, TextDecorationStyle, TextDecorationThickness,
    TextUnderlineOffset,
};
use livery::{
    InlineShorthandExpansion, PropertyId, canonicalize_specified_value,
    classify_specified_shorthand, reconstruct_specified_shorthand,
};

fn text(name: &str, value: &str) -> Option<String> {
    canonicalize_specified_value(name, value)
}

fn parts(value: &str) -> Vec<String> {
    let InlineShorthandExpansion::Expanded(parts) =
        classify_specified_shorthand("text-decoration", value)
    else {
        panic!("{value}");
    };
    parts.into_iter().map(|part| part.value).collect()
}

#[test]
fn lines_go_together_or_stand_alone() {
    for (value, expected) in [
        ("overline underline", Some("underline overline")),
        (
            "blink LINE-THROUGH overline underline",
            Some("underline overline line-through blink"),
        ),
        ("none", Some("none")),
        ("spelling-error", Some("spelling-error")),
        ("grammar-error", Some("grammar-error")),
        ("none underline", None),
        ("underline underline", None),
        ("spelling-error overline", None),
        ("spelling-error grammar-error", None),
        ("under-line", None),
        ("", None),
    ] {
        assert_eq!(
            text("text-decoration-line", value).as_deref(),
            expected,
            "{value}"
        );
    }
    let lines: TextDecorationLine = "line-through underline".parse().unwrap();
    assert!(lines.contains(TextDecorationLine::UNDERLINE));
    assert!(lines.contains(TextDecorationLine::LINE_THROUGH));
    assert!(!lines.contains(TextDecorationLine::OVERLINE));
}

#[test]
fn a_thickness_may_be_negative_and_an_offset_knows_no_font() {
    for (value, expected) in [
        ("auto", TextDecorationThickness::Auto),
        ("From-Font", TextDecorationThickness::FromFont),
        (
            "-10px",
            TextDecorationThickness::Length("-10px".parse::<LengthPercentage>().unwrap()),
        ),
    ] {
        assert_eq!(value.parse(), Ok(expected), "{value}");
    }
    for value in ["otto", "-10", "from font", "10e2"] {
        assert!(value.parse::<TextDecorationThickness>().is_err(), "{value}");
        assert!(value.parse::<TextUnderlineOffset>().is_err(), "{value}");
    }
    assert!("from-font".parse::<TextUnderlineOffset>().is_err());
    assert_eq!("AUTO".parse(), Ok(TextUnderlineOffset::Auto));
    assert_eq!("wavy".parse(), Ok(TextDecorationStyle::Wavy));
    assert!("groove".parse::<TextDecorationStyle>().is_err());
}

#[test]
fn a_position_says_how_low_and_on_which_side() {
    for (value, expected) in [
        ("auto", Some("auto")),
        ("From-Font", Some("from-font")),
        ("left", Some("left")),
        ("right under", Some("under right")),
        ("from-font left", Some("from-font left")),
        ("auto under", None),
        ("left auto", None),
        ("left right", None),
        ("under from-font", None),
        ("right under left", None),
        ("", None),
    ] {
        let position = text("text-underline-position", value);
        assert_eq!(position.as_deref(), expected, "{value}");
    }
    for (value, expected) in [("ALL", Some("all")), ("none", Some("none")), ("ink", None)] {
        let skips = text("text-decoration-skip-ink", value);
        assert_eq!(skips.as_deref(), expected, "{value}");
    }
}

#[test]
fn what_places_an_underline_is_inherited() {
    for (property, inherited) in [
        (PropertyId::TextDecorationLine, false),
        (PropertyId::TextDecorationStyle, false),
        (PropertyId::TextDecorationThickness, false),
        (PropertyId::TextDecorationColor, false),
        (PropertyId::TextUnderlineOffset, true),
        (PropertyId::TextUnderlinePosition, true),
        (PropertyId::TextDecorationSkipInk, true),
    ] {
        let metadata = property.metadata();
        assert_eq!(metadata.inherited, inherited, "{}", metadata.name);
    }
}

#[test]
fn the_shorthand_sets_all_four() {
    for (value, expected) in [
        (
            "overline from-font dotted green",
            ["overline", "from-font", "dotted", "green"],
        ),
        (
            "double overline underline",
            ["underline overline", "auto", "double", "currentcolor"],
        ),
        (
            "rgba(10, 20, 30, 0.4) dotted",
            ["none", "auto", "dotted", "rgba(10, 20, 30, 0.4)"],
        ),
        ("10px", ["none", "10px", "solid", "currentcolor"]),
        ("none", ["none", "auto", "solid", "currentcolor"]),
        (
            "red spelling-error",
            ["spelling-error", "auto", "solid", "red"],
        ),
    ] {
        assert_eq!(parts(value), expected, "{value}");
    }
    for value in [
        "",
        "double overline underline dotted",
        "red line-through green",
        "overline blue underline",
        "underline underline",
        "none underline",
        "underline 1px 2px",
        "underline groove",
    ] {
        assert_eq!(
            classify_specified_shorthand("text-decoration", value),
            InlineShorthandExpansion::Invalid,
            "{value}"
        );
    }
}

#[test]
fn the_shorthand_leaves_out_what_it_starts_with() {
    for (value, expected) in [
        ("none", "none"),
        ("solid", "none"),
        ("currentcolor", "none"),
        ("auto", "none"),
        ("from-font", "from-font"),
        ("double overline underline", "underline overline double"),
        ("overline green from-font", "overline from-font green"),
        ("underline auto", "underline"),
        ("line-through 20px", "line-through 20px"),
        ("inherit", "inherit"),
    ] {
        assert_eq!(
            text("text-decoration", value).as_deref(),
            Some(expected),
            "{value}"
        );
    }
    let of = |parts: [&str; 4]| {
        let names = [
            "text-decoration-line",
            "text-decoration-thickness",
            "text-decoration-style",
            "text-decoration-color",
        ];
        let parts: Vec<_> = names
            .iter()
            .zip(parts)
            .map(|(name, part)| ((*name).to_owned(), part.to_owned()))
            .collect();
        reconstruct_specified_shorthand("text-decoration", &parts)
    };
    assert_eq!(
        of(["underline", "auto", "wavy", "red"]).as_deref(),
        Some("underline wavy red")
    );
    assert_eq!(of(["underline", "inherit", "wavy", "red"]), None);
}

#[test]
fn an_inset_is_one_or_two_lengths_or_auto() {
    for (value, expected) in [
        ("0", Some("0px")),
        ("0px 0", Some("0px")),
        ("AUTO", Some("auto")),
        ("-1ch -1ch", Some("-1ch")),
        ("1px 2px", Some("1px 2px")),
        ("none", None),
        ("auto 1px", None),
        ("1px 2px 3px", None),
        ("10%", None),
        ("", None),
    ] {
        assert_eq!(
            text("text-decoration-inset", value).as_deref(),
            expected,
            "{value}"
        );
    }
}
