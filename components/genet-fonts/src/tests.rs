use super::*;
use kurbo::{Rect, Shape};

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
const CANVAS: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/CanvasTest.ttf");
const GENTIUM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/GentiumPlus-R.woff");

fn ahem() -> FontSet {
    let mut fonts = FontSet::without_system_fonts();
    assert!(fonts.register_bytes(AHEM.to_vec()));
    fonts
}

fn style(families: &str) -> RunStyle<'_> {
    RunStyle {
        families,
        ..RunStyle::default()
    }
}

#[test]
fn a_run_reports_glyphs_advance_metrics_and_ink() {
    let mut fonts = ahem();
    let run = RunShaper::new().shape(&mut fonts, "XX", &style("NoSuchFamily, Ahem"));
    assert_eq!(run.advance, 20.0);
    assert_eq!(run.fonts.len(), 1);
    assert_eq!(run.glyphs.iter().map(|g| (g.x, g.y)).collect::<Vec<_>>(), [(0.0, 0.0), (10.0, 0.0)]);
    let m = run.metrics;
    assert_eq!((m.font_ascent, m.font_descent, m.em_ascent, m.em_descent), (8.0, 2.0, 8.0, 2.0));
    assert_eq!((m.hanging, m.ideographic), (6.4, -2.0));
    let ink = ink_bounds(&run).unwrap();
    let want = [0.0, -8.0, 20.0, 2.0];
    let got = [ink.x0, ink.y0, ink.x1, ink.y1];
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-3), "{ink:?}");
}

#[test]
fn empty_and_blank_runs_keep_font_metrics_without_ink() {
    let mut fonts = ahem();
    let mut shaper = RunShaper::new();
    let empty = shaper.shape(&mut fonts, "", &style("Ahem"));
    assert_eq!((empty.advance, empty.glyphs.len(), empty.metrics.font_ascent), (0.0, 0, 8.0));
    let blank = shaper.shape(&mut fonts, "  ", &style("Ahem"));
    assert_eq!((blank.advance, ink_bounds(&blank)), (20.0, None));
}

#[test]
fn spacing_widens_the_run() {
    let mut fonts = ahem();
    let spaced = RunStyle {
        letter_spacing: 2.0,
        ..style("Ahem")
    };
    assert_eq!(RunShaper::new().shape(&mut fonts, "XX", &spaced).advance, 24.0);
}

#[test]
fn outlines_are_y_down_in_font_units_shared_across_sizes() {
    let mut fonts = ahem();
    let mut shaper = RunShaper::new();
    let run = shaper.shape(&mut fonts, "X ", &style("Ahem"));
    let mut outlines = GlyphOutlines::default();
    let x = outlines.glyph(&run.fonts[0], run.glyphs[0].id).unwrap();
    assert_eq!(x.path.bounding_box(), Rect::new(0.0, -800.0, 1000.0, 200.0));
    assert!((x.scale - 0.01).abs() < 1e-9);
    let space = outlines.glyph(&run.fonts[0], run.glyphs[1].id);
    assert!(space.is_none_or(|p| p.path.elements().is_empty()));
    let big = RunStyle {
        size: 40.0,
        ..style("Ahem")
    };
    let large = shaper.shape(&mut fonts, "X", &big);
    let again = outlines.glyph(&large.fonts[0], large.glyphs[0].id).unwrap();
    assert!(Arc::ptr_eq(&x.path, &again.path));
    assert!((again.scale - 0.04).abs() < 1e-9);
    assert_eq!(outlines.len(), 2);
    let mut tiny = GlyphOutlines::new(OutlineLimits { max_entries: 1 });
    tiny.glyph(&run.fonts[0], run.glyphs[0].id);
    tiny.glyph(&run.fonts[0], run.glyphs[1].id);
    assert_eq!(tiny.len(), 1);
}

#[test]
fn direction_sets_the_paragraph_level() {
    let mut fonts = ahem();
    let mut shaper = RunShaper::new();
    let ltr = shaper.shape(&mut fonts, "a!", &style("Ahem"));
    let bang = ltr.glyphs[1].id;
    assert_eq!(ltr.glyphs.iter().find(|g| g.id == bang).unwrap().x, 10.0);
    let rtl_style = RunStyle {
        rtl: true,
        ..style("Ahem")
    };
    let rtl = shaper.shape(&mut fonts, "a!", &rtl_style);
    assert_eq!(rtl.glyphs.iter().find(|g| g.id == bang).unwrap().x, 0.0);
}

#[test]
fn a_mandatory_break_does_not_overprint() {
    let mut fonts = ahem();
    let run = RunShaper::new().shape(&mut fonts, "X\u{2028}X", &style("Ahem"));
    let last = run.glyphs.last().unwrap();
    assert!(last.x >= 10.0, "{:?}", run.glyphs);
    assert!(run.glyphs.iter().all(|g| g.y == 0.0));
}

#[test]
fn metrics_come_from_the_first_listed_family_and_track_registration() {
    let mut fonts = FontSet::without_system_fonts();
    let mut shaper = RunShaper::new();
    let missing = shaper.metrics(&mut fonts, &style("Ahem"));
    assert_eq!(missing.font_ascent, 8.0);
    assert!(fonts.register_face(AHEM.to_vec(), "Tall", FaceTraits::default(), &[]));
    let tall_style = RunStyle {
        size: 20.0,
        ..style("Missing, Tall")
    };
    let tall = shaper.metrics(&mut fonts, &tall_style);
    assert_eq!((tall.font_ascent, tall.font_descent, tall.em_ascent), (16.0, 4.0, 16.0));
}

