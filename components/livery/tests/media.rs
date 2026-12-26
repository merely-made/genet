use livery::media::{
    AnyPointerCapabilities, ColorGamut, ColorScheme, ContrastPreference, Device, DisplayMode,
    ForcedColors, InvertedColors, MediaQueryList, PointerAccuracy, PointerCapabilities,
    ReducedMotion, ReducedTransparency, Scripting, UpdateFrequency,
};

fn matches(device: &Device, query: &str) -> bool {
    MediaQueryList::parse(query).matches(device)
}

#[test]
fn viewport_type_and_query_lists_evaluate() {
    let device = Device::screen(800.0, 600.0);

    assert!(matches(&device, "screen and (min-width: 500px)"));
    assert!(!matches(&device, "print and (min-width: 500px)"));
    assert!(matches(&device, "(orientation: landscape)"));
    assert!(!matches(&device, "not screen"));
    assert!(matches(&device, "(min-width: 1200px), (max-height: 600px)"));
}

#[test]
fn preferences_share_one_environment_without_clobbering() {
    let device = Device {
        color_scheme: ColorScheme::Dark,
        reduced_motion: ReducedMotion::Reduce,
        contrast: ContrastPreference::More,
        reduced_transparency: ReducedTransparency::Reduce,
        inverted_colors: InvertedColors::Inverted,
        forced_colors: ForcedColors::Active,
        display_mode: DisplayMode::Standalone,
        scripting: Scripting::None,
        ..Device::screen(640.0, 480.0)
    };

    for query in [
        "(prefers-color-scheme: dark)",
        "(prefers-reduced-motion: reduce)",
        "(prefers-contrast: more)",
        "(prefers-reduced-transparency: reduce)",
        "(inverted-colors: inverted)",
        "(forced-colors: active)",
        "(display-mode: standalone)",
        "(scripting: none)",
    ] {
        assert!(matches(&device, query), "{query}");
    }
}

#[test]
fn hybrid_pointer_capabilities_remain_multi_valued() {
    let device = Device {
        primary_pointer: PointerCapabilities::MOUSE,
        any_pointer: AnyPointerCapabilities {
            coarse: true,
            fine: true,
            hover: true,
        },
        ..Device::screen(800.0, 600.0)
    };

    assert!(matches(&device, "(pointer: fine) and (hover: hover)"));
    assert!(matches(
        &device,
        "(any-pointer: coarse) and (any-pointer: fine)"
    ));
    assert!(!matches(&device, "(pointer: coarse)"));

    let touch = Device {
        primary_pointer: PointerCapabilities::TOUCH,
        any_pointer: AnyPointerCapabilities {
            coarse: true,
            fine: false,
            hover: false,
        },
        ..device
    };
    assert!(matches(&touch, "(pointer: coarse) and (hover: none)"));
    assert_eq!(touch.primary_pointer.accuracy, PointerAccuracy::Coarse);
}

#[test]
fn ordered_capabilities_and_update_frequency_evaluate() {
    let device = Device {
        color_gamut: ColorGamut::P3,
        update: UpdateFrequency::Slow,
        ..Device::screen(800.0, 600.0)
    };

    assert!(matches(&device, "(color-gamut: srgb)"));
    assert!(matches(&device, "(color-gamut: p3)"));
    assert!(!matches(&device, "(color-gamut: rec2020)"));
    assert!(matches(&device, "(update: slow)"));
}

#[test]
fn a_malformed_query_matches_nothing_and_leaves_its_neighbours() {
    let device = Device::screen(800.0, 600.0);
    for (query, written, holds) in [
        ("", "", true),
        ("screen and min-width: 20px", "not all", false),
        (
            "print, screen and, (color)",
            "print, not all, (color)",
            true,
        ),
        ("(color),", "(color), not all", true),
        ("&, screen", "not all, screen", true),
        ("(min-width: 1px]), print", "not all, print", false),
        ("(min-width: 1px, print", "(min-width: 1px, print)", false),
        ("(color) and (width) or (height)", "not all", false),
        ("screen or (color)", "not all", false),
        ("not screen and (color) or (width)", "not all", false),
        ("layer", "not all", false),
        ("only", "not all", false),
        ("only (color)", "not all", false),
        ("(width: 1px;)", "(width: 1px;)", false),
    ] {
        let list = MediaQueryList::parse(query);
        assert_eq!(list.to_string(), written, "{query}");
        assert_eq!(list.matches(&device), holds, "{query}");
    }
    assert!(MediaQueryList::parse("screen and").is_malformed());
    assert!(!MediaQueryList::parse("(color), print").is_malformed());
}

#[test]
fn conditions_combine_and_what_is_unknown_stays_unknown() {
    let device = Device::screen(800.0, 600.0);
    for (query, holds) in [
        ("(width) and (height)", true),
        ("(width: 1px) or (height: 600px)", true),
        ("not (width: 1px)", true),
        ("not ((width: 800px) and (height: 600px))", false),
        ("((width: 1px) or (color)) and (not (grid))", true),
        ("not screen and (width: 1px)", true),
        ("only screen and (width >= 1px)", true),
        ("not print", true),
        ("speech", false),
        ("not speech", true),
        ("(unknown: 1)", false),
        ("not (unknown: 1)", false),
        ("(unknown: 1) or (color)", true),
        ("not ((unknown: 1) and (width: 1px))", true),
        ("unknown(1) or (color)", true),
        ("not all and (unknown)", false),
        ("(min-orientation: portrait)", false),
        ("not (min-orientation: portrait)", false),
        ("(min-width)", false),
        ("(min-width > 1px)", false),
        ("(width: 50%)", false),
        ("not (width: 50%)", false),
        ("(prefers-color-scheme: no-preference)", false),
        ("not (prefers-color-scheme: no-preference)", false),
    ] {
        assert_eq!(matches(&device, query), holds, "{query}");
    }
}

