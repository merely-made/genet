use super::*;

#[test]
fn the_font_shorthand_sets_and_resets_its_longhands() {
    assert_eq!(
        longhands("font: italic small-caps bold condensed 20px/1.5 Ahem, serif"),
        [
            ("font-style", "italic"),
            ("font-variant-caps", "small-caps"),
            ("font-weight", "bold"),
            ("font-width", "condensed"),
            ("font-size", "20px"),
            ("line-height", "1.5"),
            ("font-family", "Ahem, serif"),
            ("font-variant-ligatures", "normal"),
            ("font-variant-alternates", "normal"),
            ("font-variant-numeric", "normal"),
            ("font-variant-east-asian", "normal"),
            ("font-variant-position", "normal"),
            ("font-kerning", "auto"),
            ("font-feature-settings", "normal"),
            ("font-variation-settings", "normal"),
            ("font-language-override", "normal"),
            ("font-optical-sizing", "auto"),
        ]
        .map(|(name, value)| (name, value.to_owned()))
    );
}

#[test]
fn the_font_shorthand_reads_and_writes_what_the_standard_lists() {
    keeps(
        "font",
        &[
            "medium serif",
            "italic xx-small serif",
            "oblique small-caps 900 ultra-expanded 20% / calc(120% + 1.2em) FB Armada",
            "bolder larger / 1.2 cursive",
            "small-caps calc(30% - 40px) monospace",
        ],
    );
    reads(
        "font",
        &[
            (
                "normal normal normal normal medium/normal Menu",
                "medium Menu",
            ),
            (
                "condensed bold normal italic 10px fantasy",
                "italic bold condensed 10px fantasy",
            ),
            ("400 16px serif", "400 16px serif"),
        ],
    );
    refuses(
        "font",
        &[
            "menu icon",
            "italic oblique xx-small serif",
            "small-caps small-caps medium/normal sans-serif",
            "bold bolder xx-large/1.2 cursive",
            "ultra-condensed extra-condensed larger/calc(120% + 1.2em) fantasy",
            "italic small-caps lighter condensed normal smaller monospace",
            "normal normal normal normal normal 20%/1.2 \"FB Armada\"",
            "italic small-caps lighter condensed smaller",
            "normal 100 semi-condensed oblique small-caps Menu",
            "100% larger / 2 fantasy",
            "oldstyle-nums medium serif",
            "normal full-width medium serif",
            "petite-caps medium serif",
            "75% 16px serif",
            "16px/ serif",
        ],
    );
    for system in [
        "caption",
        "icon",
        "menu",
        "message-box",
        "small-caption",
        "status-bar",
    ] {
        let written = canonicalize_specified_value("font", system).expect(system);
        reads("font", &[(written.as_str(), written.as_str())]);
    }
}

#[test]
fn the_font_shorthand_is_empty_when_it_cannot_say_everything() {
    let with = |changes: &[(&str, &str)]| {
        let mut parts = expand_specified_shorthand("font", "medium serif").expect("font");
        for (name, value) in changes {
            let part = parts.iter_mut().find(|(part, _)| part == name).expect(name);
            part.1 = (*value).to_owned();
        }
        reconstruct_specified_shorthand("font", &parts)
    };
    assert_eq!(with(&[]).as_deref(), Some("medium serif"));
    assert_eq!(
        with(&[("font-variant-caps", "small-caps")]).as_deref(),
        Some("small-caps medium serif")
    );
    assert_eq!(
        with(&[("font-width", "50%")]).as_deref(),
        Some("ultra-condensed medium serif")
    );
    for change in [
        ("font-variant-caps", "titling-caps"),
        ("font-variant-east-asian", "full-width"),
        ("font-width", "50.01%"),
        ("font-kerning", "none"),
        ("font-feature-settings", "\"liga\" 0"),
        ("font-variation-settings", "\"wght\" 300"),
        ("font-language-override", "\"TRK\""),
        ("font-optical-sizing", "none"),
        ("font-size", "inherit"),
    ] {
        assert_eq!(with(&[change]), None, "{change:?}");
    }
}

#[test]
fn the_variant_and_synthesis_shorthands_read_and_write() {
    keeps(
        "font-variant",
        &[
            "normal",
            "none",
            "no-common-ligatures",
            "small-caps",
            "titling-caps",
            "historical-forms",
            "ordinal slashed-zero jis78 full-width ruby sub",
        ],
    );
    reads(
        "font-variant",
        &[(
            "super proportional-width jis83 stacked-fractions tabular-nums oldstyle-nums \
             historical-forms all-small-caps no-contextual no-common-ligatures",
            "no-common-ligatures no-contextual all-small-caps historical-forms oldstyle-nums \
             tabular-nums stacked-fractions jis83 proportional-width super",
        )],
    );
    refuses(
        "font-variant",
        &[
            "normal none",
            "small-caps normal",
            "none small-caps",
            "common-ligatures no-common-ligatures",
            "small-caps all-small-caps",
            "lining-nums oldstyle-nums",
            "ordinal slashed-zero ordinal",
            "ruby sub ruby",
            "sub super",
        ],
    );
    let mut parts = expand_specified_shorthand("font-variant", "none").expect("none");
    assert_eq!(parts[0].1, "none");
    parts[1].1 = "small-caps".to_owned();
    assert_eq!(
        reconstruct_specified_shorthand("font-variant", &parts),
        None
    );

    keeps(
        "font-synthesis",
        &[
            "none",
            "weight",
            "style",
            "oblique-only",
            "weight style small-caps position",
        ],
    );
    reads(
        "font-synthesis",
        &[
            ("style weight", "weight style"),
            (
                "small-caps oblique-only weight",
                "weight oblique-only small-caps",
            ),
        ],
    );
    refuses(
        "font-synthesis",
        &[
            "auto",
            "none weight",
            "style none",
            "style oblique-only",
            "weight weight",
        ],
    );
    assert_eq!(
        longhands("font-synthesis: oblique-only"),
        [
            ("font-synthesis-weight", "none".to_owned()),
            ("font-synthesis-style", "oblique-only".to_owned()),
            ("font-synthesis-small-caps", "none".to_owned()),
            ("font-synthesis-position", "none".to_owned()),
        ]
    );
}

#[test]
fn computed_font_shorthands_come_from_the_computed_longhands() {
    let read = |css: &str, name: &str| computed_shorthand(name, &styled(css));
    assert_eq!(
        read("font: 16px serif", "font").as_deref(),
        Some("16px serif")
    );
    assert_eq!(
        read(
            "font: italic 16px/20px serif; font-weight: 400; font-width: 75%",
            "font"
        )
        .as_deref(),
        Some("italic condensed 16px / 20px serif")
    );
    assert_eq!(read("font: 16px serif; font-kerning: none", "font"), None);
    assert_eq!(
        read("font-variant: small-caps ruby", "font-variant").as_deref(),
        Some("small-caps ruby")
    );
    assert_eq!(
        read("font-synthesis: none", "font-synthesis").as_deref(),
        Some("none")
    );
}
