use livery::{
    cascade::Origin,
    media::Device,
    stylesheet::{
        CssRule, FaceSource, FaceStyle, FaceTraits, FontFaceRule, RuleEdit, RuleMutationError,
        Stylesheet,
    },
};

fn descriptor(name: &str, value: &str) -> String {
    let rule = FontFaceRule::parse(&format!("{name}: {value}"));
    let sheet = Stylesheet::parse(&format!("@font-face {{ {name}: {value} }}"), Origin::Author);
    let style = sheet.items()[0].cssom_rule().style_text().unwrap().into_owned();
    assert_eq!(sheet.items(), [CssRule::FontFace(rule)]);
    match style.split_once(": ") {
        Some((_, value)) => value.trim_end_matches(';').to_owned(),
        None => String::new(),
    }
}

#[track_caller]
fn reads(name: &str, cases: &[(&str, &str)]) {
    for (value, expected) in cases {
        assert_eq!(descriptor(name, value), *expected, "{name}: {value}");
    }
}

#[track_caller]
fn keeps(name: &str, values: &[&str]) {
    for value in values {
        assert_eq!(descriptor(name, value), *value, "{name}");
    }
}

#[track_caller]
fn refuses(name: &str, values: &[&str]) {
    for value in values {
        assert_eq!(descriptor(name, value), "", "{name}: {value}");
    }
}

fn traits(descriptors: &str) -> FaceTraits {
    FontFaceRule::parse(descriptors).traits()
}

fn urls(rule: &FontFaceRule) -> Vec<&str> {
    rule.sources().iter().filter_map(FaceSource::url).collect()
}

#[test]
fn weights_follow_the_draft() {
    keeps(
        "font-weight",
        &[
            "normal",
            "bold",
            "auto",
            "401",
            "400.1",
            "1",
            "1000",
            "calc(100.5)",
            "calc(1001)",
            "100 900",
            "400 200",
            "900 100",
        ],
    );
    reads(
        "font-weight",
        &[
            ("calc(100.5*3 + 50.5)", "calc(352)"),
            ("calc(100.5*3 + 800)", "calc(1101.5)"),
            ("500 500", "500"),
            ("calc(100 + 100) 400", "calc(200) 400"),
            ("200 calc(200 + 200)", "200 calc(400)"),
            ("calc(100 + 100) calc(200 + 200)", "calc(200) calc(400)"),
        ],
    );
    refuses(
        "font-weight",
        &[
            "lighter",
            "bolder",
            "bold a",
            "0.999",
            "-100",
            "1000.001",
            "100 a",
            "calc(100.5px + 50.5px)",
            "0.9 100",
            "100 1001",
            "100 200 300",
            "heavy",
            "",
        ],
    );
    assert_eq!(traits("font-weight: bold").weight, Some([700.0, 700.0]));
    assert_eq!(traits("font-weight: 900 100").weight, Some([100.0, 900.0]));
    assert_eq!(traits("font-weight: auto").weight, None);
    for fallback in [
        "calc(2000) calc(0)",
        "calc(0 / 0) calc(0 / 0)",
        "calc(0 / 0)",
    ] {
        let traits = traits(&format!("font-weight: bold; font-weight: {fallback}"));
        assert_eq!(traits.weight, None, "{fallback}");
    }
}

#[test]
fn widths_follow_the_draft() {
    keeps(
        "font-stretch",
        &[
            "ultra-condensed",
            "extra-condensed",
            "condensed",
            "semi-condensed",
            "normal",
            "semi-expanded",
            "expanded",
            "extra-expanded",
            "ultra-expanded",
            "auto",
            "1%",
            "10.5%",
            "100%",
            "1000%",
            "0%",
            "calc(200.5%)",
            "calc(-100%)",
            "100% 200%",
            "200% 100%",
            "75% 125%",
        ],
    );
    reads(
        "font-width",
        &[
            ("125%", "125%"),
            ("calc(50%*2 - 20%)", "calc(80%)"),
            ("calc(50% - 50%*2)", "calc(-50%)"),
            ("100% 100%", "100%"),
            ("calc(10% + 10%) 30%", "calc(20%) 30%"),
        ],
    );
    refuses(
        "font-stretch",
        &[
            "expanded a",
            "100",
            "-1%",
            "100% a",
            "calc(100)",
            "calc(100px)",
            "-100% 100%",
            "100% 200% 300%",
            "normal, expanded",
        ],
    );
    assert_eq!(traits("font-width: 62.5% 200%").width, Some([0.625, 2.0]));
    assert_eq!(traits("font-stretch: calc(-100%)").width, Some([0.0, 0.0]));
    let both = Stylesheet::parse(
        "@font-face { font-stretch: condensed; font-width: expanded }",
        Origin::Author,
    );
    assert_eq!(
        both.items()[0].cssom_rule().css_text(),
        "@font-face { font-stretch: expanded; }"
    );
}

