use livery::cascade::{DeclaredValue, parse_declaration_block};
use livery::values::{
    CssValue, FontFeatureSettings, FontSize, FontStyle, FontVariantParts, FontVariationSettings,
    FontWeight, FontWidth, Interpolate,
};
use livery::{
    ComputedValues, PropertyId, canonicalize_specified_value, computed_shorthand,
    expand_specified_shorthand, reconstruct_specified_shorthand,
};

mod shorthands;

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

fn longhands(css: &str) -> Vec<(&'static str, String)> {
    let block = parse_declaration_block(css);
    assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
    block
        .declarations
        .iter()
        .map(|declaration| {
            let DeclaredValue::Value(value) = &declaration.value else {
                panic!("{css}: {:?} has no value", declaration.property);
            };
            (declaration.property.metadata().name, value.to_css_string())
        })
        .collect()
}

fn styled(css: &str) -> ComputedValues {
    let mut values = ComputedValues::default();
    for declaration in parse_declaration_block(css).declarations {
        let DeclaredValue::Value(value) = declaration.value else {
            panic!("{css}: {:?} has no value", declaration.property);
        };
        values.set(declaration.property, value).expect(css);
    }
    values
}

#[test]
fn weights_widths_and_styles_follow_the_grammar() {
    keeps(
        "font-weight",
        &[
            "normal",
            "bold",
            "bolder",
            "lighter",
            "1",
            "400",
            "1000",
            "101",
            "150.25",
            "calc(100)",
            "calc(0)",
            "calc(-100)",
        ],
    );
    reads("font-weight", &[("calc(100 + 100)", "calc(200)")]);
    refuses("font-weight", &["auto", "bold 900", "0", "-7", "1623"]);

    for name in ["font-width", "font-stretch"] {
        keeps(
            name,
            &[
                "normal",
                "ultra-condensed",
                "semi-condensed",
                "extra-expanded",
                "234.5%",
                "calc(100%)",
                "calc(0%)",
                "calc(-100%)",
            ],
        );
        reads(name, &[("calc(100% + 100%)", "calc(200%)")]);
        refuses(
            name,
            &[
                "auto",
                "normal, ultra-condensed",
                "condensed expanded",
                "-50%",
                "125",
            ],
        );
    }

    keeps(
        "font-style",
        &[
            "normal",
            "italic",
            "oblique",
            "oblique 10deg",
            "oblique -14deg",
            "oblique 14deg",
            "oblique -90deg",
            "oblique 90deg",
            "oblique 10grad",
            "oblique calc(100deg)",
            "oblique calc(-100deg)",
        ],
    );
    reads(
        "font-style",
        &[
            ("oblique 0deg", "normal"),
            ("oblique calc(10deg - 10deg)", "oblique calc(0deg)"),
            ("oblique calc(30deg * 2)", "oblique calc(60deg)"),
        ],
    );
    refuses(
        "font-style",
        &[
            "auto",
            "italic oblique",
            "oblique 91deg",
            "italic 10deg",
            "oblique 10",
        ],
    );
}

#[test]
fn relative_weights_follow_the_table() {
    let table = [
        (1.0, 400.0, 1.0),
        (50.0, 400.0, 50.0),
        (99.0, 400.0, 99.0),
        (100.0, 400.0, 100.0),
        (349.0, 400.0, 100.0),
        (350.0, 700.0, 100.0),
        (549.0, 700.0, 100.0),
        (550.0, 900.0, 400.0),
        (749.0, 900.0, 400.0),
        (750.0, 900.0, 700.0),
        (900.0, 900.0, 700.0),
        (950.0, 950.0, 700.0),
        (1000.0, 1000.0, 700.0),
    ];
    for (inherited, bolder, lighter) in table {
        assert_eq!(
            FontWeight::Bolder.value(inherited),
            bolder,
            "bolder than {inherited}"
        );
        assert_eq!(
            FontWeight::Lighter.value(inherited),
            lighter,
            "lighter than {inherited}"
        );
    }
}

