//! Genet receipts for vertical glyph orientation runs.

use std::{borrow::Cow, sync::Arc};

use parley::{
    FontContext, FontFamily, GlyphOrientation, LayoutContext, PositionedLayoutItem, StyleProperty,
    TextOrientation,
    fontique::{Blob, FontInfoOverride},
};

const SIZE: f32 = 20.0;

fn layout(text: &str, policy: TextOrientation) -> parley::Layout<()> {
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
    layout
}

/// (orientation, advance, baseline shift, glyph count) per run.
fn runs(text: &str, policy: TextOrientation) -> Vec<(GlyphOrientation, f32, f32, usize)> {
    let layout = layout(text, policy);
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
    assert!((runs[0].1 - 3.0 * SIZE).abs() < 0.01);
    assert_eq!(runs[0].2, 0.0);
    let layout = layout("X", TextOrientation::Horizontal);
    let line = layout.lines().next().expect("one line");
    let metrics = line.metrics();
    assert!((metrics.ascent - 0.8 * SIZE).abs() < 0.01);
    assert!((metrics.descent - 0.2 * SIZE).abs() < 0.01);
}

#[test]
fn upright_glyphs_hang_from_their_vertical_origin() {
    let layout = layout("XX", TextOrientation::Upright);
    let line = layout.lines().next().expect("one line");
    let Some(PositionedLayoutItem::GlyphRun(run)) = line.items().next() else {
        panic!("glyph run");
    };
    let baseline = run.baseline();
    let glyphs: Vec<_> = run.positioned_glyphs().collect();
    // HarfRust puts the horizontal origin one ascent down the line and half
    // an advance toward line-under from the pen.
    for (index, glyph) in glyphs.iter().enumerate() {
        let pen = index as f32 * SIZE;
        assert!((glyph.x - (pen + 0.8 * SIZE)).abs() < 0.01, "x {}", glyph.x);
        assert!(
            (glyph.y - (baseline + 0.5 * SIZE)).abs() < 0.01,
            "y {}",
            glyph.y
        );
    }
    // The run is centred on the line: its extents are half of ascent plus descent.
    let metrics = run.run().metrics();
    assert!((metrics.ascent - 0.5 * SIZE).abs() < 0.01);
    assert!((metrics.descent - 0.5 * SIZE).abs() < 0.01);
}

#[test]
fn mixed_splits_runs_at_vertical_orientation_changes() {
    // U+00D7 MULTIPLICATION SIGN is Vertical_Orientation U.
    let orientations: Vec<_> = runs("X\u{d7}X", TextOrientation::Mixed)
        .into_iter()
        .map(|run| run.0)
        .collect();
    assert_eq!(
        orientations,
        [
            GlyphOrientation::Sideways,
            GlyphOrientation::Upright,
            GlyphOrientation::Sideways
        ]
    );
    // A combining mark stays in its base's run.
    assert_eq!(runs("X\u{301}", TextOrientation::Mixed).len(), 1);
}

#[test]
fn upright_resolves_right_to_left_text_as_left_to_right() {
    let text = "\u{5d0}\u{5d1}\u{5d2}";
    let layout = layout(text, TextOrientation::Upright);
    let line = layout.lines().next().expect("one line");
    let mut starts = Vec::new();
    for item in line.items() {
        if let PositionedLayoutItem::GlyphRun(run) = item {
            assert!(!run.run().is_rtl());
            starts.extend(
                run.run()
                    .visual_clusters()
                    .map(|cluster| cluster.text_range().start),
            );
        }
    }
    assert_eq!(starts, [0, 2, 4]);
}

#[test]
fn a_sideways_span_on_a_central_line_shifts_its_alphabetic_baseline() {
    let text = "XpX";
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
    builder.push_default(StyleProperty::TextOrientation(TextOrientation::Sideways));
    builder.push_default(StyleProperty::CentralBaseline(Some(true)));
    let mut layout = builder.build(text);
    layout.break_all_lines(None);
    let line = layout.lines().next().expect("one line");
    let Some(PositionedLayoutItem::GlyphRun(run)) = line.items().next() else {
        panic!("glyph run");
    };
    assert!((run.run().baseline_shift() - 0.3 * SIZE).abs() < 0.01);
}

#[test]
fn an_upright_span_on_an_alphabetic_line_lifts_to_its_central_baseline() {
    let text = "X";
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
    builder.push_default(StyleProperty::TextOrientation(TextOrientation::Upright));
    builder.push_default(StyleProperty::CentralBaseline(Some(false)));
    let mut layout = builder.build(text);
    layout.break_all_lines(None);
    let line = layout.lines().next().expect("one line");
    let Some(PositionedLayoutItem::GlyphRun(run)) = line.items().next() else {
        panic!("glyph run");
    };
    // Alphabetic box metrics, glyphs centred 0.3em above the baseline.
    assert!((run.run().metrics().ascent - 0.8 * SIZE).abs() < 0.01);
    assert!((run.run().baseline_shift() + 0.3 * SIZE).abs() < 0.01);
}