#[test]
fn styles_follow_the_draft() {
    keeps(
        "font-style",
        &[
            "normal",
            "italic",
            "oblique",
            "auto",
            "oblique 20deg",
            "oblique 90deg",
            "oblique -90deg",
            "oblique calc(91deg)",
            "oblique calc(-91deg)",
            "oblique 10deg 20deg",
            "oblique 20deg 10deg",
            "oblique 0deg 10deg",
            "oblique 90deg -90deg",
            "oblique 10grad",
        ],
    );
    reads(
        "font-style",
        &[
            ("oblique 0deg", "normal"),
            ("oblique 0rad", "normal"),
            ("oblique 0deg 0deg", "normal"),
            ("oblique 10deg 10deg", "oblique 10deg"),
            ("oblique calc(10deg + 20deg)", "oblique calc(30deg)"),
            ("OBLIQUE 5DEG", "oblique 5deg"),
        ],
    );
    refuses(
        "font-style",
        &[
            "italic 20deg",
            "italic a",
            "normal 10deg",
            "oblique 20",
            "oblique 20px",
            "oblique a",
            "oblique -",
            "oblique - 20deg",
            "oblique -a",
            "oblique -100deg 20deg",
            "oblique 20deg 100deg",
            "oblique 10deg 20deg 30deg",
            "slanted",
        ],
    );
    let style = |value: &str| traits(&format!("font-style: {value}")).style;
    assert_eq!(style("italic"), Some(FaceStyle::Italic));
    assert_eq!(style("normal"), Some(FaceStyle::UPRIGHT));
    assert_eq!(style("oblique"), Some(FaceStyle::Oblique([14.0; 2])));
    assert_eq!(style("oblique 0.5turn"), None);
    assert_eq!(
        style("oblique 100grad"),
        Some(FaceStyle::Oblique([90.0; 2]))
    );
    assert_eq!(
        style("oblique 20deg -10deg"),
        Some(FaceStyle::Oblique([-10.0, 20.0]))
    );
    assert_eq!(
        style("oblique calc(91deg)"),
        Some(FaceStyle::Oblique([90.0; 2]))
    );
}

#[test]
fn metrics_take_percentages_that_are_not_negative() {
    for name in ["ascent-override", "descent-override", "line-gap-override"] {
        keeps(name, &["normal", "0%", "50%", "110%", "100000000000%"]);
        refuses(name, &["-1%", "10px", "auto", "10"]);
    }
    keeps("size-adjust", &["100%", "0%", "110%", "100000000000%"]);
    refuses("size-adjust", &["-100%", "-1%", "normal", "1"]);
    let metrics = FontFaceRule::parse(
        "size-adjust: 90%; ascent-override: 80%; descent-override: normal; line-gap-override: 0%",
    )
    .metrics();
    assert_eq!(
        (
            metrics.size_adjust,
            metrics.ascent,
            metrics.descent,
            metrics.line_gap
        ),
        (0.9, Some(0.8), None, Some(0.0))
    );
}

#[test]
fn settings_keep_their_tags() {
    reads(
        "font-feature-settings",
        &[
            ("normal", "normal"),
            ("'liga'", "\"liga\""),
            ("\"liga\" 0", "\"liga\" 0"),
            ("\"liga\" on, 'swsh' 2", "\"liga\", \"swsh\" 2"),
        ],
    );
    refuses(
        "font-feature-settings",
        &["liga", "\"ligatures\"", "\"liga\" 1.5", "\"liga\","],
    );
    reads(
        "font-variation-settings",
        &[
            ("normal", "normal"),
            ("'wght' 1e3, \"slnt\" -4.5", "\"wght\" 1000, \"slnt\" -4.5"),
        ],
    );
    refuses(
        "font-variation-settings",
        &["\"wght\"", "wght 700", "\"wght\" 42%"],
    );
    reads(
        "font-language-override",
        &[
            ("normal", "normal"),
            ("\"TRK \"", "\"TRK\""),
            ("'en'", "\"en\""),
        ],
    );
    refuses("font-language-override", &["auto", "\"turkish\"", "\"\""]);
    reads(
        "font-named-instance",
        &[("auto", "auto"), ("'Light Wide'", "\"Light Wide\"")],
    );
    keeps(
        "font-display",
        &["auto", "block", "swap", "fallback", "optional"],
    );
    refuses("font-display", &["none", "block swap"]);
}