#[test]
fn font_values_compute_to_plain_numbers() {
    let weight = |css: &str| {
        let weight = FontWeight::parse_css(css).expect(css);
        weight.computed(400.0).to_css_string()
    };
    for (css, computed) in [
        ("normal", "400"),
        ("bold", "700"),
        ("150.25", "150.25"),
        ("calc(0)", "1"),
        ("calc(-100)", "1"),
        ("calc(100 + 100)", "200"),
        ("calc(600 + 700)", "1000"),
    ] {
        assert_eq!(weight(css), computed, "{css}");
    }

    let width = |css: &str| {
        let width = FontWidth::parse_css(css).expect(css);
        width.computed().to_css_string()
    };
    for (css, computed) in [
        ("ultra-condensed", "50%"),
        ("extra-condensed", "62.5%"),
        ("normal", "100%"),
        ("ultra-expanded", "200%"),
        ("234.5%", "234.5%"),
        ("calc(-100%)", "0%"),
        ("calc(100% + 100%)", "200%"),
    ] {
        assert_eq!(width(css), computed, "{css}");
    }

    let style = |css: &str| {
        let style = FontStyle::parse_css(css).expect(css);
        style.computed().to_css_string()
    };
    for (css, computed) in [
        ("italic", "italic"),
        ("oblique", "oblique"),
        ("oblique calc(10deg - 10deg)", "normal"),
        ("oblique 10grad", "oblique 9deg"),
        ("oblique calc(100deg)", "oblique 90deg"),
        ("oblique calc(-100deg)", "oblique -90deg"),
    ] {
        assert_eq!(style(css), computed, "{css}");
    }

    let size = |css: &str| FontSize::parse_css(css).expect(css).used_px(40.0, 16.0);
    for (css, computed) in [
        ("10px", 10.0),
        ("20%", 8.0),
        ("calc(30% - 40px)", 0.0),
        ("calc(30% + 40px)", 52.0),
        ("calc(10px - 0.5em)", 0.0),
        ("calc(10px + 0.5em)", 30.0),
        ("medium", 16.0),
    ] {
        assert!((size(css) - computed).abs() < 1e-3, "{css}: {}", size(css));
    }
    let steps = [
        "xx-small",
        "x-small",
        "small",
        "medium",
        "large",
        "x-large",
        "xx-large",
        "xxx-large",
    ];
    assert!(steps.windows(2).all(|pair| size(pair[0]) < size(pair[1])));
    assert!(size("smaller") < 40.0 && size("larger") > 40.0);
}

#[test]
fn sizes_follow_the_grammar() {
    keeps(
        "font-size",
        &[
            "xx-small",
            "xxx-large",
            "larger",
            "smaller",
            "10px",
            "20%",
            "calc(30% - 40px)",
        ],
    );
    refuses("font-size", &["auto", "medium small", "-10px", "-20%"]);
}

