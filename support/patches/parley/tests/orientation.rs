//! Genet receipts for vertical glyph orientation runs.

use std::{borrow::Cow, sync::Arc};

use parley::{
    FontContext, FontFamily, GlyphOrientation, LayoutContext, PositionedLayoutItem, StyleProperty,
    TextOrientation,
    fontique::{Blob, FontInfoOverride},
};

const SIZE: f32 = 20.0;

/// (orientation, advance, baseline shift, glyph count) per run.
fn runs(text: &str, policy: TextOrientation) -> Vec<(GlyphOrientation, f32, f32, usize)> {
    let mut font_context = FontContext::new();
    font_context.collection.register_fonts(
        Blob::new(Arc::new(
            include_bytes!("../../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec(),
        )),
        Some(FontInfoOverride {
            family_name: Some("ahem"),
            ..Default::default()
        }),
    );
    let mut layout_context = LayoutContext::<()>::new();
    let mut builder = layout_context.ranged_builder(&mut font_context, text, 1.0, false);
    builder.push_default(StyleProperty::FontSize(SIZE));
    builder.push_default(StyleProperty::FontFamily(FontFamily::Source(
        Cow::Borrowed("ahem"),
    )));
    builder.push_default(StyleProperty::TextOrientation(policy));
    let mut layout = builder.build(text);
    layout.break_all_lines(None);
    let line = layout.lines().next().expect("one line");
    line.items()
        .filter_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => Some((
                run.run().orientation(),
                run.advance(),
                run.run().baseline_shift(),
                run.glyphs().count(),
            )),
            PositionedLayoutItem::InlineBox(_) => None,
        })
        .collect()
}

#[test]
fn upright_runs_advance_by_the_vertical_advance() {
    let runs = runs("XpX", TextOrientation::Upright);
    assert_eq!(runs.len(), 1);
    let (orientation, advance, shift, glyphs) = runs[0];
    assert_eq!(orientation, GlyphOrientation::Upright);
    assert_eq!(glyphs, 3);
    // Ahem's vertical advance falls back to ascent - descent: one em.
    assert!((advance - 3.0 * SIZE).abs() < 0.01, "advance {advance}");
    assert_eq!(shift, 0.0);
}

#[test]
fn sideways_runs_keep_horizontal_advances_on_a_horizontal_baseline() {
    let runs = runs("XpX", TextOrientation::Sideways);
    assert_eq!(runs.len(), 1);
    let (orientation, advance, shift, _) = runs[0];
    assert_eq!(orientation, GlyphOrientation::Sideways);
    assert!((advance - 3.0 * SIZE).abs() < 0.01, "advance {advance}");
    // `sideways` keeps the alphabetic baseline.
    assert_eq!(shift, 0.0);
}

#[test]
fn mixed_turns_latin_and_centres_it_on_the_line() {
    let runs = runs("XpX", TextOrientation::Mixed);
    assert_eq!(runs.len(), 1);
    let (orientation, _, shift, _) = runs[0];
    assert_eq!(orientation, GlyphOrientation::Sideways);
    // Ahem: ascent 0.8em, descent 0.2em; the central baseline sits 0.3em
    // above the alphabetic one.
    assert!((shift - 0.3 * SIZE).abs() < 0.01, "shift {shift}");
}

#[test]
fn horizontal_text_is_untouched() {
    let runs = runs("XpX", TextOrientation::Horizontal);
    assert_eq!(runs[0].0, GlyphOrientation::Horizontal);
    assert_eq!(runs[0].2, 0.0);
}