#[test]
fn ranges_of_characters_read_back_in_order() {
    reads(
        "unicode-range",
        &[
            ("U+26", "U+26"),
            ("u+0025-00ff, U+4??", "U+25-FF, U+400-4FF"),
            ("U+0-10FFFF", "U+0-10FFFF"),
        ],
    );
    refuses(
        "unicode-range",
        &["U+FF-25", "U+110000", "normal", "U+26 U+27"],
    );
    let rule = FontFaceRule::parse("unicode-range: U+30-39, U+41");
    assert_eq!(rule.coverage(), Some(&[[0x30, 0x39], [0x41, 0x41]][..]));
    assert_eq!(FontFaceRule::parse("").coverage(), None);
}

#[test]
fn sources_drop_the_components_that_cannot_be_used() {
    keeps(
        "src",
        &[
            "url(\"foo.ttf\")",
            "url(\"foo.ttf\"), url(\"bar.ttf\")",
            "url(\"foo.ttf\") format(\"woff2\")",
            "url(\"foo.ttf\") format(\"truetype\") tech(features-opentype)",
            "local(\"default A\")",
        ],
    );
    reads(
        "src",
        &[
            (
                "url(foo.ttf) format(woff)",
                "url(\"foo.ttf\") format(\"woff\")",
            ),
            (
                "url(foo.ttf) tech(features-opentype, color-COLRv0, variations, palettes)",
                "url(\"foo.ttf\") tech(features-opentype, color-colrv0, variations, palettes)",
            ),
            ("local(  A    B )", "local(\"A B\")"),
            ("local(\"inherit\")", "local(\"inherit\")"),
            (
                "url(foo.ttf) format(svg), url(bar.html)",
                "url(\"bar.html\")",
            ),
            (
                "url(foo.ttf) format(\"embedded-opentype\"), url(bar.html)",
                "url(\"bar.html\")",
            ),
            (
                "url(foo.ttf) tech(color-SVG, features-aat), url(bar.html)",
                "url(\"bar.html\")",
            ),
            ("/* empty */, url(foo.ttf)", "url(\"foo.ttf\")"),
            (
                "local(\"\"), url(foo.ttf), unparseable-garbage, local(\"another font name\")",
                "url(\"foo.ttf\"), local(\"another font name\")",
            ),
            (
                "url(d,\\(.woff) format('woff-variations'), URL( data:font/ttf;base64,AA== )",
                "url(\"d,(.woff\") format(\"woff-variations\"), url(\"data:font/ttf;base64,AA==\")",
            ),
        ],
    );
    refuses(
        "src",
        &[
            "url(foo.ttf) format()",
            "url(foo.ttf) dummy()",
            "url(foo.ttf) format(\"woff\") dummy()",
            "url(foo.ttf) format(\"opentype\", \"truetype\")",
            "url(foo.ttf) format(opentype truetype)",
            "url(foo.ttf) format(auto)",
            "url(foo.ttf) format(woff-variations)",
            "url(foo.ttf) tech()",
            "url(foo.ttf) tech(\"variations\")",
            "url(foo.ttf) tech(features-opentype color-COLRv0)",
            "url(foo.ttf) tech(features-opentype) format(opentype)",
            "local(A) dummy()",
            "local(default)",
            "local(revert)",
            "local(\"textfont\") format(opentype), local(\"emoji\") tech(color-COLRv0)",
            "local(), url(should be quoted.ttf), junk",
        ],
    );
}