#[test]
fn registration_bumps_generation_and_keeps_face_features() {
    let mut fonts = FontSet::without_system_fonts();
    assert_eq!(fonts.generation(), 0);
    let liga_off = [FaceFeature { tag: *b"liga", value: 0 }];
    assert!(fonts.register_face(AHEM.to_vec(), "Fixture", FaceTraits::default(), &liga_off));
    assert_eq!(fonts.generation(), 1);
    assert_eq!(fonts.face_features()["fixture"][..], liga_off);
    let run = RunShaper::new().shape(&mut fonts, "X", &style("Fixture"));
    assert_eq!(run.advance, 10.0);
    assert!(!fonts.register_bytes(b"wOF2 not a font".to_vec()));
    assert_eq!(fonts.generation(), 1);
}

#[test]
fn generic_bindings_validate() {
    let mut fonts = FontSet::without_system_fonts();
    assert_eq!(fonts.register_generic(AHEM.to_vec(), "cursive"), Err(GenericFontError::InvalidGeneric));
    assert_eq!(fonts.register_generic(vec![0], "serif"), Err(GenericFontError::InvalidFont));
    assert_eq!(fonts.register_generic(AHEM.to_vec(), "serif"), Ok(1));
    assert_eq!(RunShaper::new().shape(&mut fonts, "X", &style("serif")).advance, 10.0);
}

#[test]
fn the_ledger_builds_faces_from_held_sources() {
    let mut ledger = FontLedger::new();
    assert!(ledger.set_source("a.ttf".into(), AHEM.to_vec()));
    assert!(!ledger.set_source("a.ttf".into(), AHEM.to_vec()));
    assert_eq!(ledger.replace_generics([("serif".to_owned(), vec![0])]), Err(GenericFontError::InvalidFont));
    assert_eq!(ledger.replace_generics([("serif".to_owned(), AHEM.to_vec())]), Ok(true));
    let face = FaceRequest {
        family: "Claimed",
        sources: vec!["missing.ttf", "a.ttf"],
        traits: FaceTraits::default(),
        features: vec![FaceFeature { tag: *b"kern", value: 0 }],
    };
    let mut fonts = ledger.build(FontSet::without_system_fonts(), [face]);
    let mut shaper = RunShaper::new();
    assert_eq!(shaper.shape(&mut fonts, "X", &style("Claimed")).advance, 10.0);
    assert_eq!(shaper.shape(&mut fonts, "X", &style("serif")).advance, 10.0);
    let mut bare = FontLedger::new();
    bare.set_source("a.ttf".into(), AHEM.to_vec());
    let mut unclaimed = bare.build(FontSet::without_system_fonts(), []);
    assert_eq!(shaper.shape(&mut unclaimed, "X", &style("Ahem")).advance, 10.0);
    let face = FaceRequest {
        family: "Claimed",
        sources: vec!["a.ttf"],
        traits: FaceTraits::default(),
        features: Vec::new(),
    };
    let mut claimed = bare.build(FontSet::without_system_fonts(), [face]);
    assert!(shaper.shape(&mut claimed, "X", &style("Ahem")).fonts.is_empty());
}

#[test]
fn a_face_uses_the_first_source_that_holds_a_font() {
    let mut ledger = FontLedger::new();
    ledger.set_source("broken.woff2".into(), b"wOF2 not a font".to_vec());
    ledger.set_source("empty.ttf".into(), Vec::new());
    ledger.set_source("gentium.woff".into(), GENTIUM.to_vec());
    ledger.set_source("spare.ttf".into(), AHEM.to_vec());
    let face = FaceRequest {
        family: "Listed",
        sources: vec!["broken.woff2", "empty.ttf", "gentium.woff", "spare.ttf"],
        traits: FaceTraits::default(),
        features: Vec::new(),
    };
    let mut fonts = ledger.build(FontSet::without_system_fonts(), [face]);
    let mut shaper = RunShaper::new();
    let run = shaper.shape(&mut fonts, "x", &style("Listed"));
    assert_eq!(run.fonts.len(), 1);
    assert!(run.advance < 10.0, "{}", run.advance);
    assert!(shaper.shape(&mut fonts, "X", &style("Ahem")).fonts.is_empty());
}

#[test]
fn declared_traits_choose_between_faces_of_one_family() {
    let mut fonts = FontSet::without_system_fonts();
    for (bytes, weight, style) in [
        (AHEM, Some(400.0), None),
        (CANVAS, Some(700.0), None),
        (GENTIUM, None, Some(FontStyle::Italic)),
    ] {
        let traits = FaceTraits {
            weight: weight.map(FontWeight::new),
            style,
            width: None,
        };
        assert!(fonts.register_face(bytes.to_vec(), "Family", traits, &[]));
    }
    let gentium = normalized_font_bytes(GENTIUM.to_vec()).unwrap();
    for (weight, italic, expected) in [
        (400.0, false, AHEM),
        (700.0, false, CANVAS),
        (400.0, true, &gentium[..]),
    ] {
        let wanted = RunStyle {
            weight,
            italic,
            ..style("Family")
        };
        let run = RunShaper::new().shape(&mut fonts, "D", &wanted);
        assert!(run.fonts[0].data.data.data() == expected, "{weight} {italic}");
    }
}