#[test]
fn settings_follow_the_grammar() {
    keeps(
        "font-feature-settings",
        &["normal", "\"PKRN\"", "\"swsh\" 2", "\"!@#$\"", "\"a bc\""],
    );
    reads(
        "font-feature-settings",
        &[
            ("\"dlig\" 1", "\"dlig\""),
            ("\"smcp\" on", "\"smcp\""),
            ("'c2sc'", "\"c2sc\""),
            ("\"liga\" off", "\"liga\" 0"),
            ("\"tnum\", 'hist'", "\"tnum\", \"hist\""),
            ("\"\\22\\7d\\2f\\2a\"", "\"\\\"}/*\""),
            ("\"\\22\\22\\22\\22\"", "\"\\\"\\\"\\\"\\\"\""),
            (
                "\"dlig\" 1, \"smcp\" on, \"dlig\" 0",
                "\"dlig\", \"smcp\", \"dlig\" 0",
            ),
        ],
    );
    refuses(
        "font-feature-settings",
        &[
            "normal \"dlig\"",
            "normal, normal",
            "\"c2sc\", normal",
            "\"tnum\" \"hist\"",
            "\"silly\" off",
            "dlig",
            "1",
            "off",
            "\"aaaa\" 1.5",
            "\"aaaa\",",
            "\"aaaa\", on",
            ",",
            ",\"aaaa\"",
        ],
    );

    keeps(
        "font-variation-settings",
        &[
            "normal",
            "\"wght\" 700",
            "\"wght\" 700, \"XHGT\" 0.7",
            "\"a cd\" 0.5",
            "\"ab@d\" 0.5",
        ],
    );
    reads(
        "font-variation-settings",
        &[(
            "'wght' 1e3, 'slnt' -450.0e-1",
            "\"wght\" 1000, \"slnt\" -45",
        )],
    );
    refuses(
        "font-variation-settings",
        &[
            "700",
            "\"XHGT\"",
            "wght 700",
            "normal, \"wght\" 700",
            "\"wgt\" 700",
            "\"XHGTX\" 0.7",
            "\"abc\\1F\" 0.5",
            "\"abc\\7F\" 0.5",
            "\"abc\\A9\" 0.5",
            "'wght' 200 'abcd' 400",
            "'wght' 200, ",
            "'wght' 100px",
            "'wght' calc(100px + 200px)",
            "'wght' 42%",
        ],
    );

    keeps(
        "font-language-override",
        &[
            "normal", "\"KSW\"", "\"APPH\"", "\"ksw\"", "\"tr\"", "\"1 %\"",
        ],
    );
    reads(
        "font-language-override",
        &[("\"ENG \"", "\"ENG\""), ("\" en \"", "\" en\"")],
    );
    refuses(
        "font-language-override",
        &[
            "auto",
            "normal \"ksw\"",
            "\"turkish\"",
            "\"x\u{f8}x\"",
            "\"\"",
            "\"ENG  \"",
        ],
    );
}

#[test]
fn computed_settings_are_sorted_and_the_last_of_a_tag_wins() {
    let features = |css: &str| {
        let settings = FontFeatureSettings::parse_css(css).expect(css);
        settings.computed().to_css_string()
    };
    assert_eq!(features("\"tnum\", \"hist\""), "\"hist\", \"tnum\"");
    assert_eq!(
        features("\"dlig\", \"smcp\", \"dlig\" 0"),
        "\"dlig\" 0, \"smcp\""
    );

    let variations = |css: &str| {
        let settings = FontVariationSettings::parse_css(css).expect(css);
        settings.computed().to_css_string()
    };
    assert_eq!(
        variations("\"wght\" 100, \"wdth\" 200, \"wght\" 300, \"wdth\" 400"),
        "\"wdth\" 400, \"wght\" 300"
    );
    assert_eq!(variations("\"XHGT\" calc(0.4 + 0.3)"), "\"XHGT\" 0.7");
}

#[test]
fn variant_longhands_take_one_keyword_of_each_kind() {
    keeps(
        "font-variant-ligatures",
        &[
            "normal",
            "none",
            "common-ligatures no-contextual",
            "common-ligatures no-discretionary-ligatures historical-ligatures",
        ],
    );
    refuses(
        "font-variant-ligatures",
        &[
            "none normal",
            "normal common-ligatures",
            "normal normal",
            "common-ligatures no-common-ligatures",
            "common-ligatures common-ligatures",
            "contextual no-contextual",
            "25px",
            "",
        ],
    );

    keeps(
        "font-variant-numeric",
        &[
            "normal",
            "lining-nums slashed-zero",
            "oldstyle-nums tabular-nums diagonal-fractions",
        ],
    );
    reads(
        "font-variant-numeric",
        &[(
            "slashed-zero ordinal stacked-fractions proportional-nums lining-nums",
            "lining-nums proportional-nums stacked-fractions ordinal slashed-zero",
        )],
    );
    refuses(
        "font-variant-numeric",
        &[
            "auto",
            "normal lining-nums",
            "lining-nums oldstyle-nums",
            "ordinal normal",
        ],
    );

    keeps(
        "font-variant-east-asian",
        &["normal", "jis83 ruby", "jis04 proportional-width ruby"],
    );
    reads(
        "font-variant-east-asian",
        &[("ruby full-width simplified", "simplified full-width ruby")],
    );
    refuses(
        "font-variant-east-asian",
        &[
            "normal ruby",
            "jis78 jis83",
            "full-width garbage",
            "full-width 30px",
        ],
    );

    keeps(
        "font-variant-caps",
        &["normal", "all-petite-caps", "unicase", "titling-caps"],
    );
    keeps("font-variant-position", &["normal", "sub", "super"]);
    keeps("font-variant-alternates", &["normal", "historical-forms"]);
    keeps("font-kerning", &["auto", "normal", "none"]);
    keeps("font-optical-sizing", &["auto", "none"]);
    refuses("font-optical-sizing", &["normal", "auto none"]);
}