#[test]
fn a_rule_reads_back_and_ignores_what_does_not_parse() {
    let rule = FontFaceRule::parse(
        "font-family: f; src: url(good.ttf); src: nonsense; src: url(late.ttf) !important; \
         font-family: g ! IMPORTANT; font-weight: 700; font-weight: 300 !important; \
         /* a */ font-weight /* b */ : 300; made-up: 1; unicode-range: U+41;",
    );
    assert_eq!(rule.family(), "f");
    assert_eq!(urls(&rule), ["good.ttf"]);
    assert_eq!(rule.traits().weight, Some([300.0, 300.0]));

    let source = r#"@font-face { font-family: "a\"b 1"; src: url("x\"y\\z.ttf") }"#;
    let sheet = Stylesheet::parse(source, Origin::Author);
    let text = sheet.items()[0].cssom_rule().css_text();
    let again = Stylesheet::parse(&text, Origin::Author);
    assert_eq!(sheet.items(), again.items());
    assert_eq!(sheet.font_faces()[0].rule().family(), "a\"b 1");
    assert_eq!(urls(sheet.font_faces()[0].rule()), ["x\"y\\z.ttf"]);
}

#[test]
fn a_rule_without_a_family_or_a_source_stays_in_the_object_model_only() {
    let mut sheet = Stylesheet::parse(
        "@font-face { src: url(a.ttf) } @font-face { font-family: f } @font-face {}",
        Origin::Author,
    );
    assert_eq!(sheet.items().len(), 3);
    assert!(sheet.font_faces().is_empty());
    assert_eq!(sheet.items()[2].cssom_rule().css_text(), "@font-face { }");
    let edit = RuleEdit::Declarations("font-family: f; src: url(b.ttf); font-weight: x");
    assert!(sheet.edit_rule(&[1], edit));
    assert_eq!(sheet.font_faces().len(), 1);
    assert_eq!(urls(sheet.font_faces()[0].rule()), ["b.ttf"]);
}

#[test]
fn empty_urls_are_never_loaded() {
    let rule = FontFaceRule::parse("src: url(''), url(' a.ttf '), local(b)");
    assert_eq!(rule.sources().len(), 3);
    assert_eq!(urls(&rule), ["a.ttf"]);
    let remapped = rule.remap_source_urls(|url| format!("/base/{url}"));
    assert_eq!(urls(&remapped), ["/base/a.ttf"]);
}

#[test]
fn rules_that_define_names_obey_the_media_around_them() {
    let source = "@media (min-width: 700px) { \
           @font-face { font-family: wide; src: url(a.ttf) } \
           @keyframes wide { to { opacity: 0 } } \
           @counter-style wide { system: cyclic; symbols: '*' } \
           @media (min-height: 700px) { @font-face { font-family: tall; src: url(b.ttf) } } } \
         @container (width > 1px) { @font-face { font-family: any; src: url(c.ttf) } }";
    let sheet = Stylesheet::parse(source, Origin::Author);
    assert!(sheet.diagnostics().is_empty(), "{:?}", sheet.diagnostics());
    let families = |device: &Device| {
        sheet
            .font_faces()
            .iter()
            .filter(|face| face.applies(device))
            .map(|face| face.rule().family().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(families(&Device::screen(600.0, 600.0)), ["any"]);
    assert_eq!(families(&Device::screen(800.0, 600.0)), ["wide", "any"]);
    assert_eq!(
        families(&Device::screen(800.0, 800.0)),
        ["wide", "tall", "any"]
    );
    let narrow = Device::screen(600.0, 600.0);
    assert!(!sheet.keyframes()[0].applies(&narrow));
    assert!(!sheet.counter_styles()[0].applies(&narrow));

    let printed = Stylesheet::parse("@font-face { font-family: f; src: url(a) }", Origin::Author)
        .with_document_media(Some("print"));
    assert!(!printed.font_faces()[0].applies(&narrow));
}

#[test]
fn style_rules_hold_no_rules_that_define_names() {
    let mut sheet = Stylesheet::parse(
        "p { @font-face { font-family: f; src: url(a) } color: red } @media all {}",
        Origin::Author,
    );
    assert!(sheet.font_faces().is_empty());
    let face = "@font-face { font-family: f; src: url(a) }";
    assert_eq!(
        sheet.insert_rule_in(&[0], face, 0),
        Err(RuleMutationError::Hierarchy)
    );
    assert_eq!(sheet.insert_rule_in(&[1], face, 0), Ok(0));
    assert_eq!(sheet.font_faces().len(), 1);
}
