// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use kurbo::{Rect, Shape};

const AHEM: &[u8] = include_bytes!("../../../tests/wpt/tests/fonts/Ahem.ttf");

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
    let ink = run.ink.unwrap();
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
    assert_eq!((blank.advance, blank.ink), (20.0, None));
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
fn outlines_are_y_down_at_the_run_size() {
    let mut fonts = ahem();
    let run = RunShaper::new().shape(&mut fonts, "X ", &style("Ahem"));
    let mut outlines = GlyphOutlines::default();
    let x = outlines.glyph(&run.fonts[0], run.glyphs[0].id).unwrap();
    assert_eq!(x.bounding_box(), Rect::new(0.0, -8.0, 10.0, 2.0));
    assert!(outlines.glyph(&run.fonts[0], run.glyphs[1].id).is_none_or(|p| p.elements().is_empty()));
    assert!(Arc::ptr_eq(&x, &outlines.glyph(&run.fonts[0], run.glyphs[0].id).unwrap()));
    let mut tiny = GlyphOutlines::new(OutlineLimits { max_entries: 1 });
    tiny.glyph(&run.fonts[0], run.glyphs[0].id);
    tiny.glyph(&run.fonts[0], run.glyphs[1].id);
    assert_eq!(tiny.len(), 1);
}

#[test]
fn registration_bumps_generation_and_keeps_face_features() {
    let mut fonts = FontSet::without_system_fonts();
    assert_eq!(fonts.generation(), 0);
    let liga_off = [FaceFeature { tag: *b"liga", value: 0 }];
    assert!(fonts.register_face(AHEM.to_vec(), "Fixture", &liga_off));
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
        features: vec![FaceFeature { tag: *b"kern", value: 0 }],
    };
    let mut fonts = ledger.build(FontSet::without_system_fonts(), [face]);
    let mut shaper = RunShaper::new();
    assert_eq!(shaper.shape(&mut fonts, "X", &style("Claimed")).advance, 10.0);
    assert_eq!(shaper.shape(&mut fonts, "X", &style("serif")).advance, 10.0);
    // Unclaimed sources register under their own names.
    let mut bare = FontLedger::new();
    bare.set_source("a.ttf".into(), AHEM.to_vec());
    let mut unclaimed = bare.build(FontSet::without_system_fonts(), []);
    assert_eq!(shaper.shape(&mut unclaimed, "X", &style("Ahem")).advance, 10.0);
    let face = FaceRequest {
        family: "Claimed",
        sources: vec!["a.ttf"],
        features: Vec::new(),
    };
    let mut claimed = bare.build(FontSet::without_system_fonts(), [face]);
    assert!(shaper.shape(&mut claimed, "X", &style("Ahem")).fonts.is_empty());
}