#[test]
fn variants_turn_opentype_features_on_and_off() {
    let features = |css: &str| {
        let parts = css.parse::<FontVariantParts>().expect(css);
        parts
            .features()
            .map(|feature| {
                format!(
                    "{}={}",
                    String::from_utf8_lossy(&feature.tag),
                    feature.value
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(features("normal"), "");
    assert_eq!(features("none"), "liga=0 clig=0 dlig=0 hlig=0 calt=0");
    assert_eq!(features("no-common-ligatures"), "liga=0 clig=0");
    assert_eq!(features("all-small-caps"), "smcp=1 c2sc=1");
    assert_eq!(
        features("super ruby jis04 slashed-zero tabular-nums historical-forms unicase"),
        "unic=1 hist=1 tnum=1 zero=1 jp04=1 ruby=1 sups=1"
    );
}

#[test]
fn an_alias_names_the_same_property() {
    assert_eq!(
        PropertyId::from_css_name("font-stretch"),
        Some(PropertyId::FontWidth)
    );
    assert_eq!(
        longhands("font-stretch: 75%"),
        [("font-width", "75%".to_owned())]
    );
    assert!(
        livery::PROPERTY_ALIASES
            .iter()
            .any(|(alias, property)| *alias == "font-stretch" && *property == PropertyId::FontWidth)
    );
}

#[test]
fn font_values_interpolate_as_numbers_and_stay_in_range() {
    let weight = |from: FontWeight, to: FontWeight, progress: f32| {
        from.interpolate_value(&to, progress).value(400.0)
    };
    assert_eq!(weight(FontWeight::Normal, FontWeight::Bold, 0.5), 550.0);
    assert_eq!(
        weight(FontWeight::number(100.0), FontWeight::number(900.0), -1.0),
        1.0
    );
    assert_eq!(
        weight(FontWeight::number(100.0), FontWeight::number(900.0), 2.0),
        1000.0
    );

    let width = |from: &str, to: &str, progress: f32| {
        let (from, to) = (
            FontWidth::parse_css(from).unwrap(),
            FontWidth::parse_css(to).unwrap(),
        );
        from.interpolate_value(&to, progress).to_css_string()
    };
    assert_eq!(width("normal", "ultra-expanded", 0.25), "125%");
    assert_eq!(width("ultra-condensed", "normal", -2.0), "0%");

    let style = |from: &str, to: &str, progress: f32| {
        let (from, to) = (
            FontStyle::parse_css(from).unwrap(),
            FontStyle::parse_css(to).unwrap(),
        );
        from.interpolate_value(&to, progress).to_css_string()
    };
    assert_eq!(style("normal", "oblique 20deg", 0.5), "oblique 10deg");
    assert_eq!(
        style("oblique 10deg", "oblique 80deg", 2.0),
        "oblique 90deg"
    );
    assert_eq!(style("italic", "oblique 20deg", 0.4), "italic");
    assert_eq!(style("italic", "oblique 20deg", 0.6), "oblique 20deg");
}