#[test]
fn ranges_compare_from_either_side() {
    let device = Device::screen(800.0, 600.0);
    for (query, holds) in [
        ("(width > 800px)", false),
        ("(width >= 800px)", true),
        ("(width = 800px)", true),
        ("(width < 50em)", false),
        ("(width <= 50em)", true),
        ("(799px < width)", true),
        ("(800px > width)", false),
        ("(700px < width <= 800px)", true),
        ("(900px > width > 800px)", false),
        ("(width > = 1px)", false),
        ("(1px < width > 1px)", false),
        ("(1px = width = 1px)", false),
        ("(width: calc(700px + 100px))", true),
        ("(width: max(1px, 50rem))", true),
        ("(width: 100vw)", true),
        ("(width > -1px)", true),
        ("(min-width: -1px)", true),
        ("(aspect-ratio: 4/3)", true),
        ("(aspect-ratio: 1.3333333)", true),
        ("(aspect-ratio > 1/1)", true),
        ("(max-aspect-ratio: 1/0)", true),
        ("(max-aspect-ratio: 0/0)", true),
        ("(min-aspect-ratio: 0/1)", true),
        ("(color >= 8)", true),
        ("(color-index)", false),
        ("(color: sign(1em) * 8)", false),
        ("(color: calc(sign(1em) * 8))", true),
        ("(-webkit-min-device-pixel-ratio: 1)", true),
        ("(-webkit-device-pixel-ratio > 1)", false),
    ] {
        assert_eq!(matches(&device, query), holds, "{query}");
    }
}

#[test]
fn resolutions_convert_between_their_units() {
    let device = Device {
        resolution: 2.0,
        ..Device::screen(800.0, 600.0)
    };
    for (query, holds) in [
        ("(resolution: 2dppx)", true),
        ("(resolution: 2x)", true),
        ("(resolution: 192dpi)", true),
        ("(resolution: calc(96dpi * 2))", true),
        ("(min-resolution: 100dpcm)", false),
        ("(min-resolution: 75dpcm)", true),
        ("(resolution < infinite)", true),
        ("(resolution: infinite)", false),
        ("(resolution: -1dppx)", false),
        ("(resolution)", true),
        ("(-webkit-min-device-pixel-ratio: 2)", true),
        ("(-webkit-max-device-pixel-ratio: 1.5)", false),
    ] {
        assert_eq!(matches(&device, query), holds, "{query}");
    }
}

#[test]
fn a_bare_name_asks_whether_a_feature_is_there() {
    let device = Device::screen(800.0, 600.0);
    for (query, holds) in [
        ("(width)", true),
        ("(color)", true),
        ("(monochrome)", false),
        ("(grid)", false),
        ("(orientation)", true),
        ("(hover)", true),
        ("(prefers-reduced-motion)", false),
        ("(prefers-color-scheme)", true),
        ("(scripting)", true),
        ("(forced-colors)", false),
        ("(display-mode)", true),
        ("(scan)", false),
        ("(update)", true),
    ] {
        assert_eq!(matches(&device, query), holds, "{query}");
    }
    assert!(!matches(&device.without_scripts(), "(scripting)"));
    assert!(matches(&device.without_scripts(), "not (scripting)"));
}

#[test]
fn queries_are_written_in_one_form() {
    for (query, written) in [
        (
            "  SCREEN  AND ( MIN-WIDTH :  1PX ) ",
            "screen and (min-width: 1px)",
        ),
        ("all", "all"),
        ("all and (color)", "(color)"),
        ("not all and (color)", "not all and (color)"),
        ("only ALL and (color)", "only all and (color)"),
        (
            "(width>=1px)and (height<2em)",
            "(width >= 1px) and (height < 2em)",
        ),
        ("(1px<width<=2px)", "(1px < width <= 2px)"),
        ("(aspect-ratio:1/2)", "(aspect-ratio: 1 / 2)"),
        ("(aspect-ratio:2)", "(aspect-ratio: 2 / 1)"),
        ("(resolution:calc(1dppx + 1x))", "(resolution: calc(2dppx))"),
        ("(resolution: 96DPI)", "(resolution: 96dpi)"),
        ("(orientation: PORTRAIT)", "(orientation: portrait)"),
        (
            "(-WEBKIT-MIN-device-pixel-ratio: 2)",
            "(-webkit-min-device-pixel-ratio: 2)",
        ),
        ("((color))", "((color))"),
        ("NOT (color)", "not (color)"),
        ("(what  is: this)", "(what  is: this)"),
        ("pr\\69nt", "print"),
    ] {
        assert_eq!(MediaQueryList::parse(query).to_string(), written, "{query}");
    }
}

#[test]
fn deeply_nested_conditions_end_early() {
    let device = Device::screen(800.0, 600.0);
    let nested = |depth: usize| format!("{}color{}", "(".repeat(depth), ")".repeat(depth));
    assert!(matches(&device, &nested(12)));
    assert!(!matches(&device, &nested(4_000)));
}
