use livery::cascade::{
    CascadeLayer, DeclarationErrorKind, DeclaredValue, MatchedDeclaration, Origin, Specificity,
    cascade, parse_declaration_block,
};
use livery::values::{
    AutoColor, BorderWidth, Color, ComputedColor, Direction, Interpolate, Length, OutlineOffset,
    OutlineStyle, SystemColor, TransitionProperty, UsedColorContext, WritingMode,
};
use livery::{
    ComputedValues, PropertyId, canonicalize_specified_longhand, canonicalize_specified_value,
};

fn computed(css: &str) -> ComputedValues {
    let block = parse_declaration_block(css);
    assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
    cascade(
        None,
        block
            .declarations
            .into_iter()
            .map(|declaration| MatchedDeclaration {
                declaration,
                origin: Origin::Author,
                tree: 0,
                layer: CascadeLayer::Unlayered,
                specificity: Specificity(0),
                source_order: 0,
                source_url: None,
                occurrence: None,
            }),
    )
}

fn longhands(value: &str) -> Vec<(&'static str, String)> {
    let block = parse_declaration_block(&format!("outline: {value}"));
    assert!(block.errors.is_empty(), "{value}: {:?}", block.errors);
    block
        .declarations
        .iter()
        .map(|declaration| {
            let DeclaredValue::Value(value) = &declaration.value else {
                panic!("{:?}", declaration.value);
            };
            (declaration.property.metadata().name, value.to_css_string())
        })
        .collect()
}

#[test]
fn an_outline_sets_all_three_of_its_longhands() {
    for (value, color, style, width) in [
        ("3px ridge blue", "rgb(0, 0, 255)", "ridge", "3px"),
        ("dashed thin", "auto", "dashed", "thin"),
        ("thick", "auto", "none", "thick"),
        ("0", "auto", "none", "0px"),
        ("none", "auto", "none", "medium"),
        ("auto", "auto", "auto", "medium"),
        ("auto 2px", "auto", "auto", "2px"),
        ("auto auto", "auto", "auto", "medium"),
        ("solid auto", "auto", "solid", "medium"),
        ("auto red", "rgb(255, 0, 0)", "auto", "medium"),
    ] {
        assert_eq!(
            longhands(value),
            [
                ("outline-color", color.to_owned()),
                ("outline-style", style.to_owned()),
                ("outline-width", width.to_owned()),
            ],
            "{value}"
        );
    }
}

#[test]
fn what_is_no_outline_is_refused_as_a_whole() {
    for declaration in [
        "outline: thin outset thick",
        "outline: auto auto auto",
        "outline: solid auto auto",
        "outline: auto red blue",
        "outline: 2px 3px",
        "outline: hidden",
        "outline-color: invert",
        "outline-color: none",
        "outline-style: hidden",
        "outline-style: dotted dashed",
        "outline-width: auto",
        "outline-width: 1%",
        "outline-width: -1px",
        "outline-offset: auto",
        "outline-offset: 1%",
        "outline-offset: 2px 3px",
        "border-top-width: -1px",
    ] {
        let block = parse_declaration_block(declaration);
        assert!(block.declarations.is_empty(), "{declaration}");
        assert_eq!(
            block
                .errors
                .iter()
                .map(|error| error.kind)
                .collect::<Vec<_>>(),
            [DeclarationErrorKind::InvalidValue],
            "{declaration}"
        );
    }
}

#[test]
fn an_outline_reads_back_in_its_shortest_form() {
    for (value, expected) in [
        (
            "3px ridge rgba(10, 20, 30, 0.4)",
            "rgba(10, 20, 30, 0.4) ridge 3px",
        ),
        ("dashed thin", "dashed thin"),
        ("auto", "auto"),
        ("none", "none"),
        ("medium", "none"),
        ("solid RED", "red solid"),
        ("solid currentColor", "currentcolor solid"),
    ] {
        assert_eq!(
            canonicalize_specified_value("outline", value).as_deref(),
            Some(expected),
            "{value}"
        );
    }
    assert_eq!(canonicalize_specified_value("outline", "1px 2px"), None);
    for (name, value) in [("outline-color", "auto"), ("outline-offset", "inset")] {
        assert_eq!(
            canonicalize_specified_longhand(name, value).as_deref(),
            Some(value)
        );
    }
}

#[test]
fn an_automatic_color_is_the_accent_only_beside_an_automatic_style() {
    let context = UsedColorContext::legacy(Color::srgb8(1, 2, 3, 1.0));
    let system = ComputedColor::System(SystemColor::AccentColor).resolve_used(context);
    let [blackish, green] = [Color::srgb8(1, 2, 3, 1.0), Color::srgb8(0, 128, 0, 1.0)];
    for (css, expected) in [
        ("outline: auto", system),
        ("outline: auto; accent-color: rgb(0, 128, 0)", green),
        ("outline: solid; accent-color: rgb(0, 128, 0)", blackish),
        (
            "outline: auto rgb(0, 128, 0); accent-color: rgb(9, 9, 9)",
            green,
        ),
    ] {
        let mut style = computed(css);
        style.resolve_used_colors_in_place(context);
        assert_eq!(
            style.outline_color,
            AutoColor::Color(ComputedColor::Absolute(expected)),
            "{css}"
        );
    }
    assert_eq!(
        computed("outline: solid").outline_color,
        AutoColor::Auto,
        "inherits as auto"
    );
}

#[test]
fn an_offset_may_be_negative_or_inset() {
    assert_eq!(
        computed("outline-offset: -3px").outline_offset,
        OutlineOffset::Length(Length::px(-3.0))
    );
    assert_eq!(
        computed("outline-offset: inset").outline_offset,
        OutlineOffset::Inset
    );
    assert_eq!(computed("color: red").outline_offset, OutlineOffset::ZERO);
}

#[test]
fn outlines_change_over_time_as_their_types_allow() {
    let from = computed("outline: 2px solid black; outline-offset: 0");
    let to = computed("outline: 6px dashed white; outline-offset: 4px");
    assert_eq!(
        from.outline_width.interpolate(&to.outline_width, 0.5),
        "4px".parse::<BorderWidth>().unwrap()
    );
    assert_eq!(
        from.outline_offset
            .interpolate(&to.outline_offset, 0.5),
        OutlineOffset::Length(Length::px(2.0))
    );
    assert_eq!(
        from.outline_color
            .interpolate(&to.outline_color, 0.5)
            .to_string(),
        "rgb(128, 128, 128)"
    );
    for (progress, style) in [(0.49, OutlineStyle::Solid), (0.5, OutlineStyle::Dashed)] {
        assert_eq!(
            from.outline_style
                .interpolate(&to.outline_style, progress),
            style
        );
    }
    assert_eq!(
        OutlineOffset::Inset.interpolate(&to.outline_offset, 0.4),
        OutlineOffset::Inset
    );
    let named: TransitionProperty = "outline-color, outline-offset".parse().unwrap();
    let place = |property| named.position(property, WritingMode::HorizontalTb, Direction::Ltr);
    assert_eq!(place(PropertyId::OutlineColor), Some(0));
    assert_eq!(place(PropertyId::OutlineOffset), Some(1));
    assert_eq!(place(PropertyId::OutlineWidth), None);
    assert_eq!(named.to_string(), "outline-color, outline-offset");
}
