// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Clean-room Parley adapter for Livery inline formatting.

mod cache;
mod first_letter;
mod frame_splice;
pub(crate) use cache::ShapeKey;
#[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
mod parallel;
pub(crate) mod prepared;
mod shaping;
mod stats;
pub use stats::{TextShapingOptions, TextShapingStats};

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    hash::Hash,
    ops::Range,
    sync::Arc,
};

use buckram::{
    BoxId, BoxOrigin, CssBoxTree, DisplayInside, DisplayOutside, FloatLineConstraints,
    FormattingContextKind, InternalTableRole, IntrinsicSizeKind, IntrinsicSizes,
};
#[cfg(test)]
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, GeneralCategoryGroup, LineBreak},
};
#[cfg(test)]
use icu_segmenter::LineSegmenter;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind, QuirksMode};
use livery::{
    ComputedValues,
    values::{
        Color as CssColor, ComputedColor, Direction, Display, FontFamily as CssFontFamily,
        FontFeatureSetting, FontFeatureSettings as CssFontFeatureSettings,
        FontStyle as CssFontStyle, FontWeight as CssFontWeight, Hyphens, LineBreak as CssLineBreak,
        LineHeight as CssLineHeight, ListStylePosition, ListStyleType, Margin,
        OverflowWrap as CssOverflowWrap, Position, Spacing, TabSize, TextAlign, TextAlignLast,
        TextJustify, TextTransformCase, TextWrapMode, VerticalAlign, WhiteSpaceCollapse,
        WordBreak as CssWordBreak,
    },
};
use paint_list_api::{
    ColorF, CommonPlacement, FontInstanceKey, FontResource, GlyphInstance, IdNamespace,
    LayoutPoint, LayoutRect, LayoutTransform, PaintCmd, TextOptions, TextRunItem, TransformKind,
    TransformSpec,
};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontFeature, FontFeatures, FontStyle,
    FontWeight, GenericFamily, IndentOptions, InlineBox, InlineBoxKind, LayoutContext,
    OverflowWrap as ParleyOverflowWrap, PositionedLayoutItem, StyleProperty,
    TextWrapMode as ParleyTextWrapMode, WordBreak as ParleyWordBreak,
    layout::{BreakReason, YieldData},
};

use crate::{LiveryLayout, StylePlane, TextDirective, layout::Fragment, paint::resolve_color};

pub(crate) trait FragmentLookup<Id> {
    fn rect(&self, id: Id) -> Option<&Fragment>;

    fn atomic_rect(&self, id: Id) -> Option<&Fragment> {
        self.rect(id)
    }

    fn atomic_box_rect(&self, _box_id: BoxId) -> Option<&Fragment> {
        None
    }

    fn atomic_box_intrinsic_inline(&self, _box_id: BoxId) -> Option<IntrinsicSizes> {
        None
    }

    /// A first baseline from the atomic box's margin-box block-start. The
    /// default leaves existing atomic boxes on Parley's block-end fallback.
    fn atomic_box_baseline(&self, _box_id: BoxId) -> Option<f32> {
        None
    }
}

impl<Id> FragmentLookup<Id> for LiveryLayout<Id>
where
    Id: Copy + Eq + Hash,
{
    fn rect(&self, id: Id) -> Option<&Fragment> {
        self.get(id).map(|fragment| &**fragment)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Brush {
    color: [f32; 4],
    source_index: usize,
}

/// One retained text rectangle in viewport coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// One already-shaped run for a host-owned viewport overlay. These runs have
/// no DOM source and never enter text selection or the retained document tree.
#[derive(Clone, Debug)]
pub(crate) struct NativeOverlayTextRun {
    pub font: FontResource,
    pub font_instance: FontInstanceKey,
    pub font_size: f32,
    pub color: ColorF,
    pub glyphs: Vec<GlyphInstance>,
    pub fragment: LayoutRect,
    pub line_y: f32,
}

/// Livery-shaped native overlay text in coordinates rooted at `(0, 0)`.
#[derive(Clone, Debug)]
pub(crate) struct NativeOverlayText {
    pub runs: Vec<NativeOverlayTextRun>,
    pub bounds: LayoutRect,
}

/// A source-node text range in rendered byte space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange<Id> {
    pub anchor_node: Id,
    pub anchor_offset: usize,
    pub focus_node: Id,
    pub focus_offset: usize,
}

/// A non-collapsed retained selection over Livery's shaped text.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSelection<Id> {
    pub range: TextRange<Id>,
    pub source_nodes: Vec<Id>,
    pub rects: Vec<TextRect>,
    pub text: String,
}

fn break_inline_lines(
    layout: &mut parley::Layout<Brush>,
    width: f32,
    wraps: bool,
    constraints: Option<&FloatLineConstraints>,
) {
    if !width.is_finite() || width <= 0.0 {
        layout.break_all_lines(None);
        return;
    }
    let Some(constraints) = constraints else {
        layout.break_all_lines(wraps.then_some(width));
        return;
    };
    let layout_max_advance = if wraps { width } else { f32::INFINITY };

    {
        let mut breaker = layout.break_lines();
        breaker
            .state_mut()
            .set_layout_max_advance(layout_max_advance);
        'lines: loop {
            let mut line_top = breaker.committed_y() as f32;
            let mut available = constraints.horizontal_physical_space(line_top, 0.0);
            for _ in 0..32 {
                {
                    let state = breaker.state_mut();
                    state.set_line_x(available.inline_start);
                    state.set_line_y(f64::from(line_top));
                    state.set_line_max_advance(if wraps {
                        available.inline_size
                    } else {
                        f32::INFINITY
                    });
                }
                let Some(yielded) = breaker.break_next() else {
                    break 'lines;
                };
                let YieldData::LineBreak(line) = yielded else {
                    debug_assert!(false, "in-flow inline layout yielded a non-line break");
                    break 'lines;
                };

                let spanning =
                    constraints.horizontal_physical_space(line_top, line.line_height.max(0.0));
                if ((spanning.inline_start - available.inline_start).abs() > 0.01
                    || (spanning.inline_size - available.inline_size).abs() > 0.01)
                    && breaker.revert()
                {
                    available = spanning;
                    continue;
                }

                // Trailing whitespace hangs, so it never has to fit beside a
                // float; only the content ahead of it does.
                let content_advance = line.advance - line.trailing_whitespace;
                if content_advance > available.inline_size + 0.01
                    && let Some(next_top) = constraints.next_wider_block_start(
                        line_top,
                        line.line_height.max(0.0),
                        content_advance,
                    )
                    && breaker.revert()
                {
                    line_top = next_top;
                    available =
                        constraints.horizontal_physical_space(line_top, line.line_height.max(0.0));
                    continue;
                }
                break;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct InlineGroupId(pub(crate) usize);

pub(crate) struct ShapeJob {
    pub(crate) group: InlineGroupId,
    pub(crate) generation: u64,
    pub(crate) key: ShapeKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShapeBatchErrorKind {
    PassGeneration,
    FontGeneration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShapeBatchError {
    pub(crate) index: usize,
    pub(crate) kind: ShapeBatchErrorKind,
}

pub(crate) enum Candidates<'a> {
    Transactional {
        results: &'a mut Vec<ShapeResult>,
        generation: u64,
        group: InlineGroupId,
    },
    AtomicNoLate {
        results: &'a [ShapeResult],
        generation: u64,
        group: InlineGroupId,
    },
    DirectNoTransaction,
}

#[derive(Debug)]
pub(crate) enum PreparedFormatError {
    Batch(ShapeBatchError),
    EmptyLateResult,
    InvalidLateResult,
}

#[derive(Clone)]
pub(crate) struct ShapeResult {
    pub(crate) group: InlineGroupId,
    pub(crate) generation: u64,
    pub(crate) key: ShapeKey,
    pub(crate) shaped: Arc<shaping::UnbrokenText>,
}

#[cfg(test)]
thread_local! {
    // Counts actual key-resolution call sites and key/materialization boundaries.
    pub(crate) static READY_KEY_TIMED: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    pub(crate) static BORROWED_KEY_WORK: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    pub(crate) static READY_KEY_WORK: std::cell::Cell<(usize, usize, usize, usize)> = const { std::cell::Cell::new((0, 0, 0, 0)) };
    pub(crate) static LATE_FAULT: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    pub(crate) static FORMAT_TIMED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static OBSERVE_FORMAT_KEY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static OBSERVED_FORMAT_KEY: std::cell::RefCell<Option<ShapeKey>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! { pub(crate) static SPAN_OWNERSHIP: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) }; }

#[cfg(test)]
fn ready_key_work(f: impl FnOnce(&mut (usize, usize, usize, usize))) {
    READY_KEY_WORK.with(|cell| {
        let mut work = cell.get();
        f(&mut work);
        cell.set(work);
    });
}

struct ResolvedShapeStyles {
    default_features: Vec<FontFeature>,
    span_features: Vec<Vec<FontFeature>>,
    default_tab_stop: f32,
    span_tab_stops: Vec<f32>,
}

/// Retained font discovery, shaping scratch space, and font resources for one
/// Livery document session.
pub struct TextSystem {
    worker: shaping::ShapeWorker,
    #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
    parallel: parallel::ParallelShaping,
    cache: cache::ShapeCache,
    key_seed: std::collections::hash_map::RandomState,
    font_generation: u64,
    fonts: HashMap<FontInstanceKey, FontResource>,
    font_keys: HashMap<(u64, u32), FontInstanceKey>,
    ch_advances: HashMap<ChMetricKey, f32>,
    space_advances: HashMap<ChMetricKey, f32>,
    box_metrics: HashMap<ChMetricKey, FontBoxMetrics>,
    /// Set while shaping lines: whether their dominant baseline is central.
    line_central_baseline: Option<bool>,
    font_face_features: HashMap<String, Box<[FontFeatureSetting]>>,
    shape_count: u64,
    shaping_stats: TextShapingStats,
    shaping_options: TextShapingOptions,
}

/// A font at a style's size: its ascent, descent, line gap and x-height, which
/// CSS 2.1 10.8 builds an inline box's extent from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FontBoxMetrics {
    font_size: f32,
    ascent: f32,
    descent: f32,
    line_gap: f32,
    x_height: f32,
    /// The font's cap height, or its ascent where the font gives none (CSS
    /// Values 4, `cap`).
    cap_height: f32,
}

fn metric_key(style: &ComputedValues, font_size: f32) -> ChMetricKey {
    ChMetricKey {
        family: style.font_family.to_string(),
        font_size: font_size.to_bits(),
        font_weight: font_weight(style).to_bits(),
        font_style: match style.font_style {
            CssFontStyle::Normal => 0,
            CssFontStyle::Italic => 1,
            CssFontStyle::Oblique => 2,
        },
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ChMetricKey {
    family: String,
    font_size: u32,
    font_weight: u32,
    font_style: u8,
}

/// Refusal to bind an explicit host face to a CSS generic family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenericFontError {
    InvalidGeneric,
    InvalidFont,
}

impl std::fmt::Display for GenericFontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for GenericFontError {}

impl Default for TextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl TextSystem {
    pub fn new() -> Self {
        Self {
            worker: shaping::ShapeWorker::new(),
            #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
            parallel: parallel::ParallelShaping::default(),
            cache: cache::ShapeCache::default(),
            key_seed: std::collections::hash_map::RandomState::new(),
            font_generation: 0,
            fonts: HashMap::new(),
            font_keys: HashMap::new(),
            ch_advances: HashMap::new(),
            space_advances: HashMap::new(),
            box_metrics: HashMap::new(),
            line_central_baseline: None,
            font_face_features: HashMap::new(),
            shape_count: 0,
            shaping_stats: TextShapingStats::default(),
            shaping_options: TextShapingOptions::default(),
        }
    }

    pub(crate) fn fresh_font_context(&self) -> Self {
        let mut fresh = Self::new();
        fresh.shape_count = self.shape_count;
        fresh.shaping_stats = self.shaping_stats;
        fresh.set_shaping_options(self.shaping_options);
        #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
        fresh.set_shaping_pool(self.shaping_pool());
        fresh
    }

    /// Number of shape transactions, excluding separate metric builders.
    /// Unlike `format_requests`, this legacy counter tracks actual shaping
    /// when retained layouts are introduced.
    pub fn shape_count(&self) -> u64 {
        self.shape_count
    }

    pub fn shaping_stats(&self) -> TextShapingStats {
        let mut stats = self.shaping_stats;
        #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
        {
            stats.worker_scratch_slots = self.parallel.scratch_len();
        }
        stats.retained_entries = self.cache.len();
        stats.retained_text_bytes = self.cache.bytes();
        stats.retained_layout_bytes = self.cache.layout_bytes();
        stats
    }

    pub fn shaping_options(&self) -> TextShapingOptions {
        self.shaping_options
    }

    pub fn set_shaping_options(&mut self, options: TextShapingOptions) {
        self.shaping_options = options;
        self.cache.trim(
            options.retained_entries,
            options.retained_text_bytes,
            options.retained_layout_bytes,
        );
    }

    #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
    pub fn set_shaping_pool(&mut self, pool: Option<Arc<rayon::ThreadPool>>) {
        self.parallel.set_pool(pool);
    }

    #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
    pub(crate) fn shaping_pool(&self) -> Option<Arc<rayon::ThreadPool>> {
        self.parallel.pool.clone()
    }

    fn invalidate_shapes(&mut self) {
        self.font_generation = self.font_generation.wrapping_add(1);
        self.cache.clear();
        #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
        self.parallel.clear();
        self.worker.layout_context = LayoutContext::new();
    }

    pub fn retained_font_count(&self) -> usize {
        self.fonts.len()
    }

    /// Register host-supplied font bytes with this retained text system. A
    /// document owner rebuilds the system when its complete resource ledger
    /// changes, so removed faces cannot remain reachable.
    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) {
        let Some(bytes) = normalized_font_bytes(bytes) else {
            return;
        };
        self.worker
            .font_context
            .collection
            .register_fonts(parley::fontique::Blob::new(Arc::new(bytes)), None);
        self.invalidate_shapes();
        self.ch_advances.clear();
        self.space_advances.clear();
        self.box_metrics.clear();
    }

    /// Bind a host-supplied face to one CSS generic, without changing authored
    /// family requests or installing a global/system fallback. Invalid bytes
    /// leave the existing generic mapping intact. Returns registered families.
    pub fn register_generic_font_bytes(
        &mut self,
        bytes: Vec<u8>,
        generic: &str,
    ) -> Result<usize, GenericFontError> {
        let generic = match generic {
            "sans-serif" => GenericFamily::SansSerif,
            "serif" => GenericFamily::Serif,
            "monospace" => GenericFamily::Monospace,
            "system-ui" => GenericFamily::SystemUi,
            _ => return Err(GenericFontError::InvalidGeneric),
        };
        let bytes = normalized_font_bytes(bytes).ok_or(GenericFontError::InvalidFont)?;
        let mut families = self
            .worker
            .font_context
            .collection
            .register_fonts(parley::fontique::Blob::new(Arc::new(bytes)), None);
        if families.is_empty() {
            return Err(GenericFontError::InvalidFont);
        }
        families.sort_by_key(|(id, _)| {
            self.worker
                .font_context
                .collection
                .family_name(*id)
                .unwrap_or("")
                .to_owned()
        });
        let count = families.len();
        self.worker
            .font_context
            .collection
            .set_generic_families(generic, families.into_iter().map(|(id, _)| id));
        self.invalidate_shapes();
        self.ch_advances.clear();
        self.space_advances.clear();
        self.box_metrics.clear();
        Ok(count)
    }

    /// Register one host-resolved `@font-face` source under its authored CSS
    /// family and retain the face-level OpenType defaults for shaping.
    pub fn register_font_face_bytes(
        &mut self,
        bytes: Vec<u8>,
        family: &str,
        feature_settings: &CssFontFeatureSettings,
    ) {
        let Some(bytes) = normalized_font_bytes(bytes) else {
            return;
        };
        self.worker.font_context.collection.register_fonts(
            parley::fontique::Blob::new(Arc::new(bytes)),
            Some(parley::fontique::FontInfoOverride {
                family_name: Some(family),
                ..Default::default()
            }),
        );
        self.font_face_features.insert(
            family.to_ascii_lowercase(),
            feature_settings.settings().into(),
        );
        self.invalidate_shapes();
        self.ch_advances.clear();
        self.space_advances.clear();
        self.box_metrics.clear();
    }

    /// Resolve one CSS `ch` unit from the same font collection and matching
    /// inputs used by ordinary text shaping. CSS falls back to `0.5em` only
    /// when no usable `0` advance is available.
    pub(crate) fn ch_advance(&mut self, style: &ComputedValues) -> f32 {
        let font_size = super::paint::used_font_size(style);
        let key = metric_key(style, font_size);
        if let Some(advance) = self.ch_advances.get(&key) {
            return *advance;
        }

        let mut builder = self.worker.layout_context.ranged_builder(
            &mut self.worker.font_context,
            "0",
            1.0,
            true,
        );
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(font_family(style));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(font_weight(
            style,
        ))));
        builder.push_default(StyleProperty::FontStyle(font_style(style)));
        self.shaping_stats.layout_builds = self.shaping_stats.layout_builds.saturating_add(1);
        self.shaping_stats.metric_layout_builds =
            self.shaping_stats.metric_layout_builds.saturating_add(1);
        let mut layout = builder.build("0");
        layout.break_all_lines(None);
        let advance = layout
            .lines()
            .next()
            .and_then(|line| {
                line.items().find_map(|item| match item {
                    PositionedLayoutItem::GlyphRun(run) => Some(run.advance()),
                    PositionedLayoutItem::InlineBox(_) => None,
                })
            })
            .filter(|advance| advance.is_finite() && *advance > 0.0)
            .unwrap_or(font_size * 0.5);
        self.ch_advances.insert(key, advance);
        advance
    }

    /// Resolve one CSS `cap` unit: the cap height of `style`'s first
    /// available font, or its ascent where the font gives none.
    pub(crate) fn cap_height(&mut self, style: &ComputedValues) -> f32 {
        self.box_metrics(style).cap_height
    }

    /// Resolve one CSS `ex` unit: the x-height of `style`'s first available
    /// font, or 0.5em where the font gives none.
    pub(crate) fn x_height(&mut self, style: &ComputedValues) -> f32 {
        self.box_metrics(style).x_height
    }

    /// `style`'s first available font's box metrics, probed once per font.
    /// A box's font metrics about its dominant baseline: alphabetic in
    /// horizontal and sideways text, central where vertical glyphs stand
    /// upright (CSS Writing Modes 4 section 4.2).
    fn box_metrics(&mut self, style: &ComputedValues) -> FontBoxMetrics {
        let mut metrics = self.alphabetic_box_metrics(style);
        if self
            .line_central_baseline
            .unwrap_or_else(|| prepared::line_central_baseline(style))
        {
            let half = (metrics.ascent + metrics.descent) / 2.0;
            metrics.ascent = half;
            metrics.descent = half;
        }
        metrics
    }

    fn alphabetic_box_metrics(&mut self, style: &ComputedValues) -> FontBoxMetrics {
        let font_size = super::paint::used_font_size(style);
        let key = metric_key(style, font_size);
        if let Some(metrics) = self.box_metrics.get(&key) {
            return *metrics;
        }
        let mut builder = self.worker.layout_context.ranged_builder(
            &mut self.worker.font_context,
            "x",
            1.0,
            true,
        );
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(font_family(style));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(font_weight(
            style,
        ))));
        builder.push_default(StyleProperty::FontStyle(font_style(style)));
        self.shaping_stats.layout_builds = self.shaping_stats.layout_builds.saturating_add(1);
        self.shaping_stats.metric_layout_builds =
            self.shaping_stats.metric_layout_builds.saturating_add(1);
        let mut layout = builder.build("x");
        layout.break_all_lines(None);
        let metrics = layout
            .lines()
            .next()
            .and_then(|line| {
                line.items().find_map(|item| match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        let metrics = run.run().metrics();
                        Some(FontBoxMetrics {
                            font_size,
                            ascent: metrics.ascent,
                            descent: metrics.descent,
                            line_gap: metrics.leading,
                            x_height: metrics
                                .x_height
                                .filter(|height| height.is_finite() && *height > 0.0)
                                .unwrap_or(font_size * 0.5),
                            cap_height: metrics
                                .cap_height
                                .filter(|height| height.is_finite() && *height > 0.0)
                                .unwrap_or(metrics.ascent),
                        })
                    },
                    PositionedLayoutItem::InlineBox(_) => None,
                })
            })
            .unwrap_or(FontBoxMetrics {
                font_size,
                ascent: font_size * 0.8,
                descent: font_size * 0.2,
                line_gap: 0.0,
                x_height: font_size * 0.5,
                cap_height: font_size * 0.8,
            });
        self.box_metrics.insert(key, metrics);
        metrics
    }

    /// The line box one line of `style`'s own text makes: its space above the
    /// baseline and its height (CSS 2.1 10.8.1).
    pub(crate) fn line_box(&mut self, style: &ComputedValues) -> (f32, f32) {
        let metrics = self.box_metrics(style);
        let (above, below) = leading_extent(
            metrics.ascent,
            metrics.descent,
            used_line_height(style, metrics),
        );
        (above, above + below)
    }

    fn space_advance(&mut self, style: &ComputedValues) -> f32 {
        let font_size = super::paint::used_font_size(style);
        let key = metric_key(style, font_size);
        if let Some(advance) = self.space_advances.get(&key) {
            return *advance;
        }
        // Shape the space between two zeroes so font fallback cannot assign
        // an isolated whitespace run to a different face.
        let mut builder = self.worker.layout_context.ranged_builder(
            &mut self.worker.font_context,
            "0 0",
            1.0,
            true,
        );
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(font_family(style));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(font_weight(
            style,
        ))));
        builder.push_default(StyleProperty::FontStyle(font_style(style)));
        self.shaping_stats.layout_builds = self.shaping_stats.layout_builds.saturating_add(1);
        self.shaping_stats.metric_layout_builds =
            self.shaping_stats.metric_layout_builds.saturating_add(1);
        let mut layout = builder.build("0 0");
        layout.break_all_lines(None);
        let advance = layout
            .lines()
            .next()
            .and_then(|line| {
                line.items().find_map(|item| match item {
                    PositionedLayoutItem::GlyphRun(run) => run
                        .run()
                        .clusters()
                        .find(|cluster| cluster.text_range() == (1..2))
                        .map(|cluster| cluster.advance()),
                    PositionedLayoutItem::InlineBox(_) => None,
                })
            })
            .filter(|advance| advance.is_finite() && *advance > 0.0)
            .unwrap_or(font_size * 0.5);
        self.space_advances.insert(key, advance);
        advance
    }

    fn character_advance(&mut self, character: char, style: &ComputedValues) -> f32 {
        let text = character.to_string();
        let font_size = super::paint::used_font_size(style);
        let features = effective_font_features(&self.font_face_features, style);
        let mut builder = self.worker.layout_context.ranged_builder(
            &mut self.worker.font_context,
            &text,
            1.0,
            true,
        );
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(font_family(style));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(font_weight(
            style,
        ))));
        builder.push_default(StyleProperty::FontStyle(font_style(style)));
        builder.push_default(StyleProperty::FontFeatures(FontFeatures::List(Cow::Owned(
            features,
        ))));
        if let Some(letter_spacing) = spacing_px(style.letter_spacing, font_size) {
            builder.push_default(StyleProperty::LetterSpacing(letter_spacing));
        }
        self.shaping_stats.layout_builds = self.shaping_stats.layout_builds.saturating_add(1);
        self.shaping_stats.metric_layout_builds =
            self.shaping_stats.metric_layout_builds.saturating_add(1);
        let mut layout = builder.build(&text);
        layout.break_all_lines(None);
        layout
            .lines()
            .next()
            .and_then(|line| {
                line.items().find_map(|item| match item {
                    PositionedLayoutItem::GlyphRun(run) => Some(run.advance()),
                    PositionedLayoutItem::InlineBox(_) => None,
                })
            })
            .filter(|advance| advance.is_finite() && *advance > 0.0)
            .unwrap_or(0.0)
    }

    fn tab_stop(&mut self, style: &ComputedValues) -> f32 {
        let font_size = super::paint::used_font_size(style);
        match style.tab_size {
            TabSize::Number(number) => {
                let letter = spacing_px(style.letter_spacing, font_size).unwrap_or(0.0);
                let word = spacing_px(style.word_spacing, font_size).unwrap_or(0.0);
                let space = if style
                    .font_family
                    .to_string()
                    .eq_ignore_ascii_case("monospace")
                {
                    // CSS generic monospace guarantees equal advances;
                    // use the retained `ch` metric so tab stops and `ch`
                    // lengths share that invariant even if fallback gave
                    // an isolated space a different face.
                    self.ch_advance(style)
                } else {
                    self.space_advance(style)
                };
                number.max(0.0) * (space + letter + word).max(0.0)
            },
            TabSize::Length(length) => length.unit.to_px(length.value, font_size, 16.0).max(0.0),
        }
    }

    /// Format one consecutive inline group for both layout and paint.
    pub(crate) fn format_inline_group<D, F>(
        &mut self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        boxes: &CssBoxTree<D::NodeId>,
        fragments: &F,
        request: InlineRequest<'_>,
    ) -> Option<InlineLayout<BoxId>>
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
        F: FragmentLookup<D::NodeId>,
    {
        let prepared =
            self.prepare_inline_group(dom, styles, boxes, request.roots, request.parent_style);
        self.format_prepared_inline_group::<D::NodeId, F>(
            &prepared,
            fragments,
            dom.quirks_mode(),
            request,
            Candidates::DirectNoTransaction,
        )
        .expect("direct formatting cannot fail")
    }

    pub(crate) fn account_collection_ns(&mut self, ns: u64) {
        self.shaping_stats.collect_ns = self.shaping_stats.collect_ns.saturating_add(ns);
    }

    pub(crate) fn prepare_inline_group<D: LayoutDom>(
        &mut self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        boxes: &CssBoxTree<D::NodeId>,
        roots: &[BoxId],
        parent_style: &ComputedValues,
    ) -> prepared::PreparedInlineGroup
    where
        D::NodeId: Copy + Eq + Hash,
    {
        let start = self
            .shaping_options
            .record_timings
            .then(std::time::Instant::now);
        let prepared =
            prepared::PreparedInlineGroup::collect(dom, styles, boxes, roots, parent_style);
        self.shaping_stats.collect_ns = self
            .shaping_stats
            .collect_ns
            .saturating_add(stats::elapsed_ns(start));
        prepared
    }

    pub(crate) fn format_prepared_inline_group<Id, F>(
        &mut self,
        prepared: &prepared::PreparedInlineGroup,
        fragments: &F,
        quirks_mode: QuirksMode,
        request: InlineRequest<'_>,
        candidates: Candidates<'_>,
    ) -> Result<Option<InlineLayout<BoxId>>, PreparedFormatError>
    where
        F: FragmentLookup<Id>,
    {
        let parent_style = request.parent_style;
        #[cfg(test)]
        ready_key_work(|w| w.2 += 1);
        let inline_boxes =
            prepared.materialize::<Id, _>(fragments, request.width, request.intrinsic_kind);
        let text = prepared.text.clone();
        let spans = &prepared.spans;
        let inline_styles = &prepared.inline_styles;
        let (preselected, no_late) = match candidates {
            Candidates::Transactional {
                results,
                generation,
                group,
            } => {
                let resolved = self.resolve_shape_styles(spans, parent_style);
                let start = self
                    .shaping_options
                    .record_timings
                    .then(std::time::Instant::now);
                let borrowed = if let [result] = results.as_slice() {
                    #[cfg(test)]
                    BORROWED_KEY_WORK.with(|c| {
                        let (attempts, hits) = c.get();
                        c.set((attempts + 1, hits));
                    });
                    (result.generation == generation
                        && result.group == group
                        && result.key.input().matches_current(
                            &text,
                            spans,
                            &inline_boxes,
                            parent_style,
                            request.intrinsic_kind,
                            &resolved,
                        )
                        && result
                            .key
                            .fingerprint_matches(self.font_generation, &self.key_seed))
                    .then(|| (result.key.clone(), Arc::clone(&result.shaped)))
                } else {
                    None
                };
                self.shaping_stats.key_materialize_ns = self
                    .shaping_stats
                    .key_materialize_ns
                    .saturating_add(stats::elapsed_ns(start));
                #[cfg(test)]
                if borrowed.is_some() {
                    BORROWED_KEY_WORK.with(|c| {
                        let (attempts, hits) = c.get();
                        c.set((attempts, hits + 1));
                    });
                }
                let (key, selected) = if let Some((key, shaped)) = borrowed {
                    (key, Some(shaped))
                } else {
                    let key = self.shape_key_with_resolved(
                        &text,
                        spans,
                        &inline_boxes,
                        parent_style,
                        request.intrinsic_kind,
                        &resolved,
                    );
                    let selected = results
                        .as_slice()
                        .iter()
                        .find(|result| {
                            result.key == key
                                && result.generation == generation
                                && result.group == group
                        })
                        .map(|result| Arc::clone(&result.shaped));
                    (key, selected)
                };
                let shaped = if let Some(shaped) = selected {
                    shaped
                } else {
                    let job = ShapeJob {
                        group,
                        generation,
                        key: key.clone(),
                    };
                    let mut late = self
                        .shape_late_batch(&[job], generation)
                        .map_err(PreparedFormatError::Batch)?;
                    if late.is_empty() {
                        return Err(PreparedFormatError::EmptyLateResult);
                    }
                    if late.len() != 1
                        || late[0].group != group
                        || late[0].generation != generation
                        || late[0].key != key
                    {
                        return Err(PreparedFormatError::InvalidLateResult);
                    }
                    let result = late.pop().expect("validated one result");
                    let shaped = Arc::clone(&result.shaped);
                    results.push(result);
                    shaped
                };
                (Some((key, shaped)), None)
            },
            Candidates::AtomicNoLate {
                results,
                generation,
                group,
            } => (None, Some((results, generation, group))),
            Candidates::DirectNoTransaction => (None, None),
        };
        // A forced break adds text without a span, so a block holding only
        // `<br>` still formats its line. Empty-inline markers alone leave the
        // line phantom (CSS 2.1 9.4.2).
        if text.is_empty()
            && inline_boxes
                .iter()
                .all(|inline_box| inline_box.marker && inline_box.empty_line)
        {
            return Ok(None);
        }

        #[cfg(test)]
        SPAN_OWNERSHIP.with(|c| {
            let (total, shared) = c.get();
            c.set((
                total + 1,
                shared + usize::from(std::ptr::eq(spans.as_ptr(), prepared.spans.as_ptr())),
            ));
        });
        let Shaped {
            items,
            break_lines,
            column_lines,
            baselines,
            positioned_anchors,
            content_inline_extent,
            ..
        } = self.shape_with_result(
            &text,
            spans,
            &inline_boxes,
            &inline_styles,
            line_height_quirk(quirks_mode, parent_style),
            request.width,
            parent_style,
            request.line_constraints,
            request.intrinsic_kind,
            no_late,
            preselected,
            if !parent_style.writing_mode.is_vertical() || prepared.supports_vertical_text() {
                &prepared.positioned_offsets
            } else {
                &[]
            },
        );
        let mut text_sources: Vec<TextSource<BoxId>> = Vec::new();
        for span in spans.iter().filter(|span| span.selectable) {
            let Some(source) = span.source else {
                continue;
            };
            if let Some(previous) = text_sources.last_mut()
                && previous.source == source
                && previous.range.end == span.range.start
            {
                previous.range.end = span.range.end;
            } else {
                text_sources.push(TextSource {
                    source,
                    range: span.range.clone(),
                });
            }
        }
        let mut right = 0.0_f32;
        let mut top = f32::INFINITY;
        let mut bottom = f32::NEG_INFINITY;
        for item in &items {
            let fragment = match item {
                ShapedItem::Text(run) => run.line_fragment,
                ShapedItem::InlineBox { line_fragment, .. } => *line_fragment,
                ShapedItem::Empty { .. } => continue,
            };
            right = right.max(fragment.x + fragment.width);
            top = top.min(fragment.y);
            bottom = bottom.max(fragment.y + fragment.height);
        }
        if let Some((upper, lower)) = break_lines {
            top = top.min(upper);
            bottom = bottom.max(lower);
        }
        if prepared.supports_vertical_text() && request.intrinsic_kind.is_some() {
            right = content_inline_extent;
        }
        Ok(if top.is_finite() && bottom.is_finite() {
            Some(InlineLayout {
                width: right.max(0.0),
                height: (bottom - top).max(0.0),
                line_bounds: Some(Fragment {
                    x: 0.0,
                    y: top,
                    width: right.max(0.0),
                    height: (bottom - top).max(0.0),
                }),
                baselines,
                items,
                column_lines,
                text,
                text_sources,
                positioned_anchors,
            })
        } else {
            Some(InlineLayout {
                width: 0.0,
                height: 0.0,
                line_bounds: None,
                baselines: None,
                items,
                column_lines,
                text,
                text_sources,
                positioned_anchors,
            })
        })
    }

    pub(crate) fn begin_frame<Id>(&self) -> TextFrame<Id> {
        TextFrame::default()
    }

    pub(crate) fn fonts_for<Id>(&self, frame: &TextFrame<Id>) -> Vec<FontResource>
    where
        Id: Eq + Hash,
    {
        let mut fonts = frame
            .used_fonts
            .iter()
            .filter_map(|key| self.fonts.get(key).cloned())
            .collect::<Vec<_>>();
        fonts.sort_by_key(|font| (font.key.0.0, font.key.1));
        fonts
    }

    fn prepare_form_control_text<D>(
        &mut self,
        frame: &mut TextFrame<D::NodeId>,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        fragments: &LiveryLayout<D::NodeId>,
        node: D::NodeId,
    ) -> bool
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        let Some(name) = dom.element_name(node) else {
            return false;
        };
        if name.ns.as_str() != "http://www.w3.org/1999/xhtml" {
            return false;
        }
        let local = name.local.as_str();
        let is_textarea = local.eq_ignore_ascii_case("textarea");
        if !is_textarea && !local.eq_ignore_ascii_case("input") {
            return false;
        }
        let input_type = dom
            .attribute(node, &Namespace::default(), &LocalName::from("type"))
            .map(str::to_ascii_lowercase)
            .filter(|value| {
                matches!(
                    value.as_str(),
                    "button"
                        | "checkbox"
                        | "color"
                        | "date"
                        | "datetime-local"
                        | "email"
                        | "file"
                        | "hidden"
                        | "image"
                        | "month"
                        | "number"
                        | "password"
                        | "radio"
                        | "range"
                        | "reset"
                        | "search"
                        | "submit"
                        | "tel"
                        | "text"
                        | "time"
                        | "url"
                        | "week"
                )
            })
            .unwrap_or_else(|| "text".to_owned());
        if !is_textarea
            && !matches!(
                input_type.as_str(),
                "text" | "search" | "email" | "url" | "tel" | "password" | "number"
            )
        {
            return false;
        }
        // The outer inline box is recorded under the same node identity.
        // Its geometry marker does not mean the control's value was shaped.
        if frame.prepared_controls.contains(&node) {
            return true;
        }
        let state = dom.form_control_state(node);
        if is_textarea && state.is_none() {
            return false;
        }
        let mut value = state.as_ref().map_or_else(
            || {
                if is_textarea {
                    descendant_text(dom, node)
                } else {
                    dom.attribute(node, &Namespace::default(), &LocalName::from("value"))
                        .map(str::to_owned)
                        .unwrap_or_default()
                }
            },
            |state| state.value.clone(),
        );
        if let Some(draft) = dom
            .form_control_interaction_state(node)
            .filter(|interaction| interaction.bad_input)
            .and_then(|interaction| interaction.draft_value)
        {
            value = draft;
        }
        let mut password_offsets = None;
        let (display, selectable) = if value.is_empty() {
            dom.attribute(node, &Namespace::default(), &LocalName::from("placeholder"))
                .filter(|placeholder| !placeholder.is_empty())
                .map_or((value, true), |placeholder| (placeholder.to_owned(), false))
        } else if input_type == "password" && !is_textarea {
            let offsets = PasswordOffsets::new(&value);
            let display = "\u{2022}".repeat(offsets.boundaries.len().saturating_sub(1));
            password_offsets = Some(offsets);
            (display, true)
        } else {
            (value, true)
        };
        let Some(style) = styles.get(node) else {
            return true;
        };
        if style.display == Display::None {
            return true;
        }
        let Some(fragment) = fragments.principal_fragment(node) else {
            return true;
        };
        let (origin_x, origin_y, width, height) = crate::layout::content_box_rect(style, fragment);
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return true;
        }
        let mut control_style = style.clone();
        // Control text is laid out on horizontal lines.
        control_style.writing_mode = livery::values::WritingMode::HorizontalTb;
        if is_textarea {
            control_style.white_space_collapse = WhiteSpaceCollapse::Preserve;
            control_style.text_wrap_mode = TextWrapMode::Wrap;
        } else {
            control_style.white_space_collapse = WhiteSpaceCollapse::PreserveBreaks;
            control_style.text_wrap_mode = TextWrapMode::Nowrap;
        }
        if !selectable {
            control_style.color = ComputedColor::Absolute(CssColor::srgb(0.45, 0.45, 0.45, 1.0));
        }
        let text = display;
        let spans = [SourceSpan {
            first_letter: false,
            selectable,
            source: Some(node),
            owners: vec![node],
            style: control_style.clone(),
            range: 0..text.len(),
        }];
        if selectable && !text.is_empty() {
            frame.record_text_group(vec![(node, text.clone())]);
            if let Some(offsets) = password_offsets {
                frame.password_offsets.insert(node, offsets);
            }
        }
        let mut spans = spans;
        let shaped = self.shape(
            &text,
            &mut spans,
            &[],
            &HashMap::new(),
            false,
            width,
            &control_style,
            None,
            None,
        );
        let mut commands = Vec::new();
        let origin = (origin_x, origin_y);
        for item in shaped.items {
            let ShapedItem::Text(mut run) = item else {
                continue;
            };
            let mut line = run.line_fragment;
            translate_fragment(&mut line, origin);
            frame.record_line_bounds(node, line);
            translate_fragment(&mut run.fragment, origin);
            let line_y = run.line_y + origin.1;
            frame.record_inline_fragment(node, run.fragment, line_y);
            for cluster in &run.clusters {
                let mut cluster_fragment = cluster.fragment;
                translate_fragment(&mut cluster_fragment, origin);
                frame.record_text_cluster(
                    node,
                    cluster.range.clone(),
                    cluster_fragment,
                    cluster.rtl,
                );
            }
            frame.used_fonts.insert(run.font_instance);
            commands.push(PreparedCommand {
                source: node,
                owners: vec![node],
                line_y,
                rotation: None,
                glyph_origin: (origin.0.into(), origin.1.into()),
                run: TextRunItem {
                    placement: CommonPlacement::new(LayoutRect::new(
                        LayoutPoint::new(origin_x, origin_y),
                        LayoutPoint::new(origin_x + width, origin_y + height),
                    )),
                    font_instance: run.font_instance,
                    font_size: run.font_size,
                    color: run.color,
                    glyphs: run.glyphs,
                    options: TextOptions::default(),
                },
            });
        }
        if frame.prepared_controls.insert(node) {
            frame.prepared_sources.insert(node);
            frame.record_prepared_group(vec![node], commands);
        }
        true
    }

    /// Shape each consecutive inline child group into one Parley layout. The
    /// glyph runs stay keyed by their source text node so the DOM paint walk
    /// keeps source order while line breaking and baselines are shared.
    pub(crate) fn prepare_inline_children<D>(
        &mut self,
        frame: &mut TextFrame<D::NodeId>,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        fragments: &LiveryLayout<D::NodeId>,
        parent: D::NodeId,
        parent_style: &ComputedValues,
    ) where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        if self.prepare_form_control_text(frame, dom, styles, fragments, parent) {
            return;
        }
        let Some(parent_box) = fragments.boxes().principal_box(parent) else {
            return;
        };
        let mut inline_parent_style = parent_style.clone();
        if parent_style.display == Display::ListItem
            && parent_style.list_style_position == ListStylePosition::Inside
        {
            let inline_box = if fragments.boxes()[parent_box].formatting_context
                == Some(FormattingContextKind::Inline)
            {
                Some(parent_box)
            } else {
                Self::marker_inline_child(fragments.boxes(), parent_box, parent)
            };
            let Some(inline_box) = inline_box else {
                return;
            };
            let marker_box = Self::marker_box(fragments.boxes(), inline_box, parent);
            let content_box = Self::inline_content_box(fragments.boxes(), inline_box);
            let anchor_fragment = content_box
                .and_then(|content_box| {
                    fragments
                        .fragments()
                        .fragment_ids_for_box(content_box)
                        .last()
                        .and_then(|id| {
                            fragments
                                .fragments()
                                .get(*id)
                                .map(|fragment| fragment.physical_rect())
                        })
                })
                .or_else(|| {
                    marker_box.and_then(|marker_box| {
                        fragments
                            .fragments()
                            .fragment_ids_for_box(marker_box)
                            .last()
                            .and_then(|id| {
                                fragments
                                    .fragments()
                                    .get(*id)
                                    .map(|fragment| fragment.physical_rect())
                            })
                    })
                })
                .or_else(|| {
                    (inline_box == parent_box)
                        .then(|| {
                            frame
                                .inline_fragments(parent)
                                .and_then(|items| items.first())
                                .or_else(|| fragments.get(parent).map(|fragment| &**fragment))
                                .copied()
                        })
                        .flatten()
                })
                .or_else(|| {
                    fragments
                        .fragments()
                        .fragment_ids_for_box(inline_box)
                        .last()
                        .and_then(|id| {
                            fragments
                                .fragments()
                                .get(*id)
                                .map(|fragment| fragment.physical_rect())
                        })
                });
            let Some(anchor_fragment) = anchor_fragment else {
                return;
            };
            let width = fragments
                .fragments()
                .fragment_ids_for_box(parent_box)
                .last()
                .and_then(|id| fragments.fragments().get(*id))
                .map(|fragment| crate::content_box_size(parent_style, fragment).0)
                .unwrap_or(anchor_fragment.width);
            let marker_only_anchor = content_box.is_none()
                && marker_box.is_some_and(|marker_box| {
                    fragments
                        .fragments()
                        .fragment_ids_for_box(marker_box)
                        .last()
                        .and_then(|id| fragments.fragments().get(*id))
                        .is_some()
                });
            let origin_x = if marker_only_anchor
                && parent_style.direction == Direction::Rtl
                && !parent_style.writing_mode.is_vertical()
            {
                anchor_fragment.x + anchor_fragment.width - width
            } else {
                anchor_fragment.x
            };
            let roots = fragments.boxes()[inline_box].children();
            if let Some(layout) = self.format_inline_group(
                dom,
                styles,
                fragments.boxes(),
                fragments,
                InlineRequest {
                    roots,
                    parent_style,
                    width,
                    intrinsic_kind: None,
                    line_constraints: None,
                },
            ) {
                layout.place(
                    frame,
                    styles,
                    Some(parent),
                    |box_id| crate::generated_image::inline_node(fragments.boxes(), box_id),
                    (origin_x, anchor_fragment.y),
                    width,
                );
            }
            return;
        }
        if fragments.boxes()[parent_box].formatting_context != Some(FormattingContextKind::Inline) {
            return;
        }
        let Some(parent_fragment) = frame
            .inline_fragments(parent)
            .and_then(|fragments| fragments.first())
            .or_else(|| fragments.get(parent).map(|fragment| &**fragment))
            .copied()
        else {
            return;
        };
        if matches!(parent_style.position, Position::Absolute | Position::Fixed) {
            inline_parent_style.vertical_align = VerticalAlign::Baseline;
        }
        if styles
            .generated_text(parent, buckram::PseudoElement::Before)
            .is_some()
            || styles
                .generated_text(parent, buckram::PseudoElement::After)
                .is_some()
        {
            if frame.prepared_sources.contains(&parent) {
                return;
            }
            let (width, origin) = fragments
                .get(parent)
                .map(|fragment| {
                    let edges = inline_decoration_edges(parent_style, fragment.width);
                    (
                        crate::content_box_size(parent_style, fragment).0,
                        (fragment.x + edges.left, fragment.y + edges.top),
                    )
                })
                .unwrap_or((
                    parent_fragment.width,
                    (parent_fragment.x, parent_fragment.y),
                ));
            if let Some(layout) = self.format_inline_group(
                dom,
                styles,
                fragments.boxes(),
                fragments,
                InlineRequest {
                    roots: fragments.boxes()[parent_box].children(),
                    parent_style: &inline_parent_style,
                    width,
                    intrinsic_kind: None,
                    line_constraints: None,
                },
            ) {
                layout.place(
                    frame,
                    styles,
                    Some(parent),
                    |box_id| crate::generated_image::inline_node(fragments.boxes(), box_id),
                    origin,
                    width,
                );
            }
            return;
        }
        if self.place_unplaced_vertical_lines(
            frame,
            dom,
            styles,
            fragments,
            (parent, parent_box),
            &inline_parent_style,
        ) {
            return;
        }
        let mut group = Vec::new();
        for child in dom.flat_children(parent) {
            if is_inline(dom, styles, child) {
                group.push(child);
            } else {
                self.flush_group(
                    frame,
                    dom,
                    styles,
                    fragments,
                    &group,
                    (&parent_fragment, &inline_parent_style),
                    parent,
                );
                group.clear();
            }
        }
        self.flush_group(
            frame,
            dom,
            styles,
            fragments,
            &group,
            (&parent_fragment, &inline_parent_style),
            parent,
        );
    }

    /// Vertical lines that layout did not place (an inline-block's content,
    /// built by the atomic pass from a static text measure) are formatted
    /// and placed here with the vertical placement layout uses, rather than
    /// by `flush_group`, which lays out horizontal lines only.
    fn place_unplaced_vertical_lines<D>(
        &mut self,
        frame: &mut TextFrame<D::NodeId>,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        fragments: &LiveryLayout<D::NodeId>,
        (parent, parent_box): (D::NodeId, BoxId),
        parent_style: &ComputedValues,
    ) -> bool
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        if !parent_style.writing_mode.is_vertical()
            || dom
                .flat_children(parent)
                .any(|child| frame.prepared_sources.contains(&child))
        {
            return false;
        }
        let Some(fragment) = fragments.get(parent) else {
            return false;
        };
        let edges = inline_decoration_edges(parent_style, fragment.width);
        let (width, height) = crate::content_box_size(parent_style, fragment);
        let Some(layout) = self.format_inline_group(
            dom,
            styles,
            fragments.boxes(),
            fragments,
            InlineRequest {
                roots: fragments.boxes()[parent_box].children(),
                parent_style,
                width: height,
                intrinsic_kind: None,
                line_constraints: None,
            },
        ) else {
            return false;
        };
        layout.place_in_flow(
            frame,
            styles,
            Some(parent),
            |box_id| crate::generated_image::inline_node(fragments.boxes(), box_id),
            (fragment.x + edges.left, fragment.y + edges.top),
            height,
            Some(VerticalTextPlacement {
                width,
                columns_start_on_right: matches!(
                    parent_style.writing_mode,
                    livery::values::WritingMode::VerticalRl
                        | livery::values::WritingMode::SidewaysRl
                ),
                turned_left: parent_style.writing_mode == livery::values::WritingMode::SidewaysLr,
                inline_size: height,
            }),
            None,
            None,
        );
        true
    }

    fn marker_inline_child<Id>(boxes: &CssBoxTree<Id>, parent: BoxId, owner: Id) -> Option<BoxId>
    where
        Id: Copy + Eq + Hash,
    {
        boxes[parent].children().iter().copied().find(|child| {
            boxes[*child].formatting_context == Some(FormattingContextKind::Inline)
                && boxes[*child].children().iter().any(|grandchild| {
                    matches!(
                        boxes[*grandchild].origin,
                        BoxOrigin::Pseudo {
                            owner: marker_owner,
                            pseudo: buckram::PseudoElement::Marker,
                        } if marker_owner == owner
                    )
                })
        })
    }

    fn marker_box<Id>(boxes: &CssBoxTree<Id>, inline_box: BoxId, owner: Id) -> Option<BoxId>
    where
        Id: Copy + Eq + Hash,
    {
        boxes[inline_box].children().iter().copied().find(|child| matches!(
            boxes[*child].origin,
            BoxOrigin::Pseudo { owner: marker_owner, pseudo: buckram::PseudoElement::Marker } if marker_owner == owner
        ))
    }

    fn inline_content_box<Id>(boxes: &CssBoxTree<Id>, inline_box: BoxId) -> Option<BoxId>
    where
        Id: Copy + Eq + Hash,
    {
        boxes[inline_box].children().iter().copied().find(|child| {
            boxes[*child].display.outside == Some(DisplayOutside::Inline)
                && !matches!(
                    boxes[*child].origin,
                    BoxOrigin::Pseudo {
                        pseudo: buckram::PseudoElement::Marker,
                        ..
                    }
                )
        })
    }

    pub(crate) fn emit_single<Id>(
        &mut self,
        frame: &mut TextFrame<Id>,
        source: &str,
        style: &ComputedValues,
        fragment: &Fragment,
        commands: &mut Vec<PaintCmd>,
    ) where
        Id: Copy + Eq + Hash,
    {
        let text = normalized_text(source, style);
        if text.is_empty() {
            return;
        }
        let mut spans = vec![SourceSpan::<Id> {
            first_letter: false,
            selectable: true,
            source: None,
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        for item in self
            .shape(
                text.as_ref(),
                &mut spans,
                &[],
                &HashMap::new(),
                false,
                fragment.width,
                style,
                None,
                None,
            )
            .items
        {
            let ShapedItem::Text(mut run) = item else {
                continue;
            };
            for glyph in &mut run.glyphs {
                glyph.point.x += fragment.x;
                glyph.point.y += fragment.y;
            }
            frame.used_fonts.insert(run.font_instance);
            commands.push(PaintCmd::DrawText(TextRunItem {
                placement: CommonPlacement::new(super::paint::bounds(fragment)),
                font_instance: run.font_instance,
                font_size: run.font_size,
                color: run.color,
                glyphs: run.glyphs,
                options: TextOptions::default(),
            }));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn flush_group<D>(
        &mut self,
        frame: &mut TextFrame<D::NodeId>,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        fragments: &LiveryLayout<D::NodeId>,
        roots: &[D::NodeId],
        parent: (&Fragment, &ComputedValues),
        owner: D::NodeId,
    ) where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        if roots.is_empty() {
            return;
        }
        let (parent_fragment, parent_style) = parent;
        let rtl_content_geometry = (parent_style.direction == Direction::Rtl
            && !parent_style.writing_mode.is_vertical())
        .then(|| fragments.get(owner))
        .flatten()
        .map(|fragment| {
            let edges = inline_decoration_edges(parent_style, fragment.width);
            (
                crate::content_box_size(parent_style, fragment).0,
                fragment.x + edges.left,
            )
        });
        let available_width = rtl_content_geometry
            .map(|(width, _)| width)
            .unwrap_or(parent_fragment.width);
        let mut text = String::new();
        let mut spans = Vec::new();
        let mut inline_boxes = Vec::new();
        let mut inline_styles = HashMap::new();
        let mut owners = vec![owner];
        {
            let mut collector = InlineCollector {
                dom,
                styles,
                fragments,
                already_prepared: &frame.prepared_sources,
                owners: &mut owners,
                text: &mut text,
                spans: &mut spans,
                inline_boxes: &mut inline_boxes,
                inline_styles: &mut inline_styles,
                percentage_basis: available_width,
            };
            for root in roots {
                collector.collect(*root, parent_style);
            }
        }
        if spans.is_empty() && inline_boxes.is_empty() {
            return;
        }

        let mut origin = spans
            .iter()
            .filter_map(|span| span.source.and_then(|id| fragments.get(id)))
            .next()
            .or_else(|| roots.iter().find_map(|id| fragments.get(*id)))
            .map_or((parent_fragment.x, parent_fragment.y), |fragment| {
                (fragment.x, fragment.y)
            });
        if let Some((_, content_x)) = rtl_content_geometry {
            origin.0 = content_x;
        }
        let mut visual_commands = Vec::new();
        let mut prepared_sources = Vec::new();
        let text_sources = spans
            .iter()
            .filter(|span| span.selectable)
            .filter_map(|span| Some((span.source?, text.get(span.range.clone())?.to_owned())))
            .collect();
        frame.record_text_group(text_sources);
        let shaped = self.shape(
            &text,
            &mut spans,
            &inline_boxes,
            &inline_styles,
            line_height_quirk(dom.quirks_mode(), parent_style),
            available_width,
            parent_style,
            None,
            None,
        );
        if let Some((top, bottom)) = shaped.break_lines {
            frame.record_line_bounds(
                owner,
                Fragment {
                    x: origin.0,
                    y: origin.1 + top,
                    width: 0.0,
                    height: bottom - top,
                },
            );
        }
        for item in shaped.items {
            let mut line = match item {
                ShapedItem::Text(ref run) => run.line_fragment,
                ShapedItem::InlineBox { line_fragment, .. } => line_fragment,
                ShapedItem::Empty {
                    source,
                    mut fragment,
                    line_y,
                    ..
                } => {
                    translate_fragment(&mut fragment, origin);
                    frame.record_inline_fragment(source, fragment, line_y + origin.1);
                    continue;
                },
            };
            translate_fragment(&mut line, origin);
            frame.record_line_bounds(owner, line);
            match item {
                ShapedItem::Text(mut run) => {
                    let Some(source) = run.source else {
                        continue;
                    };
                    translate_fragment(&mut run.fragment, origin);
                    let line_y = run.line_y + origin.1;
                    frame.record_inline_fragment(source, run.fragment, line_y);
                    for cluster in &run.clusters {
                        let mut cluster_fragment = cluster.fragment;
                        translate_fragment(&mut cluster_fragment, origin);
                        frame.record_text_cluster(
                            cluster.source,
                            cluster.range.clone(),
                            cluster_fragment,
                            cluster.rtl,
                        );
                    }
                    for owner in &run.owners {
                        frame.record_inline_fragment(
                            *owner,
                            decorated_inline_fragment(
                                styles,
                                *owner,
                                run.fragment,
                                available_width,
                                false,
                            ),
                            line_y,
                        );
                    }
                    let text = TextRunItem {
                        placement: CommonPlacement::new(super::paint::bounds(parent_fragment)),
                        font_instance: run.font_instance,
                        font_size: run.font_size,
                        color: run.color,
                        glyphs: run.glyphs,
                        options: TextOptions::default(),
                    };
                    frame.used_fonts.insert(run.font_instance);
                    if frame.prepared_sources.insert(source) {
                        prepared_sources.push(source);
                    }
                    visual_commands.push(PreparedCommand {
                        source,
                        owners: run.owners,
                        line_y,
                        rotation: None,
                        glyph_origin: (origin.0.into(), origin.1.into()),
                        run: text,
                    });
                },
                ShapedItem::InlineBox {
                    source,
                    owners,
                    mut fragment,
                    line_fragment: _,
                    edge,
                    paint,
                    mut line_y,
                } => {
                    frame.prepared_sources.insert(source);
                    translate_fragment(&mut fragment, origin);
                    line_y += origin.1;
                    if paint {
                        frame.record_inline_fragment(
                            source,
                            if edge {
                                decorated_inline_fragment(
                                    styles,
                                    source,
                                    fragment,
                                    available_width,
                                    false,
                                )
                            } else {
                                fragment
                            },
                            line_y,
                        );
                    }
                    for owner in owners {
                        frame.record_inline_fragment(
                            owner,
                            decorated_inline_fragment(
                                styles,
                                owner,
                                fragment,
                                available_width,
                                false,
                            ),
                            line_y,
                        );
                    }
                },
                ShapedItem::Empty { .. } => {},
            }
        }
        frame.record_prepared_group(prepared_sources, visual_commands);
    }

    pub(crate) fn prepared_shape_key<Id, F: FragmentLookup<Id>>(
        &mut self,
        prepared: &prepared::PreparedInlineGroup,
        fragments: &F,
        width: f32,
        intrinsic_kind: Option<IntrinsicSizeKind>,
        root_style: &ComputedValues,
    ) -> ShapeKey {
        #[cfg(test)]
        ready_key_work(|w| w.2 += 1);
        let atoms = prepared.materialize::<Id, _>(fragments, width, intrinsic_kind);
        self.shape_key(
            &prepared.text,
            &prepared.spans,
            &atoms,
            root_style,
            intrinsic_kind,
        )
    }

    pub(crate) fn prepared_min_shape_key_for_ready<Id, F: FragmentLookup<Id>>(
        &mut self,
        prepared: &prepared::PreparedInlineGroup,
        fragments: &F,
        root_style: &ComputedValues,
    ) -> ShapeKey {
        #[cfg(test)]
        ready_key_work(|w| w.2 += 1);
        let atoms =
            prepared.materialize::<Id, _>(fragments, 0.01, Some(IntrinsicSizeKind::MinContent));
        let resolved = self.resolve_shape_styles(&prepared.spans, root_style);
        self.shape_key_with_resolved(
            &prepared.text,
            &prepared.spans,
            &atoms,
            root_style,
            Some(IntrinsicSizeKind::MinContent),
            &resolved,
        )
    }

    pub(crate) fn prepared_shape_keys_for_ready<Id, F: FragmentLookup<Id>>(
        &mut self,
        prepared: &prepared::PreparedInlineGroup,
        fragments: &F,
        root_style: &ComputedValues,
    ) -> [ShapeKey; 3] {
        #[cfg(test)]
        ready_key_work(|w| w.2 += 1);
        let min_atoms =
            prepared.materialize::<Id, _>(fragments, 0.01, Some(IntrinsicSizeKind::MinContent));
        let resolved = self.resolve_shape_styles(&prepared.spans, root_style);
        let min = self.shape_key_with_resolved(
            &prepared.text,
            &prepared.spans,
            &min_atoms,
            root_style,
            Some(IntrinsicSizeKind::MinContent),
            &resolved,
        );
        #[cfg(test)]
        ready_key_work(|w| w.2 += 1);
        drop(min_atoms);
        let max_atoms = prepared.materialize::<Id, _>(
            fragments,
            f32::INFINITY,
            Some(IntrinsicSizeKind::MaxContent),
        );
        let max = self.shape_key_with_resolved(
            &prepared.text,
            &prepared.spans,
            &max_atoms,
            root_style,
            Some(IntrinsicSizeKind::MaxContent),
            &resolved,
        );
        #[cfg(test)]
        ready_key_work(|w| w.2 += 1);
        drop(max_atoms);
        let used_atoms = prepared.materialize::<Id, _>(fragments, 0.0, None);
        let used = self.shape_key_with_resolved(
            &prepared.text,
            &prepared.spans,
            &used_atoms,
            root_style,
            None,
            &resolved,
        );
        [min, max, used]
    }

    pub(crate) fn shape_late_batch(
        &mut self,
        jobs: &[ShapeJob],
        generation: u64,
    ) -> Result<Vec<ShapeResult>, ShapeBatchError> {
        #[cfg(test)]
        let fault = LATE_FAULT.with(|fault| fault.replace(0));
        #[cfg(test)]
        if fault == 1 {
            return Err(ShapeBatchError {
                index: 0,
                kind: ShapeBatchErrorKind::PassGeneration,
            });
        }
        let before = self.shaping_stats.cache_misses;
        #[allow(unused_mut)]
        let mut results = self.shape_batch(jobs, generation)?;
        self.shaping_stats.late_misses = self
            .shaping_stats
            .late_misses
            .saturating_add(self.shaping_stats.cache_misses.saturating_sub(before));
        #[cfg(test)]
        match fault {
            2 => results.clear(),
            3 => results.push(results[0].clone()),
            4 => results[0].group = InlineGroupId(999),
            5 => results[0].generation = generation.wrapping_add(1),
            6 => {
                let mut input = results[0].key.input().clone();
                input.text.push('x');
                results[0].key = ShapeKey::new(self.font_generation, input, &self.key_seed);
            },
            7 => {
                let input = results[0].key.input().clone();
                results[0].key =
                    ShapeKey::new(self.font_generation.wrapping_add(1), input, &self.key_seed);
            },
            _ => {},
        }
        Ok(results)
    }

    pub(crate) fn shape_batch(
        &mut self,
        jobs: &[ShapeJob],
        generation: u64,
    ) -> Result<Vec<ShapeResult>, ShapeBatchError> {
        for (index, job) in jobs.iter().enumerate() {
            let kind = if job.generation != generation {
                Some(ShapeBatchErrorKind::PassGeneration)
            } else if job.key.generation() != self.font_generation {
                Some(ShapeBatchErrorKind::FontGeneration)
            } else {
                None
            };
            if let Some(kind) = kind {
                return Err(ShapeBatchError { index, kind });
            }
        }
        let start = self
            .shaping_options
            .record_timings
            .then(std::time::Instant::now);
        let mut values = HashMap::new();
        let mut misses = Vec::new();
        let mut seen = HashSet::new();
        let mut hits = 0u64;
        for job in jobs {
            if !seen.insert(job.key.clone()) {
                continue;
            }
            if let Some(value) = self.cache.get(&job.key) {
                hits = hits.saturating_add(1);
                values.insert(job.key.clone(), value);
            } else {
                misses.push(job.key.clone());
            }
        }
        #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
        let used_parallel = self.parallel.admits(&misses, self.shaping_options);
        #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
        let outputs = if used_parallel {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.parallel.shape(
                    &misses,
                    &self.worker.font_context,
                    self.shaping_options.record_timings,
                )
            })) {
                Ok(results) => results,
                Err(panic) => {
                    self.parallel.clear();
                    std::panic::resume_unwind(panic)
                },
            }
        } else {
            misses
                .iter()
                .map(|key| {
                    let start = self
                        .shaping_options
                        .record_timings
                        .then(std::time::Instant::now);
                    let output = self.worker.shape(key.input());
                    (output, stats::elapsed_ns(start))
                })
                .collect()
        };
        #[cfg(not(all(feature = "parallel-text", not(target_arch = "wasm32"))))]
        let outputs: Vec<_> = misses
            .iter()
            .map(|key| {
                let start = self
                    .shaping_options
                    .record_timings
                    .then(std::time::Instant::now);
                let output = self.worker.shape(key.input());
                (output, stats::elapsed_ns(start))
            })
            .collect();
        // Publication happens only after every task has joined successfully.
        let count = misses.len() as u64;
        self.shaping_stats.batches = self.shaping_stats.batches.saturating_add(1);
        #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
        if used_parallel {
            self.shaping_stats.parallel_batches =
                self.shaping_stats.parallel_batches.saturating_add(1);
            self.shaping_stats.parallel_jobs =
                self.shaping_stats.parallel_jobs.saturating_add(count);
        }
        self.shaping_stats.cache_hits = self.shaping_stats.cache_hits.saturating_add(hits);
        self.shaping_stats.cache_misses = self.shaping_stats.cache_misses.saturating_add(count);
        self.shaping_stats.layout_builds = self.shaping_stats.layout_builds.saturating_add(count);
        self.shaping_stats.unique_jobs = self.shaping_stats.unique_jobs.saturating_add(count);
        self.shape_count = self.shape_count.saturating_add(count);
        for (key, (output, task_ns)) in misses.into_iter().zip(outputs) {
            self.shaping_stats.worker_task_ns =
                self.shaping_stats.worker_task_ns.saturating_add(task_ns);
            let value = Arc::new(output);
            self.cache.insert(
                key.clone(),
                Arc::clone(&value),
                self.shaping_options.retained_entries,
                self.shaping_options.retained_text_bytes,
                self.shaping_options.retained_layout_bytes,
            );
            values.insert(key, value);
        }
        let results = jobs
            .iter()
            .map(|job| ShapeResult {
                group: job.group,
                generation,
                key: job.key.clone(),
                shaped: Arc::clone(&values[&job.key]),
            })
            .collect();
        self.shaping_stats.shape_wall_ns = self
            .shaping_stats
            .shape_wall_ns
            .saturating_add(stats::elapsed_ns(start));
        Ok(results)
    }

    fn shape_key<Id>(
        &mut self,
        text: &str,
        spans: &[SourceSpan<Id>],
        inline_boxes: &[InlineAtom<Id>],
        root_style: &ComputedValues,
        intrinsic_kind: Option<IntrinsicSizeKind>,
    ) -> cache::ShapeKey
    where
        Id: Copy + Eq + Hash,
    {
        let resolved = self.resolve_shape_styles(spans, root_style);
        self.shape_key_with_resolved(
            text,
            spans,
            inline_boxes,
            root_style,
            intrinsic_kind,
            &resolved,
        )
    }

    fn resolve_shape_styles<Id>(
        &mut self,
        spans: &[SourceSpan<Id>],
        root_style: &ComputedValues,
    ) -> ResolvedShapeStyles {
        let key_start = self
            .shaping_options
            .record_timings
            .then(std::time::Instant::now);
        let default_style = spans.first().map_or(root_style, |span| &span.style);
        #[cfg(test)]
        ready_key_work(|w| w.0 += 1);
        let default_features = effective_font_features(&self.font_face_features, default_style);
        let span_features = spans
            .iter()
            .map(|span| {
                #[cfg(test)]
                ready_key_work(|w| w.0 += 1);
                effective_font_features(&self.font_face_features, &span.style)
            })
            .collect::<Vec<_>>();
        #[cfg(test)]
        ready_key_work(|w| w.1 += 1);
        let default_tab_stop = self.tab_stop(default_style);
        let span_tab_stops = spans
            .iter()
            .map(|span| {
                #[cfg(test)]
                ready_key_work(|w| w.1 += 1);
                self.tab_stop(&span.style)
            })
            .collect::<Vec<_>>();
        self.shaping_stats.key_materialize_ns = self
            .shaping_stats
            .key_materialize_ns
            .saturating_add(stats::elapsed_ns(key_start));
        #[cfg(test)]
        if key_start.is_some() {
            READY_KEY_TIMED.with(|c| {
                let (a, b) = c.get();
                c.set((a + 1, b));
            });
        }
        ResolvedShapeStyles {
            default_features,
            span_features,
            default_tab_stop,
            span_tab_stops,
        }
    }

    fn shape_key_with_resolved<Id>(
        &mut self,
        text: &str,
        spans: &[SourceSpan<Id>],
        inline_boxes: &[InlineAtom<Id>],
        root_style: &ComputedValues,
        intrinsic_kind: Option<IntrinsicSizeKind>,
        resolved: &ResolvedShapeStyles,
    ) -> cache::ShapeKey
    where
        Id: Copy + Eq + Hash,
    {
        let key_start = self
            .shaping_options
            .record_timings
            .then(std::time::Instant::now);
        let default_style = spans.first().map_or(root_style, |span| &span.style);
        #[cfg(test)]
        ready_key_work(|w| w.3 += 1);
        let input = prepared::ShapeInput {
            text: text.to_owned(),
            defaults: prepared::properties(
                default_style,
                0,
                &resolved.default_features,
                intrinsic_kind,
                resolved.default_tab_stop,
            ),
            spans: spans
                .iter()
                .enumerate()
                .map(|(source_index, span)| prepared::Span {
                    range: span.range.clone(),
                    properties: prepared::properties(
                        &span.style,
                        source_index,
                        &resolved.span_features[source_index],
                        intrinsic_kind,
                        resolved.span_tab_stops[source_index],
                    ),
                })
                .collect(),
            slots: prepared::slots(inline_boxes).collect(),
            central_baseline: prepared::line_central_baseline(root_style),
            base_level: match root_style.direction {
                Direction::Ltr => 0,
                Direction::Rtl => 1,
            },
            scale: 1.0f32.to_bits(),
            quantize: true,
        };
        let key = cache::ShapeKey::new(self.font_generation, input, &self.key_seed);
        self.shaping_stats.key_materialize_ns = self
            .shaping_stats
            .key_materialize_ns
            .saturating_add(stats::elapsed_ns(key_start));
        #[cfg(test)]
        if key_start.is_some() {
            READY_KEY_TIMED.with(|c| {
                let (a, b) = c.get();
                c.set((a, b + 1));
            });
        }
        key
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one shaping transaction carries the text, source spans, inline atoms and styles, document mode, width, root policy, and optional line constraints"
    )]
    fn shape<Id>(
        &mut self,
        text: &str,
        spans: &[SourceSpan<Id>],
        inline_boxes: &[InlineAtom<Id>],
        inline_styles: &HashMap<Id, ComputedValues>,
        quirks: bool,
        width: f32,
        root_style: &ComputedValues,
        line_constraints: Option<&FloatLineConstraints>,
        intrinsic_kind: Option<IntrinsicSizeKind>,
    ) -> Shaped<Id>
    where
        Id: Copy + Eq + Hash,
    {
        self.shape_with_result(
            text,
            spans,
            inline_boxes,
            inline_styles,
            quirks,
            width,
            root_style,
            line_constraints,
            intrinsic_kind,
            None,
            None,
            &[],
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one shaping transaction carries the text, source spans, inline atoms and styles, document mode, width, root policy, and optional line constraints"
    )]
    fn shape_with_result<Id>(
        &mut self,
        text: &str,
        spans: &[SourceSpan<Id>],
        inline_boxes: &[InlineAtom<Id>],
        inline_styles: &HashMap<Id, ComputedValues>,
        quirks: bool,
        width: f32,
        root_style: &ComputedValues,
        line_constraints: Option<&FloatLineConstraints>,
        intrinsic_kind: Option<IntrinsicSizeKind>,
        candidates: Option<(&[ShapeResult], u64, InlineGroupId)>,
        preselected: Option<(ShapeKey, Arc<shaping::UnbrokenText>)>,
        positioned_offsets: &[(Id, usize)],
    ) -> Shaped<Id>
    where
        Id: Copy + Eq + Hash,
    {
        // Every box on these lines aligns on the root's dominant baseline.
        let outer = self
            .line_central_baseline
            .replace(prepared::line_central_baseline(root_style));
        let shaped = self.shape_lines(
            text,
            spans,
            inline_boxes,
            inline_styles,
            quirks,
            width,
            root_style,
            line_constraints,
            intrinsic_kind,
            candidates,
            preselected,
            positioned_offsets,
        );
        self.line_central_baseline = outer;
        shaped
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one shaping transaction carries the text, source spans, inline atoms and styles, document mode, width, root policy, and optional line constraints"
    )]
    fn shape_lines<Id>(
        &mut self,
        text: &str,
        spans: &[SourceSpan<Id>],
        inline_boxes: &[InlineAtom<Id>],
        inline_styles: &HashMap<Id, ComputedValues>,
        quirks: bool,
        width: f32,
        root_style: &ComputedValues,
        line_constraints: Option<&FloatLineConstraints>,
        intrinsic_kind: Option<IntrinsicSizeKind>,
        candidates: Option<(&[ShapeResult], u64, InlineGroupId)>,
        preselected: Option<(ShapeKey, Arc<shaping::UnbrokenText>)>,
        positioned_offsets: &[(Id, usize)],
    ) -> Shaped<Id>
    where
        Id: Copy + Eq + Hash,
    {
        self.shaping_stats.format_requests = self.shaping_stats.format_requests.saturating_add(1);
        let shape_start = self
            .shaping_options
            .record_timings
            .then(std::time::Instant::now);
        #[cfg(test)]
        if shape_start.is_some() {
            FORMAT_TIMED.with(|count| count.set(count.get() + 1));
        }
        let first_hanging_advance = if root_style.hanging_punctuation.first {
            text.char_indices()
                .find(|(_, character)| !character.is_whitespace())
                .and_then(|(index, character)| {
                    let blocked = inline_boxes.iter().any(|inline_box| {
                        inline_box.index <= index && inline_box.line_width.abs() > f32::EPSILON
                    });
                    (!blocked && is_opening_hanging_punctuation(character)).then(|| {
                        let style = spans
                            .iter()
                            .find(|span| span.range.contains(&index))
                            .map_or(root_style, |span| &span.style);
                        self.character_advance(character, style)
                    })
                })
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let (key, active) = if let Some((key, shaped)) = preselected {
            (key, Some(shaped))
        } else {
            let key = self.shape_key(text, spans, inline_boxes, root_style, intrinsic_kind);
            #[cfg(test)]
            if OBSERVE_FORMAT_KEY.with(|enabled| enabled.get()) {
                OBSERVED_FORMAT_KEY.with(|observed| *observed.borrow_mut() = Some(key.clone()));
            }
            let active = candidates.and_then(|(results, generation, group)| {
                results
                    .iter()
                    .find(|value| {
                        value.generation == generation && value.group == group && value.key == key
                    })
                    .map(|value| Arc::clone(&value.shaped))
            });
            (key, active)
        };
        let unbroken = if let Some(value) = active {
            value
        } else if let Some(value) = self.cache.get(&key) {
            self.shaping_stats.cache_hits = self.shaping_stats.cache_hits.saturating_add(1);
            value
        } else {
            self.shaping_stats.cache_misses = self.shaping_stats.cache_misses.saturating_add(1);
            self.shaping_stats.layout_builds = self.shaping_stats.layout_builds.saturating_add(1);
            self.shape_count = self.shape_count.saturating_add(1);
            let task_start = self
                .shaping_options
                .record_timings
                .then(std::time::Instant::now);
            let value = Arc::new(self.worker.shape(key.input()));
            self.shaping_stats.worker_task_ns = self
                .shaping_stats
                .worker_task_ns
                .saturating_add(stats::elapsed_ns(task_start));
            self.cache.insert(
                key,
                Arc::clone(&value),
                self.shaping_options.retained_entries,
                self.shaping_options.retained_text_bytes,
                self.shaping_options.retained_layout_bytes,
            );
            value
        };
        self.shaping_stats.shape_wall_ns = self
            .shaping_stats
            .shape_wall_ns
            .saturating_add(stats::elapsed_ns(shape_start));
        self.place(
            text,
            spans,
            inline_boxes,
            inline_styles,
            quirks,
            width,
            root_style,
            line_constraints,
            first_hanging_advance,
            &unbroken,
            positioned_offsets,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "placement needs current sources, geometry and policy"
    )]
    fn place<Id>(
        &mut self,
        text: &str,
        spans: &[SourceSpan<Id>],
        inline_boxes: &[InlineAtom<Id>],
        inline_styles: &HashMap<Id, ComputedValues>,
        quirks: bool,
        width: f32,
        root_style: &ComputedValues,
        line_constraints: Option<&FloatLineConstraints>,
        first_hanging_advance: f32,
        unbroken: &shaping::UnbrokenText,
        positioned_offsets: &[(Id, usize)],
    ) -> Shaped<Id>
    where
        Id: Copy + Eq + Hash,
    {
        let place_start = self
            .shaping_options
            .record_timings
            .then(std::time::Instant::now);
        let clone_start = self
            .shaping_options
            .record_timings
            .then(std::time::Instant::now);
        let mut layout = unbroken.layout.clone();
        self.shaping_stats.unbroken_layout_clone_ns = self
            .shaping_stats
            .unbroken_layout_clone_ns
            .saturating_add(stats::elapsed_ns(clone_start));
        // Preserve the prospective break model for its unit tests only.
        #[cfg(test)]
        let mut break_stream = {
            let mut unbounded_projection = layout.clone();
            unbounded_projection.break_all_lines(None);
            logical_break_stream(
                text,
                &unbounded_projection,
                spans,
                inline_boxes,
                inline_styles,
                root_style,
            )
        };
        let font_size = super::paint::used_font_size(root_style);
        let text_indent = root_style
            .text_indent
            .length
            .to_px(font_size, font_size, width)
            - first_hanging_advance;
        layout.set_text_indent(
            text_indent,
            IndentOptions {
                each_line: root_style.text_indent.each_line,
                hanging: root_style.text_indent.hanging,
            },
        );
        self.shaping_stats.line_breaks = self.shaping_stats.line_breaks.saturating_add(1);
        break_inline_lines(
            &mut layout,
            width,
            root_style.text_wrap_mode == TextWrapMode::Wrap,
            line_constraints,
        );
        #[cfg(test)]
        {
            // The unbounded clone supplies the full logical clusters before the
            // finite breaker chooses lines. Refresh only the break flags from
            // the matching finite-layout clusters; retain the original glyph,
            // source, font, and coordinate metadata.
            let mut retained_cluster_indices = HashMap::new();
            for (index, item) in break_stream.items.iter().enumerate() {
                if let LogicalBreakItem::Cluster { text_range, .. } = item {
                    // Keep the former first-match rule if ranges repeat.
                    retained_cluster_indices
                        .entry((text_range.start, text_range.end))
                        .or_insert(index);
                }
            }
            for line in layout.lines() {
                for run in line.runs() {
                    for cluster in run.clusters() {
                        let text_range = cluster.text_range();
                        if let Some(LogicalBreakItem::Cluster {
                            soft_break,
                            hard_break,
                            ..
                        }) = retained_cluster_indices
                            .get(&(text_range.start, text_range.end))
                            .and_then(|index| break_stream.items.get_mut(*index))
                        {
                            *soft_break = cluster.is_soft_line_break();
                            *hard_break = cluster.is_hard_line_break();
                        }
                    }
                }
            }
            for (line_index, line) in layout.lines().enumerate() {
                let kind = match line.break_reason() {
                    parley::BreakReason::Regular => SelectedBreakKind::Regular,
                    parley::BreakReason::Emergency => SelectedBreakKind::Emergency,
                    parley::BreakReason::None | parley::BreakReason::Explicit => continue,
                };
                let range = line.text_range();
                let line_atoms = positioned_atom_orders(line.clone());
                let next_atoms = layout
                    .get(line_index + 1)
                    .map(positioned_atom_orders)
                    .unwrap_or_default();
                if let Some(selected) = selected_break_position(
                    range,
                    kind,
                    &line_atoms,
                    &next_atoms,
                    &break_stream.items,
                ) {
                    break_stream.selected_breaks.push(selected);
                }
            }
        }
        let alignment = text_alignment(
            root_style.text_align,
            root_style.direction,
            root_style.text_justify,
        );
        layout.align(
            alignment,
            AlignmentOptions {
                last_line_alignment: last_line_alignment(root_style, alignment),
                ..AlignmentOptions::default()
            },
        );
        #[cfg(test)]
        let finite_break_flags = {
            let mut flags = Vec::new();
            for line in layout.lines() {
                for run in line.runs() {
                    for cluster in run.clusters() {
                        flags.push((
                            cluster.text_range(),
                            cluster.is_soft_line_break(),
                            cluster.is_hard_line_break(),
                        ));
                    }
                }
            }
            flags
        };

        let mut result = Vec::new();
        let mut break_lines: Option<(f32, f32)> = None;
        let records_columns = root_style.column_count != livery::values::ColumnCount::Auto
            || root_style.column_width != livery::values::ColumnWidth::Auto;
        let mut column_lines = Vec::new();
        // CSS 2.1 10.8: a line box is the union of its boxes' extents about
        // the baseline, starting from a strut in the root's own font.
        let root_metrics = self.box_metrics(root_style);
        let strut = leading_extent(
            root_metrics.ascent,
            root_metrics.descent,
            used_line_height(root_style, root_metrics),
        );
        // Each inline box's parent box, from the ownership chains; a box with
        // none sits in the line's root.
        let mut parents = HashMap::new();
        let chains = spans
            .iter()
            .map(|span| (span.owners.as_slice(), None))
            .chain(inline_boxes.iter().map(|inline_box| {
                let own = inline_box.edge || inline_box.empty_line;
                (
                    inline_box.owners.as_slice(),
                    own.then_some(inline_box.source),
                )
            }));
        for (owners, own) in chains {
            let mut parent = None;
            for id in owners.iter().copied().chain(own) {
                if inline_styles.contains_key(&id) {
                    if let Some(parent) = parent {
                        parents.insert(id, parent);
                    }
                    parent = Some(id);
                }
            }
        }
        let box_fonts = inline_styles
            .iter()
            .map(|(id, style)| (*id, self.box_metrics(style)))
            .collect::<HashMap<_, _>>();
        // Each box's extent, and its raise over its parent box's baseline
        // against the parent's font (CSS 2.1 10.8.1).
        let box_placements = inline_styles
            .iter()
            .map(|(id, style)| {
                let parent = parents
                    .get(id)
                    .map_or(root_metrics, |parent| box_fonts[parent]);
                (*id, inline_box_placement(style, box_fonts[id], parent))
            })
            .collect::<HashMap<_, _>>();
        let mut box_anchors = HashMap::new();
        for id in inline_styles.keys() {
            anchor_of(*id, &parents, &box_placements, &mut box_anchors);
        }
        let innermost = |owners: &[Id]| {
            owners
                .iter()
                .rev()
                .copied()
                .find(|id| box_placements.contains_key(id))
        };
        // The line height calculation quirk, as Chromium applies it: in quirks
        // mode an inline box counts on a line only where it holds text or a
        // forced break directly, or has inline-axis borders or padding (not
        // margins); the strut only where the root holds text, or a forced
        // break on a line where nothing else counts.
        let edged = quirks.then(|| {
            inline_boxes
                .iter()
                .filter(|inline_box| inline_box.edge && inline_box.paint)
                .map(|inline_box| inline_box.source)
                .collect::<HashSet<_>>()
        });
        // How far the model's line boxes have moved lines from where
        // Parley's float-aware breaking started them.
        let mut drift = 0.0_f32;
        // A non-wrapping paragraph is one unbounded Parley line per forced
        // break, which Parley aligns within its longest line; Livery places
        // each within the containing block (or float band) instead.
        let places_lines =
            root_style.text_wrap_mode != TextWrapMode::Wrap && width.is_finite() && width > 0.0;
        let mut previous_break = None;
        let mut span_cursor = 0;
        let mut baselines: Option<(f32, f32)> = None;
        // Empty inlines that hold no source fragment of their own.
        let empty_inlines = inline_boxes
            .iter()
            .filter(|inline_box| inline_box.empty_line && !inline_box.paint)
            .filter_map(|inline_box| {
                let (line, x) = empty_inline_position(&layout, text, inline_box.index)?;
                Some((line, x, inline_box.source))
            })
            .collect::<Vec<_>>();
        let mut positioned_anchors = Vec::new();
        let mut content_inline_extent = 0.0_f32;
        let positioned_on_lines = positioned_offsets
            .iter()
            .filter_map(|&(source, offset)| {
                let after_text = offset == text.len();
                let (line, x) = empty_inline_position(&layout, text, offset)?;
                Some((source, line, x, after_text))
            })
            .collect::<Vec<_>>();
        for (line_index, line) in layout.lines().enumerate() {
            let source_metrics = *line.metrics();
            content_inline_extent = content_inline_extent
                .max(source_metrics.advance - source_metrics.trailing_whitespace);
            let shift = if places_lines {
                let available = line_constraints.map_or(width, |constraints| {
                    constraints
                        .horizontal_physical_space(
                            parley_line_top(&source_metrics),
                            source_metrics.line_height.max(0.0),
                        )
                        .inline_size
                });
                let scope_line = previous_break.is_none()
                    || (root_style.text_indent.each_line
                        && previous_break == Some(BreakReason::Explicit));
                let indent = if scope_line ^ root_style.text_indent.hanging {
                    text_indent
                } else {
                    0.0
                };
                let line_alignment = match line.break_reason() {
                    BreakReason::None | BreakReason::Explicit => {
                        last_line_alignment(root_style, alignment).unwrap_or(alignment)
                    },
                    _ => alignment,
                };
                non_wrapping_line_shift(
                    &source_metrics,
                    indent,
                    available,
                    line_alignment,
                    root_style.direction == Direction::Rtl,
                )
            } else {
                0.0
            };
            previous_break = Some(line.break_reason());
            let line_top = parley_line_top(&source_metrics) + drift;
            let mut extents = LineExtents::new();
            if !quirks {
                extents.include(Anchor::root(), strut);
            }
            let mut positions = Vec::new();
            let mut seen_boxes = Vec::new();
            for item in line.items() {
                let (position, counts) = match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        // Text sits on its parent inline box's baseline.
                        let span = spans.get(run.style().brush.source_index);
                        let (anchor, mut extent) = span
                            .and_then(|span| innermost(&span.owners))
                            .map_or((Anchor::root(), strut), |owner| {
                                (box_anchors[&owner], box_placements[&owner].extent)
                            });
                        // A fallback font's own metrics count under `normal`.
                        if let Some(span) = span.filter(|span| span.first_letter) {
                            let metrics = self.box_metrics(&span.style);
                            extent = leading_extent(
                                metrics.ascent,
                                metrics.descent,
                                used_line_height(&span.style, metrics),
                            );
                        }
                        if span.is_some_and(|span| {
                            matches!(span.style.line_height, CssLineHeight::Normal)
                        }) {
                            let metrics = run.run().metrics();
                            let (above, below) = leading_extent(
                                metrics.ascent,
                                metrics.descent,
                                normal_line_height(
                                    metrics.ascent,
                                    metrics.descent,
                                    metrics.leading,
                                ),
                            );
                            extent = (extent.0.max(above), extent.1.max(below));
                        }
                        (Some((anchor, extent)), true)
                    },
                    PositionedLayoutItem::InlineBox(positioned) => {
                        let inline_box = usize::try_from(positioned.id)
                            .ok()
                            .and_then(|index| inline_boxes.get(index));
                        let position = inline_box.and_then(|inline_box| {
                            // The box an edge belongs to is on this line, and
                            // so are an atom's inline ancestors.
                            if inline_box.edge {
                                extents.include_boxes(
                                    &mut seen_boxes,
                                    std::slice::from_ref(&inline_box.source),
                                    (&box_placements, &box_anchors),
                                    edged.as_ref(),
                                );
                            }
                            extents.include_boxes(
                                &mut seen_boxes,
                                &inline_box.owners,
                                (&box_placements, &box_anchors),
                                edged.as_ref(),
                            );
                            if inline_box.edge {
                                None
                            } else if inline_box.empty_line {
                                box_placements.get(&inline_box.source).map(|placement| {
                                    (box_anchors[&inline_box.source], placement.extent)
                                })
                            } else {
                                // An atom aligns within its parent inline box.
                                let parent = innermost(&inline_box.owners);
                                let extent = (
                                    inline_box.baseline,
                                    inline_box.line_box_height - inline_box.baseline,
                                );
                                let raise = vertical_align_raise(
                                    inline_box.vertical_align,
                                    inline_box.font_size,
                                    inline_box.line_height,
                                    extent,
                                    parent.map_or(root_metrics, |parent| box_fonts[&parent]),
                                );
                                let anchor = match raise {
                                    Some(raise) => parent
                                        .map_or(Anchor::root(), |parent| box_anchors[&parent])
                                        .raised(raise),
                                    None => Anchor {
                                        group: Some((inline_box.source, inline_box.vertical_align)),
                                        raise: 0.0,
                                    },
                                };
                                Some((anchor, extent))
                            }
                        });
                        // An empty inline box holds no text.
                        let counts =
                            !(quirks && inline_box.is_some_and(|inline_box| inline_box.empty_line));
                        (position, counts)
                    },
                };
                if counts && let Some((anchor, extent)) = position {
                    extents.include(anchor, extent);
                }
                positions.push(position);
            }
            // Text on the line puts its inline boxes there, with their own
            // extents, even a box whose only content here is a preserved
            // newline or forced break that Parley gives no item. An atom-only
            // line's range is empty.
            let range = line.text_range();
            let mut root_break = false;
            if range.start < range.end {
                while spans
                    .get(span_cursor)
                    .is_some_and(|span| span.range.end <= range.start)
                {
                    span_cursor += 1;
                }
                for span in spans[span_cursor..]
                    .iter()
                    .take_while(|span| span.range.start < range.end)
                {
                    let part = span.range.start.max(range.start)..span.range.end.min(range.end);
                    match innermost(&span.owners) {
                        Some(owner) => {
                            extents.include(box_anchors[&owner], box_placements[&owner].extent)
                        },
                        None if quirks && text[part].bytes().all(|byte| byte == b'\n') => {
                            root_break = true;
                        },
                        None => extents.include(Anchor::root(), strut),
                    }
                    extents.include_boxes(
                        &mut seen_boxes,
                        &span.owners,
                        (&box_placements, &box_anchors),
                        edged.as_ref(),
                    );
                }
            }
            if root_break && extents.is_empty() {
                extents.include(Anchor::root(), strut);
            }
            let (above, line_height) = extents.resolve();
            for &(source, _, x, after_text) in positioned_on_lines
                .iter()
                .filter(|entry| entry.1 == line_index)
            {
                let x = if after_text {
                    let end = if root_style.direction == Direction::Rtl {
                        0.0
                    } else {
                        source_metrics.advance - source_metrics.trailing_whitespace
                    };
                    source_metrics.offset + end
                } else {
                    x
                };
                positioned_anchors.push((
                    source,
                    Fragment {
                        x: x + shift,
                        y: line_top,
                        width: 0.0,
                        height: line_height,
                    },
                ));
            }
            let baseline = line_top + above;
            drift += line_height - source_metrics.line_height;
            if line.break_reason() == BreakReason::Explicit {
                let (top, bottom) = (line_top, line_top + line_height);
                break_lines = Some(break_lines.map_or((top, bottom), |(upper, lower)| {
                    (upper.min(top), lower.max(bottom))
                }));
            }
            let emitted = result.len();
            for (item, position) in line.items().zip(positions) {
                let own_baseline = position.map_or(baseline, |(anchor, _)| {
                    extents.baseline_at(anchor, baseline, line_top, line_height)
                });
                match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        let parley_run = run.run();
                        let brush = &run.style().brush;
                        let span = spans.get(brush.source_index);
                        let mut glyphs = run
                            .positioned_glyphs()
                            .map(|glyph| GlyphInstance {
                                index: glyph.id,
                                point: LayoutPoint::new(glyph.x + shift, glyph.y),
                            })
                            .collect::<Vec<_>>();
                        if glyphs.is_empty() {
                            continue;
                        }
                        // Parley set every glyph on its own line's baseline.
                        for glyph in &mut glyphs {
                            glyph.point.y += own_baseline - source_metrics.baseline;
                        }
                        let line_fragment_y = line_top + (own_baseline - baseline);
                        // CSS 2.2 10.6.1: font content bounds are independent
                        // of line-height. Negative leading may put them outside
                        // the formatting line box, which still owns layout.
                        let metrics = span.map_or(root_metrics, |span| {
                            if span.first_letter {
                                self.box_metrics(&span.style)
                            } else {
                                innermost(&span.owners)
                                    .map_or(root_metrics, |owner| box_fonts[&owner])
                            }
                        });
                        let ascent = metrics.ascent.round();
                        let fragment_y = own_baseline - ascent;
                        let fragment_height = ascent + metrics.descent.round();
                        let mut cluster_x = run.offset() + shift;
                        let mut clusters = Vec::new();
                        for cluster in parley_run.visual_clusters() {
                            let advance = cluster.advance().max(0.0);
                            let global = cluster.text_range();
                            let index = cluster.first_style().brush.source_index;
                            let source_span = spans
                                .get(index)
                                .filter(|span| span.selectable)
                                .and_then(|span| span.source.map(|source| (source, span)));
                            if let Some((source, source_span)) = source_span {
                                let start = global.start.max(source_span.range.start);
                                let end = global.end.min(source_span.range.end);
                                if start < end {
                                    let source_start = source_start(spans, index, source);
                                    clusters.push(ShapedCluster {
                                        source,
                                        range: (start - source_start)..(end - source_start),
                                        fragment: Fragment {
                                            x: cluster_x,
                                            y: line_fragment_y,
                                            width: advance,
                                            height: line_height.max(0.0),
                                        },
                                        rtl: cluster.is_rtl(),
                                    });
                                }
                            }
                            cluster_x += advance;
                        }
                        let source = span.and_then(|span| span.source);
                        let trailing_content_end = source.and_then(|source| {
                            let range = &span?.range;
                            let part_end = text
                                .get(range.clone())?
                                .trim_end_matches(is_css_whitespace)
                                .len()
                                + range.start;
                            let source_end =
                                part_end - source_start(spans, brush.source_index, source);
                            clusters
                                .iter()
                                .filter(|cluster| {
                                    cluster.source == source && cluster.range.start < source_end
                                })
                                .map(|cluster| cluster.fragment.x + cluster.fragment.width)
                                .max_by(|left, right| left.total_cmp(right))
                        });
                        let [red, green, blue, alpha] = brush.color;
                        result.push(ShapedItem::Text(ShapedRun {
                            source,
                            owners: span.map_or_else(Vec::new, |span| span.owners.clone()),
                            trailing_content_end,
                            line_y: line_top,
                            fragment: Fragment {
                                x: run.offset() + shift,
                                y: fragment_y,
                                width: run.advance().max(0.0),
                                height: fragment_height.max(0.0),
                            },
                            line_fragment: Fragment {
                                x: run.offset() + shift,
                                y: line_top,
                                width: run.advance().max(0.0),
                                height: line_height.max(0.0),
                            },
                            font_instance: self.intern_font(parley_run.font()),
                            font_size: parley_run.font_size(),
                            color: ColorF::new(red, green, blue, alpha),
                            glyphs,
                            clusters,
                            upright: parley_run.orientation() == parley::GlyphOrientation::Upright,
                        }));
                    },
                    PositionedLayoutItem::InlineBox(positioned) => {
                        let Some(inline_box) = usize::try_from(positioned.id)
                            .ok()
                            .and_then(|index| inline_boxes.get(index))
                        else {
                            continue;
                        };
                        // Atoms use their margin box; edges use their own font
                        // content area and baseline, independently of line-height.
                        let top = match position {
                            Some((_, (above, _))) => own_baseline - above,
                            None => line_top,
                        };
                        result.push(ShapedItem::InlineBox {
                            source: inline_box.source,
                            owners: inline_box.owners.clone(),
                            fragment: if inline_box.edge {
                                let metrics = box_fonts
                                    .get(&inline_box.source)
                                    .copied()
                                    .unwrap_or(root_metrics);
                                let anchor = box_anchors
                                    .get(&inline_box.source)
                                    .copied()
                                    .unwrap_or_else(Anchor::root);
                                let edge_baseline =
                                    extents.baseline_at(anchor, baseline, line_top, line_height);
                                let ascent = metrics.ascent.round();
                                Fragment {
                                    x: positioned.x + shift,
                                    y: edge_baseline - ascent,
                                    width: positioned.width,
                                    height: ascent + metrics.descent.round(),
                                }
                            } else {
                                Fragment {
                                    x: positioned.x + shift + inline_box.margin_left,
                                    y: top + inline_box.margin_top,
                                    width: inline_box.fragment.width,
                                    height: inline_box.fragment.height,
                                }
                            },
                            line_fragment: Fragment {
                                x: positioned.x + shift,
                                y: line_top,
                                width: positioned.width,
                                height: line_height.max(0.0),
                            },
                            edge: inline_box.edge,
                            paint: inline_box.paint,
                            line_y: line_top,
                        });
                    },
                }
            }
            // A line ending in a forced break is no phantom even with nothing
            // else on it (CSS 2.1 9.4.2).
            if result.len() > emitted || line.break_reason() == BreakReason::Explicit {
                baselines =
                    Some(baselines.map_or((baseline, baseline), |(first, _)| (first, baseline)));
                if records_columns {
                    column_lines.push((line_top, line_top + line_height.max(0.0)));
                }
            }
            // Each sits on its own font's content area, as an edge does.
            for &(_, x, source) in empty_inlines
                .iter()
                .filter(|(line, ..)| *line == line_index)
            {
                let metrics = box_fonts.get(&source).copied().unwrap_or(root_metrics);
                let anchor = box_anchors
                    .get(&source)
                    .copied()
                    .unwrap_or_else(Anchor::root);
                let ascent = metrics.ascent.round();
                result.push(ShapedItem::Empty {
                    source,
                    fragment: Fragment {
                        x: x + shift,
                        y: extents.baseline_at(anchor, baseline, line_top, line_height) - ascent,
                        width: 0.0,
                        height: ascent + metrics.descent.round(),
                    },
                    line_fragment: Fragment {
                        x: x + shift,
                        y: line_top,
                        width: 0.0,
                        height: line_height.max(0.0),
                    },
                    line_y: line_top,
                });
            }
        }
        append_positioned_inline_start_markers(&mut result, inline_boxes);
        self.shaping_stats.place_ns = self
            .shaping_stats
            .place_ns
            .saturating_add(stats::elapsed_ns(place_start));
        Shaped {
            items: result,
            #[cfg(test)]
            break_stream,
            #[cfg(test)]
            finite_break_flags,
            break_lines,
            column_lines,
            baselines,
            positioned_anchors,
            content_inline_extent,
        }
    }

    /// Shape inert host text through the retained Livery font collection. The
    /// returned runs have no source node, owner, or selection registration.
    pub(crate) fn shape_native_overlay(
        &mut self,
        text: &str,
        max_width: f32,
    ) -> Option<NativeOverlayText> {
        if text.is_empty() || !max_width.is_finite() || max_width <= 0.0 {
            return None;
        }
        let mut style = ComputedValues::default();
        style.color = "white".parse().ok()?;
        style.white_space_collapse = WhiteSpaceCollapse::Preserve;
        style.text_wrap_mode = TextWrapMode::Wrap;
        let mut spans = [SourceSpan::<u64> {
            first_letter: false,
            selectable: false,
            source: None,
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        let shaped = self.shape(
            text,
            &mut spans,
            &[],
            &HashMap::new(),
            false,
            max_width,
            &style,
            None,
            None,
        );
        let mut runs = Vec::new();
        let mut bounds: Option<LayoutRect> = None;
        for item in shaped.items {
            let ShapedItem::Text(run) = item else {
                continue;
            };
            if run.glyphs.is_empty() {
                continue;
            }
            let font = self.fonts.get(&run.font_instance)?.clone();
            let fragment = LayoutRect::new(
                LayoutPoint::new(run.fragment.x, run.fragment.y),
                LayoutPoint::new(
                    run.fragment.x + run.fragment.width,
                    run.fragment.y + run.fragment.height,
                ),
            );
            bounds = Some(match bounds {
                Some(current) => current.union(&fragment),
                None => fragment,
            });
            runs.push(NativeOverlayTextRun {
                font,
                font_instance: run.font_instance,
                font_size: run.font_size,
                color: run.color,
                glyphs: run.glyphs,
                fragment,
                line_y: run.line_y,
            });
        }
        Some(NativeOverlayText {
            runs,
            bounds: bounds?,
        })
    }

    fn intern_font(&mut self, font: &parley::FontData) -> FontInstanceKey {
        let identity = (font.data.id(), font.index);
        if let Some(key) = self.font_keys.get(&identity) {
            return *key;
        }
        let bytes = font.data.data();
        let key = content_key(bytes, font.index);
        self.fonts.entry(key).or_insert_with(|| FontResource {
            key,
            data: Arc::new(bytes.to_vec()),
            index: font.index,
        });
        self.font_keys.insert(identity, key);
        key
    }
}

/// Turn a supported webfont container into the SFNT bytes consumed by
/// Fontique. OTS owns both WOFF2 validation and decompression, so inputs it
/// rejects never enter the retained font collection. Ordinary SFNT bytes stay
/// byte-identical and keep their existing registration path.
fn normalized_font_bytes(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.starts_with(b"wOF2") {
        #[cfg(not(target_arch = "wasm32"))]
        {
            fontsan::process(&bytes).ok()
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    } else {
        Some(bytes)
    }
}

pub(crate) struct InlineRequest<'a> {
    pub(crate) roots: &'a [BoxId],
    pub(crate) parent_style: &'a ComputedValues,
    pub(crate) width: f32,
    pub(crate) intrinsic_kind: Option<IntrinsicSizeKind>,
    pub(crate) line_constraints: Option<&'a FloatLineConstraints>,
}

pub(crate) struct InlineLayout<Source> {
    width: f32,
    height: f32,
    line_bounds: Option<Fragment>,
    baselines: Option<(f32, f32)>,
    items: Vec<ShapedItem<Source>>,
    column_lines: Vec<(f32, f32)>,
    text: String,
    text_sources: Vec<TextSource<Source>>,
    positioned_anchors: Vec<(Source, Fragment)>,
}

pub(crate) struct InlinePlacement<Source> {
    pub(crate) fragments: HashMap<Source, Vec<Fragment>>,
    pub(crate) positioned_anchors: Vec<(Source, Fragment)>,
    line_keys: HashMap<Source, Vec<f32>>,
}

pub(crate) struct InlineColumnPlacement<'a> {
    pub(crate) plan: &'a buckram::LineColumns,
    pub(crate) available_inline: f32,
    pub(crate) flow: buckram::FlowAxes,
}

impl InlineColumnPlacement<'_> {
    fn offset(&self, line: f32) -> (f32, f32) {
        let index = self.plan.column_at_block_offset(line);
        let at = self.plan.tracks.inline_start(index);
        let physical = self.flow.physical_size(buckram::LogicalSize {
            inline: self.available_inline,
            block: self.plan.block_size,
        });
        let rect = self.flow.physical_rect(
            buckram::LogicalRect {
                inline_start: at,
                block_start: -self.plan.columns[index].source_block_start,
                inline_size: self.plan.tracks.inline_size,
                block_size: self.plan.block_size,
            },
            physical,
        );
        (rect.x, rect.y)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct VerticalTextPlacement {
    pub(crate) width: f32,
    pub(crate) columns_start_on_right: bool,
    /// Sideways-lr: lines turn counter-clockwise, line-over is the physical
    /// left and the inline axis runs bottom to top across `inline_size`.
    pub(crate) turned_left: bool,
    pub(crate) inline_size: f32,
}

impl VerticalTextPlacement {
    /// The run transform from line-relative glyph space to physical space.
    fn run_transform(self, line: Fragment, glyph_origin: (f32, f32)) -> LayoutTransform {
        let (turn, tx, ty) = if self.turned_left {
            (-1.0, glyph_origin.0, glyph_origin.1 + self.inline_size)
        } else {
            (1.0, glyph_origin.0 + self.column_end(line), glyph_origin.1)
        };
        LayoutTransform::new(
            0.0, turn, 0.0, 0.0, -turn, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, 0.0, 1.0,
        )
    }

    fn column_end(self, line: Fragment) -> f32 {
        if self.columns_start_on_right {
            self.width
        } else {
            2.0 * line.y + line.height
        }
    }

    /// Maps a line-relative rect on `line` to physical axes. Line-over is
    /// the physical right in both vertical modes, so vertical-lr lines stack
    /// left to right while each line's content is mirrored within it, as the
    /// glyph rotation draws it.
    fn physical_rect(self, fragment: Fragment, line: Fragment) -> Fragment {
        if self.turned_left {
            return Fragment {
                x: fragment.y,
                y: self.inline_size - fragment.x - fragment.width,
                width: fragment.height,
                height: fragment.width,
            };
        }
        Fragment {
            x: if self.columns_start_on_right {
                self.width - fragment.y - fragment.height
            } else {
                2.0 * line.y + line.height - fragment.y - fragment.height
            },
            y: fragment.x,
            width: fragment.height,
            height: fragment.width,
        }
    }
}

impl<Source> Default for InlinePlacement<Source> {
    fn default() -> Self {
        Self {
            fragments: HashMap::new(),
            positioned_anchors: Vec::new(),
            line_keys: HashMap::new(),
        }
    }
}

impl<Source> InlinePlacement<Source>
where
    Source: Copy + Eq + Hash,
{
    pub(crate) fn source_line(&self, source: Source, fragment: usize) -> Option<f32> {
        self.line_keys.get(&source)?.get(fragment).copied()
    }

    fn record(&mut self, source: Source, fragment: Fragment, line_y: f32) {
        let fragments = self.fragments.entry(source).or_default();
        let line_keys = self.line_keys.entry(source).or_default();
        if let Some(previous) = fragments.last_mut()
            && line_keys
                .last()
                .is_some_and(|previous_line| (previous_line - line_y).abs() <= 0.5)
            && fragment.x <= previous.x + previous.width + 0.5
        {
            let right = (previous.x + previous.width).max(fragment.x + fragment.width);
            let bottom = (previous.y + previous.height).max(fragment.y + fragment.height);
            previous.x = previous.x.min(fragment.x);
            previous.width = right - previous.x;
            previous.y = previous.y.min(fragment.y);
            previous.height = bottom - previous.y;
            return;
        }
        fragments.push(fragment);
        line_keys.push(line_y);
    }
}

impl<Source> InlineLayout<Source>
where
    Source: Copy + Eq + Hash,
{
    pub(crate) fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    pub(crate) fn column_line_extents(&self) -> &[(f32, f32)] {
        &self.column_lines
    }

    pub(crate) fn measured_column_lines(&self) -> Vec<(f32, f32)> {
        if !self.column_lines.is_empty() {
            return self.column_lines.clone();
        }
        let mut lines: Vec<(f32, f32)> = Vec::new();
        for fragment in self.items.iter().filter_map(|item| match item {
            ShapedItem::Text(run) => Some(run.line_fragment),
            ShapedItem::InlineBox { line_fragment, .. } => Some(*line_fragment),
            ShapedItem::Empty { .. } => None,
        }) {
            let end = fragment.y + fragment.height;
            if let Some(last) = lines.last_mut().filter(|last| last.0 == fragment.y) {
                last.1 = last.1.max(end);
            } else {
                lines.push((fragment.y, end));
            }
        }
        if let Some(bounds) = self.line_bounds {
            if let Some(first) = lines.first_mut() {
                first.0 = first.0.min(bounds.y);
                let last = lines.last_mut().expect("nonempty line extents");
                last.1 = last.1.max(bounds.y + bounds.height);
            } else {
                lines.push((bounds.y, bounds.y + bounds.height));
            }
        }
        lines
    }

    /// The first and last line boxes' baselines, relative to this inline
    /// formatting context's block-start edge; a line of atoms alone has one
    /// too (CSS 2.1 10.8), as does a line holding only a forced break (9.4.2).
    /// None when no line holds anything, so the formatting context
    /// synthesizes its block-end fallback.
    pub(crate) fn baselines(&self) -> Option<(f32, f32)> {
        self.baselines
            .filter(|(first, last)| first.is_finite() && last.is_finite())
    }

    pub(crate) fn place<Id, Resolve>(
        &self,
        frame: &mut TextFrame<Id>,
        styles: &StylePlane<Id>,
        owner: Option<Id>,
        node_for: Resolve,
        origin: (f32, f32),
        percentage_basis: f32,
    ) -> InlinePlacement<Source>
    where
        Id: Copy + Eq + Hash,
        Resolve: FnMut(Source) -> Option<Id>,
    {
        self.place_in_flow(
            frame,
            styles,
            owner,
            node_for,
            origin,
            percentage_basis,
            None,
            None,
            None,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one placed inline group has source, dimensions and flow"
    )]
    pub(crate) fn place_in_flow<Id, Resolve>(
        &self,
        frame: &mut TextFrame<Id>,
        styles: &StylePlane<Id>,
        owner: Option<Id>,
        mut node_for: Resolve,
        origin: (f32, f32),
        percentage_basis: f32,
        vertical: Option<VerticalTextPlacement>,
        columns: Option<InlineColumnPlacement<'_>>,
        line_slice: Option<(f32, f32)>,
    ) -> InlinePlacement<Source>
    where
        Id: Copy + Eq + Hash,
        Resolve: FnMut(Source) -> Option<Id>,
    {
        let offset = |line| {
            let delta = columns
                .as_ref()
                .map_or((0.0, 0.0), |columns| columns.offset(line));
            (origin.0 + delta.0, origin.1 + delta.1)
        };
        let physical = |fragment, line_y, line: Fragment| {
            let mut fragment =
                vertical.map_or(fragment, |vertical| vertical.physical_rect(fragment, line));
            translate_fragment(&mut fragment, offset(line_y));
            fragment
        };
        let within_slice = |line| line_slice.is_none_or(|(start, end)| line >= start && line < end);
        if let (Some(owner), Some(bounds)) = (owner, self.line_bounds) {
            let bounds = columns.as_ref().map_or_else(
                || {
                    let mut bounds = bounds;
                    if let Some((start, end)) = line_slice {
                        let bottom = (bounds.y + bounds.height).min(end);
                        bounds.y = bounds.y.max(start);
                        bounds.height = (bottom - bounds.y).max(0.0);
                    }
                    physical(bounds, bounds.y, bounds)
                },
                |columns| {
                    let size = columns.flow.physical_size(buckram::LogicalSize {
                        inline: columns.available_inline,
                        block: columns.plan.block_size,
                    });
                    Fragment {
                        x: origin.0,
                        y: origin.1,
                        width: size.width,
                        height: size.height,
                    }
                },
            );
            frame.record_line_bounds(owner, bounds);
        }
        let container = Fragment {
            x: origin.0,
            y: origin.1,
            width: percentage_basis,
            height: self.height,
        };
        let mut visual_commands = Vec::new();
        let mut prepared_sources = Vec::new();
        let mut placement = InlinePlacement::default();
        placement.positioned_anchors.extend(
            self.positioned_anchors
                .iter()
                .filter(|(_, anchor)| within_slice(anchor.y))
                .map(|&(source, anchor)| (source, physical(anchor, anchor.y, anchor))),
        );
        let text_sources = self
            .text_sources
            .iter()
            .filter_map(|source| {
                Some((
                    node_for(source.source)?,
                    self.text.get(source.range.clone())?.to_owned(),
                ))
            })
            .collect();
        frame.record_text_group(text_sources);

        for item in &self.items {
            match item {
                ShapedItem::Text(run) if within_slice(run.line_y) => {
                    let Some(source) = run.source else {
                        continue;
                    };
                    let fragment = physical(run.fragment, run.line_y, run.line_fragment);
                    let line_y = run.line_y + origin.1;
                    let glyph_origin = offset(run.line_y);
                    let upright = vertical.filter(|_| run.upright).map(|vertical| {
                        let column_end = vertical.column_end(run.line_fragment);
                        run.glyphs
                            .iter()
                            .map(|glyph| GlyphInstance {
                                index: glyph.index,
                                point: LayoutPoint::new(column_end - glyph.point.y, glyph.point.x),
                            })
                            .collect::<Vec<_>>()
                    });
                    let rotation =
                        vertical
                            .filter(|_| !run.upright)
                            .map(|vertical| TransformSpec {
                                origin: LayoutPoint::new(0.0, 0.0),
                                transform: vertical.run_transform(run.line_fragment, glyph_origin),
                                kind: TransformKind::Standard,
                            });
                    placement.record(source, fragment, run.line_y);
                    let Some(source_node) = node_for(source) else {
                        continue;
                    };
                    frame.record_inline_fragment(source_node, fragment, line_y);
                    for cluster in &run.clusters {
                        let Some(cluster_node) = node_for(cluster.source) else {
                            continue;
                        };
                        frame.record_text_cluster(
                            cluster_node,
                            cluster.range.clone(),
                            physical(cluster.fragment, run.line_y, run.line_fragment),
                            cluster.rtl,
                        );
                    }
                    let mut command_owners = Vec::new();
                    for owner in &run.owners {
                        let Some(owner_node) = node_for(*owner) else {
                            continue;
                        };
                        let decorated = decorated_inline_fragment(
                            styles,
                            owner_node,
                            fragment,
                            percentage_basis,
                            vertical.is_some(),
                        );
                        placement.record(*owner, decorated, run.line_y);
                        frame.record_inline_fragment(owner_node, decorated, line_y);
                        command_owners.push(owner_node);
                    }
                    frame.used_fonts.insert(run.font_instance);
                    if frame.prepared_sources.insert(source_node)
                        || (line_slice.is_some() && !prepared_sources.contains(&source_node))
                    {
                        prepared_sources.push(source_node);
                    }
                    let column_container = columns.as_ref().map(|columns| Fragment {
                        x: glyph_origin.0,
                        height: columns.plan.block_size,
                        ..container
                    });
                    visual_commands.push(PreparedCommand {
                        source: source_node,
                        owners: command_owners,
                        line_y,
                        rotation,
                        glyph_origin: (glyph_origin.0.into(), glyph_origin.1.into()),
                        run: TextRunItem {
                            placement: CommonPlacement::new(super::paint::bounds(
                                if vertical.is_some() {
                                    &run.fragment
                                } else {
                                    column_container.as_ref().unwrap_or(&container)
                                },
                            )),
                            font_instance: run.font_instance,
                            font_size: run.font_size,
                            color: run.color,
                            glyphs: upright.unwrap_or_else(|| run.glyphs.clone()),
                            options: TextOptions::default(),
                        },
                    });
                },
                ShapedItem::InlineBox {
                    source,
                    owners,
                    fragment,
                    edge,
                    paint,
                    line_y,
                    line_fragment,
                } if within_slice(*line_y) => {
                    let fragment = physical(*fragment, *line_y, *line_fragment);
                    let source_line = *line_y;
                    let line_y = source_line + origin.1;
                    let source_node = node_for(*source);
                    if let Some(node) = source_node {
                        frame.prepared_sources.insert(node);
                    }
                    if *paint {
                        let source_fragment = if *edge {
                            source_node.map_or(fragment, |node| {
                                decorated_inline_fragment(
                                    styles,
                                    node,
                                    fragment,
                                    percentage_basis,
                                    vertical.is_some(),
                                )
                            })
                        } else {
                            fragment
                        };
                        placement.record(*source, source_fragment, source_line);
                        if let Some(node) = source_node {
                            frame.record_inline_fragment(node, source_fragment, line_y);
                        }
                    }
                    for owner in owners {
                        let Some(owner_node) = node_for(*owner) else {
                            continue;
                        };
                        let decorated = decorated_inline_fragment(
                            styles,
                            owner_node,
                            fragment,
                            percentage_basis,
                            vertical.is_some(),
                        );
                        placement.record(*owner, decorated, source_line);
                        frame.record_inline_fragment(owner_node, decorated, line_y);
                    }
                },
                ShapedItem::Empty {
                    source,
                    fragment,
                    line_fragment,
                    line_y,
                } if within_slice(*line_y) => {
                    let fragment = physical(*fragment, *line_y, *line_fragment);
                    if let Some(node) = node_for(*source) {
                        frame.record_inline_fragment(node, fragment, *line_y + origin.1);
                    }
                },
                _ => {},
            }
        }
        if line_slice.is_some()
            && let Some(&group) = prepared_sources
                .iter()
                .find_map(|source| frame.source_groups.get(source))
        {
            frame.prepared_groups[group].extend(visual_commands);
            for source in prepared_sources {
                frame.source_groups.insert(source, group);
            }
        } else {
            frame.record_prepared_group(prepared_sources, visual_commands);
        }
        placement
    }
}

/// One element's recorded inline boxes and the lines they sit on.
pub(crate) struct InlineBoxes {
    fragments: Option<Vec<Fragment>>,
    line_keys: Option<Vec<f32>>,
}

fn restore<Id: Eq + Hash, V>(map: &mut HashMap<Id, V>, key: Id, value: Option<V>) {
    match value {
        Some(value) => map.insert(key, value),
        None => map.remove(&key),
    };
}

/// The only retained information about the editing value is its grapheme
/// byte boundaries. Shaped text, selection text and paint commands keep the
/// mask. Query inputs/outputs remain source bytes even when one glyph stands
/// for several source scalars (or a single ASCII byte).
#[derive(Clone, Debug)]
struct PasswordOffsets {
    boundaries: Vec<usize>,
}

impl PasswordOffsets {
    fn new(value: &str) -> Self {
        Self {
            boundaries: icu_segmenter::GraphemeClusterSegmenter::new()
                .segment_str(value)
                .collect(),
        }
    }

    fn display_offset(&self, source: usize, round_up: bool) -> usize {
        // Interior caret positions use the leading edge. A selection's end
        // rounds outwards so selecting part of a grapheme covers its bullet.
        let index = if round_up {
            self.boundaries
                .partition_point(|boundary| *boundary < source)
        } else {
            self.boundaries
                .partition_point(|boundary| *boundary <= source)
                .saturating_sub(1)
        };
        index.min(self.boundaries.len().saturating_sub(1)) * '\u{2022}'.len_utf8()
    }

    fn source_offset(&self, display: usize) -> usize {
        self.boundaries
            [(display / '\u{2022}'.len_utf8()).min(self.boundaries.len().saturating_sub(1))]
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TextFrame<Id> {
    prepared_groups: Vec<Vec<PreparedCommand<Id>>>,
    source_groups: HashMap<Id, usize>,
    prepared_sources: HashSet<Id>,
    prepared_controls: HashSet<Id>,
    inline_fragments: HashMap<Id, Vec<Fragment>>,
    inline_line_keys: HashMap<Id, Vec<f32>>,
    /// Formatting-line bounds directly owned by each inline context, in
    /// physical layout coordinates. Separate from font-content fragments.
    line_bounds: HashMap<Id, Fragment>,
    painted_decorations: HashSet<Id>,
    deferred_decorations: Vec<DeferredDecorations<Id>>,
    held_groups: HashSet<usize>,
    used_fonts: HashSet<FontInstanceKey>,
    text_order: Vec<Id>,
    text_values: HashMap<Id, String>,
    password_offsets: HashMap<Id, PasswordOffsets>,
    text_groups: HashMap<Id, usize>,
    text_clusters: Vec<RetainedTextCluster<Id>>,
    /// Every source that has ever contributed a retained cluster. It only
    /// grows, so it is a safe over-approximation: when it says a subtree owns
    /// no clusters, the subtree owns none.
    cluster_sources: HashSet<Id>,
    next_text_group: usize,
}

impl<Id> Default for TextFrame<Id> {
    fn default() -> Self {
        Self {
            prepared_groups: Vec::new(),
            source_groups: HashMap::new(),
            prepared_sources: HashSet::new(),
            prepared_controls: HashSet::new(),
            inline_fragments: HashMap::new(),
            inline_line_keys: HashMap::new(),
            line_bounds: HashMap::new(),
            painted_decorations: HashSet::new(),
            deferred_decorations: Vec::new(),
            held_groups: HashSet::new(),
            used_fonts: HashSet::new(),
            text_order: Vec::new(),
            text_values: HashMap::new(),
            password_offsets: HashMap::new(),
            text_groups: HashMap::new(),
            text_clusters: Vec::new(),
            cluster_sources: HashSet::new(),
            next_text_group: 0,
        }
    }
}

impl<Id> TextFrame<Id>
where
    Id: Copy + Eq + Hash,
{
    pub(crate) fn drain(
        &mut self,
        source: Id,
        inline_owner: Option<Id>,
        excluded_roots: Option<&HashSet<Id>>,
        commands: &mut Vec<PaintCmd>,
    ) -> bool {
        let prepared = self.prepared_sources.contains(&source);
        if let Some(group) = self.source_groups.get(&source).copied() {
            let limit = self.deferred_limit(group);
            let mut retained = Vec::new();
            for prepared in std::mem::take(&mut self.prepared_groups[group]) {
                let belongs_to_owner =
                    inline_owner.is_none_or(|owner| prepared.owners.contains(&owner));
                let belongs_to_child_context = excluded_roots
                    .is_some_and(|roots| prepared.owners.iter().any(|owner| roots.contains(owner)));
                let held = limit.is_some_and(|limit| prepared.line_y > limit - 0.5);
                if belongs_to_owner && !belongs_to_child_context && !held {
                    prepared.emit(commands);
                } else {
                    if held && belongs_to_owner && !belongs_to_child_context {
                        self.held_groups.insert(group);
                    }
                    retained.push(prepared);
                }
            }
            self.prepared_groups[group] = retained;
        }
        prepared
    }

    /// The earliest line, in `group`, of a decoration that has yet to paint at
    /// its source-order walk. Runs on or after it wait for that walk.
    fn deferred_limit(&self, group: usize) -> Option<f32> {
        self.deferred_decorations
            .iter()
            .filter(|deferred| deferred.groups.contains(&group))
            .flat_map(|deferred| deferred.pending.iter().map(|(_, line)| *line))
            .min_by(|left, right| left.total_cmp(right))
    }

    /// Open a deferral scope: `elements` are decorations that begin on a later
    /// line than the group's first, and `groups` the shaped text groups whose
    /// runs they overlap.
    pub(crate) fn begin_deferred_decorations(
        &mut self,
        sources: &[Id],
        elements: Vec<(Id, f32)>,
    ) -> bool {
        if elements.is_empty() {
            return false;
        }
        let groups = sources
            .iter()
            .filter_map(|source| self.source_groups.get(source).copied())
            .collect();
        self.deferred_decorations.push(DeferredDecorations {
            groups,
            pending: elements,
        });
        true
    }

    /// An element reached its source-order walk: its decoration (if any) is
    /// about to paint, so the runs it was holding back may drain.
    pub(crate) fn note_walked(&mut self, element: Id) {
        for deferred in &mut self.deferred_decorations {
            deferred.pending.retain(|(id, _)| *id != element);
        }
    }

    /// Close the innermost deferral scope and emit every run it still holds.
    pub(crate) fn end_deferred_decorations(&mut self, commands: &mut Vec<PaintCmd>) {
        let Some(deferred) = self.deferred_decorations.pop() else {
            return;
        };
        for group in deferred.groups {
            if self.held_groups.remove(&group) {
                for prepared in std::mem::take(&mut self.prepared_groups[group]) {
                    prepared.emit(commands);
                }
            }
        }
    }

    fn record_prepared_group(&mut self, sources: Vec<Id>, commands: Vec<PreparedCommand<Id>>) {
        if sources.is_empty() {
            return;
        }
        let group = self.prepared_groups.len();
        self.prepared_groups.push(commands);
        for source in sources {
            self.source_groups.insert(source, group);
        }
    }

    /// A lone source in a clipped formatting root has no sibling or deferred
    /// inline decorations. Read just its group without draining the live frame.
    pub(crate) fn isolated_glyphs(
        &self,
        source: Id,
    ) -> Option<impl Iterator<Item = PaintCmd> + '_> {
        let group = self
            .prepared_groups
            .get(*self.source_groups.get(&source)?)?;
        (!group.is_empty()
            && group
                .iter()
                .all(|cmd| cmd.source == source && cmd.rotation.is_none()))
        .then(|| {
            group
                .iter()
                .map(|cmd| draw_glyphs_at(cmd.run.clone(), cmd.glyph_origin))
        })
    }

    pub(crate) fn same_source_membership(&self, fresh: &Self, replaced: &HashSet<Id>) -> bool {
        replaced
            .iter()
            .all(|id| self.text_values.contains_key(id) == fresh.text_values.contains_key(id))
    }

    /// Replace text data produced by one retained formatting subtree without
    /// disturbing shaped commands, clusters, and text order outside it. The
    /// caller supplies flat-tree order if membership or DOM order may have
    /// changed; otherwise the existing source order remains authoritative.
    pub(crate) fn replace_subtree_from(
        &mut self,
        fresh: &Self,
        replaced: &HashSet<Id>,
        text_source_order: Option<&[Id]>,
    ) {
        let mut merged = Self::default();
        merged.append_prepared_from(self, |source| !replaced.contains(&source));
        merged.append_prepared_from(fresh, |source| replaced.contains(&source));

        merged.copy_geometry_from(self, |source| !replaced.contains(&source));
        merged.copy_geometry_from(fresh, |source| replaced.contains(&source));
        merged.rebuild_used_fonts();

        merged.copy_text_from(self, |source| !replaced.contains(&source), 0);
        let fresh_group_base = merged.next_text_group;
        merged.copy_text_from(fresh, |source| replaced.contains(&source), fresh_group_base);
        merged.next_text_group = fresh_group_base.saturating_add(fresh.next_text_group);
        merged.text_order = match text_source_order {
            None => std::mem::take(&mut self.text_order),
            Some(order) => order
                .iter()
                .copied()
                .filter(|source| merged.text_values.contains_key(source))
                .collect(),
        };

        *self = merged;
    }

    fn rebuild_used_fonts(&mut self) {
        self.used_fonts.clear();
        for command in self.prepared_groups.iter().flatten() {
            self.used_fonts.insert(command.run.font_instance);
        }
    }

    fn append_prepared_from(&mut self, source_frame: &Self, mut includes: impl FnMut(Id) -> bool) {
        for (old_group, commands) in source_frame.prepared_groups.iter().enumerate() {
            let sources = source_frame
                .source_groups
                .iter()
                .filter_map(|(source, group)| {
                    (*group == old_group && includes(*source)).then_some(*source)
                })
                .collect::<Vec<_>>();
            if sources.is_empty() {
                continue;
            }
            let group = self.prepared_groups.len();
            self.prepared_groups.push(commands.clone());
            for source in sources {
                self.source_groups.insert(source, group);
                self.prepared_sources.insert(source);
                if source_frame.prepared_controls.contains(&source) {
                    self.prepared_controls.insert(source);
                }
            }
        }
    }

    fn copy_geometry_from(&mut self, source_frame: &Self, mut includes: impl FnMut(Id) -> bool) {
        for (owner, bounds) in &source_frame.line_bounds {
            if includes(*owner) {
                self.line_bounds.insert(*owner, *bounds);
            }
        }
        for (source, fragments) in &source_frame.inline_fragments {
            if includes(*source) {
                self.inline_fragments.insert(*source, fragments.clone());
            }
        }
        for (source, lines) in &source_frame.inline_line_keys {
            if includes(*source) {
                self.inline_line_keys.insert(*source, lines.clone());
            }
        }
        let copied = source_frame
            .text_clusters
            .iter()
            .filter(|cluster| includes(cluster.source))
            .cloned()
            .collect::<Vec<_>>();
        self.cluster_sources
            .extend(copied.iter().map(|cluster| cluster.source));
        self.text_clusters.extend(copied);
    }

    fn copy_text_from(
        &mut self,
        source_frame: &Self,
        mut includes: impl FnMut(Id) -> bool,
        group_offset: usize,
    ) {
        for (source, value) in &source_frame.text_values {
            if includes(*source) {
                self.text_values.insert(*source, value.clone());
                if let Some(offsets) = source_frame.password_offsets.get(source) {
                    self.password_offsets.insert(*source, offsets.clone());
                }
                let group = source_frame
                    .text_groups
                    .get(source)
                    .copied()
                    .unwrap_or_default();
                self.text_groups
                    .insert(*source, group.saturating_add(group_offset));
            }
        }
        self.next_text_group = self
            .next_text_group
            .max(source_frame.next_text_group.saturating_add(group_offset));
    }

    pub(crate) fn mark_decoration_painted(&mut self, source: Id) -> bool {
        self.painted_decorations.insert(source)
    }

    /// Move all shaped text belonging to a translated DOM subtree.
    ///
    /// Final relative and absolute positioning moves the fragment tree after
    /// inline formatting has already placed glyphs in document coordinates.
    /// Keep the retained text frame in lockstep with that fragment translation.
    pub(crate) fn translate_subtree<D>(&mut self, dom: &D, root: Id, offset: (f32, f32))
    where
        D: LayoutDom<NodeId = Id>,
    {
        if offset.0 == 0.0 && offset.1 == 0.0 {
            return;
        }
        let mut nodes = HashSet::new();
        collect_subtree_nodes(dom, root, &mut nodes);
        // T2: final positioning calls this once per positioned box. A document
        // whose positioned boxes carry no text — the L0b shape, and most
        // application chrome — must not pay a corpus scan per box, so the
        // subtree is asked first whether it owns any retained text at all.
        let owns_text = nodes.iter().any(|node| {
            self.source_groups.contains_key(node)
                || self.cluster_sources.contains(node)
                || self.inline_fragments.contains_key(node)
                || self.inline_line_keys.contains_key(node)
                || self.line_bounds.contains_key(node)
        });
        if !owns_text {
            return;
        }
        for group in &mut self.prepared_groups {
            for prepared in group {
                if nodes.contains(&prepared.source) {
                    prepared.line_y += offset.1;
                    if let Some(rotation) = &mut prepared.rotation {
                        rotation.transform.m41 += offset.0;
                        rotation.transform.m42 += offset.1;
                    } else {
                        prepared.glyph_origin.0 += f64::from(offset.0);
                        prepared.glyph_origin.1 += f64::from(offset.1);
                        let bounds = &mut prepared.run.placement.bounds;
                        bounds.min.x += offset.0;
                        bounds.max.x += offset.0;
                        bounds.min.y += offset.1;
                        bounds.max.y += offset.1;
                    }
                }
            }
        }
        // The keyed planes are walked by subtree node, not by corpus entry.
        for node in &nodes {
            if let Some(bounds) = self.line_bounds.get_mut(node) {
                translate_fragment(bounds, offset);
            }
            if let Some(fragments) = self.inline_fragments.get_mut(node) {
                for fragment in fragments {
                    translate_fragment(fragment, offset);
                }
            }
            if let Some(lines) = self.inline_line_keys.get_mut(node) {
                for line in lines {
                    *line += offset.1;
                }
            }
        }
        for cluster in &mut self.text_clusters {
            if nodes.contains(&cluster.source) {
                translate_fragment(&mut cluster.fragment, offset);
            }
        }
    }

    /// Whether a retained DOM subtree owns shaped text commands.
    ///
    /// A geometry-only leaf resize cannot reuse these commands because a new
    /// inline size may change wrapping and glyph placement. Pure translation
    /// remains safe and is handled by [`Self::translate_subtree`].
    pub(crate) fn subtree_has_prepared_text<D>(&self, dom: &D, root: Id) -> bool
    where
        D: LayoutDom<NodeId = Id>,
    {
        let mut nodes = HashSet::new();
        collect_subtree_nodes(dom, root, &mut nodes);
        if !nodes
            .iter()
            .any(|node| self.source_groups.contains_key(node))
        {
            return false;
        }
        self.prepared_groups
            .iter()
            .flatten()
            .any(|prepared| nodes.contains(&prepared.source))
    }

    pub(crate) fn inline_fragments(&self, source: Id) -> Option<&[Fragment]> {
        self.inline_fragments.get(&source).map(Vec::as_slice)
    }

    pub(crate) fn line_bounds(&self, owner: Id) -> Option<Fragment> {
        self.line_bounds.get(&owner).copied()
    }

    fn record_line_bounds(&mut self, owner: Id, bounds: Fragment) {
        self.line_bounds
            .entry(owner)
            .and_modify(|previous| {
                let right = (previous.x + previous.width).max(bounds.x + bounds.width);
                let bottom = (previous.y + previous.height).max(bounds.y + bounds.height);
                previous.x = previous.x.min(bounds.x);
                previous.y = previous.y.min(bounds.y);
                previous.width = right - previous.x;
                previous.height = bottom - previous.y;
            })
            .or_insert(bounds);
    }

    /// `source`'s recorded inline boxes, to put back with
    /// [`Self::restore_inline_boxes`].
    pub(crate) fn inline_boxes(&self, source: Id) -> InlineBoxes {
        InlineBoxes {
            fragments: self.inline_fragments.get(&source).cloned(),
            line_keys: self.inline_line_keys.get(&source).cloned(),
        }
    }

    /// Put back the inline boxes [`Self::inline_boxes`] read for `source`.
    pub(crate) fn restore_inline_boxes(&mut self, source: Id, boxes: InlineBoxes) {
        restore(&mut self.inline_fragments, source, boxes.fragments);
        restore(&mut self.inline_line_keys, source, boxes.line_keys);
    }

    pub(crate) fn first_inline_line(&self, source: Id) -> Option<f32> {
        self.inline_line_keys
            .get(&source)
            .and_then(|lines| lines.first().copied())
    }

    #[cfg(test)]
    pub(crate) fn text_order(&self) -> &[Id] {
        &self.text_order
    }

    fn record_inline_fragment(&mut self, source: Id, fragment: Fragment, line_y: f32) {
        let fragments = self.inline_fragments.entry(source).or_default();
        let line_keys = self.inline_line_keys.entry(source).or_default();
        if let Some(previous) = fragments.last_mut()
            && line_keys
                .last()
                .is_some_and(|previous_line| (previous_line - line_y).abs() <= 0.5)
            && fragment.x <= previous.x + previous.width + 0.5
        {
            let right = (previous.x + previous.width).max(fragment.x + fragment.width);
            let bottom = (previous.y + previous.height).max(fragment.y + fragment.height);
            previous.x = previous.x.min(fragment.x);
            previous.width = right - previous.x;
            previous.y = previous.y.min(fragment.y);
            previous.height = bottom - previous.y;
            return;
        }
        fragments.push(fragment);
        line_keys.push(line_y);
    }

    fn record_text_group(&mut self, sources: Vec<(Id, String)>) {
        if sources.is_empty() {
            return;
        }
        let group = self.next_text_group;
        self.next_text_group = self.next_text_group.saturating_add(1);
        for (source, text) in sources {
            if self.text_values.contains_key(&source) {
                continue;
            }
            self.text_order.push(source);
            self.text_values.insert(source, text);
            self.text_groups.insert(source, group);
        }
    }

    fn record_text_cluster(
        &mut self,
        source: Id,
        range: Range<usize>,
        fragment: Fragment,
        rtl: bool,
    ) {
        self.cluster_sources.insert(source);
        self.text_clusters.push(RetainedTextCluster {
            source,
            range,
            fragment,
            rtl,
        });
    }

    pub(crate) fn text_position_at_point<F>(
        &self,
        x: f32,
        y: f32,
        mut transform: F,
    ) -> Option<(Id, usize)>
    where
        F: FnMut(Id, Fragment) -> TextRect,
    {
        let mut closest = None::<(f32, &RetainedTextCluster<Id>, TextRect)>;
        for cluster in &self.text_clusters {
            let rect = transform(cluster.source, cluster.fragment);
            if rect.height <= 0.0 || y < rect.y || y >= rect.y + rect.height {
                continue;
            }
            let distance = if x < rect.x {
                rect.x - x
            } else if x > rect.x + rect.width {
                x - (rect.x + rect.width)
            } else {
                0.0
            };
            if closest.as_ref().is_none_or(|(best, _, _)| distance < *best) {
                closest = Some((distance, cluster, rect));
            }
        }
        let (_, cluster, rect) = closest?;
        let leading = x <= rect.x + rect.width * 0.5;
        let offset = match (cluster.rtl, leading) {
            (false, true) | (true, false) => cluster.range.start,
            (false, false) | (true, true) => cluster.range.end,
        };
        let offset = self
            .password_offsets
            .get(&cluster.source)
            .map_or(offset, |offsets| offsets.source_offset(offset));
        Some((cluster.source, offset))
    }

    pub(crate) fn find_text_range(&self, needle: &str) -> Option<TextRange<Id>> {
        let needle = needle.to_ascii_lowercase();
        if needle.is_empty() {
            return None;
        }
        self.text_order.iter().find_map(|source| {
            let text = self.text_values.get(source)?;
            let start = text.to_ascii_lowercase().find(&needle)?;
            Some(TextRange {
                anchor_node: *source,
                anchor_offset: self.source_offset(*source, start),
                focus_node: *source,
                focus_offset: self.source_offset(*source, start + needle.len()),
            })
        })
    }

    /// Resolve a parsed URL Text Directive against the retained logical text.
    ///
    /// Text sources in one retained inline group stay contiguous. A group
    /// boundary contributes a newline, which lets range ends and context cross
    /// blocks through whitespace without allowing one directive term to bridge
    /// non-whitespace content that Livery never shaped together.
    pub(crate) fn find_text_directive_range(
        &self,
        directive: &TextDirective,
    ) -> Option<TextRange<Id>> {
        let mut logical = String::new();
        let mut segments = Vec::new();
        let mut previous_group = None;
        for source in &self.text_order {
            let text = self.text_values.get(source)?;
            let group = self.text_groups.get(source).copied();
            if !logical.is_empty() && previous_group != group {
                logical.push('\n');
            }
            let start = logical.len();
            logical.push_str(text);
            let end = logical.len();
            if start != end {
                segments.push((start, end, *source));
            }
            previous_group = group;
        }
        if logical.is_empty() {
            return None;
        }

        let whitespace = |character: char| character.is_whitespace();
        let has_prefix = |start: usize| {
            directive.prefix.as_ref().is_none_or(|prefix| {
                logical[..start]
                    .trim_end_matches(whitespace)
                    .ends_with(prefix)
            })
        };
        let has_suffix = |end: usize| {
            directive.suffix.as_ref().is_none_or(|suffix| {
                logical[end..]
                    .trim_start_matches(whitespace)
                    .starts_with(suffix)
            })
        };

        let mut search_start = 0;
        while search_start < logical.len() {
            let relative = logical[search_start..].find(&directive.start)?;
            let range_start = search_start + relative;
            let after_start = range_start + directive.start.len();
            if has_prefix(range_start) {
                let range_end = match directive.end.as_deref() {
                    Some(end_term) => {
                        let mut end_search_start = after_start;
                        let mut found = None;
                        while end_search_start < logical.len() {
                            let Some(relative_end) = logical[end_search_start..].find(end_term)
                            else {
                                break;
                            };
                            let end_start = end_search_start + relative_end;
                            let end = end_start + end_term.len();
                            if has_suffix(end) {
                                found = Some(end);
                                break;
                            }
                            end_search_start = next_char_boundary(&logical, end_start);
                        }
                        found
                    },
                    None => has_suffix(after_start).then_some(after_start),
                };
                if let Some(range_end) = range_end
                    && let (Some(anchor), Some(focus)) = (
                        position_in_segment(&segments, range_start, false),
                        position_in_segment(&segments, range_end, true),
                    )
                {
                    return Some(TextRange {
                        anchor_node: anchor.0,
                        anchor_offset: self.source_offset(anchor.0, anchor.1),
                        focus_node: focus.0,
                        focus_offset: self.source_offset(focus.0, focus.1),
                    });
                }
            }
            search_start = next_char_boundary(&logical, range_start);
        }
        None
    }

    fn source_offset(&self, source: Id, display: usize) -> usize {
        self.password_offsets
            .get(&source)
            .map_or(display, |offsets| offsets.source_offset(display))
    }

    pub(crate) fn caret_rect<F>(
        &self,
        source: Id,
        offset: usize,
        mut transform: F,
    ) -> Option<TextRect>
    where
        F: FnMut(Id, Fragment) -> TextRect,
    {
        let offset = self
            .password_offsets
            .get(&source)
            .map_or(offset, |offsets| offsets.display_offset(offset, false));
        let cluster = self
            .text_clusters
            .iter()
            .filter(|cluster| cluster.source == source)
            // Distance from the offset to the cluster, zero when inside it.
            .min_by_key(|cluster| {
                cluster
                    .range
                    .start
                    .saturating_sub(offset)
                    .max(offset.saturating_sub(cluster.range.end))
            })?;
        let rect = transform(source, cluster.fragment);
        let length = cluster.range.end.saturating_sub(cluster.range.start);
        let fraction = if length == 0 {
            0.0
        } else {
            (offset.clamp(cluster.range.start, cluster.range.end) - cluster.range.start) as f32
                / length as f32
        };
        let fraction = if cluster.rtl {
            1.0 - fraction
        } else {
            fraction
        };
        Some(TextRect {
            x: rect.x + rect.width * fraction,
            y: rect.y,
            width: 1.0,
            height: rect.height,
        })
    }

    pub(crate) fn text_selection<F>(
        &self,
        range: TextRange<Id>,
        mut transform: F,
    ) -> Option<TextSelection<Id>>
    where
        F: FnMut(Id, Fragment) -> TextRect,
    {
        let anchor_index = self
            .text_order
            .iter()
            .position(|source| *source == range.anchor_node)?;
        let focus_index = self
            .text_order
            .iter()
            .position(|source| *source == range.focus_node)?;
        let ((start_index, start_offset), (end_index, end_offset)) = if anchor_index < focus_index
            || (anchor_index == focus_index && range.anchor_offset <= range.focus_offset)
        {
            (
                (anchor_index, range.anchor_offset),
                (focus_index, range.focus_offset),
            )
        } else {
            (
                (focus_index, range.focus_offset),
                (anchor_index, range.anchor_offset),
            )
        };
        if start_index == end_index && start_offset == end_offset {
            return None;
        }

        let ordered = TextRange {
            anchor_node: self.text_order[start_index],
            anchor_offset: start_offset,
            focus_node: self.text_order[end_index],
            focus_offset: end_offset,
        };
        let mut selected = Vec::new();
        let mut text = String::new();
        let mut previous_group = None;
        for index in start_index..=end_index {
            let source = self.text_order[index];
            let value = self.text_values.get(&source)?;
            let start = if index == start_index {
                self.password_offsets
                    .get(&source)
                    .map_or(start_offset, |offsets| {
                        offsets.display_offset(start_offset, false)
                    })
                    .min(value.len())
            } else {
                0
            };
            let end = if index == end_index {
                self.password_offsets
                    .get(&source)
                    .map_or(end_offset, |offsets| {
                        offsets.display_offset(end_offset, true)
                    })
                    .min(value.len())
            } else {
                value.len()
            };
            if start >= end {
                continue;
            }
            if let Some(slice) = value.get(start..end) {
                let group = self.text_groups.get(&source).copied();
                if !text.is_empty() && previous_group != group {
                    text.push('\n');
                }
                text.push_str(slice);
                previous_group = group;
                selected.push((source, start, end));
            }
        }
        if text.is_empty() {
            return None;
        }

        let mut rects = Vec::new();
        for cluster in &self.text_clusters {
            let Some((_, start, end)) = selected
                .iter()
                .find(|(source, _, _)| *source == cluster.source)
            else {
                continue;
            };
            let start = (*start).max(cluster.range.start);
            let end = (*end).min(cluster.range.end);
            if start >= end {
                continue;
            }
            let mut rect = transform(cluster.source, cluster.fragment);
            let length = cluster.range.end.saturating_sub(cluster.range.start);
            if length > 0 {
                let start_fraction = (start - cluster.range.start) as f32 / length as f32;
                let end_fraction = (end - cluster.range.start) as f32 / length as f32;
                let (left, right) = if cluster.rtl {
                    (1.0 - end_fraction, 1.0 - start_fraction)
                } else {
                    (start_fraction, end_fraction)
                };
                rect.x += rect.width * left;
                rect.width *= right - left;
            }
            if rect.width > 0.0 && rect.height > 0.0 {
                rects.push(rect);
            }
        }
        rects.sort_by(|left, right| {
            left.y
                .total_cmp(&right.y)
                .then_with(|| left.x.total_cmp(&right.x))
        });
        let mut merged = Vec::<TextRect>::new();
        for rect in rects {
            if let Some(previous) = merged.last_mut()
                && (previous.y - rect.y).abs() <= 0.5
                && (previous.height - rect.height).abs() <= 0.5
                && rect.x <= previous.x + previous.width + 0.5
            {
                let right = (previous.x + previous.width).max(rect.x + rect.width);
                previous.x = previous.x.min(rect.x);
                previous.width = right - previous.x;
                continue;
            }
            merged.push(rect);
        }
        if merged.is_empty() {
            return None;
        }
        Some(TextSelection {
            range: ordered,
            source_nodes: selected.iter().map(|(source, _, _)| *source).collect(),
            rects: merged,
            text,
        })
    }
}

fn next_char_boundary(text: &str, index: usize) -> usize {
    index
        .checked_add(text[index..].chars().next().map_or(1, char::len_utf8))
        .unwrap_or(text.len())
        .min(text.len())
}

fn position_in_segment<Id: Copy>(
    segments: &[(usize, usize, Id)],
    position: usize,
    is_end: bool,
) -> Option<(Id, usize)> {
    segments.iter().find_map(|(start, end, source)| {
        let contains = if is_end {
            *start < position && position <= *end
        } else {
            *start <= position && position < *end
        };
        contains.then_some((*source, position - *start))
    })
}

#[derive(Clone, Debug)]
struct PreparedCommand<Id> {
    source: Id,
    owners: Vec<Id>,
    /// The line key the run sits on, in the same coordinates as
    /// `inline_line_keys`, so paint can hold a run back until a decoration
    /// that begins on its line has been emitted.
    line_y: f32,
    rotation: Option<TransformSpec>,
    // Keep shaped glyph coordinates local. Positioning a subtree moves the run
    // origin; adding it to every glyph earlier would round twice.
    glyph_origin: (f64, f64),
    run: TextRunItem,
}

impl<Id> PreparedCommand<Id> {
    fn emit(self, commands: &mut Vec<PaintCmd>) {
        if let Some(rotation) = self.rotation {
            commands.push(PaintCmd::PushTransform(rotation));
            commands.push(PaintCmd::DrawText(self.run));
            commands.push(PaintCmd::PopTransform);
        } else {
            commands.push(draw_glyphs_at(self.run, self.glyph_origin));
        }
    }
}

/// Inline decorations that begin on a later line than their group's first
/// line, which paint at their source-order walk rather than in the prepass.
/// Text on or after such a line must not drain before that walk, or the
/// decoration's background would cover it.
#[derive(Clone, Debug)]
struct DeferredDecorations<Id> {
    groups: HashSet<usize>,
    pending: Vec<(Id, f32)>,
}

#[derive(Clone, Debug)]
struct RetainedTextCluster<Id> {
    source: Id,
    range: Range<usize>,
    fragment: Fragment,
    rtl: bool,
}

#[derive(Clone)]
struct SourceSpan<Id> {
    first_letter: bool,
    selectable: bool,
    source: Option<Id>,
    owners: Vec<Id>,
    style: ComputedValues,
    range: Range<usize>,
}

// A styled letter splits a source span without splitting the live text node.
fn source_start<Id: Copy + Eq>(spans: &[SourceSpan<Id>], index: usize, source: Id) -> usize {
    let mut start = spans[index].range.start;
    for span in spans[..index].iter().rev() {
        if span.source != Some(source) || span.range.end != start {
            break;
        }
        start = span.range.start;
    }
    start
}

fn append_generated_marker<Id>(
    text: &mut String,
    spans: &mut Vec<SourceSpan<Id>>,
    source: Id,
    owners: &[Id],
    style: &ComputedValues,
    marker: &str,
) where
    Id: Copy,
{
    let isolate = style.list_style_position == ListStylePosition::Inside
        && style.list_style_type == ListStyleType::Decimal
        && style.direction == Direction::Rtl
        && !style.writing_mode.is_vertical();
    if isolate {
        append_generated_marker_control(text, spans, owners, style, '\u{2067}');
    }

    let start = text.len();
    text.push_str(marker);
    if text.len() != start {
        spans.push(SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(source),
            owners: owners.to_vec(),
            style: style.clone(),
            range: start..text.len(),
        });
    }

    if isolate {
        append_generated_marker_control(text, spans, owners, style, '\u{2069}');
    }
}

fn append_generated_marker_control<Id>(
    text: &mut String,
    spans: &mut Vec<SourceSpan<Id>>,
    owners: &[Id],
    style: &ComputedValues,
    control: char,
) where
    Id: Copy,
{
    let start = text.len();
    text.push(control);
    spans.push(SourceSpan {
        first_letter: false,
        selectable: true,
        source: None,
        owners: owners.to_vec(),
        style: style.clone(),
        range: start..text.len(),
    });
}

#[derive(Clone)]
struct TextSource<Id> {
    source: Id,
    range: Range<usize>,
}

pub(crate) struct InlineAtom<Id> {
    source: Id,
    owners: Vec<Id>,
    index: usize,
    fragment: Fragment,
    line_width: f32,
    line_box_height: f32,
    /// First baseline from this atom's margin-box block-start. Non-table
    /// atomic boxes keep their prior block-end fallback here.
    baseline: f32,
    margin_left: f32,
    margin_top: f32,
    edge: bool,
    paint: bool,
    marker: bool,
    /// An empty inline element standing in for its own box on the line; its
    /// extent comes from its font, not from `line_box_height`.
    empty_line: bool,
    vertical_align: VerticalAlign,
    font_size: f32,
    line_height: f32,
}

/// What shaping one inline formatting context produced.
struct Shaped<Id> {
    items: Vec<ShapedItem<Id>>,
    #[cfg(test)]
    break_stream: LogicalBreakStream<Id>,
    #[cfg(test)]
    finite_break_flags: Vec<(Range<usize>, bool, bool)>,
    /// The block extent of the line boxes that end in a preserved newline or
    /// forced break. Such a line box may hold no item, yet CSS 2.1 section
    /// 9.4.2 gives it height; an empty line after a trailing break has none.
    break_lines: Option<(f32, f32)>,
    column_lines: Vec<(f32, f32)>,
    /// The first and last baselines of the line boxes that hold anything,
    /// a line of atoms alone or of a forced break alone included.
    baselines: Option<(f32, f32)>,
    positioned_anchors: Vec<(Id, Fragment)>,
    content_inline_extent: f32,
}

/// Test-only view of a paragraph before Parley's finite-width breaker
/// selects lines. Byte ranges refer to the exact transformed/collapsed input
/// passed to Parley; `span_range` is local to its transformed source span.
#[derive(Clone, Debug)]
#[allow(dead_code, reason = "test-only prospective break diagnostics")]
#[cfg(test)]
struct LogicalBreakStream<Id> {
    paragraph_text: String,
    items: Vec<LogicalBreakItem<Id>>,
    candidate_offsets: Vec<usize>,
    emergency_candidate_offsets: Vec<usize>,
    atomic_opportunities: Vec<AtomicOpportunity>,
    emergency_atomic_opportunities: Vec<AtomicOpportunity>,
    selected_breaks: Vec<SelectedBreak>,
}

#[cfg(test)]
impl<Id> LogicalBreakStream<Id> {
    #[cfg(test)]
    fn selected_breaks_are_permitted(&self) -> bool {
        self.selected_breaks
            .iter()
            .all(|selected| match selected.location {
                SelectedBreakLocation::Text => match selected.kind {
                    SelectedBreakKind::Regular => {
                        self.candidate_offsets.contains(&selected.byte_index)
                    },
                    SelectedBreakKind::Emergency => self
                        .emergency_candidate_offsets
                        .contains(&selected.byte_index),
                },
                SelectedBreakLocation::BeforeInline(insertion_order) => {
                    let opportunity = AtomicOpportunity {
                        byte_index: selected.byte_index,
                        insertion_order,
                        side: AtomicOpportunitySide::Before,
                        kind: selected.kind,
                    };
                    self.atomic_opportunities.contains(&opportunity)
                        || (selected.kind == SelectedBreakKind::Emergency
                            && self.emergency_atomic_opportunities.contains(&opportunity))
                },
                SelectedBreakLocation::AfterInline(insertion_order) => {
                    let opportunity = AtomicOpportunity {
                        byte_index: selected.byte_index,
                        insertion_order,
                        side: AtomicOpportunitySide::After,
                        kind: selected.kind,
                    };
                    self.atomic_opportunities.contains(&opportunity)
                        || (selected.kind == SelectedBreakKind::Emergency
                            && self.emergency_atomic_opportunities.contains(&opportunity))
                },
                SelectedBreakLocation::BetweenInlines { after, before } => {
                    after.is_some_and(|insertion_order| {
                        let opportunity = AtomicOpportunity {
                            byte_index: selected.byte_index,
                            insertion_order,
                            side: AtomicOpportunitySide::After,
                            kind: selected.kind,
                        };
                        self.atomic_opportunities.contains(&opportunity)
                            || (selected.kind == SelectedBreakKind::Emergency
                                && self.emergency_atomic_opportunities.contains(&opportunity))
                    }) || before.is_some_and(|insertion_order| {
                        let opportunity = AtomicOpportunity {
                            byte_index: selected.byte_index,
                            insertion_order,
                            side: AtomicOpportunitySide::Before,
                            kind: selected.kind,
                        };
                        self.atomic_opportunities.contains(&opportunity)
                            || (selected.kind == SelectedBreakKind::Emergency
                                && self.emergency_atomic_opportunities.contains(&opportunity))
                    })
                },
            })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg(test)]
struct SelectedBreak {
    byte_index: usize,
    kind: SelectedBreakKind,
    location: SelectedBreakLocation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg(test)]
enum SelectedBreakKind {
    Regular,
    Emergency,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg(test)]
enum SelectedBreakLocation {
    Text,
    BeforeInline(usize),
    AfterInline(usize),
    BetweenInlines {
        after: Option<usize>,
        before: Option<usize>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(dead_code, reason = "test-only prospective break diagnostics")]
#[cfg(test)]
struct AtomicOpportunity {
    byte_index: usize,
    insertion_order: usize,
    side: AtomicOpportunitySide,
    kind: SelectedBreakKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(dead_code, reason = "test-only prospective break diagnostics")]
#[cfg(test)]
enum AtomicOpportunitySide {
    Before,
    After,
}

#[derive(Clone, Debug)]
#[allow(dead_code, reason = "test-only prospective break diagnostics")]
#[cfg(test)]
enum LogicalBreakItem<Id> {
    Cluster {
        text_range: Range<usize>,
        contains_tab: bool,
        contains_preserved_space: bool,
        hangs_trailing_space: bool,
        font: Option<parley::FontData>,
        font_size: f32,
        normalized_coords: Vec<i16>,
        source_mappings: Vec<SourceSlice<Id>>,
        start_owners: Vec<Id>,
        end_owners: Vec<Id>,
        advance: f32,
        glyphs: Vec<parley::Glyph>,
        soft_break: bool,
        hard_break: bool,
        rtl: bool,
    },
    InlineBox {
        byte_index: usize,
        source: Id,
        owners: Vec<Id>,
        insertion_order: usize,
        advance: f32,
        atomic: bool,
    },
}

#[derive(Clone, Debug)]
#[allow(dead_code, reason = "test-only prospective break diagnostics")]
#[cfg(test)]
struct SourceSlice<Id> {
    text_range: Range<usize>,
    source: Option<Id>,
    span_range: Range<usize>,
    owners: Vec<Id>,
    break_style: BreakStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(test)]
struct BreakStyle {
    white_space_collapse: WhiteSpaceCollapse,
    text_wrap_mode: TextWrapMode,
    line_break: CssLineBreak,
    word_break: CssWordBreak,
    overflow_wrap: CssOverflowWrap,
}

#[cfg(test)]
impl From<&ComputedValues> for BreakStyle {
    fn from(style: &ComputedValues) -> Self {
        Self {
            white_space_collapse: style.white_space_collapse,
            text_wrap_mode: style.text_wrap_mode,
            line_break: style.line_break,
            word_break: style.word_break,
            overflow_wrap: style.overflow_wrap,
        }
    }
}

#[cfg(test)]
fn logical_break_stream<Id>(
    text: &str,
    layout: &parley::Layout<Brush>,
    spans: &[SourceSpan<Id>],
    inline_boxes: &[InlineAtom<Id>],
    inline_styles: &HashMap<Id, ComputedValues>,
    root_style: &ComputedValues,
) -> LogicalBreakStream<Id>
where
    Id: Copy + Eq + Hash,
{
    use std::collections::BTreeSet;

    let mut items = Vec::new();
    for line in layout.lines() {
        for run in line.runs() {
            // `Run::clusters()` is logical order. Do not use positioned
            // GlyphRuns here: visual runs may split a logical run by style.
            for cluster in run.clusters() {
                let text_range = cluster.text_range();
                let source_mappings = spans
                    .iter()
                    .filter_map(|span| {
                        let start = text_range.start.max(span.range.start);
                        let end = text_range.end.min(span.range.end);
                        (start < end).then(|| SourceSlice {
                            text_range: start..end,
                            source: span.source,
                            span_range: (start - span.range.start)..(end - span.range.start),
                            owners: span.owners.clone(),
                            break_style: BreakStyle::from(&span.style),
                        })
                    })
                    .collect::<Vec<_>>();
                let cluster_text = text.get(text_range.clone()).unwrap_or_default();
                let contains_preserved_space = cluster_text.contains(' ')
                    && (source_mappings.iter().any(|mapping| {
                        matches!(
                            mapping.break_style.white_space_collapse,
                            WhiteSpaceCollapse::Preserve
                                | WhiteSpaceCollapse::PreserveSpaces
                                | WhiteSpaceCollapse::BreakSpaces
                        )
                    }) || (source_mappings.is_empty()
                        && matches!(
                            root_style.white_space_collapse,
                            WhiteSpaceCollapse::Preserve
                                | WhiteSpaceCollapse::PreserveSpaces
                                | WhiteSpaceCollapse::BreakSpaces
                        )));
                let hangs_trailing_space = cluster_text.ends_with(' ')
                    && (source_mappings.iter().any(|mapping| {
                        mapping.break_style.white_space_collapse == WhiteSpaceCollapse::Preserve
                            && mapping.break_style.text_wrap_mode == TextWrapMode::Wrap
                    }) || (source_mappings.is_empty()
                        && root_style.white_space_collapse == WhiteSpaceCollapse::Preserve
                        && root_style.text_wrap_mode == TextWrapMode::Wrap));
                let start_owners = source_mappings
                    .iter()
                    .find(|mapping| mapping.text_range.contains(&text_range.start))
                    .map_or_else(Vec::new, |mapping| mapping.owners.clone());
                let end_owners = source_mappings
                    .iter()
                    .rev()
                    .find(|mapping| {
                        mapping
                            .text_range
                            .contains(&text_range.end.saturating_sub(1))
                    })
                    .map_or_else(Vec::new, |mapping| mapping.owners.clone());
                items.push(LogicalBreakItem::Cluster {
                    text_range,
                    contains_tab: cluster_text.contains('\t'),
                    contains_preserved_space,
                    hangs_trailing_space,
                    font: Some(run.font().clone()),
                    font_size: run.font_size(),
                    normalized_coords: run.normalized_coords().to_vec(),
                    source_mappings,
                    start_owners,
                    end_owners,
                    advance: cluster.advance(),
                    glyphs: cluster.glyphs().collect(),
                    soft_break: cluster.is_soft_line_break(),
                    hard_break: cluster.is_hard_line_break(),
                    rtl: cluster.is_rtl(),
                });
            }
        }
    }
    for (insertion_order, atom) in inline_boxes.iter().enumerate() {
        if atom.marker {
            continue;
        }
        items.push(LogicalBreakItem::InlineBox {
            byte_index: atom.index,
            source: atom.source,
            owners: atom.owners.clone(),
            insertion_order,
            advance: atom.line_width,
            atomic: !atom.edge && !atom.empty_line,
        });
    }
    items.sort_by_key(|item| match item {
        // An atom inserted at this byte offset precedes the following text
        // cluster. Text ending at the offset already sorts before the atom.
        LogicalBreakItem::Cluster { text_range, .. } => (text_range.start, usize::MAX),
        LogicalBreakItem::InlineBox {
            byte_index,
            insertion_order,
            ..
        } => (*byte_index, insertion_order.saturating_add(1)),
    });

    // ICU4X returns UTF-8 byte offsets. Keep ordinary and emergency
    // opportunities distinct so a later breaker can exhaust ordinary
    // opportunities before considering overflow-wrap opportunities.
    let atomic_text = inline_marker_text(text, inline_boxes);
    let mut style_pairs = vec![(
        root_style.line_break,
        root_style.word_break,
        root_style.overflow_wrap,
    )];
    for style in spans
        .iter()
        .map(|span| &span.style)
        .chain(inline_styles.values())
    {
        let options = (style.line_break, style.word_break, style.overflow_wrap);
        if !style_pairs.contains(&options) {
            style_pairs.push(options);
        }
    }
    let styled_candidates = style_pairs
        .iter()
        .map(|(line_break, word_break, overflow_wrap)| {
            (
                *line_break,
                *word_break,
                *overflow_wrap,
                icu_line_candidates(&atomic_text, *line_break, *word_break, *overflow_wrap),
            )
        })
        .collect::<Vec<_>>();
    let cluster_edges = items
        .iter()
        .filter_map(|item| match item {
            LogicalBreakItem::Cluster { text_range, .. } => {
                Some([text_range.start, text_range.end])
            },
            LogicalBreakItem::InlineBox { .. } => None,
        })
        .flatten()
        .collect::<BTreeSet<_>>();
    let atomic_indices = inline_boxes
        .iter()
        .filter(|atom| !atom.marker && !atom.edge && !atom.empty_line)
        .map(|atom| atom.index)
        .collect::<BTreeSet<_>>();
    // Multiplicity matters: every atom contributes a marker at the same offset.
    let mut atomic_marker_indices = inline_boxes
        .iter()
        .filter(|atom| !atom.marker && !atom.edge && !atom.empty_line)
        .map(|atom| atom.index)
        .collect::<Vec<_>>();
    atomic_marker_indices.sort_unstable();
    let boundary_index = BoundaryIndex::new(text, &items);
    let mut candidate_offsets = Vec::new();
    let mut emergency_candidate_offsets = Vec::new();
    for offset in cluster_edges.iter().copied() {
        if atomic_indices.contains(&offset) {
            continue;
        }
        let hard_break = is_hard_break_boundary(text, offset);
        let style = boundary_index.style(offset, inline_styles, root_style);
        if !hard_break && style.text_wrap_mode != TextWrapMode::Wrap {
            continue;
        }
        if hard_break {
            candidate_offsets.push(offset);
            continue;
        }
        for (line_break, word_break, overflow_wrap, (normal, emergency)) in &styled_candidates {
            if *line_break != style.line_break
                || *word_break != style.word_break
                || *overflow_wrap != style.overflow_wrap
            {
                continue;
            }
            let marker_shift = atomic_marker_indices.partition_point(|index| *index < offset)
                * '\u{fffc}'.len_utf8();
            let marked_offset = offset + marker_shift;
            if normal.contains(&marked_offset) || preserved_space_opportunity(text, offset, style) {
                candidate_offsets.push(offset);
            }
            if emergency.contains(&marked_offset) {
                emergency_candidate_offsets.push(offset);
            }
        }
    }
    candidate_offsets.sort_unstable();
    candidate_offsets.dedup();
    emergency_candidate_offsets.sort_unstable();
    emergency_candidate_offsets.dedup();
    let mut atomic_opportunities = Vec::new();
    let mut emergency_atomic_opportunities = Vec::new();
    for (insertion_order, atom) in inline_boxes
        .iter()
        .enumerate()
        .filter(|(_, atom)| !atom.marker && !atom.edge && !atom.empty_line)
    {
        for (side, before) in [
            (AtomicOpportunitySide::Before, true),
            (AtomicOpportunitySide::After, false),
        ] {
            if let Some(kind) = atomic_side_opportunity(
                text,
                atom,
                insertion_order,
                before,
                &items,
                inline_styles,
                root_style,
            ) {
                let opportunity = AtomicOpportunity {
                    byte_index: atom.index,
                    insertion_order,
                    side,
                    kind,
                };
                match kind {
                    SelectedBreakKind::Regular => atomic_opportunities.push(opportunity),
                    SelectedBreakKind::Emergency => {
                        emergency_atomic_opportunities.push(opportunity)
                    },
                }
            }
        }
    }
    LogicalBreakStream {
        paragraph_text: text.to_owned(),
        items,
        candidate_offsets,
        emergency_candidate_offsets,
        atomic_opportunities,
        emergency_atomic_opportunities,
        selected_breaks: Vec::new(),
    }
}

#[cfg(test)]
fn positioned_atom_orders(line: parley::Line<'_, Brush>) -> Vec<usize> {
    line.items()
        .filter_map(|item| match item {
            parley::PositionedLayoutItem::InlineBox(inline_box) => {
                usize::try_from(inline_box.id).ok()
            },
            parley::PositionedLayoutItem::GlyphRun(_) => None,
        })
        .collect()
}

#[cfg(test)]
fn selected_break_position<Id>(
    range: Range<usize>,
    kind: SelectedBreakKind,
    line_atoms: &[usize],
    next_atoms: &[usize],
    items: &[LogicalBreakItem<Id>],
) -> Option<SelectedBreak> {
    let offset = range.end;
    let mut atoms_at_offset = items
        .iter()
        .filter_map(|item| match item {
            LogicalBreakItem::InlineBox {
                byte_index,
                insertion_order,
                atomic: true,
                ..
            } if *byte_index == offset => Some(*insertion_order),
            LogicalBreakItem::Cluster { .. } | LogicalBreakItem::InlineBox { .. } => None,
        })
        .collect::<Vec<_>>();
    atoms_at_offset.sort_unstable();
    let after = atoms_at_offset
        .iter()
        .rev()
        .find(|order| line_atoms.contains(order))
        .copied();
    let before = atoms_at_offset
        .iter()
        .find(|order| next_atoms.contains(order))
        .copied();
    let location = match (after, before) {
        (Some(after), Some(before)) => SelectedBreakLocation::BetweenInlines {
            after: Some(after),
            before: Some(before),
        },
        (Some(after), None) => SelectedBreakLocation::AfterInline(after),
        (None, Some(before)) => SelectedBreakLocation::BeforeInline(before),
        (None, None) => SelectedBreakLocation::Text,
    };
    Some(SelectedBreak {
        byte_index: offset,
        kind,
        location,
    })
}

#[cfg(test)]
fn adjacent_character(text: &str, offset: usize, before: bool) -> Option<char> {
    let adjacent = if before {
        text.get(..offset)
            .and_then(|prefix| prefix.chars().next_back())
    } else {
        text.get(offset..).and_then(|suffix| suffix.chars().next())
    };
    adjacent
}

#[cfg(test)]
fn atomic_side_opportunity<Id: Copy + Eq + Hash>(
    text: &str,
    atom: &InlineAtom<Id>,
    insertion_order: usize,
    before: bool,
    items: &[LogicalBreakItem<Id>],
    inline_styles: &HashMap<Id, ComputedValues>,
    root_style: &ComputedValues,
) -> Option<SelectedBreakKind> {
    let style = atom_side_style(
        atom,
        insertion_order,
        items,
        inline_styles,
        root_style,
        before,
    );
    if style.text_wrap_mode != TextWrapMode::Wrap {
        return None;
    }
    // `line-break: anywhere` explicitly overrides the GL/WJ/ZWJ blockers for
    // atomic-inline opportunities, after the owning style and nowrap gate.
    if style.line_break == CssLineBreak::Anywhere {
        return Some(SelectedBreakKind::Regular);
    }
    let adjacent = atom_side_text_neighbor(text, atom, insertion_order, items, before);
    // CSS Text's atomic-inline rule creates both sides even where the normal
    // UAX #14 pair would suppress a break. Glue, WJ, and ZWJ remain blockers;
    // NBSP keeps the explicitly required CSS compatibility exception.
    let blocked = adjacent.is_some_and(|character| {
        if character == '\u{00a0}' {
            return false;
        }
        matches!(
            CodePointMapData::<LineBreak>::new().get(character),
            LineBreak::Glue | LineBreak::WordJoiner | LineBreak::ZWJ
        )
    });
    if !blocked {
        Some(SelectedBreakKind::Regular)
    } else if style.overflow_wrap != CssOverflowWrap::Normal
        || style.word_break == CssWordBreak::BreakWord
    {
        Some(SelectedBreakKind::Emergency)
    } else {
        None
    }
}

#[cfg(test)]
fn atom_side_text_neighbor<Id>(
    text: &str,
    atom: &InlineAtom<Id>,
    insertion_order: usize,
    items: &[LogicalBreakItem<Id>],
    before: bool,
) -> Option<char> {
    let position = items.iter().position(|item| {
        matches!(
            item,
            LogicalBreakItem::InlineBox {
                insertion_order: order,
                ..
            } if *order == insertion_order
        )
    })?;
    let neighbor = if before {
        items[..position]
            .iter()
            .rev()
            .find(|item| is_logical_neighbor(item))
    } else {
        items[position + 1..]
            .iter()
            .find(|item| is_logical_neighbor(item))
    }?;
    match neighbor {
        LogicalBreakItem::Cluster { .. } => adjacent_character(text, atom.index, before),
        LogicalBreakItem::InlineBox { .. } => None,
    }
}

#[cfg(test)]
fn inline_marker_text<Id>(text: &str, inline_boxes: &[InlineAtom<Id>]) -> String {
    let mut atoms = inline_boxes
        .iter()
        .enumerate()
        .filter(|(_, atom)| !atom.marker && !atom.edge && !atom.empty_line)
        .collect::<Vec<_>>();
    atoms.sort_by_key(|(order, atom)| (atom.index, *order));

    let mut marked = String::with_capacity(text.len() + atoms.len() * '\u{fffc}'.len_utf8());
    let mut text_offset = 0;
    for (_insertion_order, atom) in atoms {
        if atom.index > text_offset {
            if let Some(slice) = text.get(text_offset..atom.index) {
                marked.push_str(slice);
            }
            text_offset = atom.index;
        }
        marked.push('\u{fffc}');
    }
    if let Some(tail) = text.get(text_offset..) {
        marked.push_str(tail);
    }
    marked
}

#[cfg(test)]
fn is_hard_break_boundary(text: &str, offset: usize) -> bool {
    text.get(..offset)
        .and_then(|prefix| prefix.chars().next_back())
        .is_some_and(|character| {
            matches!(
                character,
                '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}'
            )
        })
}

#[cfg(test)]
fn preserved_space_opportunity(text: &str, offset: usize, style: BreakStyle) -> bool {
    if style.white_space_collapse != WhiteSpaceCollapse::BreakSpaces || offset == 0 {
        return false;
    }
    text.get(..offset)
        .and_then(|prefix| prefix.chars().next_back())
        .is_some_and(|character| matches!(character, ' ' | '\t' | '\u{000c}'))
}

#[cfg(test)]
fn icu_line_candidates(
    text: &str,
    line_break: CssLineBreak,
    word_break: CssWordBreak,
    overflow_wrap: CssOverflowWrap,
) -> (
    std::collections::BTreeSet<usize>,
    std::collections::BTreeSet<usize>,
) {
    use icu_segmenter::options::{LineBreakOptions, LineBreakStrictness, LineBreakWordOption};
    use std::collections::BTreeSet;

    let mut options = LineBreakOptions::default();
    options.strictness = Some(match line_break {
        CssLineBreak::Loose => LineBreakStrictness::Loose,
        CssLineBreak::Strict => LineBreakStrictness::Strict,
        CssLineBreak::Anywhere => LineBreakStrictness::Anywhere,
        CssLineBreak::Auto | CssLineBreak::Normal => LineBreakStrictness::Normal,
    });
    options.word_option = Some(match word_break {
        CssWordBreak::BreakAll => LineBreakWordOption::BreakAll,
        CssWordBreak::KeepAll => LineBreakWordOption::KeepAll,
        CssWordBreak::Normal | CssWordBreak::BreakWord => LineBreakWordOption::Normal,
    });
    let segmenter = LineSegmenter::new_for_non_complex_scripts(options);
    let mut candidates = segmenter.segment_str(text).collect::<BTreeSet<_>>();
    let mut emergency = BTreeSet::new();
    // CSS Text requires a soft opportunity between typographic letter units
    // when the UA cannot perform the lexical analysis needed by the writing
    // system. ICU's non-complex segmenter has no dictionary path for SA runs,
    // so use extended grapheme boundaries between adjacent SA units as that
    // normal (non-emergency) fallback.
    candidates.extend(complex_context_fallback_boundaries(text));
    if line_break == CssLineBreak::Anywhere {
        candidates.extend(icu_segmenter::GraphemeClusterSegmenter::new().segment_str(text));
    }
    if overflow_wrap != CssOverflowWrap::Normal || word_break == CssWordBreak::BreakWord {
        emergency.extend(icu_segmenter::GraphemeClusterSegmenter::new().segment_str(text));
    }
    (candidates, emergency)
}

#[cfg(test)]
fn complex_context_fallback_boundaries(text: &str) -> impl Iterator<Item = usize> + '_ {
    let graphemes = icu_segmenter::GraphemeClusterSegmenter::new()
        .segment_str(text)
        .collect::<Vec<_>>();
    let line_break = CodePointMapData::<LineBreak>::new();
    let general_category = CodePointMapData::<GeneralCategory>::new();
    graphemes
        .windows(3)
        .filter_map(|triple| {
            let (left_start, boundary, right_end) = (triple[0], triple[1], triple[2]);
            let is_sa_letter_unit = |unit: &str| {
                unit.chars()
                    .find(|character| {
                        GeneralCategoryGroup::Letter.contains(general_category.get(*character))
                            || GeneralCategoryGroup::Number
                                .contains(general_category.get(*character))
                    })
                    .is_some_and(|base| line_break.get(base) == LineBreak::ComplexContext)
            };
            (is_sa_letter_unit(&text[left_start..boundary])
                && is_sa_letter_unit(&text[boundary..right_end]))
            .then_some(boundary)
        })
        .collect::<Vec<_>>()
        .into_iter()
}

#[cfg(test)]
fn common_style<'a, Id: Copy + Eq + Hash>(
    left: &[Id],
    right: &[Id],
    inline_styles: &'a HashMap<Id, ComputedValues>,
    root_style: &'a ComputedValues,
) -> &'a ComputedValues {
    left.iter()
        .zip(right)
        .take_while(|(left, right)| left == right)
        .filter_map(|(id, _)| inline_styles.get(id))
        .last()
        .unwrap_or(root_style)
}

/// Lookup tables for CSS boundary ownership, built once per shaped paragraph.
/// Owners are borrowed, not copied per opportunity. Sorting includes the logical
/// item ordinal to preserve the scan's last-equal left / first-equal right rules,
/// including gaps, overlapping ranges and bidi runs. Atoms do not own text edges.
#[cfg(test)]
struct BoundaryIndex<'a, Id> {
    starts: Vec<(usize, usize, &'a [Id])>,
    ends: Vec<(usize, usize, &'a [Id])>,
    disappearing_spaces: HashMap<usize, BreakStyle>,
    #[cfg(test)]
    comparisons: std::cell::Cell<usize>,
}

#[cfg(test)]
impl<'a, Id> BoundaryIndex<'a, Id> {
    fn new(text: &str, items: &'a [LogicalBreakItem<Id>]) -> Self {
        let mut starts = Vec::new();
        let mut ends = Vec::new();
        let mut disappearing_spaces = HashMap::new();
        for (ordinal, item) in items.iter().enumerate() {
            let LogicalBreakItem::Cluster {
                text_range,
                start_owners,
                end_owners,
                source_mappings,
                ..
            } = item
            else {
                continue;
            };
            starts.push((text_range.start, ordinal, start_owners.as_slice()));
            ends.push((text_range.end, ordinal, end_owners.as_slice()));
            for mapping in source_mappings {
                if !matches!(
                    mapping.break_style.white_space_collapse,
                    WhiteSpaceCollapse::Collapse | WhiteSpaceCollapse::PreserveBreaks
                ) {
                    continue;
                }
                // Real source mappings are clipped to their cluster. Inspect
                // only that slice, not all items at every space boundary. ASCII
                // space ends are necessarily valid UTF-8 boundaries. Iteration
                // and first insertion retain the former find_map precedence.
                let start = mapping.text_range.start.min(text.len());
                let end = mapping.text_range.end.min(text.len());
                if let Some(bytes) = text.as_bytes().get(start..end) {
                    for (relative, byte) in bytes.iter().enumerate() {
                        if *byte == b' ' {
                            disappearing_spaces
                                .entry(start + relative + 1)
                                .or_insert(mapping.break_style);
                        }
                    }
                }
            }
        }
        starts.sort_unstable_by_key(|(offset, ordinal, _)| (*offset, *ordinal));
        ends.sort_unstable_by_key(|(offset, ordinal, _)| (*offset, *ordinal));
        Self {
            starts,
            ends,
            disappearing_spaces,
            #[cfg(test)]
            comparisons: std::cell::Cell::new(0),
        }
    }

    fn adjacent_owners(&self, offset: usize, before: bool) -> Option<&'a [Id]> {
        if before {
            self.ends
                .partition_point(|(end, _, _)| {
                    #[cfg(test)]
                    self.comparisons.set(self.comparisons.get() + 1);
                    *end <= offset
                })
                .checked_sub(1)
                .map(|index| self.ends[index].2)
        } else {
            self.starts
                .get(self.starts.partition_point(|(start, _, _)| {
                    #[cfg(test)]
                    self.comparisons.set(self.comparisons.get() + 1);
                    *start < offset
                }))
                .map(|(_, _, owners)| *owners)
        }
    }
}

#[cfg(test)]
impl<Id: Copy + Eq + Hash> BoundaryIndex<'_, Id> {
    fn style(
        &self,
        offset: usize,
        inline_styles: &HashMap<Id, ComputedValues>,
        root_style: &ComputedValues,
    ) -> BreakStyle {
        if let Some(style) = self.disappearing_spaces.get(&offset) {
            return *style;
        }
        match (
            self.adjacent_owners(offset, true),
            self.adjacent_owners(offset, false),
        ) {
            (Some(left), Some(right)) => {
                BreakStyle::from(common_style(left, right, inline_styles, root_style))
            },
            _ => BreakStyle::from(root_style),
        }
    }
}

// Straightforward S1.1 scans remain only as an independent test oracle.
#[cfg(test)]
fn adjacent_cluster_owners<Id: Copy>(
    offset: usize,
    items: &[LogicalBreakItem<Id>],
    before: bool,
) -> Option<&[Id]> {
    let candidate = items.iter().filter_map(|item| match item {
        LogicalBreakItem::Cluster {
            text_range,
            start_owners,
            end_owners,
            ..
        } if if before {
            text_range.end <= offset
        } else {
            text_range.start >= offset
        } =>
        {
            Some((
                text_range.clone(),
                if before {
                    end_owners.as_slice()
                } else {
                    start_owners.as_slice()
                },
            ))
        },
        _ => None,
    });
    if before {
        candidate
            .max_by_key(|(range, _)| range.end)
            .map(|(_, owners)| owners)
    } else {
        candidate
            .min_by_key(|(range, _)| range.start)
            .map(|(_, owners)| owners)
    }
}

#[cfg(test)]
fn logical_item_owners<Id>(item: &LogicalBreakItem<Id>, preceding: bool) -> &[Id] {
    match item {
        LogicalBreakItem::Cluster {
            start_owners,
            end_owners,
            ..
        } => {
            if preceding {
                end_owners
            } else {
                start_owners
            }
        },
        LogicalBreakItem::InlineBox { owners, .. } => owners,
    }
}

#[cfg(test)]
fn is_logical_neighbor<Id>(item: &LogicalBreakItem<Id>) -> bool {
    match item {
        LogicalBreakItem::Cluster { .. } => true,
        LogicalBreakItem::InlineBox { atomic, .. } => *atomic,
    }
}

#[cfg(test)]
fn boundary_allows_wrap<Id: Copy + Eq + Hash>(
    text: &str,
    offset: usize,
    items: &[LogicalBreakItem<Id>],
    inline_styles: &HashMap<Id, ComputedValues>,
    root_style: &ComputedValues,
) -> bool {
    boundary_style(text, offset, items, inline_styles, root_style).text_wrap_mode
        == TextWrapMode::Wrap
}

#[cfg(test)]
fn boundary_style<Id: Copy + Eq + Hash>(
    text: &str,
    offset: usize,
    items: &[LogicalBreakItem<Id>],
    inline_styles: &HashMap<Id, ComputedValues>,
    root_style: &ComputedValues,
) -> BreakStyle {
    if let Some(style) = disappearing_space_owner_style(text, offset, items) {
        return style;
    }
    match (
        adjacent_cluster_owners(offset, items, true),
        adjacent_cluster_owners(offset, items, false),
    ) {
        (Some(left), Some(right)) => {
            BreakStyle::from(common_style(left, right, inline_styles, root_style))
        },
        _ => BreakStyle::from(root_style),
    }
}

#[cfg(test)]
fn disappearing_space_owner_style<Id>(
    text: &str,
    offset: usize,
    items: &[LogicalBreakItem<Id>],
) -> Option<BreakStyle> {
    let preceding_byte = offset.checked_sub(1)?;
    if text
        .get(..offset)
        .and_then(|prefix| prefix.chars().next_back())
        != Some(' ')
    {
        return None;
    }
    items.iter().find_map(|item| match item {
        LogicalBreakItem::Cluster {
            source_mappings, ..
        } => source_mappings.iter().find_map(|mapping| {
            (mapping.text_range.start <= preceding_byte
                && preceding_byte < mapping.text_range.end
                && matches!(
                    mapping.break_style.white_space_collapse,
                    WhiteSpaceCollapse::Collapse | WhiteSpaceCollapse::PreserveBreaks
                ))
            .then_some(mapping.break_style)
        }),
        LogicalBreakItem::InlineBox { .. } => None,
    })
}

#[cfg(test)]
fn atom_side_style<'a, Id: Copy + Eq + Hash>(
    atom: &InlineAtom<Id>,
    insertion_order: usize,
    items: &[LogicalBreakItem<Id>],
    inline_styles: &'a HashMap<Id, ComputedValues>,
    root_style: &'a ComputedValues,
    before: bool,
) -> &'a ComputedValues {
    let atom_position = items.iter().position(|item| {
        matches!(
            item,
            LogicalBreakItem::InlineBox {
                insertion_order: order,
                ..
            } if *order == insertion_order
        )
    });
    let left = atom_position
        .and_then(|position| {
            items[..position]
                .iter()
                .rev()
                .find(|item| is_logical_neighbor(item))
        })
        .map(|item| logical_item_owners(item, true))
        .unwrap_or(&[]);
    let right = atom_position
        .and_then(|position| {
            items[position + 1..]
                .iter()
                .find(|item| is_logical_neighbor(item))
        })
        .map(|item| logical_item_owners(item, false))
        .unwrap_or(&[]);
    if before {
        common_style(left, &atom.owners, inline_styles, root_style)
    } else {
        common_style(&atom.owners, right, inline_styles, root_style)
    }
}

enum ShapedItem<Id> {
    Text(ShapedRun<Id>),
    InlineBox {
        source: Id,
        owners: Vec<Id>,
        fragment: Fragment,
        line_fragment: Fragment,
        edge: bool,
        paint: bool,
        line_y: f32,
    },
    /// An empty inline's zero-width box at its place in the line: geometry
    /// only, never painted and outside the line's bounds.
    Empty {
        source: Id,
        fragment: Fragment,
        line_fragment: Fragment,
        line_y: f32,
    },
}

struct ShapedRun<Id> {
    source: Option<Id>,
    owners: Vec<Id>,
    trailing_content_end: Option<f32>,
    line_y: f32,
    fragment: Fragment,
    line_fragment: Fragment,
    font_instance: FontInstanceKey,
    font_size: f32,
    color: ColorF,
    glyphs: Vec<GlyphInstance>,
    clusters: Vec<ShapedCluster<Id>>,
    /// Glyphs stand upright in vertical text: paint maps each glyph to the
    /// physical axes instead of turning the run with its line.
    upright: bool,
}

/// A positioned inline whose first in-flow content wraps to the next line
/// still owns an empty first fragment at the preceding line's content end.
/// Keep this as retained geometry after line breaking instead of an in-flow
/// Parley atom: an atom would make a preceding collapsible space significant
/// and shift the CSS fragment start.
fn append_positioned_inline_start_markers<Id>(
    items: &mut Vec<ShapedItem<Id>>,
    inline_boxes: &[InlineAtom<Id>],
) where
    Id: Copy + Eq,
{
    for marker in inline_boxes
        .iter()
        .filter(|inline_box| inline_box.marker && !inline_box.empty_line)
    {
        let Some((first_index, first_line)) =
            items
                .iter()
                .enumerate()
                .find_map(|(index, item)| match item {
                    ShapedItem::Text(run) if run.owners.contains(&marker.source) => {
                        Some((index, run.line_y))
                    },
                    ShapedItem::InlineBox {
                        source,
                        owners,
                        line_y,
                        ..
                    } if *source == marker.source || owners.contains(&marker.source) => {
                        Some((index, *line_y))
                    },
                    ShapedItem::Text(_)
                    | ShapedItem::InlineBox { .. }
                    | ShapedItem::Empty { .. } => None,
                })
        else {
            continue;
        };
        let Some(previous_line) = items
            .iter()
            .map(shaped_item_line_y)
            .filter(|line_y| *line_y < first_line - 0.5)
            .max_by(|left, right| left.total_cmp(right))
        else {
            continue;
        };
        let Some(content_end) = items
            .iter()
            .filter(|item| (shaped_item_line_y(item) - previous_line).abs() <= 0.5)
            .map(shaped_item_inline_end)
            .max_by(|left, right| left.total_cmp(right))
        else {
            continue;
        };
        items.insert(
            first_index,
            ShapedItem::InlineBox {
                source: marker.source,
                owners: marker.owners.clone(),
                fragment: Fragment {
                    x: content_end,
                    y: previous_line,
                    ..Fragment::default()
                },
                line_fragment: Fragment {
                    x: content_end,
                    y: previous_line,
                    ..Fragment::default()
                },
                edge: false,
                paint: true,
                line_y: previous_line,
            },
        );
    }
}

fn shaped_item_line_y<Id>(item: &ShapedItem<Id>) -> f32 {
    match item {
        ShapedItem::Text(run) => run.line_y,
        ShapedItem::InlineBox { line_y, .. } | ShapedItem::Empty { line_y, .. } => *line_y,
    }
}

fn shaped_item_inline_end<Id>(item: &ShapedItem<Id>) -> f32 {
    match item {
        ShapedItem::Text(run) => run.trailing_content_end.unwrap_or(run.line_fragment.x),
        ShapedItem::InlineBox { line_fragment, .. } => line_fragment.x + line_fragment.width,
        ShapedItem::Empty { fragment, .. } => fragment.x,
    }
}

/// Where an empty inline at byte `index` sits: its line and the visual x of
/// that offset in Parley's layout, before Livery's line shift. Downstream: the
/// next cluster's leading side, else the previous one's trailing side.
fn empty_inline_position(
    layout: &parley::Layout<Brush>,
    text: &str,
    index: usize,
) -> Option<(usize, f32)> {
    use parley::Cluster;

    let side = |cluster: &Cluster<'_, Brush>, trailing: bool| {
        let offset = cluster.visual_offset()?;
        let end = if trailing ^ cluster.is_rtl() {
            cluster.advance()
        } else {
            0.0
        };
        Some((cluster.path().line_index(), offset + end))
    };
    if let Some(cluster) = Cluster::from_byte_index(layout, index) {
        return side(&cluster, false);
    }
    let previous = index.checked_sub(text.get(..index)?.chars().next_back()?.len_utf8())?;
    let cluster = Cluster::from_byte_index(layout, previous)?;
    if cluster.is_hard_line_break() {
        return None;
    }
    side(&cluster, true)
}

#[derive(Clone)]
struct ShapedCluster<Id> {
    source: Id,
    range: Range<usize>,
    fragment: Fragment,
    rtl: bool,
}

fn translate_fragment(fragment: &mut Fragment, origin: (f32, f32)) {
    fragment.x += origin.0;
    fragment.y += origin.1;
}

fn collect_subtree_nodes<D>(dom: &D, node: D::NodeId, nodes: &mut HashSet<D::NodeId>)
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    nodes.insert(node);
    for child in dom.flat_children(node) {
        collect_subtree_nodes(dom, child, nodes);
    }
}

fn draw_glyphs_at(mut run: TextRunItem, origin: (f64, f64)) -> PaintCmd {
    for glyph in &mut run.glyphs {
        glyph.point.x = (f64::from(glyph.point.x) + origin.0) as f32;
        glyph.point.y = (f64::from(glyph.point.y) + origin.1) as f32;
    }
    PaintCmd::DrawText(run)
}

fn is_inline<D>(dom: &D, styles: &StylePlane<D::NodeId>, id: D::NodeId) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    match dom.kind(id) {
        NodeKind::Text => true,
        NodeKind::Element => styles.get(id).is_some_and(|style| {
            matches!(
                style.display,
                Display::Inline | Display::InlineBlock | Display::InlineGrid
            ) && !matches!(style.position, Position::Absolute | Position::Fixed)
                && !(style.display == Display::Inline
                    && dom.flat_children(id).any(|child| {
                        !is_inline(dom, styles, child)
                            && !styles
                                .get(child)
                                .is_some_and(|child_style| child_style.display == Display::None)
                    }))
        }),
        _ => false,
    }
}

fn is_replaced_element<D>(dom: &D, id: D::NodeId) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy,
{
    dom.kind(id) == NodeKind::Element
        && dom.element_name(id).is_some_and(|name| {
            name.local.as_str().eq_ignore_ascii_case("img")
                || name.local.as_str().eq_ignore_ascii_case("canvas")
                || name.local.as_str().eq_ignore_ascii_case("iframe")
        })
}

fn is_forced_line_break<D>(dom: &D, id: D::NodeId) -> bool
where
    D: LayoutDom,
{
    dom.kind(id) == NodeKind::Element
        && dom
            .element_name(id)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("br"))
}

fn descendant_text<D: LayoutDom>(dom: &D, node: D::NodeId) -> String {
    fn append<D: LayoutDom>(dom: &D, node: D::NodeId, out: &mut String) {
        if dom.kind(node) == NodeKind::Text {
            out.push_str(dom.text(node).unwrap_or(""));
        }
        for child in dom.dom_children(node) {
            append(dom, child, out);
        }
    }
    let mut text = String::new();
    append(dom, node, &mut text);
    text
}

struct TapeCollector<'a, D: LayoutDom> {
    dom: &'a D,
    styles: &'a StylePlane<D::NodeId>,
    boxes: &'a CssBoxTree<D::NodeId>,
    owners: &'a mut Vec<BoxId>,
    text: &'a mut String,
    spans: &'a mut Vec<SourceSpan<BoxId>>,
    inline_styles: &'a mut HashMap<BoxId, ComputedValues>,
    events: &'a mut Vec<prepared::GeometryEvent>,
    inline_owners: &'a mut Vec<prepared::InlineOwner>,
}
impl<D: LayoutDom> TapeCollector<'_, D>
where
    D::NodeId: Copy + Eq + Hash,
{
    /// Nested inline boxes recurse here below `build_box`'s guard, so a deep inline
    /// run can outgrow its red zone between two checks; each level checks again.
    fn collect(&mut self, box_id: BoxId, inherited: &ComputedValues) {
        crate::with_recursion_stack(|| self.collect_level(box_id, inherited));
    }

    fn collect_level(&mut self, box_id: BoxId, inherited: &ComputedValues) {
        let css_box = &self.boxes[box_id];
        if matches!(css_box.origin, BoxOrigin::Pseudo { .. }) && !css_box.positioning.is_in_flow() {
            // Its generated text belongs to the positioned fragment's paint slot.
            return;
        }
        match css_box.origin {
            BoxOrigin::Text(node) => {
                // Text inherits from its parent element, which generates no
                // box when it is `display: contents`.
                let inherited = self
                    .dom
                    .parent(node)
                    .and_then(|parent| self.styles.get(parent))
                    .filter(|parent| parent.display == Display::Contents)
                    .unwrap_or(inherited);
                let start = self.text.len();
                append_inline_text(self.text, self.dom.text(node).unwrap_or(""), inherited);
                if self.text.len() == start {
                    return;
                }
                self.spans.push(SourceSpan {
                    first_letter: false,
                    selectable: true,
                    source: Some(box_id),
                    owners: self.owners.clone(),
                    style: inherited.clone(),
                    range: start..self.text.len(),
                });
            },
            BoxOrigin::Element(node) => {
                if matches!(
                    css_box.positioning,
                    buckram::PositioningScheme::Absolute | buckram::PositioningScheme::Fixed
                ) {
                    // The enclosing inline run supplies this box's static
                    // source, but an out-of-flow subtree never contributes
                    // text, line width, or line height to that run. Livery's
                    // layout bridge formats the root separately for K5d.
                    return;
                }
                let Some(style) = self.styles.get(node).cloned() else {
                    return;
                };
                if style.display == Display::None {
                    return;
                }
                if is_forced_line_break(self.dom, node) {
                    let start = append_forced_line_break(self.text);
                    push_forced_break_span(self.spans, self.owners, &style, start..self.text.len());
                    return;
                }
                // An inline-level formatting root (inline-block, inline-grid)
                // occupies line space as a unit, laid out in the atomic plane.
                let atomic = css_box.replaced
                    || (css_box.display.outside == Some(DisplayOutside::Inline)
                        && matches!(
                            css_box.display.inside,
                            Some(
                                DisplayInside::FlowRoot | DisplayInside::Flex | DisplayInside::Grid
                            )
                        ));
                if atomic {
                    self.events.push(prepared::GeometryEvent::Atomic {
                        source: box_id,
                        style: style.clone(),
                        owners: self.owners.clone(),
                        index: self.text.len(),
                    });
                    return;
                }

                let ancestor_owners = self.owners.clone();
                let text_start = self.text.len();
                let positioned = matches!(
                    css_box.positioning,
                    buckram::PositioningScheme::Relative | buckram::PositioningScheme::Sticky
                );
                let slot = self.inline_owners.len();
                self.inline_owners.push(prepared::InlineOwner {
                    source: box_id,
                    style: style.clone(),
                    owners: ancestor_owners,
                    positioned,
                });
                self.events.push(prepared::GeometryEvent::Begin {
                    slot,
                    index: text_start,
                });
                self.owners.push(box_id);
                for child in css_box.children() {
                    self.collect(*child, &style);
                }
                self.owners.pop();
                self.events.push(prepared::GeometryEvent::End {
                    slot,
                    index: self.text.len(),
                    text_empty: self.text.len() == text_start,
                });
                self.inline_styles.insert(box_id, style);
            },
            BoxOrigin::Anonymous { .. } => {
                // K4e4: an inline-table's wrapper is the atom that occupies
                // line space - the box that carries the element's margins
                // (CSS 2.1 section 17.4) and contains its captions. Without
                // this arm the wrapper would be walked as an ordinary inline
                // container and the grid's blocks shredded into the line.
                if css_box.display.internal_table == Some(InternalTableRole::Wrapper)
                    && css_box.display.outside == Some(DisplayOutside::Inline)
                    && let Some(owner) =
                        css_box.origin.node().and_then(|node| self.styles.get(node))
                {
                    if owner.display == Display::None {
                        return;
                    }
                    let mut style = crate::table_wrapper::wrapper_style(owner);
                    // Alignment in the line is the table element's own
                    // vertical-align; it is not on the wrapper's migrated
                    // property list, and for_child reset it.
                    style.vertical_align = owner.vertical_align;
                    self.events.push(prepared::GeometryEvent::Atomic {
                        source: box_id,
                        style: style.clone(),
                        owners: self.owners.clone(),
                        index: self.text.len(),
                    });
                    return;
                }
                for child in css_box.children() {
                    self.collect(*child, inherited);
                }
            },
            BoxOrigin::Pseudo {
                owner,
                pseudo: buckram::PseudoElement::Marker,
            } => {
                let Some(style) = self.styles.get(owner) else {
                    return;
                };
                let Some(marker) = inside_marker_text(self.dom, self.styles, owner, style) else {
                    return;
                };
                // Marker pseudo-elements preserve an authored string verbatim.
                append_generated_marker(self.text, self.spans, box_id, self.owners, style, &marker);
            },
            BoxOrigin::Pseudo { owner, pseudo }
                if crate::generated_image::is_generated_image(css_box) =>
            {
                // A lone `content: url()` image is one atom on the line; its
                // geometry comes from the atomic plane like any replaced root.
                let Some(style) = self.styles.generated_style(owner, pseudo) else {
                    return;
                };
                self.events.push(prepared::GeometryEvent::Atomic {
                    source: box_id,
                    style: style.clone(),
                    owners: self.owners.clone(),
                    index: self.text.len(),
                });
            },
            BoxOrigin::Pseudo { owner, pseudo } => {
                let Some(style) = self.styles.generated_style(owner, pseudo) else {
                    return;
                };
                let Some(text) = self.styles.generated_text(owner, pseudo) else {
                    return;
                };
                let start = self.text.len();
                append_inline_text(self.text, text, style);
                if self.text.len() > start {
                    self.spans.push(SourceSpan {
                        first_letter: false,
                        selectable: false,
                        source: Some(box_id),
                        owners: self.owners.clone(),
                        style: style.clone(),
                        range: start..self.text.len(),
                    });
                }
            },
        }
    }
}

struct GeometryMaterializer<'a, Id, F: FragmentLookup<Id>> {
    fragments: &'a F,
    owners: Vec<BoxId>,
    inline_boxes: Vec<InlineAtom<BoxId>>,
    percentage_basis: f32,
    intrinsic_kind: Option<IntrinsicSizeKind>,
    index: usize,
    /// Vertical lines of this mode: atoms report line-relative extents.
    line_mode: Option<livery::values::WritingMode>,
    /// The lines' dominant baseline is central.
    central_baseline: bool,
    marker: std::marker::PhantomData<Id>,
}
impl<Id, F: FragmentLookup<Id>> GeometryMaterializer<'_, Id, F> {
    /// One atomic inline box: its whole subtree was laid out separately and
    /// its rectangle occupies line space as a unit.
    fn push_atomic_box(&mut self, box_id: BoxId, style: &ComputedValues) {
        let Some(mut fragment) = self.fragments.atomic_box_rect(box_id).copied() else {
            return;
        };
        if self.line_mode.is_some() {
            // Line-relative: the inline extent is the physical height, and
            // line-over is the physical right.
            fragment = Fragment {
                x: fragment.y,
                y: fragment.x,
                width: fragment.height,
                height: fragment.width,
            };
        }
        // Recorded intrinsic contributions are physical widths.
        if self.line_mode.is_none()
            && let Some(kind) = self.intrinsic_kind
            && let Some(intrinsic) = self.fragments.atomic_box_intrinsic_inline(box_id)
        {
            fragment.width = intrinsic.get(kind);
        }
        let font_size = super::paint::used_font_size(style);
        let (line_width, line_box_height, margin_left, margin_top) =
            if let Some(mode) = self.line_mode {
                vertical_margin_box(style, mode, fragment, font_size, self.percentage_basis)
            } else {
                inline_margin_box(style, fragment, font_size, self.percentage_basis)
            };
        let exported_baseline = self
            .fragments
            .atomic_box_baseline(box_id)
            .filter(|baseline| baseline.is_finite() && *baseline >= 0.0);
        // Vertical lines align atoms on their central baseline, or on
        // their line-under margin edge when the baseline is alphabetic.
        let baseline = if self.line_mode.is_none() {
            exported_baseline.map_or(line_box_height, |baseline| margin_top + baseline)
        } else if self.central_baseline {
            line_box_height / 2.0
        } else {
            line_box_height
        };
        self.inline_boxes.push(InlineAtom {
            source: box_id,
            owners: self.owners.clone(),
            index: self.index,
            fragment,
            line_width,
            line_box_height,
            baseline,
            margin_left,
            margin_top,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: style.vertical_align,
            font_size,
            line_height: super::layout::line_height_px(&style.line_height, font_size),
        });
    }

    fn push_edge(&mut self, source: BoxId, style: &ComputedValues, owners: &[BoxId], start: bool) {
        let edges = inline_decoration_edges(style, self.percentage_basis);
        let em = super::paint::used_font_size(style);
        let margin = inline_axis_margin(style, start, self.percentage_basis);
        let decoration = inline_axis_decoration(style, edges, start);
        let mut push = |width: f32, paint: bool| {
            if width.is_finite() && width.abs() > f32::EPSILON {
                self.inline_boxes.push(InlineAtom {
                    source,
                    owners: owners.to_vec(),
                    index: self.index,
                    fragment: Fragment {
                        width,
                        ..Fragment::default()
                    },
                    line_width: width,
                    line_box_height: 0.0,
                    baseline: 0.0,
                    margin_left: 0.0,
                    margin_top: 0.0,
                    edge: true,
                    paint,
                    marker: false,
                    empty_line: false,
                    vertical_align: style.vertical_align,
                    font_size: em,
                    line_height: super::layout::line_height_px(&style.line_height, em),
                });
            }
        };
        if start {
            push(margin, false);
        }
        push(decoration, true);
        if !start {
            push(margin, false);
        }
    }

    /// Keep the first content edge of a positioned inline even when its first
    /// visible content wraps to a following line. This zero-width atom does
    /// not paint or consume line width; it gives the retained fragment tree
    /// the empty first box fragment CSS Positioned Layout uses for the
    /// containing block of an absolute descendant.
    fn push_positioned_start_marker(
        &mut self,
        source: BoxId,
        style: &ComputedValues,
        owners: &[BoxId],
        positioned: bool,
    ) {
        if !positioned {
            return;
        }
        let font_size = super::paint::used_font_size(style);
        let line_height = super::layout::line_height_px(&style.line_height, font_size);
        self.inline_boxes.push(InlineAtom {
            source,
            owners: owners.to_vec(),
            index: self.index,
            fragment: Fragment::default(),
            line_width: 0.0,
            line_box_height: line_height,
            baseline: line_height,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: true,
            empty_line: false,
            vertical_align: style.vertical_align,
            font_size,
            line_height,
        });
    }

    fn push_empty_line_box(
        &mut self,
        source: BoxId,
        style: &ComputedValues,
        owners: &[BoxId],
        positioned: bool,
    ) {
        // An empty positioned inline still establishes the containing block
        // for an absolute descendant, so its atom keeps its line rectangle.
        self.inline_boxes.push(empty_inline_atom(
            source, owners, self.index, style, positioned,
        ));
    }
}

/// The admitted inside-marker slice follows HTML ordered-list ordinals. Outside
/// markers retain their separate formatting path.
pub(crate) fn inside_marker_text<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    owner: D::NodeId,
    style: &ComputedValues,
) -> Option<String>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if style.list_style_position != ListStylePosition::Inside {
        return None;
    }
    match &style.list_style_type {
        ListStyleType::None => None,
        ListStyleType::Disc => Some("• ".to_owned()),
        ListStyleType::Decimal => decimal_inside_marker_text(dom, styles, owner),
        ListStyleType::String(value) => Some(value.clone()),
    }
}

fn decimal_inside_marker_text<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    item: D::NodeId,
) -> Option<String>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !is_html_element(dom, item, "li") {
        return None;
    }
    let list = dom.parent(item)?;
    if !is_html_element(dom, list, "ol") || html_attribute(dom, list, "reversed").is_some() {
        return None;
    }

    let mut ordinal = html_integer_attribute(dom, list, "start").unwrap_or(1);
    for sibling in dom.dom_children(list) {
        if !is_html_element(dom, sibling, "li")
            || styles
                .get(sibling)
                .is_none_or(|style| style.display != Display::ListItem)
        {
            continue;
        }
        if let Some(value) = html_integer_attribute(dom, sibling, "value") {
            ordinal = value;
        }
        if sibling == item {
            return Some(format!("{ordinal}. "));
        }
        ordinal = ordinal.checked_add(1)?;
    }
    None
}

fn is_html_element<D>(dom: &D, id: D::NodeId, local: &str) -> bool
where
    D: LayoutDom,
{
    dom.kind(id) == NodeKind::Element
        && dom.element_name(id).is_some_and(|name| {
            name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && name.local.as_str().eq_ignore_ascii_case(local)
        })
}

fn html_attribute<'a, D>(dom: &'a D, id: D::NodeId, local: &str) -> Option<&'a str>
where
    D: LayoutDom,
{
    dom.attribute(id, &Namespace::from(""), &LocalName::from(local))
}

fn html_integer_attribute<D>(dom: &D, id: D::NodeId, local: &str) -> Option<i64>
where
    D: LayoutDom,
{
    html_attribute(dom, id, local).and_then(crate::presentational_hints::parse_integer)
}

struct InlineCollector<'a, D, F>
where
    D: LayoutDom,
    F: FragmentLookup<D::NodeId>,
{
    dom: &'a D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &'a F,
    already_prepared: &'a HashSet<D::NodeId>,
    owners: &'a mut Vec<D::NodeId>,
    text: &'a mut String,
    spans: &'a mut Vec<SourceSpan<D::NodeId>>,
    inline_boxes: &'a mut Vec<InlineAtom<D::NodeId>>,
    inline_styles: &'a mut HashMap<D::NodeId, ComputedValues>,
    percentage_basis: f32,
}

impl<D, F> InlineCollector<'_, D, F>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    F: FragmentLookup<D::NodeId>,
{
    fn collect(&mut self, id: D::NodeId, inherited: &ComputedValues) {
        match self.dom.kind(id) {
            NodeKind::Text => {
                if self.already_prepared.contains(&id) {
                    return;
                }
                let start = self.text.len();
                append_inline_text(self.text, self.dom.text(id).unwrap_or(""), inherited);
                if self.text.len() == start {
                    return;
                }
                self.spans.push(SourceSpan {
                    first_letter: false,
                    selectable: true,
                    source: Some(id),
                    owners: self.owners.clone(),
                    style: inherited.clone(),
                    range: start..self.text.len(),
                });
            },
            NodeKind::Element => {
                if self.already_prepared.contains(&id) {
                    return;
                }
                let Some(style) = self.styles.get(id).cloned() else {
                    return;
                };
                if style.display == Display::None {
                    return;
                }
                if is_forced_line_break(self.dom, id) {
                    self.push_forced_line_break(id, &style);
                    return;
                }
                if is_replaced_element(self.dom, id)
                    && !matches!(style.display, Display::InlineBlock | Display::InlineGrid)
                {
                    if let Some(fragment) = self.fragments.atomic_rect(id).copied() {
                        let font_size = super::paint::used_font_size(&style);
                        let (line_width, line_box_height, margin_left, margin_top) =
                            inline_margin_box(&style, fragment, font_size, self.percentage_basis);
                        self.inline_boxes.push(InlineAtom {
                            source: id,
                            owners: self.owners.clone(),
                            index: self.text.len(),
                            fragment,
                            line_width,
                            line_box_height,
                            baseline: line_box_height,
                            margin_left,
                            margin_top,
                            edge: false,
                            paint: true,
                            marker: false,
                            empty_line: false,
                            vertical_align: style.vertical_align,
                            font_size,
                            line_height: super::layout::line_height_px(
                                &style.line_height,
                                font_size,
                            ),
                        });
                    }
                    return;
                }
                if matches!(style.display, Display::InlineBlock | Display::InlineGrid) {
                    if let Some(fragment) = self.fragments.atomic_rect(id).copied() {
                        let font_size = super::paint::used_font_size(&style);
                        let (line_width, line_box_height, margin_left, margin_top) =
                            inline_margin_box(&style, fragment, font_size, self.percentage_basis);
                        self.inline_boxes.push(InlineAtom {
                            source: id,
                            owners: self.owners.clone(),
                            index: self.text.len(),
                            fragment,
                            line_width,
                            line_box_height,
                            baseline: line_box_height,
                            margin_left,
                            margin_top,
                            edge: false,
                            paint: true,
                            marker: false,
                            empty_line: false,
                            vertical_align: style.vertical_align,
                            font_size: super::paint::used_font_size(&style),
                            line_height: super::layout::line_height_px(
                                &style.line_height,
                                super::paint::used_font_size(&style),
                            ),
                        });
                    }
                    return;
                }
                let ancestor_owners = self.owners.clone();
                let text_start = self.text.len();
                self.push_edge(id, &style, &ancestor_owners, true);
                self.push_positioned_start_marker(id, &style, &ancestor_owners);
                let content_start = self.inline_boxes.len();
                self.owners.push(id);
                for child in self.dom.flat_children(id) {
                    if is_inline(self.dom, self.styles, child) {
                        self.collect(child, &style);
                    }
                }
                self.owners.pop();
                let has_inline_content = self.inline_boxes.len() > content_start;
                self.push_edge(id, &style, &ancestor_owners, false);
                if self.text.len() == text_start && !has_inline_content {
                    self.push_empty_line_box(id, &style, &ancestor_owners);
                }
                self.inline_styles.insert(id, style);
            },
            _ => {},
        }
    }
}

impl<D, F> InlineCollector<'_, D, F>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    F: FragmentLookup<D::NodeId>,
{
    fn push_edge(
        &mut self,
        source: D::NodeId,
        style: &ComputedValues,
        owners: &[D::NodeId],
        start: bool,
    ) {
        let edges = inline_decoration_edges(style, self.percentage_basis);
        let em = super::paint::used_font_size(style);
        let margin = inline_axis_margin(style, start, self.percentage_basis);
        let decoration = inline_axis_decoration(style, edges, start);
        let mut push = |width: f32, paint: bool| {
            if width.is_finite() && width.abs() > f32::EPSILON {
                self.inline_boxes.push(InlineAtom {
                    source,
                    owners: owners.to_vec(),
                    index: self.text.len(),
                    fragment: Fragment {
                        width,
                        ..Fragment::default()
                    },
                    line_width: width,
                    line_box_height: 0.0,
                    baseline: 0.0,
                    margin_left: 0.0,
                    margin_top: 0.0,
                    edge: true,
                    paint,
                    marker: false,
                    empty_line: false,
                    vertical_align: style.vertical_align,
                    font_size: em,
                    line_height: super::layout::line_height_px(&style.line_height, em),
                });
            }
        };
        if start {
            push(margin, false);
        }
        push(decoration, true);
        if !start {
            push(margin, false);
        }
    }

    fn push_positioned_start_marker(
        &mut self,
        source: D::NodeId,
        style: &ComputedValues,
        owners: &[D::NodeId],
    ) {
        if !matches!(style.position, Position::Relative | Position::Sticky) {
            return;
        }
        let font_size = super::paint::used_font_size(style);
        let line_height = super::layout::line_height_px(&style.line_height, font_size);
        self.inline_boxes.push(InlineAtom {
            source,
            owners: owners.to_vec(),
            index: self.text.len(),
            fragment: Fragment::default(),
            line_width: 0.0,
            line_box_height: line_height,
            baseline: line_height,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: true,
            empty_line: false,
            vertical_align: style.vertical_align,
            font_size,
            line_height,
        });
    }

    fn push_empty_line_box(
        &mut self,
        source: D::NodeId,
        style: &ComputedValues,
        owners: &[D::NodeId],
    ) {
        // Paint's pass skips prepared text, so an inline here may only look
        // empty; it takes the atom alone, never a marker.
        let atom = empty_inline_atom(source, owners, self.text.len(), style, false);
        if !atom.marker {
            self.inline_boxes.push(atom);
        }
    }

    fn push_forced_line_break(&mut self, _source: D::NodeId, style: &ComputedValues) {
        let start = append_forced_line_break(self.text);
        push_forced_break_span(self.spans, self.owners, style, start..self.text.len());
    }
}

/// An inline element holding no text and no atoms. Under an explicit line
/// height it is a zero-width Parley atom adding its own line height; otherwise
/// a marker kept out of Parley, boxed after line breaking (CSS 2.1 10.8).
/// `retain` keeps an atom's line rectangle as its source fragment.
fn empty_inline_atom<Id: Clone>(
    source: Id,
    owners: &[Id],
    index: usize,
    style: &ComputedValues,
    retain: bool,
) -> InlineAtom<Id> {
    let font_size = super::paint::used_font_size(style);
    let line_height = super::layout::line_height_px(&style.line_height, font_size);
    let atom = !matches!(style.line_height, CssLineHeight::Normal) && line_height > 0.0;
    let height = if atom { line_height } else { 0.0 };
    InlineAtom {
        source,
        owners: owners.to_vec(),
        index,
        fragment: Fragment {
            width: 0.0,
            height,
            ..Fragment::default()
        },
        line_width: 0.0,
        line_box_height: height,
        baseline: height,
        margin_left: 0.0,
        margin_top: 0.0,
        edge: false,
        paint: atom && retain,
        marker: !atom,
        empty_line: true,
        vertical_align: style.vertical_align,
        font_size,
        line_height,
    }
}

#[derive(Clone, Copy)]
struct InlineDecorationEdges {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// Resolve the physical margin that occupies the inline start or end edge.
/// Parley's line coordinates follow the CSS inline axis, not always physical
/// left-to-right, so vertical writing modes use top and bottom margins.
fn inline_axis_margin(style: &ComputedValues, start: bool, percentage_basis: f32) -> f32 {
    let margins = [
        style.margin_top,
        style.margin_right,
        style.margin_bottom,
        style.margin_left,
    ];
    let margin = margins[line_relative_sides(style.writing_mode)[usize::from(!start)]];
    inline_margin_px(
        margin,
        super::paint::used_font_size(style),
        percentage_basis,
    )
}

/// Resolve the physical decoration that occupies the inline start or end
/// edge. Left and right borders belong to the block axis in vertical writing
/// modes and therefore must not widen the inline line box.
fn inline_axis_decoration(
    style: &ComputedValues,
    edges: InlineDecorationEdges,
    start: bool,
) -> f32 {
    let sides = [edges.top, edges.right, edges.bottom, edges.left];
    sides[line_relative_sides(style.writing_mode)[usize::from(!start)]]
}

/// The physical sides (indices into top, right, bottom, left) at a line's
/// inline start, inline end, line-over and line-under for lines of `mode`.
fn line_relative_sides(mode: livery::values::WritingMode) -> [usize; 4] {
    use livery::values::WritingMode::*;
    match mode {
        HorizontalTb => [3, 1, 0, 2],
        SidewaysLr => [2, 0, 3, 1],
        VerticalRl | VerticalLr | SidewaysRl => [0, 2, 1, 3],
    }
}

fn inline_decoration_edges(style: &ComputedValues, percentage_basis: f32) -> InlineDecorationEdges {
    let em = super::paint::used_font_size(style);
    InlineDecorationEdges {
        left: super::layout::length_percentage_px(style.padding_left.0, em, percentage_basis)
            + super::layout::border_width_px(style.border_left_style, style.border_left_width, em),
        right: super::layout::length_percentage_px(style.padding_right.0, em, percentage_basis)
            + super::layout::border_width_px(
                style.border_right_style,
                style.border_right_width,
                em,
            ),
        top: super::layout::length_percentage_px(style.padding_top.0, em, percentage_basis)
            + super::layout::border_width_px(style.border_top_style, style.border_top_width, em),
        bottom: super::layout::length_percentage_px(style.padding_bottom.0, em, percentage_basis)
            + super::layout::border_width_px(
                style.border_bottom_style,
                style.border_bottom_width,
                em,
            ),
    }
}

fn inline_margin_px(value: Margin, em: f32, percentage_basis: f32) -> f32 {
    match value {
        Margin::Auto => 0.0,
        Margin::Value(value) => {
            super::layout::signed_length_percentage_px(value, em, percentage_basis)
        },
    }
}

/// `inline_margin_box` for a vertical line: line-relative margin-box extents
/// and the inline-start and line-over margins.
fn vertical_margin_box(
    style: &ComputedValues,
    line_mode: livery::values::WritingMode,
    fragment: Fragment,
    font_size: f32,
    percentage_basis: f32,
) -> (f32, f32, f32, f32) {
    let margins = [
        style.margin_top,
        style.margin_right,
        style.margin_bottom,
        style.margin_left,
    ]
    .map(|value| inline_margin_px(value, font_size, percentage_basis));
    let [start, end, over, under] = line_relative_sides(line_mode).map(|side| margins[side]);
    (
        (fragment.width + start + end).max(0.0),
        (fragment.height + over + under).max(0.0),
        start,
        over,
    )
}

fn inline_margin_box(
    style: &ComputedValues,
    fragment: Fragment,
    font_size: f32,
    percentage_basis: f32,
) -> (f32, f32, f32, f32) {
    let margin_left = inline_margin_px(style.margin_left, font_size, percentage_basis);
    let margin_right = inline_margin_px(style.margin_right, font_size, percentage_basis);
    let margin_top = inline_margin_px(style.margin_top, font_size, percentage_basis);
    let margin_bottom = inline_margin_px(style.margin_bottom, font_size, percentage_basis);
    (
        (fragment.width + margin_left + margin_right).max(0.0),
        (fragment.height + margin_top + margin_bottom).max(0.0),
        margin_left,
        margin_top,
    )
}

fn decorated_inline_fragment<Id>(
    styles: &StylePlane<Id>,
    source: Id,
    mut fragment: Fragment,
    percentage_basis: f32,
    vertical: bool,
) -> Fragment
where
    Id: Copy + Eq + Hash,
{
    let Some(style) = styles.get(source) else {
        return fragment;
    };
    let edges = inline_decoration_edges(style, percentage_basis);
    if vertical {
        fragment.x -= edges.left;
        fragment.width += edges.left + edges.right;
    } else {
        fragment.y -= edges.top;
        fragment.height += edges.top + edges.bottom;
    }
    fragment
}

fn is_opening_hanging_punctuation(character: char) -> bool {
    matches!(
        character,
        '\u{0022}'
            | '\u{0027}'
            | '\u{0028}'
            | '\u{005b}'
            | '\u{007b}'
            | '\u{00ab}'
            | '\u{2018}'
            | '\u{201b}'
            | '\u{201c}'
            | '\u{201f}'
            | '\u{2039}'
            | '\u{2045}'
            | '\u{207d}'
            | '\u{208d}'
            | '\u{2308}'
            | '\u{230a}'
            | '\u{2329}'
            | '\u{2768}'..='\u{2775}'
            | '\u{27c5}'
            | '\u{27e6}'..='\u{27ef}'
            | '\u{2983}'..='\u{2998}'
            | '\u{29d8}'..='\u{29db}'
            | '\u{29fc}'
            | '\u{2e02}'
            | '\u{2e04}'
            | '\u{2e09}'
            | '\u{2e0c}'
            | '\u{2e1c}'
            | '\u{2e20}'
            | '\u{2e22}'
            | '\u{2e24}'
            | '\u{2e26}'
            | '\u{2e28}'
            | '\u{2e42}'
            | '\u{3008}'
            | '\u{300a}'
            | '\u{300c}'
            | '\u{300e}'
            | '\u{3010}'
            | '\u{3014}'
            | '\u{3016}'
            | '\u{3018}'
            | '\u{301a}'
            | '\u{301d}'
            | '\u{fd3e}'
            | '\u{fe17}'
            | '\u{fe35}'
            | '\u{fe37}'
            | '\u{fe39}'
            | '\u{fe3b}'
            | '\u{fe3d}'
            | '\u{fe3f}'
            | '\u{fe41}'
            | '\u{fe43}'
            | '\u{fe47}'
            | '\u{fe59}'
            | '\u{fe5b}'
            | '\u{fe5d}'
            | '\u{ff08}'
            | '\u{ff3b}'
            | '\u{ff5b}'
            | '\u{ff5f}'
            | '\u{ff62}'
    )
}

fn normalized_text<'a>(source: &'a str, style: &ComputedValues) -> Cow<'a, str> {
    use livery::values::WhiteSpaceCollapse;

    let normalized = if matches!(
        style.white_space_collapse,
        WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces
    ) {
        source.to_owned()
    } else if style.white_space_collapse == WhiteSpaceCollapse::PreserveBreaks {
        let mut output = String::new();
        append_preserving_breaks(&mut output, source);
        output
    } else {
        collapse_css_whitespace(source)
    };
    Cow::Owned(transform_text(&normalized, style))
}

fn append_inline_text(target: &mut String, source: &str, style: &ComputedValues) {
    use livery::values::WhiteSpaceCollapse;

    if matches!(
        style.white_space_collapse,
        WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces
    ) {
        target.push_str(&transform_text(source, style));
        return;
    }
    if style.white_space_collapse == WhiteSpaceCollapse::PreserveBreaks {
        let start = target.len();
        append_preserving_breaks(target, source);
        let normalized = target[start..].to_owned();
        target.truncate(start);
        target.push_str(&transform_text(&normalized, style));
        return;
    }

    let leading = source.chars().next().is_some_and(is_css_whitespace);
    let trailing = source.chars().next_back().is_some_and(is_css_whitespace);
    let mut normalized = String::new();
    if leading && !target.is_empty() && !target.ends_with(char::is_whitespace) {
        normalized.push(' ');
    }
    let collapsed = collapse_css_whitespace(source);
    if !collapsed.is_empty() {
        normalized.push_str(&collapsed);
    }
    if trailing
        && (!target.is_empty() || !normalized.is_empty())
        && !normalized.ends_with(char::is_whitespace)
        && !(normalized.is_empty() && target.ends_with(char::is_whitespace))
    {
        normalized.push(' ');
    }
    target.push_str(&transform_text(&normalized, style));
}

fn transform_text(source: &str, style: &ComputedValues) -> String {
    let without_soft_hyphens = if style.hyphens == Hyphens::None {
        Cow::Owned(
            source
                .chars()
                .filter(|character| *character != '\u{00ad}')
                .collect(),
        )
    } else {
        Cow::Borrowed(source)
    };
    let mut transformed = match style.text_transform.case {
        TextTransformCase::None | TextTransformCase::MathAuto => without_soft_hyphens.into_owned(),
        TextTransformCase::Uppercase => without_soft_hyphens.to_uppercase(),
        TextTransformCase::Lowercase => without_soft_hyphens.to_lowercase(),
        TextTransformCase::Capitalize => capitalize_text(&without_soft_hyphens),
    };
    if style.text_transform.full_width {
        transformed = transformed.chars().map(full_width_character).collect();
    }
    if style.text_transform.full_size_kana {
        transformed = transformed.chars().map(full_size_kana_character).collect();
    }
    transformed
}

fn capitalize_text(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut at_word_start = true;
    for character in source.chars() {
        let enclosed_alphanumeric = matches!(character, '\u{2460}'..='\u{24ff}');
        if character.is_alphanumeric() && !enclosed_alphanumeric {
            if at_word_start {
                output.extend(character.to_uppercase());
            } else {
                output.push(character);
            }
            at_word_start = false;
        } else {
            output.push(character);
            if character != '\'' && character != '\u{2019}' {
                at_word_start = true;
            }
        }
    }
    output
}

fn full_width_character(character: char) -> char {
    match character {
        ' ' => '\u{3000}',
        '!'..='~' => char::from_u32(character as u32 + 0xfee0).unwrap_or(character),
        _ => character,
    }
}

fn full_size_kana_character(character: char) -> char {
    match character {
        '\u{3041}' => '\u{3042}',
        '\u{3043}' => '\u{3044}',
        '\u{3045}' => '\u{3046}',
        '\u{3047}' => '\u{3048}',
        '\u{3049}' => '\u{304a}',
        '\u{3063}' => '\u{3064}',
        '\u{3083}' => '\u{3084}',
        '\u{3085}' => '\u{3086}',
        '\u{3087}' => '\u{3088}',
        '\u{308e}' => '\u{308f}',
        '\u{30a1}' => '\u{30a2}',
        '\u{30a3}' => '\u{30a4}',
        '\u{30a5}' => '\u{30a6}',
        '\u{30a7}' => '\u{30a8}',
        '\u{30a9}' => '\u{30aa}',
        '\u{30c3}' => '\u{30c4}',
        '\u{30e3}' => '\u{30e4}',
        '\u{30e5}' => '\u{30e6}',
        '\u{30e7}' => '\u{30e8}',
        '\u{30ee}' => '\u{30ef}',
        '\u{31f0}'..='\u{31ff}' => character,
        _ => character,
    }
}

fn append_preserving_breaks(target: &mut String, source: &str) {
    let mut pending_space = false;
    let mut previous_was_cr = false;
    for character in source.chars() {
        if character == '\n' && previous_was_cr {
            previous_was_cr = false;
            continue;
        }
        previous_was_cr = false;
        match character {
            '\n' | '\r' | '\u{000c}' => {
                while target.ends_with(' ') {
                    target.pop();
                }
                target.push('\n');
                pending_space = false;
                previous_was_cr = character == '\r';
            },
            '\t' | ' ' => pending_space = true,
            _ => {
                if pending_space && !target.is_empty() && !target.ends_with('\n') {
                    target.push(' ');
                }
                pending_space = false;
                target.push(character);
            },
        }
    }
    if pending_space && !target.is_empty() && !target.ends_with('\n') {
        target.push(' ');
    }
}

/// A forced break sits in its parent inline box on the line, as text does, so
/// that box's extent counts there; with no source it is not text content.
fn push_forced_break_span<Id>(
    spans: &mut Vec<SourceSpan<Id>>,
    owners: &[Id],
    style: &ComputedValues,
    range: Range<usize>,
) where
    Id: Copy,
{
    spans.push(SourceSpan {
        first_letter: false,
        selectable: true,
        source: None,
        owners: owners.to_vec(),
        style: style.clone(),
        range,
    });
}

fn append_forced_line_break(target: &mut String) -> usize {
    let index = target.len();
    target.push('\n');
    index
}

fn is_css_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}' | '\u{000A}' | '\u{000C}' | '\u{000D}' | ' '
    )
}

fn collapse_css_whitespace(source: &str) -> String {
    let mut output = String::new();
    let mut pending_space = false;
    for character in source.chars() {
        if is_css_whitespace(character) {
            pending_space = true;
            continue;
        }
        if pending_space && !output.is_empty() {
            output.push(' ');
        }
        pending_space = false;
        output.push(character);
    }
    if pending_space && !output.is_empty() {
        output.push(' ');
    }
    output
}

fn effective_font_features(
    face_features: &HashMap<String, Box<[FontFeatureSetting]>>,
    style: &ComputedValues,
) -> Vec<FontFeature> {
    let mut features = BTreeMap::<[u8; 4], u16>::new();
    let mut set = |tag: [u8; 4], value: u16| {
        features.insert(tag, value);
    };

    if let CssFontFamily::Named(family) = &style.font_family
        && let Some(defaults) = face_features.get(&family.to_ascii_lowercase())
    {
        for setting in defaults.iter() {
            set(setting.tag, setting.value);
        }
    }

    if let Some(value) = style.font_variant_ligatures.common() {
        set(*b"liga", u16::from(value));
        set(*b"clig", u16::from(value));
    }
    if let Some(value) = style.font_variant_ligatures.discretionary() {
        set(*b"dlig", u16::from(value));
    }
    if let Some(value) = style.font_variant_ligatures.historical() {
        set(*b"hlig", u16::from(value));
    }
    if let Some(value) = style.font_variant_ligatures.contextual() {
        set(*b"calt", u16::from(value));
    }

    if spacing_px(style.letter_spacing, super::paint::used_font_size(style))
        .is_some_and(|spacing| spacing.abs() > f32::EPSILON)
    {
        for tag in [*b"liga", *b"clig", *b"dlig", *b"hlig", *b"calt"] {
            set(tag, 0);
        }
    }

    for setting in style.font_feature_settings.settings() {
        set(setting.tag, setting.value);
    }

    features
        .into_iter()
        .map(|(tag, value)| FontFeature::new(parley::setting::Tag::from_bytes(tag), value))
        .collect()
}

fn text_alignment(style: TextAlign, direction: Direction, justify: TextJustify) -> Alignment {
    if style == TextAlign::Justify && justify == TextJustify::None {
        return directional_alignment(TextAlign::Start, direction);
    }
    match style {
        TextAlign::Start | TextAlign::End => directional_alignment(style, direction),
        TextAlign::Left => Alignment::Left,
        TextAlign::Right => Alignment::Right,
        TextAlign::Center => Alignment::Center,
        TextAlign::Justify => Alignment::Justify,
        TextAlign::JustifyAll => Alignment::Justify,
    }
}

/// How far a non-wrapping line moves from where Parley aligned it, within its
/// longest line, to where `text-align` places it within `available`. Mirrors
/// Parley's own alignment: an overflowing line sits at its start edge, and
/// justification (which spreads spaces rather than moving the line) is left
/// as Parley set it.
fn non_wrapping_line_shift(
    metrics: &parley::LineMetrics,
    indent: f32,
    available: f32,
    alignment: Alignment,
    rtl: bool,
) -> f32 {
    let content = indent + metrics.advance - metrics.trailing_whitespace;
    let placed = |inline_size: f32| {
        let free = inline_size - content;
        if free <= 0.0 {
            return if rtl { free } else { 0.0 };
        }
        match (alignment, rtl) {
            (Alignment::Left, _) | (Alignment::Start, false) | (Alignment::End, true) => 0.0,
            (Alignment::Right, _) | (Alignment::Start, true) | (Alignment::End, false) => free,
            (Alignment::Center, _) => free * 0.5,
            (Alignment::Justify, _) => {
                if rtl {
                    free
                } else {
                    0.0
                }
            },
        }
    };
    placed(available) - placed(metrics.inline_max_coord - metrics.inline_min_coord)
}

fn directional_alignment(style: TextAlign, direction: Direction) -> Alignment {
    match (style, direction) {
        (TextAlign::Start, Direction::Ltr) | (TextAlign::End, Direction::Rtl) => Alignment::Left,
        (TextAlign::Start, Direction::Rtl) | (TextAlign::End, Direction::Ltr) => Alignment::Right,
        _ => Alignment::Start,
    }
}

fn last_line_alignment(style: &ComputedValues, primary: Alignment) -> Option<Alignment> {
    if style.text_align == TextAlign::JustifyAll && style.text_justify != TextJustify::None {
        return Some(Alignment::Justify);
    }
    match style.text_align_last {
        TextAlignLast::Auto => None,
        TextAlignLast::Start => Some(directional_alignment(TextAlign::Start, style.direction)),
        TextAlignLast::End => Some(directional_alignment(TextAlign::End, style.direction)),
        TextAlignLast::Left => Some(Alignment::Left),
        TextAlignLast::Right => Some(Alignment::Right),
        TextAlignLast::Center => Some(Alignment::Center),
        TextAlignLast::Justify if style.text_justify == TextJustify::None => Some(primary),
        TextAlignLast::Justify => Some(Alignment::Justify),
    }
}

fn word_break(style: &ComputedValues) -> ParleyWordBreak {
    if style.line_break == CssLineBreak::Anywhere {
        return ParleyWordBreak::BreakAll;
    }
    match style.word_break {
        CssWordBreak::Normal | CssWordBreak::BreakWord => ParleyWordBreak::Normal,
        CssWordBreak::KeepAll => ParleyWordBreak::KeepAll,
        CssWordBreak::BreakAll => ParleyWordBreak::BreakAll,
    }
}

#[cfg(test)]
pub(crate) fn test_equivalent_overflow(
    prepared: &prepared::PreparedInlineGroup,
    root: &ComputedValues,
) -> bool {
    let equivalent = |style: &ComputedValues| {
        let min = overflow_wrap(style, Some(IntrinsicSizeKind::MinContent));
        min == overflow_wrap(style, Some(IntrinsicSizeKind::MaxContent))
            && min == overflow_wrap(style, None)
    };
    equivalent(prepared.spans.first().map_or(root, |span| &span.style))
        && prepared.spans.iter().all(|span| equivalent(&span.style))
}

fn overflow_wrap(
    style: &ComputedValues,
    intrinsic_kind: Option<IntrinsicSizeKind>,
) -> ParleyOverflowWrap {
    // The legacy `word-break: break-word` value has the min-content
    // behavior of `overflow-wrap: anywhere`, unlike
    // `overflow-wrap: break-word` itself.
    if style.word_break == CssWordBreak::BreakWord {
        return ParleyOverflowWrap::Anywhere;
    }
    if intrinsic_kind == Some(IntrinsicSizeKind::MinContent)
        && style.overflow_wrap == CssOverflowWrap::BreakWord
    {
        return ParleyOverflowWrap::Normal;
    }
    match (style.word_break, style.overflow_wrap) {
        (CssWordBreak::BreakWord, _) => unreachable!("handled above"),
        (_, CssOverflowWrap::Normal) => ParleyOverflowWrap::Normal,
        (_, CssOverflowWrap::BreakWord) => ParleyOverflowWrap::BreakWord,
        (_, CssOverflowWrap::Anywhere) => ParleyOverflowWrap::Anywhere,
    }
}

fn text_wrap_mode(style: &ComputedValues) -> ParleyTextWrapMode {
    match style.text_wrap_mode {
        TextWrapMode::Wrap => ParleyTextWrapMode::Wrap,
        TextWrapMode::Nowrap => ParleyTextWrapMode::NoWrap,
    }
}

/// The used `line-height` of a box in `style` whose font has `metrics`.
fn used_line_height(style: &ComputedValues, metrics: FontBoxMetrics) -> f32 {
    match style.line_height {
        CssLineHeight::Normal => {
            normal_line_height(metrics.ascent, metrics.descent, metrics.line_gap)
        },
        _ => super::layout::line_height_px(&style.line_height, super::paint::used_font_size(style)),
    }
}

/// `line-height: normal`: ascent, descent and line gap each rounded, as
/// Chromium's font metrics do, so a normal line box is a whole number of
/// pixels (18 for Arial at 16px, not 18.4).
fn normal_line_height(ascent: f32, descent: f32, line_gap: f32) -> f32 {
    ascent.round() + descent.round() + line_gap.round()
}

/// An inline box's space above and below its baseline (CSS 2.1 10.8.1): its
/// font's ascent and descent, rounded first, plus half the leading on each
/// side, the larger half below. Chromium's rule, which Parley's quantized
/// metrics follow for whole-pixel leadings.
fn leading_extent(ascent: f32, descent: f32, line_height: f32) -> (f32, f32) {
    let (ascent, descent) = (ascent.round(), descent.round());
    let leading = line_height - (ascent + descent);
    let above = (leading * 0.5).floor();
    (ascent + above, descent + leading - above)
}

/// How far `vertical-align` raises a box whose extent about its baseline is
/// `(above, below)`, against its parent's font; `sub` and `super` take
/// Chromium's offsets from the parent's size. None for `top` and `bottom`,
/// which align to the line box once the rest are placed.
fn vertical_align_raise(
    value: VerticalAlign,
    font_size: f32,
    line_height: f32,
    (above, below): (f32, f32),
    parent: FontBoxMetrics,
) -> Option<f32> {
    Some(match value {
        VerticalAlign::Baseline => 0.0,
        VerticalAlign::Sub => -(parent.font_size / 5.0 + 1.0),
        VerticalAlign::Super => parent.font_size / 3.0 + 1.0,
        VerticalAlign::Length(value) => {
            super::layout::signed_length_percentage_px(value, font_size, line_height)
        },
        VerticalAlign::TextTop => parent.ascent.round() - above,
        VerticalAlign::TextBottom => below - parent.descent.round(),
        VerticalAlign::Middle => (parent.x_height + below - above) * 0.5,
        VerticalAlign::MiddleWithBaseline => (below - above) * 0.5,
        VerticalAlign::Top | VerticalAlign::Bottom => return None,
    })
}

/// Whether the line height calculation quirk applies to lines whose root is
/// `root`: in quirks and limited-quirks mode, except in a list item, which
/// forces strict line height (whatwg/quirks#38, as Chromium does).
fn line_height_quirk(mode: QuirksMode, root: &ComputedValues) -> bool {
    mode != QuirksMode::NoQuirks && root.display != Display::ListItem
}

/// Where Parley started a line: its baseline less the quantized ascent and
/// upper half-leading it added.
fn parley_line_top(metrics: &parley::LineMetrics) -> f32 {
    let (ascent, descent) = (metrics.ascent.round(), metrics.descent.round());
    let leading = metrics.line_height - (ascent + descent);
    metrics.baseline - ascent - (leading * 0.5).floor()
}

/// One inline box: its `vertical-align`, its extent (above, below) about its
/// own baseline, and how far that baseline sits above its parent box's; None
/// for `top` and `bottom`.
#[derive(Clone, Copy)]
struct Placement {
    value: VerticalAlign,
    extent: (f32, f32),
    raise: Option<f32>,
}

/// Where a baseline sits on the line: in the root's aligned subtree (`group`
/// None) or in the one a `top` or `bottom` box heads, `raise` above that
/// subtree's baseline (CSS 2.1 10.8.1's aligned subtrees).
#[derive(Clone, Copy)]
struct Anchor<Id> {
    group: Option<(Id, VerticalAlign)>,
    raise: f32,
}

impl<Id> Anchor<Id> {
    fn root() -> Self {
        Self {
            group: None,
            raise: 0.0,
        }
    }

    /// A baseline `raise` above this one.
    fn raised(self, raise: f32) -> Self {
        Self {
            group: self.group,
            raise: self.raise + raise,
        }
    }
}

/// An inline box in `style` with font `metrics`: its extent about its baseline
/// and its `vertical-align` raise over its parent's (CSS 2.1 10.8.1).
fn inline_box_placement(
    style: &ComputedValues,
    metrics: FontBoxMetrics,
    parent: FontBoxMetrics,
) -> Placement {
    let line_height = used_line_height(style, metrics);
    let extent = leading_extent(metrics.ascent, metrics.descent, line_height);
    Placement {
        value: style.vertical_align,
        extent,
        raise: vertical_align_raise(
            style.vertical_align,
            super::paint::used_font_size(style),
            line_height,
            extent,
            parent,
        ),
    }
}

/// `id`'s anchor: its own aligned subtree when it is `top` or `bottom`, else
/// its parent's anchor raised by its own raise. Memoized in `anchors`.
fn anchor_of<Id>(
    id: Id,
    parents: &HashMap<Id, Id>,
    placements: &HashMap<Id, Placement>,
    anchors: &mut HashMap<Id, Anchor<Id>>,
) -> Anchor<Id>
where
    Id: Copy + Eq + Hash,
{
    if let Some(anchor) = anchors.get(&id) {
        return *anchor;
    }
    let placement = placements[&id];
    let anchor = match placement.raise {
        Some(raise) => parents
            .get(&id)
            .map_or(Anchor::root(), |parent| {
                anchor_of(*parent, parents, placements, anchors)
            })
            .raised(raise),
        None => Anchor {
            group: Some((id, placement.value)),
            raise: 0.0,
        },
    };
    anchors.insert(id, anchor);
    anchor
}

/// The space a line box needs about its baseline (CSS 2.1 10.8): the root's
/// aligned subtree, and each subtree a `top` or `bottom` box heads, held back
/// until the rest is placed and then growing the line if taller.
struct LineExtents<Id> {
    above: f32,
    below: f32,
    held: Vec<(Id, VerticalAlign, f32, f32)>,
}

impl<Id> LineExtents<Id>
where
    Id: Copy + Eq + Hash,
{
    fn new() -> Self {
        Self {
            above: f32::NEG_INFINITY,
            below: f32::NEG_INFINITY,
            held: Vec::new(),
        }
    }

    /// Whether nothing on the line has counted yet.
    fn is_empty(&self) -> bool {
        !self.above.is_finite() && self.held.is_empty()
    }

    /// Include a box whose baseline sits at `anchor`, with its extent about it.
    fn include(&mut self, anchor: Anchor<Id>, (above, below): (f32, f32)) {
        let (above, below) = (above + anchor.raise, below - anchor.raise);
        match anchor.group {
            None => {
                self.above = self.above.max(above);
                self.below = self.below.max(below);
            },
            Some((id, value)) => match self.held.iter_mut().find(|held| held.0 == id) {
                Some(held) => {
                    held.2 = held.2.max(above);
                    held.3 = held.3.max(below);
                },
                None => self.held.push((id, value, above, below)),
            },
        }
    }

    /// Include each of `boxes` not yet seen on this line by its own extent;
    /// in quirks mode, only those in `edged`.
    fn include_boxes(
        &mut self,
        seen: &mut Vec<Id>,
        boxes: &[Id],
        (placements, anchors): (&HashMap<Id, Placement>, &HashMap<Id, Anchor<Id>>),
        edged: Option<&HashSet<Id>>,
    ) {
        for id in boxes {
            if seen.contains(id) || edged.is_some_and(|edged| !edged.contains(id)) {
                continue;
            }
            seen.push(*id);
            if let (Some(placement), Some(anchor)) = (placements.get(id), anchors.get(id)) {
                self.include(*anchor, placement.extent);
            }
        }
    }

    /// The space above the root's baseline, and the line box's height.
    fn resolve(&self) -> (f32, f32) {
        // Only a quirks-mode line can hold nothing that counts.
        let (mut above, mut below) = if self.above.is_finite() {
            (self.above, self.below)
        } else {
            (0.0, 0.0)
        };
        for &(_, value, held_above, held_below) in &self.held {
            let height = held_above + held_below;
            if height > above + below {
                if matches!(value, VerticalAlign::Top) {
                    below = height - above;
                } else {
                    above = height - below;
                }
            }
        }
        (above, above + below)
    }

    /// The baseline at `anchor`, on a line box with the given root baseline,
    /// top and height.
    fn baseline_at(&self, anchor: Anchor<Id>, baseline: f32, line_top: f32, height: f32) -> f32 {
        let group = anchor.group.and_then(|(id, value)| {
            let &(_, _, above, below) = self.held.iter().find(|held| held.0 == id)?;
            Some(if matches!(value, VerticalAlign::Bottom) {
                line_top + height - below
            } else {
                line_top + above
            })
        });
        group.unwrap_or(baseline) - anchor.raise
    }
}

fn spacing_px(spacing: Spacing, font_size: f32) -> Option<f32> {
    match spacing {
        Spacing::Normal => None,
        Spacing::Length(length) => Some(length.to_px(font_size, 16.0, font_size)),
    }
}

fn brush(style: &ComputedValues, source_index: usize) -> Brush {
    let color = resolve_color(&style.color);
    Brush {
        color: [
            color.r,
            color.g,
            color.b,
            if style.visibility == livery::values::Visibility::Visible {
                color.a
            } else {
                0.0
            },
        ],
        source_index,
    }
}

fn font_family(style: &ComputedValues) -> StyleProperty<'_, Brush> {
    let family = match &style.font_family {
        CssFontFamily::UserAgentDefault => FontFamily::from(GenericFamily::SansSerif),
        CssFontFamily::SystemUi => FontFamily::from(GenericFamily::SystemUi),
        CssFontFamily::Named(name) | CssFontFamily::List(name) => {
            FontFamily::Source(Cow::Borrowed(name))
        },
    };
    StyleProperty::FontFamily(family)
}

fn font_weight(style: &ComputedValues) -> f32 {
    match style.font_weight {
        CssFontWeight::Normal => 400.0,
        CssFontWeight::Bold | CssFontWeight::Bolder => 700.0,
        CssFontWeight::Lighter => 300.0,
        CssFontWeight::Number(value) => f32::from(value),
    }
}

fn font_style(style: &ComputedValues) -> FontStyle {
    match style.font_style {
        CssFontStyle::Normal => FontStyle::Normal,
        CssFontStyle::Italic | CssFontStyle::Oblique => FontStyle::Italic,
    }
}

fn line_height(style: &ComputedValues) -> StyleProperty<'static, Brush> {
    let value = match style.line_height {
        CssLineHeight::Normal => parley::LineHeight::MetricsRelative(1.0),
        CssLineHeight::Number(value) => parley::LineHeight::FontSizeRelative(value),
        CssLineHeight::Value(_) => parley::LineHeight::Absolute(super::layout::line_height_px(
            &style.line_height,
            super::paint::used_font_size(style),
        )),
    };
    StyleProperty::LineHeight(value)
}

fn content_key(bytes: &[u8], index: u32) -> FontInstanceKey {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in bytes.iter().copied().chain(index.to_le_bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    FontInstanceKey::new(IdNamespace((hash >> 32) as u32), hash as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use livery::values::FontSize as CssFontSize;

    #[test]
    fn explicit_generic_font_shapes_without_system_and_invalid_replace_preserves_face() {
        let bytes = include_bytes!("../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec();
        let mut system = TextSystem::new();
        system.worker.font_context.collection =
            parley::fontique::Collection::new(parley::fontique::CollectionOptions {
                shared: false,
                system_fonts: false,
            });
        assert!(system.shape_native_overlay("real text", 300.0).is_none());
        assert_eq!(
            system.register_generic_font_bytes(bytes.clone(), "sans-serif"),
            Ok(1)
        );
        let shaped = system
            .shape_native_overlay("real text", 300.0)
            .expect("explicit generic must shape");
        assert!(!shaped.runs.is_empty());
        assert!(
            shaped
                .runs
                .iter()
                .all(|run| !run.glyphs.is_empty() && run.font.data.as_slice() == bytes)
        );
        assert_eq!(
            system.register_generic_font_bytes(vec![0, 1], "sans-serif"),
            Err(GenericFontError::InvalidFont)
        );
        assert_eq!(
            system.register_generic_font_bytes(bytes.clone(), "invented-generic"),
            Err(GenericFontError::InvalidGeneric)
        );
        let again = system
            .shape_native_overlay("real text", 300.0)
            .expect("prior mapping survived refusal");
        assert!(
            again
                .runs
                .iter()
                .all(|run| run.font.data.as_slice() == bytes)
        );
        assert_eq!(
            system.register_generic_font_bytes(bytes.clone(), "sans-serif"),
            Ok(1)
        );
        assert!(
            system
                .shape_native_overlay("real text", 300.0)
                .unwrap()
                .runs
                .iter()
                .all(|run| run.font.data.as_slice() == bytes)
        );
    }

    #[test]
    fn native_validation_overlay_preserves_custom_whitespace() {
        let mut system = TextSystem::new();
        let single = system
            .shape_native_overlay("a b", 500.0)
            .expect("single space");
        let double = system
            .shape_native_overlay("a  b", 500.0)
            .expect("double space");
        assert!(
            double.bounds.width() > single.bounds.width(),
            "custom spaces must remain visible"
        );
        let lines = system
            .shape_native_overlay("a\nb", 500.0)
            .expect("two lines");
        assert!(
            lines
                .runs
                .iter()
                .any(|run| run.line_y > lines.runs[0].line_y),
            "custom newline must force another line"
        );
    }

    fn shape_fixture_stream(
        text: &str,
        spans: &mut [SourceSpan<u8>],
        inline_boxes: &[InlineAtom<u8>],
        inline_styles: &HashMap<u8, ComputedValues>,
        root_style: &ComputedValues,
        width: f32,
        font_bytes: Option<&[u8]>,
    ) -> LogicalBreakStream<u8> {
        let mut text_system = TextSystem::new();
        if let Some(font_bytes) = font_bytes {
            text_system.register_font_bytes(font_bytes.to_vec());
        }
        let Shaped {
            break_stream,
            finite_break_flags,
            ..
        } = text_system.shape(
            text,
            spans,
            inline_boxes,
            inline_styles,
            false,
            width,
            root_style,
            None,
            None,
        );
        for (text_range, soft_break, hard_break) in &finite_break_flags {
            let retained = break_stream.items.iter().find_map(|item| match item {
                LogicalBreakItem::Cluster {
                    text_range: retained_range,
                    soft_break,
                    hard_break,
                    ..
                } if retained_range == text_range => Some((*soft_break, *hard_break)),
                LogicalBreakItem::Cluster { .. } | LogicalBreakItem::InlineBox { .. } => None,
            });
            assert_eq!(
                retained,
                Some((*soft_break, *hard_break)),
                "retained flags for finite Parley cluster {text_range:?}"
            );
        }
        assert_eq!(
            finite_break_flags.len(),
            break_stream
                .items
                .iter()
                .filter(|item| matches!(item, LogicalBreakItem::Cluster { .. }))
                .count(),
            "finite and retained shaped clusters have the same ranges"
        );
        break_stream
    }

    fn shape_fixture_stream_with_font_face(
        text: &str,
        spans: &mut [SourceSpan<u8>],
        inline_boxes: &[InlineAtom<u8>],
        inline_styles: &HashMap<u8, ComputedValues>,
        root_style: &ComputedValues,
        width: f32,
        font_bytes: &[u8],
        family: &str,
    ) -> LogicalBreakStream<u8> {
        let mut text_system = TextSystem::new();
        text_system.register_font_face_bytes(
            font_bytes.to_vec(),
            family,
            &CssFontFeatureSettings::Normal,
        );
        let Shaped {
            break_stream,
            finite_break_flags,
            ..
        } = text_system.shape(
            text,
            spans,
            inline_boxes,
            inline_styles,
            false,
            width,
            root_style,
            None,
            None,
        );
        for (text_range, soft_break, hard_break) in &finite_break_flags {
            let retained = break_stream.items.iter().find_map(|item| match item {
                LogicalBreakItem::Cluster {
                    text_range: retained_range,
                    soft_break,
                    hard_break,
                    ..
                } if retained_range == text_range => Some((*soft_break, *hard_break)),
                LogicalBreakItem::Cluster { .. } | LogicalBreakItem::InlineBox { .. } => None,
            });
            assert_eq!(retained, Some((*soft_break, *hard_break)));
        }
        assert_eq!(
            finite_break_flags.len(),
            break_stream
                .items
                .iter()
                .filter(|item| matches!(item, LogicalBreakItem::Cluster { .. }))
                .count()
        );
        break_stream
    }

    fn parley_ligature_cluster_metadata(
        text: &str,
        style: &ComputedValues,
        font_bytes: &[u8],
        family: &str,
    ) -> Vec<(Range<usize>, bool, bool, usize)> {
        let mut text_system = TextSystem::new();
        text_system.register_font_face_bytes(
            font_bytes.to_vec(),
            family,
            &CssFontFeatureSettings::Normal,
        );
        let features = effective_font_features(&text_system.font_face_features, style);
        let tab_stop = text_system.tab_stop(style);
        let input = prepared::ShapeInput {
            text: text.to_owned(),
            defaults: prepared::properties(style, 0, &features, None, tab_stop),
            spans: Vec::new(),
            slots: Vec::new(),
            central_baseline: prepared::line_central_baseline(style),
            base_level: match style.direction {
                Direction::Ltr => 0,
                Direction::Rtl => 1,
            },
            scale: 1.0f32.to_bits(),
            quantize: true,
        };
        let mut layout = text_system.worker.shape(&input).layout;
        layout.break_all_lines(None);
        let mut metadata = Vec::new();
        for line in layout.lines() {
            for run in line.runs() {
                for cluster in run.clusters() {
                    metadata.push((
                        cluster.text_range(),
                        cluster.is_ligature_start(),
                        cluster.is_ligature_continuation(),
                        cluster.glyphs().count(),
                    ));
                }
            }
        }
        metadata
    }

    fn atomic_fixture_side_allowed<Id: Copy + Eq + Hash>(
        text: &str,
        atom: &InlineAtom<Id>,
        before: bool,
        items: &[LogicalBreakItem<Id>],
        inline_styles: &HashMap<Id, ComputedValues>,
        root_style: &ComputedValues,
    ) -> bool {
        atomic_fixture_side_kind(text, atom, before, items, inline_styles, root_style)
            == Some(SelectedBreakKind::Regular)
    }

    fn atomic_fixture_side_kind<Id: Copy + Eq + Hash>(
        text: &str,
        atom: &InlineAtom<Id>,
        before: bool,
        items: &[LogicalBreakItem<Id>],
        inline_styles: &HashMap<Id, ComputedValues>,
        root_style: &ComputedValues,
    ) -> Option<SelectedBreakKind> {
        let mut fixture_items = items.to_vec();
        if !fixture_items.iter().any(|item| {
            matches!(
                item,
                LogicalBreakItem::InlineBox {
                    insertion_order: 0,
                    ..
                }
            )
        }) {
            fixture_items.push(LogicalBreakItem::InlineBox {
                byte_index: atom.index,
                source: atom.source,
                owners: atom.owners.clone(),
                insertion_order: 0,
                advance: atom.line_width,
                atomic: true,
            });
        }
        if !fixture_items
            .iter()
            .any(|item| matches!(item, LogicalBreakItem::Cluster { .. }))
        {
            for range in [0..atom.index, atom.index..text.len()] {
                if range.start < range.end {
                    fixture_items.push(LogicalBreakItem::Cluster {
                        text_range: range,
                        contains_tab: false,
                        contains_preserved_space: false,
                        hangs_trailing_space: false,
                        font: None,
                        font_size: 0.0,
                        normalized_coords: Vec::new(),
                        source_mappings: Vec::new(),
                        start_owners: Vec::new(),
                        end_owners: Vec::new(),
                        advance: 0.0,
                        glyphs: Vec::new(),
                        soft_break: false,
                        hard_break: false,
                        rtl: false,
                    });
                }
            }
        }
        if !fixture_items.is_empty() {}
        fixture_items.sort_by_key(|item| match item {
            LogicalBreakItem::Cluster { text_range, .. } => (text_range.start, usize::MAX),
            LogicalBreakItem::InlineBox {
                byte_index,
                insertion_order,
                ..
            } => (*byte_index, insertion_order.saturating_add(1)),
        });
        atomic_side_opportunity(
            text,
            atom,
            0,
            before,
            &fixture_items,
            inline_styles,
            root_style,
        )
    }

    #[test]
    fn icu_candidate_boundaries_are_utf8_aligned_and_emergency_rules_are_observable() {
        let (normal, normal_emergency) = icu_line_candidates(
            "é x",
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(normal.contains(&3), "space break is a UTF-8 byte offset");
        assert!(!normal.contains(&1), "never split a multibyte character");
        assert!(
            icu_line_candidates(
                "a\tb",
                CssLineBreak::Normal,
                CssWordBreak::Normal,
                CssOverflowWrap::Normal,
            )
            .0
            .contains(&2)
        );

        let (anywhere_normal, emergency) = icu_line_candidates(
            "abc",
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Anywhere,
        );
        assert!(emergency.contains(&1) && emergency.contains(&2));
        assert!(!normal.contains(&1));
        assert!(!normal_emergency.contains(&1));
        assert!(!anywhere_normal.contains(&1));

        let (break_all, _) = icu_line_candidates(
            "word",
            CssLineBreak::Normal,
            CssWordBreak::BreakAll,
            CssOverflowWrap::Normal,
        );
        assert!(break_all.contains(&1) && break_all.contains(&2));

        let glue = "a\u{00a0}b";
        let (normal_glue, _) = icu_line_candidates(
            glue,
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        let (line_anywhere, _) = icu_line_candidates(
            glue,
            CssLineBreak::Anywhere,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        let (_, wrap_anywhere) = icu_line_candidates(
            glue,
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Anywhere,
        );
        assert!(!normal_glue.contains(&1) && !normal_glue.contains(&3));
        assert!(line_anywhere.contains(&1) && line_anywhere.contains(&3));
        assert!(wrap_anywhere.contains(&1) && wrap_anywhere.contains(&3));
    }

    #[test]
    fn css_complex_script_fallback_adds_regular_grapheme_boundaries() {
        let khmer = "\u{1780}\u{1781}";
        let (normal, emergency) = icu_line_candidates(
            khmer,
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(
            normal.contains(&3),
            "Khmer EGC boundary is a regular fallback"
        );
        assert!(
            !emergency.contains(&3),
            "CSS fallback is not emergency wrapping"
        );

        let (thai, thai_emergency) = icu_line_candidates(
            "\u{0e01}\u{0e02}",
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(thai.contains(&3), "Thai EGC boundary is a regular fallback");
        assert!(!thai_emergency.contains(&3));

        let khmer_with_mark = "\u{1780}\u{0301}\u{1781}";
        let (marked, _) = icu_line_candidates(
            khmer_with_mark,
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(
            marked.contains(&5),
            "fallback follows a marked Khmer letter unit"
        );
        assert!(!marked.contains(&3), "fallback never splits inside an EGC");

        let mut style = ComputedValues::default();
        style.color = "black".parse().expect("test text color");
        style.text_wrap_mode = TextWrapMode::Wrap;
        let mut spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..khmer.len(),
        }];
        let stream =
            shape_fixture_stream(khmer, &mut spans, &[], &HashMap::new(), &style, 1.0, None);
        assert!(stream.candidate_offsets.contains(&3));
        assert!(!stream.emergency_candidate_offsets.contains(&3));

        let mut marked_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..khmer_with_mark.len(),
        }];
        let marked_stream = shape_fixture_stream(
            khmer_with_mark,
            &mut marked_spans,
            &[],
            &HashMap::new(),
            &style,
            1.0,
            None,
        );
        assert!(marked_stream.candidate_offsets.contains(&5));
        assert!(!marked_stream.candidate_offsets.contains(&3));
        assert!(!marked_stream.emergency_candidate_offsets.contains(&5));
    }

    #[test]
    fn glue_and_joiner_boundaries_are_not_generic_whitespace_candidates() {
        let (nbsp, _) = icu_line_candidates(
            "a\u{00a0}b",
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(!nbsp.contains(&1) && !nbsp.contains(&3));
        let (after_space, _) = icu_line_candidates(
            "a \u{00a0}b",
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(
            after_space.contains(&2),
            "LB12a permits a break after space before GL"
        );
        let (word_joiner, _) = icu_line_candidates(
            "a\u{2060}b",
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(!word_joiner.contains(&1) && !word_joiner.contains(&4));
        let (zero_width_joiner, _) = icu_line_candidates(
            "a\u{200d}b",
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(!zero_width_joiner.contains(&1) && !zero_width_joiner.contains(&4));
    }

    #[test]
    fn break_spaces_adds_an_opportunity_after_each_preserved_space() {
        let mut style = ComputedValues::default();
        style.white_space_collapse = WhiteSpaceCollapse::BreakSpaces;
        assert!(preserved_space_opportunity(
            "a  b",
            2,
            BreakStyle::from(&style)
        ));
        assert!(preserved_space_opportunity(
            "a  b",
            3,
            BreakStyle::from(&style)
        ));
        style.white_space_collapse = WhiteSpaceCollapse::Preserve;
        assert!(!preserved_space_opportunity(
            "a  b",
            2,
            BreakStyle::from(&style)
        ));
    }

    #[test]
    fn boundary_style_uses_deepest_common_inline_owner() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut common = ComputedValues::default();
        common.text_wrap_mode = TextWrapMode::Nowrap;
        let mut styles = HashMap::new();
        styles.insert(1_u8, common);
        styles.insert(2_u8, ComputedValues::default());
        styles.insert(3_u8, ComputedValues::default());

        let actual = common_style(&[1, 2], &[1, 3], &styles, &root);
        assert_eq!(actual.text_wrap_mode, TextWrapMode::Nowrap);
        let (normal, _) = icu_line_candidates(
            "a\u{00a0}b",
            CssLineBreak::Normal,
            CssWordBreak::Normal,
            CssOverflowWrap::Normal,
        );
        assert!(!normal.contains(&1));
    }

    #[test]
    fn atomic_line_break_anywhere_uses_the_common_owner_after_nowrap_gate() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut common = ComputedValues::default();
        common.text_wrap_mode = TextWrapMode::Wrap;
        common.line_break = CssLineBreak::Anywhere;
        let mut leaf = ComputedValues::default();
        leaf.text_wrap_mode = TextWrapMode::Wrap;
        let styles = HashMap::from([
            (10_u8, common.clone()),
            (20, leaf.clone()),
            (21, leaf.clone()),
            (22, leaf),
        ]);
        let atom = |index| InlineAtom {
            source: 30_u8,
            owners: vec![10, 21],
            index,
            fragment: Fragment::default(),
            line_width: 1.0,
            line_box_height: 1.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 16.0,
            line_height: 20.0,
        };
        let cluster =
            |range: std::ops::Range<usize>, start_owners, end_owners| LogicalBreakItem::Cluster {
                text_range: range,
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 16.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners,
                end_owners,
                advance: 1.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            };
        let before_text = "a\u{2007}";
        let before_atom = atom(before_text.len());
        let before_items = [
            cluster(0..before_text.len(), vec![10, 20], vec![10, 20]),
            LogicalBreakItem::InlineBox {
                byte_index: before_text.len(),
                source: 30_u8,
                owners: before_atom.owners.clone(),
                insertion_order: 0,
                advance: 1.0,
                atomic: true,
            },
        ];
        assert_eq!(
            atomic_side_opportunity(
                before_text,
                &before_atom,
                0,
                true,
                &before_items,
                &styles,
                &root,
            ),
            Some(SelectedBreakKind::Regular),
            "the common owner supplies anywhere before an atom next to GL"
        );

        let after_text = "a\u{2007}";
        let after_atom = atom(1);
        let after_items = [
            cluster(0..1, vec![10, 20], vec![10, 20]),
            LogicalBreakItem::InlineBox {
                byte_index: 1,
                source: 30_u8,
                owners: after_atom.owners.clone(),
                insertion_order: 0,
                advance: 1.0,
                atomic: true,
            },
            cluster(1..after_text.len(), vec![10, 22], vec![10, 22]),
        ];
        assert_eq!(
            atomic_side_opportunity(
                after_text,
                &after_atom,
                0,
                false,
                &after_items,
                &styles,
                &root,
            ),
            Some(SelectedBreakKind::Regular),
            "the common owner supplies anywhere after an atom next to GL"
        );

        common.text_wrap_mode = TextWrapMode::Nowrap;
        let nowrap_styles = HashMap::from([
            (10_u8, common),
            (20, styles[&20].clone()),
            (21, styles[&21].clone()),
            (22, styles[&22].clone()),
        ]);
        assert_eq!(
            atomic_side_opportunity(
                before_text,
                &before_atom,
                0,
                true,
                &before_items,
                &nowrap_styles,
                &root,
            ),
            None,
            "the common-owner nowrap gate precedes the anywhere override"
        );
        assert_eq!(
            atomic_side_opportunity(
                after_text,
                &after_atom,
                0,
                false,
                &after_items,
                &nowrap_styles,
                &root,
            ),
            None,
            "the common-owner nowrap gate precedes the anywhere override"
        );
    }
    #[test]
    fn atomic_marker_uses_icu_gl_wj_zwj_rules_with_nbsp_compatibility() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let atom = |index| InlineAtom {
            source: 1_u8,
            owners: Vec::new(),
            index,
            fragment: Fragment::default(),
            line_width: 60.0,
            line_box_height: 60.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 60.0,
            line_height: 60.0,
        };
        for blocker in ['\u{2007}', '\u{2060}', '\u{200d}'] {
            let before_text = format!("a{blocker}");
            let before_index = before_text.len();
            let marked = inline_marker_text(&before_text, &[atom(before_index)]);
            let before_atom = atom(before_index);
            let (normal, _) = icu_line_candidates(
                &marked,
                root.line_break,
                root.word_break,
                root.overflow_wrap,
            );
            assert!(!normal.contains(&marked.find('\u{fffc}').unwrap()));
            assert!(!atomic_fixture_side_allowed(
                &before_text,
                &before_atom,
                true,
                &[],
                &HashMap::new(),
                &root,
            ));

            let after_text = format!("a{blocker}");
            let after_atom = atom(1);
            assert!(!atomic_fixture_side_allowed(
                &after_text,
                &after_atom,
                false,
                &[],
                &HashMap::new(),
                &root,
            ));

            let mut anywhere_style = root.clone();
            anywhere_style.line_break = CssLineBreak::Anywhere;
            assert_eq!(
                atomic_fixture_side_kind(
                    &before_text,
                    &before_atom,
                    true,
                    &[],
                    &HashMap::new(),
                    &anywhere_style,
                ),
                Some(SelectedBreakKind::Regular),
                "line-break:anywhere overrides {blocker:?} before an atom"
            );
            assert_eq!(
                atomic_fixture_side_kind(
                    &after_text,
                    &after_atom,
                    false,
                    &[],
                    &HashMap::new(),
                    &anywhere_style,
                ),
                Some(SelectedBreakKind::Regular),
                "line-break:anywhere overrides {blocker:?} after an atom"
            );
            let mut nowrap_anywhere_style = anywhere_style.clone();
            nowrap_anywhere_style.text_wrap_mode = TextWrapMode::Nowrap;
            assert_eq!(
                atomic_fixture_side_kind(
                    &before_text,
                    &before_atom,
                    true,
                    &[],
                    &HashMap::new(),
                    &nowrap_anywhere_style,
                ),
                None,
                "the NCA nowrap gate still suppresses anywhere before the atom"
            );
            assert_eq!(
                atomic_fixture_side_kind(
                    &after_text,
                    &after_atom,
                    false,
                    &[],
                    &HashMap::new(),
                    &nowrap_anywhere_style,
                ),
                None,
                "the NCA nowrap gate still suppresses anywhere after the atom"
            );

            let mut emergency_style = root.clone();
            emergency_style.overflow_wrap = CssOverflowWrap::Anywhere;
            assert_eq!(
                atomic_fixture_side_kind(
                    &before_text,
                    &before_atom,
                    true,
                    &[],
                    &HashMap::new(),
                    &emergency_style,
                ),
                Some(SelectedBreakKind::Emergency),
                "overflow-wrap:anywhere keeps its emergency classification"
            );
        }

        let nbsp = "a\u{00a0}";
        let inline = [atom(nbsp.len())];
        let marked = inline_marker_text(nbsp, &inline);
        let (normal, _) = icu_line_candidates(
            &marked,
            root.line_break,
            root.word_break,
            root.overflow_wrap,
        );
        assert!(!normal.contains(&marked.find('\u{fffc}').expect("atomic marker offset")));
        assert!(atomic_fixture_side_allowed(
            nbsp,
            &inline[0],
            true,
            &[],
            &HashMap::new(),
            &root,
        ));
    }
    #[test]
    fn atomic_inline_adds_regular_breaks_by_punctuation_and_nbsp_exception() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let atom = |index| InlineAtom {
            source: 1_u8,
            owners: Vec::new(),
            index,
            fragment: Fragment::default(),
            line_width: 1.0,
            line_box_height: 1.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 16.0,
            line_height: 20.0,
        };
        let no_styles = HashMap::new();
        let before_close = atom("a)".len());
        assert_eq!(
            atomic_fixture_side_kind("a)", &before_close, true, &[], &no_styles, &root),
            Some(SelectedBreakKind::Regular)
        );
        let after_open = atom(0);
        assert_eq!(
            atomic_fixture_side_kind("(a", &after_open, false, &[], &no_styles, &root),
            Some(SelectedBreakKind::Regular)
        );
        let before_gl = atom("a\u{2007}".len());
        assert_eq!(
            atomic_fixture_side_kind("a\u{2007}", &before_gl, true, &[], &no_styles, &root),
            None
        );
        let nbsp = "a\u{00a0}";
        let before_nbsp = atom(nbsp.len());
        assert_eq!(
            atomic_fixture_side_kind(nbsp, &before_nbsp, true, &[], &no_styles, &root),
            Some(SelectedBreakKind::Regular)
        );
    }

    #[test]
    fn atomic_boundaries_use_the_common_ancestor_white_space() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut styles = HashMap::new();
        let mut common = ComputedValues::default();
        common.text_wrap_mode = TextWrapMode::Wrap;
        styles.insert(10_u8, common);
        let mut child = ComputedValues::default();
        child.text_wrap_mode = TextWrapMode::Nowrap;
        styles.insert(11_u8, child.clone());
        styles.insert(12_u8, child);
        let mut items = vec![
            LogicalBreakItem::Cluster {
                text_range: 0..1,
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 0.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners: vec![10, 11],
                end_owners: vec![10, 11],
                advance: 1.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            },
            LogicalBreakItem::Cluster {
                text_range: 1..2,
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 0.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners: vec![10, 12],
                end_owners: vec![10, 12],
                advance: 1.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            },
        ];
        items.sort_by_key(|item| match item {
            LogicalBreakItem::Cluster { text_range, .. } => (text_range.start, 0),
            LogicalBreakItem::InlineBox { byte_index, .. } => (*byte_index, 1),
        });
        let atom = InlineAtom {
            source: 13,
            owners: vec![10],
            index: 1,
            fragment: Fragment::default(),
            line_width: 1.0,
            line_box_height: 1.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 10.0,
            line_height: 10.0,
        };
        items.push(LogicalBreakItem::InlineBox {
            byte_index: 1,
            source: 13_u8,
            owners: vec![10],
            insertion_order: 0,
            advance: 1.0,
            atomic: true,
        });
        items.sort_by_key(|item| match item {
            LogicalBreakItem::Cluster { text_range, .. } => (text_range.start, usize::MAX),
            LogicalBreakItem::InlineBox {
                byte_index,
                insertion_order,
                ..
            } => (*byte_index, insertion_order.saturating_add(1)),
        });

        assert!(atomic_fixture_side_allowed(
            "ab", &atom, true, &items, &styles, &root
        ));
        assert!(atomic_fixture_side_allowed(
            "ab", &atom, false, &items, &styles, &root
        ));
        styles.get_mut(&10).unwrap().text_wrap_mode = TextWrapMode::Nowrap;
        assert!(!atomic_fixture_side_allowed(
            "ab", &atom, true, &items, &styles, &root
        ));
        assert!(!atomic_fixture_side_allowed(
            "ab", &atom, false, &items, &styles, &root
        ));
    }

    #[test]
    fn adjacent_atoms_use_each_others_owner_chain_in_logical_order() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut common = ComputedValues::default();
        common.text_wrap_mode = TextWrapMode::Nowrap;
        let mut styles = HashMap::from([(10_u8, common)]);
        let atom = |source, insertion_order| InlineAtom {
            source,
            owners: vec![10],
            index: 0,
            fragment: Fragment::default(),
            line_width: 1.0,
            line_box_height: 1.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: insertion_order as f32,
            line_height: 1.0,
        };
        let atoms = [atom(11_u8, 1), atom(12_u8, 2)];
        let items = [
            LogicalBreakItem::InlineBox {
                byte_index: 0,
                source: 11_u8,
                owners: vec![10],
                insertion_order: 0,
                advance: 1.0,
                atomic: true,
            },
            LogicalBreakItem::InlineBox {
                byte_index: 0,
                source: 12_u8,
                owners: vec![10],
                insertion_order: 1,
                advance: 1.0,
                atomic: true,
            },
        ];
        assert_eq!(
            atomic_side_opportunity("", &atoms[0], 0, false, &items, &styles, &root),
            None
        );
        assert_eq!(
            atomic_side_opportunity("", &atoms[1], 1, true, &items, &styles, &root),
            None
        );

        styles.get_mut(&10).unwrap().text_wrap_mode = TextWrapMode::Wrap;
        assert_eq!(
            atomic_side_opportunity("", &atoms[0], 0, false, &items, &styles, &root),
            Some(SelectedBreakKind::Regular)
        );
        assert_eq!(
            atomic_side_opportunity("", &atoms[1], 1, true, &items, &styles, &root),
            Some(SelectedBreakKind::Regular)
        );
    }

    #[test]
    fn adjacent_atoms_break_the_middle_edge_despite_outer_glue() {
        let text = "a\u{2007}b";
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let styles = HashMap::new();
        let atom = |source, index| InlineAtom {
            source,
            owners: Vec::new(),
            index,
            fragment: Fragment::default(),
            line_width: 1.0,
            line_box_height: 1.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 16.0,
            line_height: 20.0,
        };
        let offset = "a\u{2007}".len();
        let atoms = [atom(1_u8, offset), atom(2_u8, offset)];
        let items = [
            LogicalBreakItem::Cluster {
                text_range: 0..offset,
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 16.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners: Vec::new(),
                end_owners: Vec::new(),
                advance: 1.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            },
            LogicalBreakItem::InlineBox {
                byte_index: offset,
                source: 1_u8,
                owners: Vec::new(),
                insertion_order: 0,
                advance: 1.0,
                atomic: true,
            },
            LogicalBreakItem::InlineBox {
                byte_index: offset,
                source: 2_u8,
                owners: Vec::new(),
                insertion_order: 1,
                advance: 1.0,
                atomic: true,
            },
            LogicalBreakItem::Cluster {
                text_range: offset..text.len(),
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 16.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners: Vec::new(),
                end_owners: Vec::new(),
                advance: 1.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            },
        ];
        assert_eq!(
            atomic_side_opportunity(text, &atoms[0], 0, true, &items, &styles, &root),
            None,
            "the first atom remains adjacent to the GL character"
        );
        assert_eq!(
            atomic_side_opportunity(text, &atoms[0], 0, false, &items, &styles, &root),
            Some(SelectedBreakKind::Regular)
        );
        assert_eq!(
            atomic_side_opportunity(text, &atoms[1], 1, true, &items, &styles, &root),
            Some(SelectedBreakKind::Regular),
            "the middle edge is bounded by the first atom, not the earlier GL"
        );
        assert_eq!(
            atomic_side_opportunity(text, &atoms[1], 1, false, &items, &styles, &root),
            Some(SelectedBreakKind::Regular)
        );
    }

    #[test]
    fn synthetic_inline_edges_do_not_hide_text_or_replace_the_nca_owner() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut common = ComputedValues::default();
        common.text_wrap_mode = TextWrapMode::Wrap;
        let mut child = ComputedValues::default();
        child.text_wrap_mode = TextWrapMode::Nowrap;
        let mut sibling = ComputedValues::default();
        sibling.text_wrap_mode = TextWrapMode::Wrap;
        let styles = HashMap::from([(10_u8, common), (11_u8, sibling), (12_u8, child)]);
        let atom = |index| InlineAtom {
            source: 13_u8,
            owners: vec![10, 12],
            index,
            fragment: Fragment::default(),
            line_width: 1.0,
            line_box_height: 1.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 16.0,
            line_height: 20.0,
        };

        let glue = "a\u{2007}";
        let glue_items = [
            LogicalBreakItem::Cluster {
                text_range: 0..glue.len(),
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 16.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners: vec![10, 12],
                end_owners: vec![10, 12],
                advance: 1.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            },
            LogicalBreakItem::InlineBox {
                byte_index: glue.len(),
                source: 11_u8,
                owners: vec![10, 11],
                insertion_order: 0,
                advance: 0.0,
                atomic: false,
            },
            LogicalBreakItem::InlineBox {
                byte_index: glue.len(),
                source: 13_u8,
                owners: vec![10, 12],
                insertion_order: 1,
                advance: 1.0,
                atomic: true,
            },
        ];
        assert_eq!(
            atomic_side_opportunity(
                glue,
                &atom(glue.len()),
                1,
                true,
                &glue_items,
                &styles,
                &root,
            ),
            None,
            "the synthetic edge must not hide the actual GL text neighbor"
        );

        let punctuation = "a)";
        let styled_items = [
            LogicalBreakItem::Cluster {
                text_range: 0..punctuation.len(),
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 16.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners: vec![10, 12],
                end_owners: vec![10, 12],
                advance: 1.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            },
            LogicalBreakItem::InlineBox {
                byte_index: punctuation.len(),
                source: 11_u8,
                owners: vec![10, 11],
                insertion_order: 0,
                advance: 0.0,
                atomic: false,
            },
            LogicalBreakItem::InlineBox {
                byte_index: punctuation.len(),
                source: 13_u8,
                owners: vec![10, 12],
                insertion_order: 1,
                advance: 1.0,
                atomic: true,
            },
        ];
        assert_eq!(
            atomic_side_opportunity(
                punctuation,
                &atom(punctuation.len()),
                1,
                true,
                &styled_items,
                &styles,
                &root,
            ),
            None,
            "the text span's nowrap owner is the NCA; the synthetic sibling is not"
        );
    }

    #[test]
    fn t1_shaped_60px_nowrap_inline_box_edges_have_a_failing_control() {
        let text = "aa cc  dd ee";
        let mut root = ComputedValues::default();
        root.color = "black".parse().expect("test text color");
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut nowrap_span = ComputedValues::default();
        nowrap_span.color = "black".parse().expect("test text color");
        nowrap_span.text_wrap_mode = TextWrapMode::Nowrap;
        let mut styles = HashMap::new();
        styles.insert(1_u8, nowrap_span.clone());
        let mut spans = vec![
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(1),
                owners: Vec::new(),
                style: root.clone(),
                range: 0..3,
            },
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(1),
                owners: vec![1],
                style: nowrap_span.clone(),
                range: 3..6,
            },
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(1),
                owners: vec![1],
                style: nowrap_span.clone(),
                range: 6..9,
            },
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(1),
                owners: Vec::new(),
                style: root.clone(),
                range: 9..text.len(),
            },
        ];
        let atom = InlineAtom {
            source: 2,
            owners: vec![1],
            index: 6,
            fragment: Fragment {
                x: 0.0,
                y: 0.0,
                width: 60.0,
                height: 16.0,
            },
            line_width: 60.0,
            line_box_height: 16.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 16.0,
            line_height: 16.0,
        };

        assert_eq!(text.len(), 12);
        let mut text_system = TextSystem::new();
        let shaped = text_system.shape(
            text,
            &mut spans,
            std::slice::from_ref(&atom),
            &styles,
            false,
            60.0,
            &root,
            None,
            None,
        );
        assert_eq!(shaped.break_stream.paragraph_text, text);
        assert!(shaped.break_stream.items.iter().any(|item| matches!(
            item,
            LogicalBreakItem::InlineBox {
                byte_index: 6,
                owners,
                atomic: true,
                ..
            } if owners == &[1]
        )));
        assert!(
            !shaped
                .break_stream
                .atomic_opportunities
                .iter()
                .any(|edge| { edge.byte_index == 6 })
        );

        styles.get_mut(&1).unwrap().text_wrap_mode = TextWrapMode::Wrap;
        for span in &mut spans {
            if span.owners.as_slice() == [1_u8] {
                span.style.text_wrap_mode = TextWrapMode::Wrap;
            }
        }
        let control = text_system.shape(
            text,
            &mut spans,
            std::slice::from_ref(&atom),
            &styles,
            false,
            60.0,
            &root,
            None,
            None,
        );
        assert!(
            control
                .break_stream
                .atomic_opportunities
                .iter()
                .any(|edge| edge.byte_index == 6 && edge.side == AtomicOpportunitySide::Before)
        );
        assert!(
            control
                .break_stream
                .atomic_opportunities
                .iter()
                .any(|edge| edge.byte_index == 6 && edge.side == AtomicOpportunitySide::After)
        );
    }

    #[test]
    fn wpt_031_text_before_atomic_inline_uses_common_ancestor_white_space() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut styles = HashMap::new();
        styles.insert(10_u8, root.clone());
        let mut pre = ComputedValues::default();
        pre.white_space_collapse = WhiteSpaceCollapse::Preserve;
        pre.text_wrap_mode = TextWrapMode::Nowrap;
        styles.insert(11_u8, pre.clone());
        styles.insert(12_u8, pre);
        let items = vec![LogicalBreakItem::Cluster {
            text_range: 0..1,
            contains_tab: false,
            contains_preserved_space: false,
            hangs_trailing_space: false,
            font: None,
            font_size: 0.0,
            normalized_coords: Vec::new(),
            source_mappings: Vec::new(),
            start_owners: vec![10, 11],
            end_owners: vec![10, 11],
            advance: 60.0,
            glyphs: Vec::new(),
            soft_break: false,
            hard_break: false,
            rtl: false,
        }];
        let atom = InlineAtom {
            source: 13,
            owners: vec![10, 12],
            index: 1,
            fragment: Fragment::default(),
            line_width: 60.0,
            line_box_height: 60.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 60.0,
            line_height: 60.0,
        };
        let mut items = items;
        items.push(LogicalBreakItem::InlineBox {
            byte_index: 1,
            source: 13_u8,
            owners: vec![10, 12],
            insertion_order: 0,
            advance: 60.0,
            atomic: true,
        });

        assert!(atomic_fixture_side_allowed(
            "X", &atom, true, &items, &styles, &root
        ));
        styles.get_mut(&10).unwrap().text_wrap_mode = TextWrapMode::Nowrap;
        assert!(!atomic_fixture_side_allowed(
            "X", &atom, true, &items, &styles, &root
        ));
    }

    #[test]
    fn wpt_032_atomic_inline_before_text_uses_common_ancestor_white_space() {
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut styles = HashMap::new();
        styles.insert(10_u8, root.clone());
        let mut pre = ComputedValues::default();
        pre.white_space_collapse = WhiteSpaceCollapse::Preserve;
        pre.text_wrap_mode = TextWrapMode::Nowrap;
        styles.insert(11_u8, pre.clone());
        styles.insert(12_u8, pre);
        let mut items = vec![LogicalBreakItem::Cluster {
            text_range: 0..1,
            contains_tab: false,
            contains_preserved_space: false,
            hangs_trailing_space: false,
            font: None,
            font_size: 0.0,
            normalized_coords: Vec::new(),
            source_mappings: Vec::new(),
            start_owners: vec![10, 12],
            end_owners: vec![10, 12],
            advance: 60.0,
            glyphs: Vec::new(),
            soft_break: false,
            hard_break: false,
            rtl: false,
        }];
        let atom = InlineAtom {
            source: 13,
            owners: vec![10, 11],
            index: 0,
            fragment: Fragment::default(),
            line_width: 60.0,
            line_box_height: 60.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 60.0,
            line_height: 60.0,
        };
        items.push(LogicalBreakItem::InlineBox {
            byte_index: 0,
            source: 13_u8,
            owners: vec![10, 11],
            insertion_order: 0,
            advance: 60.0,
            atomic: true,
        });

        assert!(atomic_fixture_side_allowed(
            "X", &atom, false, &items, &styles, &root
        ));
        styles.get_mut(&10).unwrap().text_wrap_mode = TextWrapMode::Nowrap;
        assert!(!atomic_fixture_side_allowed(
            "X", &atom, false, &items, &styles, &root
        ));
    }

    #[test]
    fn selected_break_mapping_uses_logical_ranges_and_atom_insertion_order() {
        let rtl = selected_break_position(
            0..2,
            SelectedBreakKind::Regular,
            &[],
            &[],
            &[LogicalBreakItem::<u8>::Cluster {
                text_range: 0..2,
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 0.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners: Vec::new(),
                end_owners: Vec::new(),
                advance: 10.0,
                glyphs: Vec::new(),
                soft_break: true,
                hard_break: false,
                rtl: true,
            }],
        )
        .unwrap();
        assert_eq!(rtl.byte_index, 2);
        assert_eq!(rtl.kind, SelectedBreakKind::Regular);
        assert_eq!(rtl.location, SelectedBreakLocation::Text);

        let adjacent_atoms = [
            LogicalBreakItem::InlineBox {
                byte_index: 1,
                source: 1_u8,
                owners: Vec::new(),
                insertion_order: 2,
                advance: 1.0,
                atomic: true,
            },
            LogicalBreakItem::InlineBox {
                byte_index: 1,
                source: 2_u8,
                owners: Vec::new(),
                insertion_order: 3,
                advance: 1.0,
                atomic: true,
            },
        ];
        let between = selected_break_position(
            1..1,
            SelectedBreakKind::Emergency,
            &[2],
            &[3],
            &adjacent_atoms,
        )
        .unwrap();
        assert_eq!(
            between.location,
            SelectedBreakLocation::BetweenInlines {
                after: Some(2),
                before: Some(3),
            }
        );

        let synthetic_edge = [LogicalBreakItem::InlineBox {
            byte_index: 1,
            source: 4_u8,
            owners: Vec::new(),
            insertion_order: 4,
            advance: 0.0,
            atomic: false,
        }];
        let text_break =
            selected_break_position(0..1, SelectedBreakKind::Regular, &[4], &[], &synthetic_edge)
                .unwrap();
        assert_eq!(text_break.location, SelectedBreakLocation::Text);
    }

    #[test]
    fn disappearing_space_uses_its_direct_white_space_owner() {
        let text = "a b";
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut direct_space_owner = ComputedValues::default();
        direct_space_owner.text_wrap_mode = TextWrapMode::Nowrap;
        direct_space_owner.line_break = CssLineBreak::Loose;
        direct_space_owner.word_break = CssWordBreak::BreakAll;
        direct_space_owner.overflow_wrap = CssOverflowWrap::Anywhere;
        let mut styles = HashMap::new();
        styles.insert(1_u8, direct_space_owner.clone());
        let items = vec![
            LogicalBreakItem::Cluster {
                text_range: 0..2,
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 0.0,
                normalized_coords: Vec::new(),
                source_mappings: vec![SourceSlice {
                    text_range: 1..2,
                    source: Some(1),
                    span_range: 1..2,
                    owners: vec![1],
                    break_style: BreakStyle::from(&direct_space_owner),
                }],
                start_owners: vec![1],
                end_owners: vec![1],
                advance: 2.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            },
            LogicalBreakItem::Cluster {
                text_range: 2..3,
                contains_tab: false,
                contains_preserved_space: false,
                hangs_trailing_space: false,
                font: None,
                font_size: 0.0,
                normalized_coords: Vec::new(),
                source_mappings: Vec::new(),
                start_owners: Vec::new(),
                end_owners: Vec::new(),
                advance: 1.0,
                glyphs: Vec::new(),
                soft_break: false,
                hard_break: false,
                rtl: false,
            },
        ];

        assert!(!boundary_allows_wrap(text, 2, &items, &styles, &root));
        let effective = boundary_style(text, 2, &items, &styles, &root);
        assert_eq!(effective.text_wrap_mode, TextWrapMode::Nowrap);
        assert_eq!(effective.line_break, CssLineBreak::Loose);
        assert_eq!(effective.word_break, CssWordBreak::BreakAll);
        assert_eq!(effective.overflow_wrap, CssOverflowWrap::Anywhere);
        let mut control = items.clone();
        if let LogicalBreakItem::Cluster {
            source_mappings, ..
        } = &mut control[0]
        {
            source_mappings[0].break_style.text_wrap_mode = TextWrapMode::Wrap;
            source_mappings[0].break_style.line_break = CssLineBreak::Strict;
            source_mappings[0].break_style.word_break = CssWordBreak::KeepAll;
            source_mappings[0].break_style.overflow_wrap = CssOverflowWrap::Normal;
        }
        assert!(boundary_allows_wrap(text, 2, &control, &styles, &root));
        let effective = boundary_style(text, 2, &control, &styles, &root);
        assert_eq!(effective.line_break, CssLineBreak::Strict);
        assert_eq!(effective.word_break, CssWordBreak::KeepAll);
        assert_eq!(effective.overflow_wrap, CssOverflowWrap::Normal);
    }

    #[test]
    fn shaped_stream_keeps_utf8_source_ranges_and_permits_selected_breaks() {
        let mut text_system = TextSystem::new();
        let mut style = ComputedValues::default();
        style.color = "black".parse().expect("test text color");
        let text = "é a";
        let mut spans = vec![SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(7_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        let shaped = text_system.shape(
            text,
            &mut spans,
            &[],
            &HashMap::new(),
            false,
            1.0,
            &style,
            None,
            None,
        );

        let clusters = shaped
            .break_stream
            .items
            .iter()
            .filter_map(|item| match item {
                LogicalBreakItem::Cluster {
                    text_range,
                    source_mappings,
                    ..
                } => Some((text_range, source_mappings)),
                LogicalBreakItem::InlineBox { .. } => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(shaped.break_stream.paragraph_text, text);
        assert!(shaped.break_stream.items.iter().any(|item| matches!(
            item,
            LogicalBreakItem::Cluster {
                font: Some(_),
                font_size,
                ..
            } if *font_size > 0.0
        )));
        assert!(clusters.iter().any(|(range, mappings)| {
            **range == (0..2)
                && mappings.iter().any(|mapping| {
                    mapping.source == Some(7)
                        && mapping.text_range == (0..2)
                        && mapping.span_range == (0..2)
                })
        }));
        assert!(!shaped.break_stream.selected_breaks.is_empty());
        assert!(shaped.break_stream.selected_breaks_are_permitted());
        assert!(!shaped.break_stream.candidate_offsets.contains(&1));
        let mut control = shaped.break_stream.clone();
        control.candidate_offsets.clear();
        control.emergency_candidate_offsets.clear();
        control.atomic_opportunities.clear();
        assert!(!control.selected_breaks_are_permitted());
    }

    #[test]
    fn correct_today_css_text_and_line_box_breaks_are_candidates() {
        // Mirrors every property arm in
        // css_text_lane::overflow_wrap_and_word_break_wrap_unbreakable_words,
        // using its exact word, font, size, and width. The normal case has no
        // interior candidate; each current wrapping case must expose the
        // selected logical breaks through its correct opportunity class.
        let word = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";
        let cases = [
            (
                "normal",
                CssOverflowWrap::Normal,
                CssWordBreak::Normal,
                false,
                None,
            ),
            (
                "overflow-wrap:break-word",
                CssOverflowWrap::BreakWord,
                CssWordBreak::Normal,
                false,
                Some(SelectedBreakKind::Emergency),
            ),
            (
                "overflow-wrap:anywhere",
                CssOverflowWrap::Anywhere,
                CssWordBreak::Normal,
                false,
                Some(SelectedBreakKind::Emergency),
            ),
            (
                "word-wrap:break-word alias",
                CssOverflowWrap::BreakWord,
                CssWordBreak::Normal,
                false,
                Some(SelectedBreakKind::Emergency),
            ),
            (
                "word-break:break-all",
                CssOverflowWrap::Normal,
                CssWordBreak::BreakAll,
                false,
                Some(SelectedBreakKind::Regular),
            ),
            (
                "legacy word-break:break-word",
                CssOverflowWrap::Normal,
                CssWordBreak::BreakWord,
                false,
                Some(SelectedBreakKind::Emergency),
            ),
            (
                "nested overflow-wrap:anywhere",
                CssOverflowWrap::Normal,
                CssWordBreak::Normal,
                true,
                Some(SelectedBreakKind::Emergency),
            ),
        ];
        for (label, overflow_wrap, word_break, nested, expected_kind) in cases {
            let mut root_style = ComputedValues::default();
            root_style.color = "black".parse().expect("test text color");
            root_style.font_family = CssFontFamily::Named("sans-serif".into());
            root_style.font_size = CssFontSize::Value("16px".parse().expect("16px font size"));
            root_style.line_height =
                CssLineHeight::Value("20px".parse().expect("20px line height"));
            let mut span_style = root_style.clone();
            span_style.overflow_wrap = overflow_wrap;
            span_style.word_break = word_break;
            let owners = if nested { vec![9_u8] } else { Vec::new() };
            let mut inline_styles = HashMap::new();
            if nested {
                span_style.overflow_wrap = CssOverflowWrap::Anywhere;
                root_style.overflow_wrap = CssOverflowWrap::Normal;
                root_style.word_break = CssWordBreak::Normal;
                inline_styles.insert(9_u8, span_style.clone());
            } else {
                root_style.overflow_wrap = overflow_wrap;
                root_style.word_break = word_break;
            }
            let mut spans = vec![SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(1_u8),
                owners,
                style: span_style,
                range: 0..word.len(),
            }];
            let stream = shape_fixture_stream(
                word,
                &mut spans,
                &[],
                &inline_styles,
                &root_style,
                100.0,
                None,
            );
            if let Some(expected_kind) = expected_kind {
                assert!(!stream.selected_breaks.is_empty(), "{label} must wrap");
                assert!(
                    stream.items.iter().any(|item| matches!(
                        item,
                        LogicalBreakItem::Cluster {
                            soft_break: true,
                            ..
                        }
                    )),
                    "{label} retains the finite Parley soft-break flag"
                );
                assert!(
                    stream
                        .selected_breaks
                        .iter()
                        .all(|selected| selected.kind == expected_kind),
                    "{label} selected ordinary/emergency kinds: {:?}",
                    stream.selected_breaks
                );
            } else {
                assert!(
                    stream.selected_breaks.is_empty(),
                    "{label} overflows intact"
                );
                assert!(
                    !stream
                        .candidate_offsets
                        .iter()
                        .any(|offset| 0 < *offset && *offset < word.len()),
                    "{label} must not gain ordinary internal opportunities"
                );
                assert!(
                    !stream
                        .emergency_candidate_offsets
                        .iter()
                        .any(|offset| 0 < *offset && *offset < word.len()),
                    "{label} must not gain emergency internal opportunities"
                );
            }
            assert!(
                stream.selected_breaks_are_permitted(),
                "{label} selected breaks must match their exact ordinary/emergency candidates"
            );
        }
        // Mirrors the `wrapped-atom` line-box fixture in
        // tests/line_box_model.rs: ordinary word spaces and an 80px inline
        // atom compete for line endings in a 160px block.
        let text = "aaaa bbbb cccc  dddd eeee ffff";
        let mut style = ComputedValues::default();
        style.color = "black".parse().expect("test text color");
        style.font_family = CssFontFamily::Named("Ahem".into());
        style.font_size = CssFontSize::Value("16px".parse().expect("16px font size"));
        style.line_height = CssLineHeight::Value("20px".parse().expect("20px line height"));
        let mut spans = vec![SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        let atom = InlineAtom {
            source: 2_u8,
            owners: Vec::new(),
            index: 15,
            fragment: Fragment {
                x: 0.0,
                y: 0.0,
                width: 80.0,
                height: 40.0,
            },
            line_width: 80.0,
            line_box_height: 40.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            edge: false,
            paint: true,
            marker: false,
            empty_line: false,
            vertical_align: VerticalAlign::Baseline,
            font_size: 16.0,
            line_height: 20.0,
        };
        let ahem = include_bytes!("../../../tests/wpt/tests/fonts/Ahem.ttf");
        let line_box = shape_fixture_stream(
            text,
            &mut spans,
            std::slice::from_ref(&atom),
            &HashMap::new(),
            &style,
            160.0,
            Some(ahem),
        );
        assert!(!line_box.selected_breaks.is_empty());
        assert!(line_box.selected_breaks_are_permitted());
    }

    #[test]
    fn correct_today_css_text_contexts_keep_current_breaks_and_prohibitions() {
        let mut base = ComputedValues::default();
        base.color = "black".parse().expect("test text color");
        base.font_family = CssFontFamily::Named("sans-serif".into());
        base.font_size = CssFontSize::Value("16px".parse().expect("16px font size"));
        base.line_height = CssLineHeight::Value("20px".parse().expect("20px line height"));

        // Exact text and child/block widths from
        // css_text_lane::word_break_keep_all_keeps_cjk_runs_together.
        let cjk = "\u{4e2d}\u{6587}\u{4e2d}\u{6587}\u{4e2d}\u{6587}\u{4e2d}\u{6587}";
        let mut normal = base.clone();
        let normal_spans = &mut [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1),
            owners: Vec::new(),
            style: normal.clone(),
            range: 0..cjk.len(),
        }];
        let normal_stream =
            shape_fixture_stream(cjk, normal_spans, &[], &HashMap::new(), &normal, 60.0, None);
        assert!(!normal_stream.selected_breaks.is_empty());
        assert!(normal_stream.selected_breaks_are_permitted());
        normal.word_break = CssWordBreak::KeepAll;
        let keep_spans = &mut [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1),
            owners: Vec::new(),
            style: normal.clone(),
            range: 0..cjk.len(),
        }];
        let keep_stream =
            shape_fixture_stream(cjk, keep_spans, &[], &HashMap::new(), &normal, 60.0, None);
        assert!(keep_stream.selected_breaks.is_empty());
        assert!(
            !keep_stream
                .candidate_offsets
                .iter()
                .any(|offset| 0 < *offset && *offset < cjk.len())
        );
        assert!(
            !keep_stream
                .emergency_candidate_offsets
                .iter()
                .any(|offset| 0 < *offset && *offset < cjk.len())
        );

        // Exact two-span text, white-space ownership, sans-serif font, and
        // 120px block from css_text_lane::nowrap_inline_inside_a_wrapping_block.
        let nowrap_text = "aaaa bbbb cccc dddd eeee";
        let nowrap_root = base.clone();
        let mut nowrap_span = base.clone();
        nowrap_span.text_wrap_mode = TextWrapMode::Nowrap;
        let mut following_span = base.clone();
        following_span.text_wrap_mode = TextWrapMode::Wrap;
        let styles = HashMap::from([(1_u8, nowrap_span.clone()), (2_u8, following_span.clone())]);
        let first_end = "aaaa bbbb cccc dddd".len();
        let separator_end = first_end + 1;
        let mut nowrap_spans = vec![
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(1),
                owners: vec![1],
                style: nowrap_span,
                range: 0..first_end,
            },
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(2),
                owners: Vec::new(),
                style: nowrap_root.clone(),
                range: first_end..separator_end,
            },
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(3),
                owners: vec![2],
                style: following_span,
                range: separator_end..nowrap_text.len(),
            },
        ];
        let nowrap_stream = shape_fixture_stream(
            nowrap_text,
            &mut nowrap_spans,
            &[],
            &styles,
            &nowrap_root,
            120.0,
            None,
        );
        for offset in [5, 10, 15] {
            assert!(!nowrap_stream.candidate_offsets.contains(&offset));
            assert!(!nowrap_stream.emergency_candidate_offsets.contains(&offset));
        }
        assert!(nowrap_stream.candidate_offsets.contains(&separator_end));
        assert!(
            nowrap_stream
                .selected_breaks
                .iter()
                .any(|selected| selected.byte_index == separator_end)
        );
        assert!(nowrap_stream.selected_breaks_are_permitted());

        // The pre-line fixture's effective text has collapsed spaces but
        // retains the segment break; the exact block is 300px wide.
        let pre_line_text = "ab\ncd";
        let mut pre_line = base.clone();
        pre_line.white_space_collapse = WhiteSpaceCollapse::PreserveBreaks;
        let mut pre_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1),
            owners: Vec::new(),
            style: pre_line.clone(),
            range: 0..pre_line_text.len(),
        }];
        let pre_stream = shape_fixture_stream(
            pre_line_text,
            &mut pre_spans,
            &[],
            &HashMap::new(),
            &pre_line,
            300.0,
            None,
        );
        assert!(pre_stream.candidate_offsets.contains(&3));
        assert!(pre_stream.items.iter().any(|item| matches!(
            item,
            LogicalBreakItem::Cluster {
                hard_break: true,
                ..
            }
        )));
        assert!(pre_stream.selected_breaks_are_permitted());

        // Exact preserved-tab content from preserved_tabs_advance_to_tab_stops.
        let tab_text = "ab\tx\n\tx";
        let mut preserved = base.clone();
        preserved.font_family = CssFontFamily::Named("monospace".into());
        preserved.white_space_collapse = WhiteSpaceCollapse::Preserve;
        let mut tab_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1),
            owners: Vec::new(),
            style: preserved.clone(),
            range: 0..tab_text.len(),
        }];
        let tab_stream = shape_fixture_stream(
            tab_text,
            &mut tab_spans,
            &[],
            &HashMap::new(),
            &preserved,
            800.0,
            None,
        );
        assert!(tab_stream.items.iter().any(|item| matches!(
            item,
            LogicalBreakItem::Cluster {
                contains_tab: true,
                ..
            }
        )));
        assert!(tab_stream.selected_breaks_are_permitted());

        // `<br>` is represented by the forced segment break in the shaped
        // stream. It is not treated as a regular/emergency word opportunity.
        let forced_text = "one\ntwo";
        let mut forced_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1),
            owners: Vec::new(),
            style: base.clone(),
            range: 0..forced_text.len(),
        }];
        let forced_stream = shape_fixture_stream(
            forced_text,
            &mut forced_spans,
            &[],
            &HashMap::new(),
            &base,
            300.0,
            None,
        );
        assert!(forced_stream.candidate_offsets.contains(&4));
        assert!(forced_stream.items.iter().any(|item| matches!(
            item,
            LogicalBreakItem::Cluster {
                hard_break: true,
                ..
            }
        )));
        assert!(forced_stream.selected_breaks.is_empty());

        // Exact ideographic-space fixture text, monospace 25px/25px, 2ch
        // (50px) block and overflow-wrap:anywhere.
        let ideographic_text = "XX\u{3000}XX";
        let mut ideographic = ComputedValues::default();
        ideographic.color = "black".parse().expect("test text color");
        ideographic.font_family = CssFontFamily::Named("monospace".into());
        ideographic.font_size = CssFontSize::Value("25px".parse().expect("25px font size"));
        ideographic.line_height = CssLineHeight::Value("25px".parse().expect("25px line height"));
        ideographic.overflow_wrap = CssOverflowWrap::Anywhere;
        let mut ideographic_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1),
            owners: Vec::new(),
            style: ideographic.clone(),
            range: 0..ideographic_text.len(),
        }];
        let ideographic_stream = shape_fixture_stream(
            ideographic_text,
            &mut ideographic_spans,
            &[],
            &HashMap::new(),
            &ideographic,
            50.0,
            None,
        );
        assert!(!ideographic_stream.selected_breaks.is_empty());
        assert!(ideographic_stream.selected_breaks_are_permitted());

        // The existing manual-vs-none fixture compares the same SHY word,
        // sans-serif 16px/20px and 40px block after its actual text transform.
        let shy_word = "ab\u{00ad}cd\u{00ad}ef\u{00ad}gh\u{00ad}ij\u{00ad}kl\u{00ad}mn\u{00ad}op";
        let mut manual = base.clone();
        manual.hyphens = Hyphens::Manual;
        let manual_text = transform_text(shy_word, &manual);
        let mut manual_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1),
            owners: Vec::new(),
            style: manual.clone(),
            range: 0..manual_text.len(),
        }];
        let manual_stream = shape_fixture_stream(
            &manual_text,
            &mut manual_spans,
            &[],
            &HashMap::new(),
            &manual,
            40.0,
            None,
        );
        assert!(!manual_stream.selected_breaks.is_empty());
        assert!(manual_stream.selected_breaks_are_permitted());
        let mut no_hyphens = manual.clone();
        no_hyphens.hyphens = Hyphens::None;
        let no_hyphens_text = transform_text(shy_word, &no_hyphens);
        let mut no_hyphens_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1),
            owners: Vec::new(),
            style: no_hyphens.clone(),
            range: 0..no_hyphens_text.len(),
        }];
        let no_hyphens_stream = shape_fixture_stream(
            &no_hyphens_text,
            &mut no_hyphens_spans,
            &[],
            &HashMap::new(),
            &no_hyphens,
            40.0,
            None,
        );
        assert!(no_hyphens_stream.selected_breaks.is_empty());
        assert!(
            !no_hyphens_stream
                .candidate_offsets
                .iter()
                .any(|offset| 0 < *offset && *offset < no_hyphens_text.len())
        );
        assert!(no_hyphens_stream.selected_breaks_are_permitted());
    }

    #[test]
    fn shaped_stream_retains_tabs_and_trailing_hanging_space_metadata() {
        let mut text_system = TextSystem::new();
        let mut style = ComputedValues::default();
        style.color = "black".parse().expect("test text color");
        style.white_space_collapse = WhiteSpaceCollapse::Preserve;
        style.text_wrap_mode = TextWrapMode::Wrap;
        let text = "a \tb ";
        let mut spans = vec![SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        let shaped = text_system.shape(
            text,
            &mut spans,
            &[],
            &HashMap::new(),
            false,
            60.0,
            &style,
            None,
            None,
        );

        assert_eq!(shaped.break_stream.paragraph_text, text);
        assert!(shaped.break_stream.items.iter().any(|item| matches!(
            item,
            LogicalBreakItem::Cluster {
                contains_tab: true,
                ..
            }
        )));
        assert!(shaped.break_stream.items.iter().any(|item| matches!(
            item,
            LogicalBreakItem::Cluster {
                contains_preserved_space: true,
                hangs_trailing_space: true,
                ..
            }
        )));
    }

    #[test]
    fn retained_forced_break_cluster_keeps_finite_hard_flag() {
        let text = "one\ntwo";
        let mut style = ComputedValues::default();
        style.color = "black".parse().expect("test text color");
        style.white_space_collapse = WhiteSpaceCollapse::PreserveBreaks;
        style.text_wrap_mode = TextWrapMode::Nowrap;
        let mut spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        let stream =
            shape_fixture_stream(text, &mut spans, &[], &HashMap::new(), &style, 300.0, None);
        assert!(stream.items.iter().any(|item| matches!(
            item,
            LogicalBreakItem::Cluster {
                hard_break: true,
                ..
            }
        )));
    }

    #[test]
    fn forced_break_boundary_is_a_regular_candidate() {
        let text = "one\ntwo";
        let mut style = ComputedValues::default();
        style.color = "black".parse().expect("test text color");
        style.white_space_collapse = WhiteSpaceCollapse::PreserveBreaks;
        style.text_wrap_mode = TextWrapMode::Nowrap;
        let mut spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        let stream =
            shape_fixture_stream(text, &mut spans, &[], &HashMap::new(), &style, 300.0, None);
        assert!(stream.candidate_offsets.contains(&4));
        assert!(stream.selected_breaks.is_empty());
    }

    #[test]
    fn ideographic_space_fixture_keeps_its_opportunity_class() {
        let text = "XX\u{3000}XX";
        let mut style = ComputedValues::default();
        style.color = "black".parse().expect("test text color");
        style.font_family = CssFontFamily::Named("monospace".into());
        style.font_size = CssFontSize::Value("25px".parse().expect("25px font size"));
        style.line_height = CssLineHeight::Value("25px".parse().expect("25px line height"));
        style.overflow_wrap = CssOverflowWrap::Anywhere;
        let mut spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        let stream =
            shape_fixture_stream(text, &mut spans, &[], &HashMap::new(), &style, 50.0, None);
        assert!(stream.candidate_offsets.contains(&5));
        assert!(
            stream
                .selected_breaks
                .iter()
                .any(|selected| selected.byte_index == 5)
        );
        assert!(stream.selected_breaks_are_permitted());
    }

    #[test]
    fn manual_soft_hyphen_breaks_survive_while_hyphens_none_removes_them() {
        let source = "ab\u{00ad}cd\u{00ad}ef\u{00ad}gh\u{00ad}ij\u{00ad}kl\u{00ad}mn\u{00ad}op";
        let mut style = ComputedValues::default();
        style.color = "black".parse().expect("test text color");
        style.font_family = CssFontFamily::Named("sans-serif".into());
        style.font_size = CssFontSize::Value("16px".parse().expect("16px font size"));
        style.line_height = CssLineHeight::Value("20px".parse().expect("20px line height"));
        style.hyphens = Hyphens::Manual;
        let manual_text = transform_text(source, &style);
        let mut manual_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..manual_text.len(),
        }];
        let manual = shape_fixture_stream(
            &manual_text,
            &mut manual_spans,
            &[],
            &HashMap::new(),
            &style,
            40.0,
            None,
        );
        assert!(!manual.selected_breaks.is_empty());
        assert!(manual.selected_breaks_are_permitted());

        style.hyphens = Hyphens::None;
        let no_hyphens_text = transform_text(source, &style);
        let mut no_hyphens_spans = [SourceSpan {
            first_letter: false,
            selectable: true,
            source: Some(1_u8),
            owners: Vec::new(),
            style: style.clone(),
            range: 0..no_hyphens_text.len(),
        }];
        let no_hyphens = shape_fixture_stream(
            &no_hyphens_text,
            &mut no_hyphens_spans,
            &[],
            &HashMap::new(),
            &style,
            40.0,
            None,
        );
        assert!(no_hyphens.selected_breaks.is_empty());
        assert!(
            !no_hyphens
                .candidate_offsets
                .iter()
                .any(|offset| { 0 < *offset && *offset < no_hyphens_text.len() })
        );
    }

    #[test]
    fn malformed_woff2_is_rejected_before_font_registration() {
        assert!(normalized_font_bytes(b"wOF2not-a-font".to_vec()).is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn valid_woff2_is_decoded_to_sfnt_with_its_nko_glyph() {
        use read_fonts::TableProvider;

        let woff2 = include_bytes!("../tests/data/NotoSansNko-regular-webfont.woff2");
        assert!(woff2.starts_with(b"wOF2"));
        let sfnt = normalized_font_bytes(woff2.to_vec()).expect("valid WOFF2 must sanitize");
        assert!(sfnt.starts_with(b"\0\x01\0\0"));
        let font = read_fonts::FontRef::new(&sfnt).expect("sanitized SFNT must parse");
        let glyph = font
            .cmap()
            .expect("NKo font must have a character map")
            .map_codepoint(0x07cau32)
            .expect("NKo letter A must retain its glyph");
        assert_ne!(glyph.to_u32(), 0);
        assert!(glyph.to_u32() < u32::from(font.maxp().unwrap().num_glyphs()));
        assert_eq!(normalized_font_bytes(sfnt.clone()), Some(sfnt));
    }

    #[cfg(target_arch = "wasm32")]
    #[test]
    fn wasm_rejects_woff2_without_native_sanitizer() {
        assert!(normalized_font_bytes(b"wOF2opaque".to_vec()).is_none());
    }

    #[test]
    fn sfnt_font_bytes_keep_their_existing_identity() {
        let bytes = b"\0\x01\0\0existing-sfnt".to_vec();
        assert_eq!(normalized_font_bytes(bytes.clone()), Some(bytes));
    }

    #[test]
    fn adjacent_inline_text_nodes_do_not_create_a_collapsed_space() {
        let style = ComputedValues::default();
        let mut text = String::new();

        append_inline_text(&mut text, "12", &style);
        append_inline_text(&mut text, "34", &style);

        assert_eq!(text, "1234");
    }

    #[test]
    fn forced_line_break_is_not_collapsed_to_a_space() {
        let style = ComputedValues::default();
        let mut text = String::new();

        append_inline_text(&mut text, "12", &style);
        assert_eq!(append_forced_line_break(&mut text), 2);
        append_inline_text(&mut text, "34", &style);

        assert_eq!(text, "12\n34");
    }

    #[test]
    fn text_directive_matches_contextual_range_across_retained_sources() {
        let mut frame = TextFrame::<u8>::default();
        frame.text_order = vec![1, 2];
        frame.text_values.insert(1, "prefix start ".to_owned());
        frame.text_values.insert(2, "end suffix".to_owned());
        frame.text_groups.insert(1, 0);
        frame.text_groups.insert(2, 0);

        assert_eq!(
            frame.find_text_directive_range(&TextDirective {
                prefix: Some("prefix".to_owned()),
                start: "start".to_owned(),
                end: Some("end".to_owned()),
                suffix: Some("suffix".to_owned()),
            }),
            Some(TextRange {
                anchor_node: 1,
                anchor_offset: 7,
                focus_node: 2,
                focus_offset: 3,
            })
        );
    }

    #[test]
    fn text_directive_skips_occurrences_without_the_required_context() {
        let mut frame = TextFrame::<u8>::default();
        frame.text_order = vec![1];
        frame
            .text_values
            .insert(1, "start wrong prefix start right suffix".to_owned());
        frame.text_groups.insert(1, 0);

        assert_eq!(
            frame.find_text_directive_range(&TextDirective {
                prefix: Some("prefix".to_owned()),
                start: "start".to_owned(),
                end: None,
                suffix: Some("right".to_owned()),
            }),
            Some(TextRange {
                anchor_node: 1,
                anchor_offset: 19,
                focus_node: 1,
                focus_offset: 24,
            })
        );
    }

    fn boundary_test_cluster(
        text_range: Range<usize>,
        start_owners: &[u8],
        end_owners: &[u8],
        source_mappings: Vec<SourceSlice<u8>>,
    ) -> LogicalBreakItem<u8> {
        LogicalBreakItem::Cluster {
            text_range,
            contains_tab: false,
            contains_preserved_space: false,
            hangs_trailing_space: false,
            font: None,
            font_size: 0.0,
            normalized_coords: Vec::new(),
            source_mappings,
            start_owners: start_owners.to_vec(),
            end_owners: end_owners.to_vec(),
            advance: 0.0,
            glyphs: Vec::new(),
            soft_break: false,
            hard_break: false,
            rtl: false,
        }
    }

    fn boundary_test_atom(byte_index: usize, insertion_order: usize) -> LogicalBreakItem<u8> {
        LogicalBreakItem::InlineBox {
            byte_index,
            source: insertion_order as u8,
            owners: vec![9],
            insertion_order,
            advance: 1.0,
            atomic: true,
        }
    }

    fn boundary_test_mapping(text_range: Range<usize>, style: &ComputedValues) -> SourceSlice<u8> {
        SourceSlice {
            span_range: 0..text_range.len(),
            text_range,
            source: Some(1),
            owners: vec![1],
            break_style: BreakStyle::from(style),
        }
    }

    fn assert_boundary_index_matches_scan(
        text: &str,
        items: &[LogicalBreakItem<u8>],
        inline_styles: &HashMap<u8, ComputedValues>,
        root_style: &ComputedValues,
    ) {
        let index = BoundaryIndex::new(text, items);
        for offset in 0..=text.len() {
            for before in [true, false] {
                assert_eq!(
                    index.adjacent_owners(offset, before),
                    adjacent_cluster_owners(offset, items, before),
                    "owners at byte {offset}, before={before}"
                );
            }
            assert_eq!(
                index.style(offset, inline_styles, root_style),
                boundary_style(text, offset, items, inline_styles, root_style),
                "style at byte {offset}"
            );
        }
    }

    #[test]
    fn boundary_index_matches_scan_for_ties_gaps_overlaps_and_atoms() {
        let text = "ab c\u{3000}de ";
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let mut ineligible = root.clone();
        ineligible.white_space_collapse = WhiteSpaceCollapse::Preserve;
        ineligible.text_wrap_mode = TextWrapMode::Nowrap;
        let mut collapsed_first = root.clone();
        collapsed_first.white_space_collapse = WhiteSpaceCollapse::Collapse;
        collapsed_first.text_wrap_mode = TextWrapMode::Nowrap;
        collapsed_first.line_break = CssLineBreak::Loose;
        let mut collapsed_later = root.clone();
        collapsed_later.white_space_collapse = WhiteSpaceCollapse::PreserveBreaks;
        collapsed_later.text_wrap_mode = TextWrapMode::Wrap;
        collapsed_later.word_break = CssWordBreak::KeepAll;
        let mut style_map = HashMap::new();
        style_map.insert(1, collapsed_first.clone());
        style_map.insert(2, collapsed_later.clone());
        style_map.insert(3, ineligible.clone());

        // The first three clusters tie at byte 3 and overlap. The source
        // mappings deliberately put an ineligible white-space style first,
        // followed by two eligible owners for the same disappearing space.
        // The final clusters tie at byte 8 and leave a gap at 7..8. Atomic
        // boxes are interspersed at both boundaries but own no text edge.
        let items = vec![
            boundary_test_cluster(
                0..3,
                &[1],
                &[1, 2],
                vec![boundary_test_mapping(2..3, &ineligible)],
            ),
            boundary_test_atom(3, 0),
            boundary_test_cluster(
                1..3,
                &[3],
                &[1, 4],
                vec![boundary_test_mapping(2..3, &collapsed_first)],
            ),
            boundary_test_cluster(
                2..3,
                &[2],
                &[2],
                vec![boundary_test_mapping(2..3, &collapsed_later)],
            ),
            boundary_test_cluster(
                3..7,
                &[3],
                &[3],
                vec![boundary_test_mapping(3..7, &collapsed_later)],
            ),
            boundary_test_atom(6, 1),
            boundary_test_cluster(8..9, &[1], &[1], Vec::new()),
            boundary_test_cluster(
                8..10,
                &[2],
                &[2],
                vec![boundary_test_mapping(8..10, &collapsed_later)],
            ),
        ];

        assert_boundary_index_matches_scan(text, &items, &style_map, &root);

        let index = BoundaryIndex::new(text, &items);
        assert_eq!(
            index.disappearing_spaces.get(&3),
            Some(&BreakStyle::from(&collapsed_first)),
            "skip the first ineligible mapping, then preserve the first eligible mapping"
        );
        assert!(
            !index.disappearing_spaces.contains_key(&7),
            "U+3000 is multibyte whitespace, not a disappearing U+0020 space"
        );
        assert_eq!(
            index.style(7, &style_map, &root),
            boundary_style(text, 7, &items, &style_map, &root),
            "the byte after U+3000 uses adjacent boundary ownership"
        );
    }

    #[test]
    fn boundary_index_matches_shaped_rtl_and_ligature_cluster_edges() {
        let mut root = ComputedValues::default();
        root.color = "black".parse().expect("test text color");
        root.text_wrap_mode = TextWrapMode::Wrap;
        root.direction = Direction::Rtl;
        root.font_family = CssFontFamily::Named("Noto Naskh Arabic".into());
        root.font_size = CssFontSize::Value("24px".parse().expect("24px font size"));

        let rtl_text = "سلام اختبار";
        let split = "سلام".len();
        let mut rtl_first = root.clone();
        rtl_first.text_wrap_mode = TextWrapMode::Nowrap;
        let mut rtl_second = root.clone();
        rtl_second.line_break = CssLineBreak::Loose;
        let rtl_styles = HashMap::from([(1, rtl_first.clone()), (2, rtl_second.clone())]);
        let mut rtl_spans = vec![
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(1),
                owners: vec![1],
                style: rtl_first,
                range: 0..split,
            },
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(2),
                owners: vec![2],
                style: rtl_second,
                range: split..rtl_text.len(),
            },
        ];
        let arabic_font =
            include_bytes!("../../../tests/wpt/tests/fonts/noto/NotoNaskhArabic-regular.woff2");
        let rtl_stream = shape_fixture_stream(
            rtl_text,
            &mut rtl_spans,
            &[],
            &rtl_styles,
            &root,
            600.0,
            Some(arabic_font),
        );
        assert!(
            rtl_stream
                .items
                .iter()
                .any(|item| matches!(item, LogicalBreakItem::Cluster { rtl: true, .. })),
            "the registered Arabic font produces a genuinely RTL shaped cluster"
        );
        assert_boundary_index_matches_scan(rtl_text, &rtl_stream.items, &rtl_styles, &root);

        let mut latin_root = root.clone();
        latin_root.direction = Direction::Ltr;
        latin_root.font_family = CssFontFamily::Named("ligature-font".into());
        let ligature_text = "office fine";
        let mut office_style = latin_root.clone();
        office_style.text_wrap_mode = TextWrapMode::Nowrap;
        let mut following_style = latin_root.clone();
        following_style.line_break = CssLineBreak::Strict;
        let office_end = "office".len();
        let following_start = office_end + " ".len();
        let ligature_styles =
            HashMap::from([(1, office_style.clone()), (2, following_style.clone())]);
        let mut ligature_spans = vec![
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(1),
                owners: vec![1],
                style: office_style,
                range: 0..office_end,
            },
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(3),
                owners: Vec::new(),
                style: latin_root.clone(),
                range: office_end..following_start,
            },
            SourceSpan {
                first_letter: false,
                selectable: true,
                source: Some(2),
                owners: vec![2],
                style: following_style,
                range: following_start..ligature_text.len(),
            },
        ];
        // This WPT font is specifically designed to create common ligatures;
        // register the same face alias used by its @font-face fixture.
        let lato_font = include_bytes!("../../../tests/wpt/tests/fonts/Lato-Medium-Liga.ttf");
        let ligature_stream = shape_fixture_stream_with_font_face(
            ligature_text,
            &mut ligature_spans,
            &[],
            &ligature_styles,
            &latin_root,
            600.0,
            lato_font,
            "ligature-font",
        );
        let ligature_metadata = parley_ligature_cluster_metadata(
            "office fine",
            &latin_root,
            lato_font,
            "ligature-font",
        );
        let mut ligature_ranges = Vec::new();
        for (index, (range, is_start, _, _)) in ligature_metadata.iter().enumerate() {
            if !is_start {
                continue;
            }
            let mut group_end = range.end;
            for (component_range, _, is_continuation, _) in ligature_metadata.iter().skip(index + 1)
            {
                if !is_continuation {
                    break;
                }
                group_end = component_range.end;
            }
            ligature_ranges.push(range.start..group_end);
        }
        assert!(
            ligature_ranges
                .iter()
                .any(|range| range.start <= 2 && range.end >= 4),
            "the pinned Lato fixture exposes its `fi` ligature through Parley's start/component metadata; clusters are not required to merge their text ranges"
        );
        assert_boundary_index_matches_scan(
            ligature_text,
            &ligature_stream.items,
            &ligature_styles,
            &latin_root,
        );
    }

    #[test]
    fn boundary_index_lookup_comparisons_scale_logarithmically_per_edge() {
        for cluster_count in [256_usize, 512, 1024, 2048] {
            let text = "x".repeat(cluster_count);
            let items = (0..cluster_count)
                .map(|offset| boundary_test_cluster(offset..offset + 1, &[1], &[1], Vec::new()))
                .collect::<Vec<_>>();
            let index = BoundaryIndex::new(&text, &items);
            for offset in 0..=cluster_count {
                let _ = index.adjacent_owners(offset, true);
                let _ = index.adjacent_owners(offset, false);
            }

            let maximum_per_lookup = cluster_count.ilog2() as usize + 2;
            let maximum_total = 2 * (cluster_count + 1) * maximum_per_lookup;
            assert!(
                index.comparisons.get() <= maximum_total,
                "{cluster_count} clusters used {} comparisons, expected at most {maximum_total}",
                index.comparisons.get()
            );
        }
    }

    #[test]
    #[ignore = "manual bounded timing observation; comparison-count scaling is the enforced gate"]
    fn boundary_index_timing_matches_reference_semantics() {
        use std::time::Instant;

        let cluster_count = 1024_usize;
        let text = (0..cluster_count)
            .map(|index| if index % 2 == 0 { 'a' } else { ' ' })
            .collect::<String>();
        let mut root = ComputedValues::default();
        root.text_wrap_mode = TextWrapMode::Wrap;
        let styles = (1_u8..=4)
            .map(|owner| {
                let mut style = root.clone();
                style.text_wrap_mode = if owner % 2 == 0 {
                    TextWrapMode::Nowrap
                } else {
                    TextWrapMode::Wrap
                };
                style.white_space_collapse = WhiteSpaceCollapse::Collapse;
                (owner, style)
            })
            .collect::<HashMap<_, _>>();
        let items = (0..cluster_count)
            .map(|offset| {
                let owner = (offset % 4 + 1) as u8;
                let mappings = if text.as_bytes()[offset] == b' ' {
                    vec![boundary_test_mapping(offset..offset + 1, &styles[&owner])]
                } else {
                    Vec::new()
                };
                boundary_test_cluster(offset..offset + 1, &[owner], &[owner], mappings)
            })
            .collect::<Vec<_>>();

        let mut reference_times = Vec::new();
        let mut indexed_times = Vec::new();
        for _ in 0..5 {
            let started = Instant::now();
            let reference = (0..=text.len())
                .map(|offset| boundary_style(&text, offset, &items, &styles, &root))
                .collect::<Vec<_>>();
            reference_times.push(started.elapsed());

            let started = Instant::now();
            let index = BoundaryIndex::new(&text, &items);
            let indexed = (0..=text.len())
                .map(|offset| index.style(offset, &styles, &root))
                .collect::<Vec<_>>();
            indexed_times.push(started.elapsed());

            assert_eq!(
                indexed, reference,
                "timed paths must preserve every byte-offset style"
            );
        }
        eprintln!(
            "boundary-index timing, {cluster_count} clusters, five iterations: reference={reference_times:?}, indexed={indexed_times:?}"
        );
    }
}

#[cfg(test)]
mod reuse_tests;

#[cfg(test)]
pub(crate) mod prepared_geometry_tests {
    use super::*;
    use crate::{Device, InteractionStates, StyleSet, box_tree::GeneratedBoxTree, resolve_styles};
    use genet_static_dom::StaticDocument;

    pub(crate) struct CountingDom<'a> {
        pub(crate) inner: &'a StaticDocument,
        pub(crate) reads: std::cell::Cell<usize>,
    }
    impl CountingDom<'_> {
        fn hit(&self) {
            self.reads.set(self.reads.get() + 1);
        }
    }
    impl LayoutDom for CountingDom<'_> {
        type NodeId = <StaticDocument as LayoutDom>::NodeId;
        fn document(&self) -> Self::NodeId {
            self.hit();
            self.inner.document()
        }
        fn parent(&self, id: Self::NodeId) -> Option<Self::NodeId> {
            self.hit();
            self.inner.parent(id)
        }
        fn prev_sibling(&self, id: Self::NodeId) -> Option<Self::NodeId> {
            self.hit();
            self.inner.prev_sibling(id)
        }
        fn next_sibling(&self, id: Self::NodeId) -> Option<Self::NodeId> {
            self.hit();
            self.inner.next_sibling(id)
        }
        fn dom_children(&self, id: Self::NodeId) -> impl Iterator<Item = Self::NodeId> + '_ {
            self.hit();
            self.inner.dom_children(id)
        }
        fn kind(&self, id: Self::NodeId) -> NodeKind {
            self.hit();
            self.inner.kind(id)
        }
        fn element_name(&self, id: Self::NodeId) -> Option<&layout_dom_api::QualName> {
            self.hit();
            self.inner.element_name(id)
        }
        fn attribute(&self, id: Self::NodeId, ns: &Namespace, local: &LocalName) -> Option<&str> {
            self.hit();
            self.inner.attribute(id, ns, local)
        }
        fn attributes(
            &self,
            id: Self::NodeId,
        ) -> impl Iterator<Item = layout_dom_api::AttributeView<'_>> + '_ {
            self.hit();
            self.inner.attributes(id)
        }
        fn text(&self, id: Self::NodeId) -> Option<&str> {
            self.hit();
            self.inner.text(id)
        }
    }
    struct Plane {
        atom: BoxId,
        fragment: Option<Fragment>,
        baseline: f32,
    }
    impl<Id> FragmentLookup<Id> for Plane {
        fn rect(&self, _: Id) -> Option<&Fragment> {
            None
        }
        fn atomic_box_rect(&self, id: BoxId) -> Option<&Fragment> {
            if id == self.atom {
                self.fragment.as_ref()
            } else {
                None
            }
        }
        fn atomic_box_baseline(&self, id: BoxId) -> Option<f32> {
            (id == self.atom).then_some(self.baseline)
        }
        fn atomic_box_intrinsic_inline(&self, id: BoxId) -> Option<IntrinsicSizes> {
            (id == self.atom).then(|| IntrinsicSizes::new(7.0, 19.0).unwrap())
        }
    }
    fn digest(atoms: &[InlineAtom<BoxId>]) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for a in atoms {
            a.source.hash(&mut h);
            a.owners.hash(&mut h);
            a.index.hash(&mut h);
            for x in [
                a.fragment.x,
                a.fragment.y,
                a.fragment.width,
                a.fragment.height,
                a.line_width,
                a.line_box_height,
                a.baseline,
                a.margin_left,
                a.margin_top,
                a.font_size,
                a.line_height,
            ] {
                x.to_bits().hash(&mut h);
            }
            (a.edge, a.paint, a.marker, a.empty_line).hash(&mut h);
        }
        h.finish()
    }
    #[test]
    fn ready_batch_resolves_each_style_position_once_but_keeps_three_keys() {
        let dom = StaticDocument::parse("<div><span id=a>one span</span></div>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let root = boxes
            .iter()
            .find_map(|(id, b)| {
                b.origin
                    .node()
                    .filter(|n| {
                        dom.attribute(*n, &Namespace::from(""), &LocalName::from("id")) == Some("a")
                    })
                    .map(|_| id)
            })
            .unwrap();
        let parent = ComputedValues::default();
        let prepared =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[root], &parent);
        assert_eq!(prepared.spans.len(), 1);
        let fragments = Plane {
            atom: root,
            fragment: None,
            baseline: 0.0,
        };
        assert!(prepared.ready::<<StaticDocument as LayoutDom>::NodeId, _>(&fragments));
        let mut system = TextSystem::new();
        READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
        let keys = system
            .prepared_shape_keys_for_ready::<<StaticDocument as LayoutDom>::NodeId, _>(
                &prepared, &fragments, &parent,
            );
        assert_eq!(keys.len(), 3);
        assert_eq!(READY_KEY_WORK.with(|w| w.get()), (2, 2, 3, 3));
        for enabled in [false, true] {
            let mut system = TextSystem::new();
            system.set_shaping_options(TextShapingOptions {
                record_timings: enabled,
                ..Default::default()
            });
            READY_KEY_TIMED.with(|c| c.set((0, 0)));
            system.prepared_shape_keys_for_ready::<<StaticDocument as LayoutDom>::NodeId, _>(
                &prepared, &fragments, &parent,
            );
            assert_eq!(
                READY_KEY_TIMED.with(|c| c.get()),
                if enabled { (1, 3) } else { (0, 0) }
            );
            assert_eq!(system.shaping_stats.key_materialize_ns > 0, enabled);
        }
    }

    #[test]
    fn eager_equivalence_rejects_events_and_differing_span_policy() {
        type Node = <StaticDocument as LayoutDom>::NodeId;
        let dom =
            StaticDocument::parse("<div><span id=a>first</span><span id=b>second</span></div>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let span = boxes
            .iter()
            .find_map(|(id, b)| {
                b.origin
                    .node()
                    .filter(|n| {
                        dom.attribute(*n, &Namespace::from(""), &LocalName::from("id")) == Some("a")
                    })
                    .map(|_| id)
            })
            .unwrap();
        let text = *boxes[span]
            .children()
            .iter()
            .find(|id| matches!(boxes[**id].origin, BoxOrigin::Text(_)))
            .unwrap();
        let parent = ComputedValues::default();
        let mut nested =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[span], &parent);
        assert_eq!(nested.test_individual_event_rejections(&parent), (1, 1, 0));
        assert!(!nested.test_empty_events());
        assert!(!nested.can_share_eager_key(&parent));
        let mut plain =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[text], &parent);
        let plane = Plane {
            atom: span,
            fragment: None,
            baseline: 0.0,
        };
        assert!(plain.ready::<Node, _>(&plane));
        assert!(plain.can_share_eager_key(&parent));
        plain.spans[0].style.overflow_wrap = CssOverflowWrap::BreakWord;
        assert!(!plain.can_share_eager_key(&parent));
        plain.spans[0].style.word_break = CssWordBreak::BreakWord;
        assert!(plain.can_share_eager_key(&parent));
        let mut second = plain.spans[0].clone();
        second.style.word_break = CssWordBreak::Normal;
        plain.spans.push(second);
        assert!(!plain.can_share_eager_key(&parent));
        plain.spans.clear();
        let mut different_root = parent.clone();
        different_root.overflow_wrap = CssOverflowWrap::BreakWord;
        assert!(!plain.can_share_eager_key(&different_root));
        assert!(plain.can_share_eager_key(&parent));
    }

    #[test]
    fn eager_equivalence_rejects_atomic_event_with_and_without_geometry() {
        type Node = <StaticDocument as LayoutDom>::NodeId;
        let dom = StaticDocument::parse("<div><img id=atom></div>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let atom = boxes
            .iter()
            .find_map(|(id, b)| {
                b.origin
                    .node()
                    .filter(|n| {
                        dom.attribute(*n, &Namespace::from(""), &LocalName::from("id"))
                            == Some("atom")
                    })
                    .map(|_| id)
            })
            .unwrap();
        let parent = ComputedValues::default();
        let mut prepared =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[atom], &parent);
        assert_eq!(
            prepared.test_individual_event_rejections(&parent),
            (0, 0, 1)
        );
        let missing = Plane {
            atom,
            fragment: None,
            baseline: 0.0,
        };
        let fixed = Plane {
            atom,
            fragment: Some(Fragment {
                width: 29.0,
                height: 12.0,
                ..Fragment::default()
            }),
            baseline: 6.0,
        };
        assert!(!prepared.ready::<Node, _>(&missing));
        assert!(prepared.ready::<Node, _>(&fixed));
        assert!(!prepared.can_share_eager_key(&parent));
        let widths = [
            Some(IntrinsicSizeKind::MinContent),
            Some(IntrinsicSizeKind::MaxContent),
            None,
        ]
        .map(|kind| prepared.materialize::<Node, _>(&fixed, 320.0, kind)[0].line_width);
        assert_eq!(widths, [7.0, 19.0, 29.0]);
    }

    #[test]
    fn transactional_late_validation_precedes_formatting_and_append() {
        type Node = <StaticDocument as LayoutDom>::NodeId;
        let dom = StaticDocument::parse("<div id=a>(hello</div>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let root = boxes
            .iter()
            .find_map(|(id, b)| {
                b.origin
                    .node()
                    .filter(|n| {
                        dom.attribute(*n, &Namespace::from(""), &LocalName::from("id")) == Some("a")
                    })
                    .map(|_| id)
            })
            .unwrap();
        let plane = Plane {
            atom: root,
            fragment: None,
            baseline: 0.0,
        };
        let mut parent = ComputedValues::default();
        parent.hanging_punctuation.first = true;
        parent.color = ComputedColor::Absolute(CssColor::srgb(0.0, 0.0, 0.0, 1.0));
        let prepared =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[root], &parent);
        for fault in 1..=7 {
            let mut system = TextSystem::new();
            let mut results = Vec::new();
            let before = system.shaping_stats();
            LATE_FAULT.with(|f| f.set(fault));
            let output = system.format_prepared_inline_group::<Node, _>(
                &prepared,
                &plane,
                LayoutDom::quirks_mode(&dom),
                InlineRequest {
                    roots: &[root],
                    parent_style: &parent,
                    width: 100.0,
                    intrinsic_kind: None,
                    line_constraints: None,
                },
                Candidates::Transactional {
                    results: &mut results,
                    generation: 11,
                    group: InlineGroupId(9),
                },
            );
            assert!(match fault {
                1 => matches!(output, Err(PreparedFormatError::Batch(_))),
                2 => matches!(output, Err(PreparedFormatError::EmptyLateResult)),
                _ => matches!(output, Err(PreparedFormatError::InvalidLateResult)),
            });
            assert!(results.is_empty());
            let after = system.shaping_stats();
            assert_eq!(after.format_requests, before.format_requests);
            assert_eq!(after.shape_wall_ns, before.shape_wall_ns);
            // Metadata injection occurs after batch cache publication.
            if fault != 1 {
                assert!(after.cache_misses > before.cache_misses);
            }
        }
    }

    #[test]
    fn formatted_output_outlives_prepared_group() {
        type Node = <StaticDocument as LayoutDom>::NodeId;
        let dom = StaticDocument::parse("<span id=a>owned hello</span>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let root = boxes
            .iter()
            .find_map(|(id, b)| {
                b.origin
                    .node()
                    .filter(|n| {
                        dom.attribute(*n, &Namespace::from(""), &LocalName::from("id")) == Some("a")
                    })
                    .map(|_| id)
            })
            .unwrap();
        let parent = ComputedValues::default();
        let plane = Plane {
            atom: root,
            fragment: None,
            baseline: 0.0,
        };
        let mut system = TextSystem::new();
        let output = {
            let prepared =
                prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[root], &parent);
            let key = system.prepared_shape_key::<Node, _>(&prepared, &plane, 100.0, None, &parent);
            let mut results = system
                .shape_batch(
                    &[ShapeJob {
                        group: InlineGroupId(9),
                        generation: 11,
                        key,
                    }],
                    11,
                )
                .unwrap();
            BORROWED_KEY_WORK.with(|c| c.set((0, 0)));
            let output = system
                .format_prepared_inline_group::<Node, _>(
                    &prepared,
                    &plane,
                    LayoutDom::quirks_mode(&dom),
                    InlineRequest {
                        roots: &[root],
                        parent_style: &parent,
                        width: 100.0,
                        intrinsic_kind: None,
                        line_constraints: None,
                    },
                    Candidates::Transactional {
                        results: &mut results,
                        generation: 11,
                        group: InlineGroupId(9),
                    },
                )
                .unwrap()
                .unwrap();
            assert_eq!(BORROWED_KEY_WORK.with(|c| c.get()), (1, 1));
            output
        };
        assert_eq!(output.text, "owned hello");
        assert!(!output.items.is_empty());
        assert!(!output.text_sources.is_empty());
    }

    #[test]
    fn transactional_candidates_require_key_group_and_pass() {
        type Node = <StaticDocument as LayoutDom>::NodeId;
        let dom = StaticDocument::parse("<span id=a>hello</span>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let root = boxes
            .iter()
            .find_map(|(id, b)| {
                b.origin
                    .node()
                    .filter(|n| {
                        dom.attribute(*n, &Namespace::from(""), &LocalName::from("id")) == Some("a")
                    })
                    .map(|_| id)
            })
            .unwrap();
        let plane = Plane {
            atom: root,
            fragment: None,
            baseline: 0.0,
        };
        let mut parent = ComputedValues::default();
        parent.color = ComputedColor::Absolute(CssColor::srgb(0.0, 0.0, 0.0, 1.0));
        let prepared =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[root], &parent);
        let mut system = TextSystem::new();
        let mut options = system.shaping_options();
        options.retained_entries = 0;
        options.record_timings = true;
        system.set_shaping_options(options);
        let key = system.prepared_shape_key::<Node, _>(&prepared, &plane, 100.0, None, &parent);
        let valid = system
            .shape_batch(
                &[ShapeJob {
                    group: InlineGroupId(9),
                    generation: 11,
                    key,
                }],
                11,
            )
            .unwrap()
            .pop()
            .unwrap();
        let mut wrong_group = valid.clone();
        wrong_group.group = InlineGroupId(8);
        let mut stale = valid.clone();
        stale.generation = 10;
        let roots = [root];
        let request = || InlineRequest {
            roots: &roots,
            parent_style: &parent,
            width: 100.0,
            intrinsic_kind: None,
            line_constraints: None,
        };
        let mut foreign = valid.clone();
        foreign.key = cache::ShapeKey::new(
            system.font_generation,
            valid.key.input().clone(),
            &std::collections::hash_map::RandomState::new(),
        );
        let mut forged = valid.clone();
        forged.key.force_fingerprint(0);
        let mut wrong_font = valid.clone();
        wrong_font.key = cache::ShapeKey::new(
            system.font_generation + 1,
            valid.key.input().clone(),
            &system.key_seed,
        );
        let mut different_value = valid.clone();
        let mut input = valid.key.input().clone();
        input.text.push('!');
        different_value.key = cache::ShapeKey::new(system.font_generation, input, &system.key_seed);
        let mut collision = different_value.clone();
        collision.key.force_fingerprint_from(&valid.key);
        for (candidate, hit) in [
            (valid.clone(), true),
            (wrong_group.clone(), false),
            (stale.clone(), false),
            (foreign, false),
            (forged, false),
            (wrong_font, false),
            (different_value, false),
            (collision, false),
        ] {
            let mut choices = vec![candidate];
            READY_KEY_WORK.with(|c| c.set((0, 0, 0, 0)));
            BORROWED_KEY_WORK.with(|c| c.set((0, 0)));
            system
                .format_prepared_inline_group::<Node, _>(
                    &prepared,
                    &plane,
                    LayoutDom::quirks_mode(&dom),
                    request(),
                    Candidates::Transactional {
                        results: &mut choices,
                        generation: 11,
                        group: InlineGroupId(9),
                    },
                )
                .unwrap()
                .unwrap();
            assert_eq!(BORROWED_KEY_WORK.with(|c| c.get()), (1, usize::from(hit)));
            assert_eq!(READY_KEY_WORK.with(|c| c.get().3), usize::from(!hit));
            assert_eq!(choices.len(), if hit { 1 } else { 2 });
        }
        let mut choices = vec![wrong_group.clone(), stale.clone(), valid.clone()];
        READY_KEY_TIMED.with(|c| c.set((0, 0)));
        FORMAT_TIMED.with(|c| c.set(0));
        let before = system.shaping_stats();
        let builds_before = system.shape_count();
        system
            .format_prepared_inline_group::<Node, _>(
                &prepared,
                &plane,
                LayoutDom::quirks_mode(&dom),
                request(),
                Candidates::Transactional {
                    results: &mut choices,
                    generation: 11,
                    group: InlineGroupId(9),
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(choices.len(), 3);
        assert_eq!(system.shaping_stats().batches, before.batches);
        assert_eq!(READY_KEY_TIMED.with(|c| c.get()), (1, 1));
        assert_eq!(FORMAT_TIMED.with(|c| c.get()), 1);
        assert!(system.shaping_stats().shape_wall_ns > before.shape_wall_ns);
        assert_eq!(
            system.shape_count(),
            builds_before,
            "active result survives zero retention"
        );
        let mut invalid_only = vec![wrong_group, stale];
        let before = system.shaping_stats();
        system
            .format_prepared_inline_group::<Node, _>(
                &prepared,
                &plane,
                LayoutDom::quirks_mode(&dom),
                request(),
                Candidates::Transactional {
                    results: &mut invalid_only,
                    generation: 11,
                    group: InlineGroupId(9),
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(invalid_only.len(), 3);
        assert_eq!(invalid_only[2].group, InlineGroupId(9));
        assert_eq!(invalid_only[2].generation, 11);
        assert_eq!(system.shaping_stats().batches, before.batches + 1);
    }

    #[test]
    fn fallback_and_late_format_construct_one_current_key_each() {
        type Node = <StaticDocument as LayoutDom>::NodeId;
        let dom = StaticDocument::parse("<span id=a>hello</span>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let root = boxes
            .iter()
            .find_map(|(id, b)| {
                b.origin
                    .node()
                    .filter(|n| {
                        dom.attribute(*n, &Namespace::from(""), &LocalName::from("id")) == Some("a")
                    })
                    .map(|_| id)
            })
            .unwrap();
        let plane = Plane {
            atom: root,
            fragment: None,
            baseline: 0.0,
        };
        let mut parent = ComputedValues::default();
        parent.color = ComputedColor::Absolute(CssColor::srgb(0.0, 0.0, 0.0, 1.0));
        let prepared =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[root], &parent);
        let mut system = TextSystem::new();
        let mut reference = TextSystem::new();
        reference.key_seed = system.key_seed.clone();
        let old_format = |system: &mut TextSystem,
                          results: &mut Vec<ShapeResult>,
                          generation: u64| {
            let key = system.prepared_shape_key::<Node, _>(&prepared, &plane, 100.0, None, &parent);
            let index = if let Some(index) = results.iter().position(|result| result.key == key) {
                index
            } else {
                let mut late = system
                    .shape_late_batch(
                        &[ShapeJob {
                            group: InlineGroupId(9),
                            generation,
                            key,
                        }],
                        generation,
                    )
                    .unwrap();
                let index = results.len();
                results.append(&mut late);
                index
            };
            system
                .format_prepared_inline_group::<Node, _>(
                    &prepared,
                    &plane,
                    LayoutDom::quirks_mode(&dom),
                    InlineRequest {
                        roots: &[root],
                        parent_style: &parent,
                        width: 100.0,
                        intrinsic_kind: None,
                        line_constraints: None,
                    },
                    Candidates::AtomicNoLate {
                        results: std::slice::from_ref(&results[index]),
                        generation,
                        group: InlineGroupId(9),
                    },
                )
                .unwrap()
                .unwrap()
        };
        READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
        let old_keys =
            reference.prepared_shape_keys_for_ready::<Node, _>(&prepared, &plane, &parent);
        let old_jobs = old_keys
            .into_iter()
            .map(|key| ShapeJob {
                group: InlineGroupId(9),
                generation: 11,
                key,
            })
            .collect::<Vec<_>>();
        let mut old_results = reference.shape_batch(&old_jobs, 11).unwrap();
        let old_first = old_format(&mut reference, &mut old_results, 11);
        let old_work = READY_KEY_WORK.with(|w| w.get());
        assert_eq!(
            (old_work.2, old_work.3),
            (5, 5),
            "old three eager plus two current boundaries"
        );
        let old_eager_work = old_work;
        READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
        let old_repeat = old_format(&mut reference, &mut old_results, 11);
        let old_work = READY_KEY_WORK.with(|w| w.get());
        assert_eq!((old_work.2, old_work.3), (2, 2), "old repeated format");
        assert_eq!(old_first.size(), old_repeat.size());
        let old_repeat_work = old_work;
        READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
        let keys = system.prepared_shape_keys_for_ready::<Node, _>(&prepared, &plane, &parent);
        let jobs = keys
            .into_iter()
            .map(|key| ShapeJob {
                group: InlineGroupId(9),
                generation: 11,
                key,
            })
            .collect::<Vec<_>>();
        let mut results = system.shape_batch(&jobs, 11).unwrap();
        let roots = [root];
        let request = || InlineRequest {
            roots: &roots,
            parent_style: &parent,
            width: 100.0,
            intrinsic_kind: None,
            line_constraints: None,
        };
        let first = system
            .format_prepared_inline_group::<Node, _>(
                &prepared,
                &plane,
                LayoutDom::quirks_mode(&dom),
                request(),
                Candidates::Transactional {
                    results: &mut results,
                    generation: 11,
                    group: InlineGroupId(9),
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(old_first.size(), first.size());
        let work = READY_KEY_WORK.with(|w| w.get());
        assert_eq!(
            (work.2, work.3),
            (4, 4),
            "three eager keys plus one current key"
        );
        let new_eager_work = work;
        READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
        system
            .format_prepared_inline_group::<Node, _>(
                &prepared,
                &plane,
                LayoutDom::quirks_mode(&dom),
                request(),
                Candidates::Transactional {
                    results: &mut results,
                    generation: 11,
                    group: InlineGroupId(9),
                },
            )
            .unwrap()
            .unwrap();
        let work = READY_KEY_WORK.with(|w| w.get());
        assert_eq!(
            (work.2, work.3),
            (1, 1),
            "repeated formatting makes one current key"
        );
        let new_repeat_work = work;
        let mut old_cold = TextSystem::new();
        let mut new_cold = TextSystem::new();
        new_cold.key_seed = old_cold.key_seed.clone();
        for cold in [&mut old_cold, &mut new_cold] {
            let mut options = cold.shaping_options();
            options.retained_entries = 0;
            cold.set_shaping_options(options);
        }
        READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
        let mut old_late = Vec::new();
        let old_before = old_cold.shaping_stats();
        let old_output = old_format(&mut old_cold, &mut old_late, 12);
        let old_work = READY_KEY_WORK.with(|w| w.get());
        assert_eq!((old_work.2, old_work.3), (2, 2), "old cold late format");
        let old_after = old_cold.shaping_stats();
        assert_eq!(old_after.batches - old_before.batches, 1);
        assert_eq!(old_after.cache_misses - old_before.cache_misses, 1);
        assert_eq!(old_after.late_misses - old_before.late_misses, 1);
        assert_eq!(old_after.cache_hits - old_before.cache_hits, 0);
        READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
        let mut late = Vec::new();
        let before = new_cold.shaping_stats();
        let output = new_cold
            .format_prepared_inline_group::<Node, _>(
                &prepared,
                &plane,
                LayoutDom::quirks_mode(&dom),
                request(),
                Candidates::Transactional {
                    results: &mut late,
                    generation: 12,
                    group: InlineGroupId(9),
                },
            )
            .unwrap()
            .unwrap();
        let work = READY_KEY_WORK.with(|w| w.get());
        assert_eq!(
            (work.2, work.3),
            (1, 1),
            "late formatting makes one current key"
        );
        assert_eq!(late.len(), 1);
        assert_eq!(old_output.size(), output.size());
        let after = new_cold.shaping_stats();
        assert_eq!(after.batches - before.batches, 1);
        assert_eq!(after.cache_misses - before.cache_misses, 1);
        assert_eq!(after.late_misses - before.late_misses, 1);
        assert_eq!(after.cache_hits - before.cache_hits, 0);
        println!(
            "old/new boundaries eager+current {}/{}, repeat {}/{}, cold late {}/{}; cold batches/misses/late-misses old {}/{}/{}, new {}/{}/{}",
            old_eager_work.3,
            new_eager_work.3,
            old_repeat_work.3,
            new_repeat_work.3,
            old_work.3,
            work.3,
            old_after.batches - old_before.batches,
            old_after.cache_misses - old_before.cache_misses,
            old_after.late_misses - old_before.late_misses,
            after.batches - before.batches,
            after.cache_misses - before.cache_misses,
            after.late_misses - before.late_misses
        );
    }

    #[test]
    fn old_and_current_late_batch_failure_have_same_early_effects() {
        type Node = <StaticDocument as LayoutDom>::NodeId;
        let dom = StaticDocument::parse("<span id=a>(hello</span>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let root = boxes
            .iter()
            .find_map(|(id, b)| {
                b.origin
                    .node()
                    .filter(|n| {
                        dom.attribute(*n, &Namespace::from(""), &LocalName::from("id")) == Some("a")
                    })
                    .map(|_| id)
            })
            .unwrap();
        let plane = Plane {
            atom: root,
            fragment: None,
            baseline: 0.0,
        };
        let mut parent = ComputedValues::default();
        parent.hanging_punctuation.first = true;
        parent.color = ComputedColor::Absolute(CssColor::srgb(0.0, 0.0, 0.0, 1.0));
        let prepared =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[root], &parent);
        let mut old = TextSystem::new();
        let mut current = TextSystem::new();
        current.key_seed = old.key_seed.clone();
        for system in [&mut old, &mut current] {
            let mut options = system.shaping_options();
            options.record_timings = true;
            system.set_shaping_options(options);
        }
        // Seed a distinct successful batch first. Failure must not undo this publication.
        let seed_key = old.prepared_shape_key::<Node, _>(&prepared, &plane, 100.0, None, &parent);
        let current_seed =
            current.prepared_shape_key::<Node, _>(&prepared, &plane, 100.0, None, &parent);
        assert_eq!(seed_key, current_seed);
        let mut input = seed_key.input().clone();
        input.text.push('x');
        let earlier = ShapeKey::new(seed_key.generation(), input, &old.key_seed);
        for system in [&mut old, &mut current] {
            system
                .shape_batch(
                    &[ShapeJob {
                        group: InlineGroupId(8),
                        generation: 10,
                        key: earlier.clone(),
                    }],
                    10,
                )
                .unwrap();
        }
        let old_before = old.shaping_stats();
        let current_before = current.shaping_stats();
        READY_KEY_TIMED.with(|c| c.set((0, 0)));
        FORMAT_TIMED.with(|c| c.set(0));
        let key = old.prepared_shape_key::<Node, _>(&prepared, &plane, 100.0, None, &parent);
        LATE_FAULT.with(|f| f.set(1));
        let old_error = old
            .shape_late_batch(
                &[ShapeJob {
                    group: InlineGroupId(9),
                    generation: 11,
                    key,
                }],
                11,
            )
            .err()
            .unwrap();
        assert_eq!(READY_KEY_TIMED.with(|c| c.get()), (1, 1));
        assert_eq!(FORMAT_TIMED.with(|c| c.get()), 0);
        READY_KEY_TIMED.with(|c| c.set((0, 0)));
        FORMAT_TIMED.with(|c| c.set(0));
        LATE_FAULT.with(|f| f.set(1));
        let mut results = Vec::new();
        let current_error = current
            .format_prepared_inline_group::<Node, _>(
                &prepared,
                &plane,
                LayoutDom::quirks_mode(&dom),
                InlineRequest {
                    roots: &[root],
                    parent_style: &parent,
                    width: 100.0,
                    intrinsic_kind: None,
                    line_constraints: None,
                },
                Candidates::Transactional {
                    results: &mut results,
                    generation: 11,
                    group: InlineGroupId(9),
                },
            )
            .err()
            .unwrap();
        assert!(matches!(current_error, PreparedFormatError::Batch(error) if error == old_error));
        assert!(results.is_empty());
        assert_eq!(READY_KEY_TIMED.with(|c| c.get()), (1, 1));
        assert_eq!(FORMAT_TIMED.with(|c| c.get()), 0);
        let old_after = old.shaping_stats();
        let current_after = current.shaping_stats();
        for (before, after) in [(old_before, old_after), (current_before, current_after)] {
            assert_eq!(after.format_requests, before.format_requests);
            assert_eq!(after.batches, before.batches);
            assert_eq!(after.cache_misses, before.cache_misses);
            assert_eq!(after.late_misses, before.late_misses);
            assert_eq!(after.shape_wall_ns, before.shape_wall_ns);
            assert!(after.key_materialize_ns > before.key_materialize_ns);
            assert_eq!(after.retained_entries, before.retained_entries);
        }
        assert_eq!(
            old_after.layout_builds - old_before.layout_builds,
            current_after.layout_builds - current_before.layout_builds
        );
        assert_eq!(
            old_after.metric_layout_builds - old_before.metric_layout_builds,
            current_after.metric_layout_builds - current_before.metric_layout_builds
        );
        assert_eq!(old.ch_advances, current.ch_advances);
        assert_eq!(old.space_advances, current.space_advances);
        assert_eq!(
            old_after.cache_hits - old_before.cache_hits,
            current_after.cache_hits - current_before.cache_hits
        );
        assert_eq!(
            old_after.unique_jobs - old_before.unique_jobs,
            current_after.unique_jobs - current_before.unique_jobs
        );
        assert!(old.cache.get(&earlier).is_some());
        assert!(current.cache.get(&earlier).is_some());
    }

    #[test]
    fn old_selection_key_survives_late_batch_and_hanging_measurement() {
        type Node = <StaticDocument as LayoutDom>::NodeId;
        for markup in [
            "<div id=a>(hello\tworld</div>",
            "<div id=a>(नमस्ते\tworld</div>",
            "<div id=a></div>",
        ] {
            let dom = StaticDocument::parse(markup);
            let styles = resolve_styles(
                &dom,
                &StyleSet::cambium(&[
                    "#a { tab-size: 3; font-family: Ahem, 'Noto Sans Devanagari'; white-space: pre; }",
                ]),
                &Device::screen(320.0, 240.0),
                &InteractionStates::default(),
            );
            let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
            let root = boxes
                .iter()
                .find_map(|(id, b)| {
                    b.origin
                        .node()
                        .filter(|n| {
                            dom.attribute(*n, &Namespace::from(""), &LocalName::from("id"))
                                == Some("a")
                        })
                        .map(|_| id)
                })
                .unwrap();
            let plane = Plane {
                atom: root,
                fragment: None,
                baseline: 0.0,
            };
            let mut parent = ComputedValues::default();
            parent.hanging_punctuation.first = true;
            parent.tab_size = TabSize::Number(3.0);
            parent.color = ComputedColor::Absolute(CssColor::srgb(0.0, 0.0, 0.0, 1.0));
            let prepared =
                prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[root], &parent);
            if !prepared.text.is_empty() {
                assert!(prepared.text.contains('\t'));
                assert!(is_opening_hanging_punctuation(
                    prepared.text.chars().next().unwrap()
                ));
            }
            for prewarm in [false, true] {
                for (width, intrinsic_kind) in [
                    (0.01, Some(IntrinsicSizeKind::MinContent)),
                    (f32::INFINITY, Some(IntrinsicSizeKind::MaxContent)),
                    (100.0, None),
                ] {
                    let mut system = TextSystem::new();
                    system
                        .register_generic_font_bytes(
                            include_bytes!("../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec(),
                            "monospace",
                        )
                        .unwrap();
                    let fallback = include_bytes!(
                        "../../../tests/wpt/tests/fonts/noto/NotoSansDevanagari-Regular.ttf"
                    );
                    system.register_font_bytes(fallback.to_vec());
                    let mut actual = TextSystem::new();
                    actual.key_seed = system.key_seed.clone();
                    actual
                        .register_generic_font_bytes(
                            include_bytes!("../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec(),
                            "monospace",
                        )
                        .unwrap();
                    actual.register_font_bytes(fallback.to_vec());
                    if prewarm {
                        for span in &prepared.spans {
                            system.tab_stop(&span.style);
                            actual.tab_stop(&span.style);
                        }
                        system.tab_stop(&parent);
                        actual.tab_stop(&parent);
                    }
                    let first = system.prepared_shape_key::<Node, _>(
                        &prepared,
                        &plane,
                        width,
                        intrinsic_kind,
                        &parent,
                    );
                    let generation = system.font_generation;
                    let results = system
                        .shape_late_batch(
                            &[ShapeJob {
                                group: InlineGroupId(9),
                                generation: 11,
                                key: first.clone(),
                            }],
                            11,
                        )
                        .unwrap();
                    OBSERVED_FORMAT_KEY.with(|key| *key.borrow_mut() = None);
                    OBSERVE_FORMAT_KEY.with(|enabled| enabled.set(true));
                    let output = system
                        .format_prepared_inline_group::<Node, _>(
                            &prepared,
                            &plane,
                            LayoutDom::quirks_mode(&dom),
                            InlineRequest {
                                roots: &[root],
                                parent_style: &parent,
                                width,
                                intrinsic_kind,
                                line_constraints: None,
                            },
                            Candidates::AtomicNoLate {
                                results: &results,
                                generation: 11,
                                group: InlineGroupId(9),
                            },
                        )
                        .unwrap();
                    OBSERVE_FORMAT_KEY.with(|enabled| enabled.set(false));
                    let second = OBSERVED_FORMAT_KEY.with(|key| key.borrow_mut().take());
                    if prepared.text.is_empty() {
                        assert!(output.is_none());
                        assert!(second.is_none(), "old empty path returns before second key");
                    } else {
                        assert_eq!(Some(first), second, "{markup}, prewarm={prewarm}");
                    }
                    assert_eq!(system.font_generation, generation);
                    let mut current_results = Vec::new();
                    let current = actual
                        .format_prepared_inline_group::<Node, _>(
                            &prepared,
                            &plane,
                            LayoutDom::quirks_mode(&dom),
                            InlineRequest {
                                roots: &[root],
                                parent_style: &parent,
                                width,
                                intrinsic_kind,
                                line_constraints: None,
                            },
                            Candidates::Transactional {
                                results: &mut current_results,
                                generation: 11,
                                group: InlineGroupId(9),
                            },
                        )
                        .unwrap();
                    assert_eq!(system.font_generation, actual.font_generation);
                    assert_eq!(system.ch_advances, actual.ch_advances);
                    assert_eq!(system.space_advances, actual.space_advances);
                    for (left, right) in [
                        (&system.ch_advances, &actual.ch_advances),
                        (&system.space_advances, &actual.space_advances),
                    ] {
                        for (key, value) in left {
                            assert_eq!(value.to_bits(), right[key].to_bits());
                        }
                    }
                    assert_eq!(
                        system.shaping_stats.layout_builds,
                        actual.shaping_stats.layout_builds
                    );
                    assert_eq!(
                        system.shaping_stats.metric_layout_builds,
                        actual.shaping_stats.metric_layout_builds
                    );
                    assert_eq!(
                        system.shaping_stats.format_requests,
                        actual.shaping_stats.format_requests
                    );
                    match (&output, &current) {
                        (None, None) => {},
                        (Some(left), Some(right)) => {
                            assert_eq!(left.size(), right.size());
                            assert_eq!(left.baselines(), right.baselines());
                            assert_eq!(left.text, right.text);
                            assert_eq!(
                                format!("{:?}", left.line_bounds),
                                format!("{:?}", right.line_bounds)
                            );
                            let mut left_frame = TextFrame::default();
                            let mut right_frame = TextFrame::default();
                            let owner = boxes[root].origin.node();
                            left.place(
                                &mut left_frame,
                                &styles,
                                owner,
                                |id| boxes[id].origin.node(),
                                (0.0, 0.0),
                                320.0,
                            );
                            right.place(
                                &mut right_frame,
                                &styles,
                                owner,
                                |id| boxes[id].origin.node(),
                                (0.0, 0.0),
                                320.0,
                            );
                            assert!(
                                left_frame
                                    .prepared_groups
                                    .iter()
                                    .any(|group| !group.is_empty())
                            );
                            assert_eq!(
                                format!("{:?}", left_frame.prepared_groups),
                                format!("{:?}", right_frame.prepared_groups)
                            );
                            let first = left_frame
                                .text_clusters
                                .first()
                                .expect("nonempty output binds a caret cluster");
                            let rect = |_, f: Fragment| TextRect {
                                x: f.x,
                                y: f.y,
                                width: f.width,
                                height: f.height,
                            };
                            for offset in [first.range.start, first.range.end] {
                                let l = left_frame.caret_rect(first.source, offset, rect);
                                let r = right_frame.caret_rect(first.source, offset, rect);
                                assert!(l.is_some() && r.is_some());
                                assert_eq!(l, r);
                            }
                            let runs = |layout: &InlineLayout<BoxId>, system: &TextSystem| {
                                layout
                                    .items
                                    .iter()
                                    .filter_map(|item| match item {
                                        ShapedItem::Text(run) => Some(format!(
                                            "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
                                            run.source,
                                            run.owners,
                                            run.fragment,
                                            run.line_fragment,
                                            run.glyphs,
                                            run.clusters
                                                .iter()
                                                .map(|c| (
                                                    c.source,
                                                    c.range.clone(),
                                                    c.fragment,
                                                    c.rtl
                                                ))
                                                .collect::<Vec<_>>(),
                                            run.color,
                                            system.fonts[&run.font_instance].data
                                        )),
                                        _ => None,
                                    })
                                    .collect::<Vec<_>>()
                            };
                            assert_eq!(runs(left, &system), runs(right, &actual));
                        },
                        _ => panic!("old/current empty mismatch"),
                    }
                    if markup.contains("नमस्ते") {
                        let output = output.unwrap();
                        assert!(output.items.iter().any(|item| matches!(item, ShapedItem::Text(run) if system.fonts.get(&run.font_instance).is_some_and(|font| font.data.as_slice() == fallback))));
                    }
                }
            }
        }
    }

    #[test]
    fn ready_keys_match_independent_original_requests_after_font_registration() {
        use std::hash::{Hash, Hasher};
        type Node = <StaticDocument as LayoutDom>::NodeId;
        let font = include_bytes!("../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec();
        for (markup, css) in [
            (
                "<div><span id=a>eligible hello world</span></div>",
                "#a { overflow-wrap: anywhere; }",
            ),
            ("<div><span id=a></span></div>", ""),
            (
                "<div><span id=a>hello\tworld</span></div>",
                "#a { font-family: monospace; tab-size: 3; overflow-wrap: break-word; }",
            ),
            (
                "<div><span id=a>abc <b>مرحبا</b> z</span></div>",
                "#a { direction: rtl; overflow-wrap: anywhere; font-feature-settings: 'liga' 0; } b { tab-size: 4; letter-spacing: 2px; }",
            ),
            (
                "<div><span id=a>abc <b></b><img id=atom> z</span></div>",
                "#a { word-break: break-word; padding: 2px; } b { margin-left: 3px; }",
            ),
        ] {
            let dom = StaticDocument::parse(markup);
            let styles = resolve_styles(
                &dom,
                &StyleSet::cambium(&[css]),
                &Device::screen(320.0, 240.0),
                &InteractionStates::default(),
            );
            let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
            let find = |name| {
                boxes.iter().find_map(|(id, b)| {
                    b.origin
                        .node()
                        .filter(|n| {
                            dom.attribute(*n, &Namespace::from(""), &LocalName::from("id"))
                                == Some(name)
                        })
                        .map(|_| id)
                })
            };
            let mut root = find("a").unwrap();
            if markup.contains("eligible hello world") {
                root = *boxes[root]
                    .children()
                    .iter()
                    .find(|id| matches!(boxes[**id].origin, BoxOrigin::Text(_)))
                    .expect("text box");
            }
            let atom = find("atom").unwrap_or(root);
            let plane = Plane {
                atom,
                fragment: Some(Fragment {
                    width: 29.0,
                    height: 12.0,
                    ..Fragment::default()
                }),
                baseline: 6.0,
            };
            let mut parent = ComputedValues::default();
            parent.direction = Direction::Rtl;
            parent.font_family = CssFontFamily::Named("different-root-face".into());
            parent.tab_size = TabSize::Number(9.0);
            parent.color = ComputedColor::Absolute(CssColor::srgb(0.0, 0.0, 0.0, 1.0));
            let prepared =
                prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, &[root], &parent);
            assert!(prepared.ready::<Node, _>(&plane));
            if markup.contains("<span id=a></span>") {
                assert!(prepared.spans.is_empty());
                assert!(prepared.text.is_empty());
            }
            if markup.contains("مرحبا") {
                assert!(prepared.spans.len() > 1);
                let first = &prepared.spans[0].style;
                assert!(
                    prepared.spans.iter().skip(1).any(|span| {
                        metric_key(first, super::super::paint::used_font_size(first))
                            == metric_key(
                                &span.style,
                                super::super::paint::used_font_size(&span.style),
                            )
                            && first.letter_spacing != span.style.letter_spacing
                    }),
                    "fixture must include distinct styles sharing a metric key"
                );
            }
            for prewarm in [false, true] {
                let mut reference = TextSystem::new();
                let mut actual = TextSystem::new();
                actual.key_seed = reference.key_seed.clone();
                for system in [&mut reference, &mut actual] {
                    system
                        .register_generic_font_bytes(font.clone(), "sans-serif")
                        .unwrap();
                    system
                        .register_generic_font_bytes(font.clone(), "monospace")
                        .unwrap();
                    if prewarm {
                        for span in &prepared.spans {
                            system.tab_stop(&span.style);
                        }
                        system.tab_stop(&parent);
                    }
                }
                for generation in 0..2 {
                    if generation == 1 {
                        let replacement = include_bytes!(
                            "../../../tests/wpt/tests/fonts/CanvasTest-ascent256.ttf"
                        )
                        .to_vec();
                        for system in [&mut reference, &mut actual] {
                            system
                                .register_generic_font_bytes(replacement.clone(), "sans-serif")
                                .unwrap();
                            if prewarm {
                                for span in &prepared.spans {
                                    system.tab_stop(&span.style);
                                }
                                system.tab_stop(&parent);
                            }
                        }
                    }
                    READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
                    let expected = [
                        reference.prepared_shape_key::<Node, _>(
                            &prepared,
                            &plane,
                            0.01,
                            Some(IntrinsicSizeKind::MinContent),
                            &parent,
                        ),
                        reference.prepared_shape_key::<Node, _>(
                            &prepared,
                            &plane,
                            f32::INFINITY,
                            Some(IntrinsicSizeKind::MaxContent),
                            &parent,
                        ),
                        reference
                            .prepared_shape_key::<Node, _>(&prepared, &plane, 0.0, None, &parent),
                    ];
                    let n = 1 + prepared.spans.len();
                    assert_eq!(READY_KEY_WORK.with(|w| w.get()), (3 * n, 3 * n, 3, 3));
                    READY_KEY_WORK.with(|w| w.set((0, 0, 0, 0)));
                    let eligible = markup.contains("eligible hello world");
                    let got = if eligible {
                        let key = actual.prepared_min_shape_key_for_ready::<Node, _>(
                            &prepared, &plane, &parent,
                        );
                        [key.clone(), key.clone(), key]
                    } else {
                        actual.prepared_shape_keys_for_ready::<Node, _>(&prepared, &plane, &parent)
                    };
                    assert_eq!(
                        READY_KEY_WORK.with(|w| w.get()),
                        if eligible { (n, n, 1, 1) } else { (n, n, 3, 3) }
                    );
                    assert_eq!(
                        expected, got,
                        "{markup} {css} prewarm={prewarm} generation={generation}"
                    );
                    if !prepared.spans.is_empty() {
                        assert_eq!(got[0].input().defaults, got[0].input().spans[0].properties);
                    }
                    for (a, b) in expected.iter().zip(&got) {
                        let mut ah = std::collections::hash_map::DefaultHasher::new();
                        let mut bh = std::collections::hash_map::DefaultHasher::new();
                        a.hash(&mut ah);
                        b.hash(&mut bh);
                        assert_eq!(ah.finish(), bh.finish());
                    }
                    assert_eq!(reference.ch_advances, actual.ch_advances);
                    assert_eq!(reference.space_advances, actual.space_advances);
                    for (left, right) in [
                        (&reference.ch_advances, &actual.ch_advances),
                        (&reference.space_advances, &actual.space_advances),
                    ] {
                        assert_eq!(left.len(), right.len());
                        for (key, value) in left {
                            assert_eq!(value.to_bits(), right[key].to_bits());
                        }
                    }
                    assert_eq!(
                        reference.shaping_stats.metric_layout_builds,
                        actual.shaping_stats.metric_layout_builds
                    );
                    if find("atom").is_some() {
                        let widths = got
                            .each_ref()
                            .map(|k| k.input().slots.iter().map(|s| s.width).collect::<Vec<_>>());
                        assert!(widths[0].contains(&7.0f32.to_bits()));
                        assert!(widths[1].contains(&19.0f32.to_bits()));
                        assert!(widths[2].contains(&29.0f32.to_bits()));
                    }
                    let jobs = |keys: &[ShapeKey; 3]| {
                        keys.iter()
                            .cloned()
                            .map(|key| ShapeJob {
                                group: InlineGroupId(1),
                                generation: 42,
                                key,
                            })
                            .collect::<Vec<_>>()
                    };
                    let ref_results = reference.shape_batch(&jobs(&expected), 42).unwrap();
                    let actual_jobs = jobs(&got);
                    let results = actual
                        .shape_batch(
                            if eligible {
                                &actual_jobs[..1]
                            } else {
                                &actual_jobs
                            },
                            42,
                        )
                        .unwrap();
                    if markup.contains("eligible hello world") {
                        assert!(prepared.test_empty_events());
                        assert_eq!(expected[0], expected[1]);
                        assert_eq!(expected[0], expected[2]);
                    }
                    for (index, (width, intrinsic_kind)) in [
                        (0.01, Some(IntrinsicSizeKind::MinContent)),
                        (f32::INFINITY, Some(IntrinsicSizeKind::MaxContent)),
                        (0.0, None),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let request = || InlineRequest {
                            roots: std::slice::from_ref(&root),
                            parent_style: &parent,
                            width,
                            intrinsic_kind,
                            line_constraints: None,
                        };
                        let left = reference
                            .format_prepared_inline_group::<Node, _>(
                                &prepared,
                                &plane,
                                LayoutDom::quirks_mode(&dom),
                                request(),
                                Candidates::AtomicNoLate {
                                    results: std::slice::from_ref(&ref_results[index]),
                                    generation: 42,
                                    group: InlineGroupId(1),
                                },
                            )
                            .unwrap();
                        let right = actual
                            .format_prepared_inline_group::<Node, _>(
                                &prepared,
                                &plane,
                                LayoutDom::quirks_mode(&dom),
                                request(),
                                Candidates::AtomicNoLate {
                                    results: &results,
                                    generation: 42,
                                    group: InlineGroupId(1),
                                },
                            )
                            .unwrap();
                        if markup.contains("<span id=a></span>") {
                            assert!(left.is_none() && right.is_none(), "empty inline is phantom");
                            continue;
                        }
                        let left = left.expect("reference nonempty output");
                        let right = right.expect("optimized nonempty output");
                        assert!(!left.items.is_empty() && !right.items.is_empty());
                        assert!(left.items.iter().any(
                            |item| matches!(item, ShapedItem::Text(run) if !run.glyphs.is_empty())
                        ));
                        assert!(right.items.iter().any(
                            |item| matches!(item, ShapedItem::Text(run) if !run.glyphs.is_empty())
                        ));
                        assert_eq!(left.size(), right.size());
                        assert_eq!(left.baselines(), right.baselines());
                        assert_eq!(left.text, right.text);
                        assert_eq!(
                            format!("{:?}", left.line_bounds),
                            format!("{:?}", right.line_bounds)
                        );
                        let sources = |layout: &InlineLayout<BoxId>| {
                            layout
                                .text_sources
                                .iter()
                                .map(|source| (source.source, source.range.clone()))
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(sources(&left), sources(&right));
                        // Include ordered lines, source/owner binding, atom geometry and glyphs.
                        let items = |layout: &InlineLayout<BoxId>| {
                            layout
                                .items
                                .iter()
                                .map(|item| match item {
                                    ShapedItem::Text(run) => format!(
                                        "text {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
                                        run.source,
                                        run.owners,
                                        run.line_y.to_bits(),
                                        run.fragment,
                                        run.line_fragment,
                                        run.font_instance,
                                        run.font_size.to_bits(),
                                        run.color,
                                        run.glyphs,
                                        run.clusters
                                            .iter()
                                            .map(|c| (c.source, c.range.clone(), c.fragment, c.rtl))
                                            .collect::<Vec<_>>()
                                    ),
                                    ShapedItem::InlineBox {
                                        source,
                                        owners,
                                        fragment,
                                        line_fragment,
                                        edge,
                                        paint,
                                        line_y,
                                    } => format!(
                                        "atom {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
                                        source,
                                        owners,
                                        fragment,
                                        line_fragment,
                                        edge,
                                        paint,
                                        line_y.to_bits()
                                    ),
                                    ShapedItem::Empty {
                                        source,
                                        fragment,
                                        line_fragment,
                                        line_y,
                                    } => format!(
                                        "empty {:?} {:?} {:?} {:?}",
                                        source,
                                        fragment,
                                        line_fragment,
                                        line_y.to_bits()
                                    ),
                                })
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(items(&left), items(&right));
                        let fonts = |system: &TextSystem, layout: &InlineLayout<BoxId>| {
                            layout
                                .items
                                .iter()
                                .filter_map(|item| match item {
                                    ShapedItem::Text(run) => {
                                        let font = &system.fonts[&run.font_instance];
                                        Some((font.index, font.data.as_ref().clone()))
                                    },
                                    _ => None,
                                })
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(fonts(&reference, &left), fonts(&actual, &right));
                        let mut left_frame = TextFrame::default();
                        let mut right_frame = TextFrame::default();
                        let owner = boxes[root].origin.node();
                        left.place(
                            &mut left_frame,
                            &styles,
                            owner,
                            |id| boxes[id].origin.node(),
                            (0.0, 0.0),
                            320.0,
                        );
                        right.place(
                            &mut right_frame,
                            &styles,
                            owner,
                            |id| boxes[id].origin.node(),
                            (0.0, 0.0),
                            320.0,
                        );
                        assert!(
                            left_frame
                                .prepared_groups
                                .iter()
                                .any(|group| !group.is_empty()),
                            "nonempty output must project paint commands"
                        );
                        assert!(
                            right_frame
                                .prepared_groups
                                .iter()
                                .any(|group| !group.is_empty()),
                            "nonempty output must project paint commands"
                        );
                        assert_eq!(
                            format!("{:?}", left_frame.prepared_groups),
                            format!("{:?}", right_frame.prepared_groups)
                        );
                        if eligible {
                            let first = left_frame
                                .text_clusters
                                .first()
                                .expect("eligible output binds caret clusters");
                            let rect = |_, f: Fragment| TextRect {
                                x: f.x,
                                y: f.y,
                                width: f.width,
                                height: f.height,
                            };
                            for offset in [first.range.start, first.range.end] {
                                let expected_caret =
                                    left_frame.caret_rect(first.source, offset, rect);
                                let actual_caret =
                                    right_frame.caret_rect(first.source, offset, rect);
                                assert!(expected_caret.is_some() && actual_caret.is_some());
                                assert_eq!(expected_caret, actual_caret);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn inline_first_letter_keeps_original_text_offsets() {
        let dom = StaticDocument::parse(
            "<p id=opener><span style='font-size:20px; --accent:green'>「T」est</span></p>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[
                "p::first-letter { color: var(--accent); font-size: 2em; line-height: 2 }",
            ]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let (paragraph_box, paragraph) = boxes
            .iter()
            .find_map(|(id, css_box)| {
                let BoxOrigin::Element(node) = css_box.origin else {
                    return None;
                };
                (dom.attribute(node, &Namespace::from(""), &LocalName::from("id"))
                    == Some("opener"))
                .then_some((id, node))
            })
            .unwrap();
        let roots = boxes[paragraph_box].children();
        let parent_style = styles.get(paragraph).unwrap();
        let prepared =
            prepared::PreparedInlineGroup::collect(&dom, &styles, &boxes, roots, parent_style);
        assert_eq!(prepared.spans.len(), 2);
        let (letter, tail) = (&prepared.spans[0], &prepared.spans[1]);
        assert!(letter.first_letter);
        assert_eq!(&prepared.text[letter.range.clone()], "「T」");
        assert_eq!(&prepared.text[tail.range.clone()], "est");
        assert_eq!(super::super::paint::used_font_size(&letter.style), 40.0);
        assert_eq!(super::super::paint::used_font_size(&tail.style), 20.0);
        assert_eq!(
            brush(&letter.style, 0).color,
            [0.0, 128.0 / 255.0, 0.0, 1.0]
        );

        let fragments = Plane {
            atom: roots[0],
            fragment: None,
            baseline: 0.0,
        };
        let layout = TextSystem::new()
            .format_inline_group(
                &dom,
                &styles,
                &boxes,
                &fragments,
                InlineRequest {
                    roots,
                    parent_style,
                    width: 320.0,
                    intrinsic_kind: None,
                    line_constraints: None,
                },
            )
            .unwrap();
        assert_eq!(layout.text_sources.len(), 1);
        assert_eq!(layout.text_sources[0].range, 0.."「T」est".len());
        let clusters = layout
            .items
            .iter()
            .filter_map(|item| match item {
                ShapedItem::Text(run) => Some(run.clusters.iter()),
                _ => None,
            })
            .flatten()
            .map(|cluster| cluster.range.clone())
            .collect::<Vec<_>>();
        assert!(clusters.contains(&("「T」".len().."「T」e".len())));
        assert!(clusters.contains(&("「T」es".len().."「T」est".len())));
    }

    #[test]
    fn prepared_batch_formats_current_owners_without_dom_rereads() {
        let dom = StaticDocument::parse(
            "<div><span id=a>same text</span><span id=b>same text</span></div>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let find = |name| {
            boxes
                .iter()
                .find_map(|(id, b)| {
                    b.origin
                        .node()
                        .filter(|n| {
                            dom.attribute(*n, &Namespace::from(""), &LocalName::from("id"))
                                == Some(name)
                        })
                        .map(|_| id)
                })
                .unwrap()
        };
        let roots_a = [find("a")];
        let roots_b = [find("b")];
        let parent = ComputedValues::default();
        let counting = CountingDom {
            inner: &dom,
            reads: std::cell::Cell::new(0),
        };
        let a =
            prepared::PreparedInlineGroup::collect(&counting, &styles, &boxes, &roots_a, &parent);
        let b =
            prepared::PreparedInlineGroup::collect(&counting, &styles, &boxes, &roots_b, &parent);
        let reads = counting.reads.get();
        let fragments = Plane {
            atom: roots_a[0],
            fragment: None,
            baseline: 0.0,
        };
        let mut system = TextSystem::new();
        let mut options = system.shaping_options();
        options.retained_entries = 0;
        system.set_shaping_options(options);
        for (width, intrinsic) in [
            (40.0, None),
            (200.0, None),
            (0.01, Some(IntrinsicSizeKind::MinContent)),
            (f32::INFINITY, Some(IntrinsicSizeKind::MaxContent)),
        ] {
            let key_a = system.prepared_shape_key::<<StaticDocument as LayoutDom>::NodeId, _>(
                &a, &fragments, width, intrinsic, &parent,
            );
            let key_b = system.prepared_shape_key::<<StaticDocument as LayoutDom>::NodeId, _>(
                &b, &fragments, width, intrinsic, &parent,
            );
            assert_eq!(key_a, key_b);
            let jobs = [
                ShapeJob {
                    group: InlineGroupId(4),
                    generation: 99,
                    key: key_a,
                },
                ShapeJob {
                    group: InlineGroupId(8),
                    generation: 99,
                    key: key_b,
                },
            ];
            let before = system.shape_count();
            let results = system.shape_batch(&jobs, 99).expect("valid batch");
            assert_eq!(system.shape_count() - before, 1);
            let request = |roots| InlineRequest {
                roots,
                parent_style: &parent,
                width,
                intrinsic_kind: intrinsic,
                line_constraints: None,
            };
            let first = system
                .format_prepared_inline_group::<<StaticDocument as LayoutDom>::NodeId, _>(
                    &a,
                    &fragments,
                    LayoutDom::quirks_mode(&dom),
                    request(&roots_a),
                    Candidates::AtomicNoLate {
                        results: std::slice::from_ref(&results[0]),
                        generation: 99,
                        group: InlineGroupId(4),
                    },
                )
                .unwrap()
                .unwrap();
            let second = system
                .format_prepared_inline_group::<<StaticDocument as LayoutDom>::NodeId, _>(
                    &b,
                    &fragments,
                    LayoutDom::quirks_mode(&dom),
                    request(&roots_b),
                    Candidates::AtomicNoLate {
                        results: std::slice::from_ref(&results[1]),
                        generation: 99,
                        group: InlineGroupId(8),
                    },
                )
                .unwrap()
                .unwrap();
            assert_eq!(
                system.shape_count() - before,
                1,
                "active result must avoid a cache lookup"
            );
            assert_ne!(first.text_sources[0].source, second.text_sources[0].source);
            let fresh = system
                .format_inline_group(&dom, &styles, &boxes, &fragments, request(&roots_b))
                .unwrap();
            assert_eq!(second.size(), fresh.size());
            assert_eq!(second.baselines(), fresh.baselines());
            assert_eq!(second.text, fresh.text);
            assert_eq!(second.text_sources[0].source, fresh.text_sources[0].source);
            assert_eq!(counting.reads.get(), reads);
            let before_stale = system.shape_count();
            system
                .format_prepared_inline_group::<<StaticDocument as LayoutDom>::NodeId, _>(
                    &a,
                    &fragments,
                    LayoutDom::quirks_mode(&dom),
                    request(&roots_a),
                    Candidates::AtomicNoLate {
                        results: std::slice::from_ref(&results[0]),
                        generation: 100,
                        group: InlineGroupId(4),
                    },
                )
                .unwrap()
                .unwrap();
            assert_eq!(
                system.shape_count() - before_stale,
                1,
                "stale result must be rejected"
            );
            let wrong_key = ShapeResult {
                group: InlineGroupId(4),
                generation: 99,
                key: {
                    let mut input = results[0].key.input().clone();
                    input.text.push('x');
                    cache::ShapeKey::new(results[0].key.generation(), input, &system.key_seed)
                },
                shaped: Arc::clone(&results[0].shaped),
            };
            for (result, group) in [
                (&results[0], InlineGroupId(8)),
                (&wrong_key, InlineGroupId(4)),
            ] {
                let before = system.shape_count();
                let rejected = system
                    .format_prepared_inline_group::<<StaticDocument as LayoutDom>::NodeId, _>(
                        &a,
                        &fragments,
                        LayoutDom::quirks_mode(&dom),
                        request(&roots_a),
                        Candidates::AtomicNoLate {
                            results: std::slice::from_ref(result),
                            generation: 99,
                            group,
                        },
                    )
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    system.shape_count() - before,
                    1,
                    "wrong group or key must be rejected"
                );
                assert_eq!(rejected.size(), first.size());
            }
        }
        // Retention is enabled, but a second unique key evicts the first.
        let mut options = system.shaping_options();
        options.retained_entries = 1;
        system.set_shaping_options(options);
        let key = system.prepared_shape_key::<<StaticDocument as LayoutDom>::NodeId, _>(
            &a, &fragments, 80.0, None, &parent,
        );
        let mut other_input = key.input().clone();
        other_input.text.push('x');
        let other = cache::ShapeKey::new(key.generation(), other_input, &system.key_seed);
        let jobs = [
            ShapeJob {
                group: InlineGroupId(4),
                generation: 101,
                key: key.clone(),
            },
            ShapeJob {
                group: InlineGroupId(5),
                generation: 101,
                key: other,
            },
        ];
        let results = system
            .shape_batch(&jobs, 101)
            .expect("valid eviction batch");
        assert!(
            system.cache.get(&key).is_none(),
            "first entry must be evicted"
        );
        let request = || InlineRequest {
            roots: &roots_a,
            parent_style: &parent,
            width: 80.0,
            intrinsic_kind: None,
            line_constraints: None,
        };
        let before = system.shape_count();
        let actual = system
            .format_prepared_inline_group::<<StaticDocument as LayoutDom>::NodeId, _>(
                &a,
                &fragments,
                LayoutDom::quirks_mode(&dom),
                request(),
                Candidates::AtomicNoLate {
                    results: std::slice::from_ref(&results[0]),
                    generation: 101,
                    group: InlineGroupId(4),
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            system.shape_count(),
            before,
            "evicted active result must not rebuild"
        );
        let mut fresh_system = TextSystem::new();
        let fresh = fresh_system
            .format_inline_group(&dom, &styles, &boxes, &fragments, request())
            .unwrap();
        assert_eq!(actual.size(), fresh.size());
        assert_eq!(actual.baselines(), fresh.baselines());
        assert_eq!(actual.text, fresh.text);
        assert_eq!(actual.text_sources[0].source, fresh.text_sources[0].source);
        let glyphs = |layout: &InlineLayout<BoxId>| {
            layout
                .items
                .iter()
                .filter_map(|item| match item {
                    ShapedItem::Text(run) => Some(
                        run.glyphs
                            .iter()
                            .map(|g| (g.index, g.point.x.to_bits(), g.point.y.to_bits()))
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(glyphs(&actual), glyphs(&fresh));

        options.retained_layout_bytes = 0;
        system.set_shaping_options(options);
        assert_eq!(system.shaping_stats().retained_layout_bytes, 0);
        let disabled = system
            .shape_batch(&jobs, 101)
            .expect("disabled cache batch");
        assert_eq!(system.shaping_stats().retained_entries, 0);
        let before = system.shape_count();
        let actual = system
            .format_prepared_inline_group::<<StaticDocument as LayoutDom>::NodeId, _>(
                &a,
                &fragments,
                LayoutDom::quirks_mode(&dom),
                request(),
                Candidates::AtomicNoLate {
                    results: std::slice::from_ref(&disabled[0]),
                    generation: 101,
                    group: InlineGroupId(4),
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(system.shape_count(), before);
        assert_eq!(actual.text, fresh.text);
        assert_eq!(actual.text_sources[0].source, fresh.text_sources[0].source);
        assert_eq!(glyphs(&actual), glyphs(&fresh));
    }

    #[test]
    fn split_shape_geometry_materialization_matches_fresh() {
        let dom = StaticDocument::parse(
            "<div><span id=words>é</span><span id=outer><span id=inner style='padding-left:10%'></span></span><span id=middle>ok</span><span id=positioned style='position:relative'></span><img id=atom></div>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        let find = |name| {
            boxes
                .iter()
                .find_map(|(id, b)| {
                    b.origin
                        .node()
                        .filter(|n| {
                            dom.attribute(*n, &Namespace::from(""), &LocalName::from("id"))
                                == Some(name)
                        })
                        .map(|_| id)
                })
                .unwrap()
        };
        let outer = find("outer");
        let inner = find("inner");
        let positioned = find("positioned");
        let atom = find("atom");
        let roots = [find("words"), outer, find("middle"), positioned, atom];
        let parent = ComputedValues::default();
        let counting = CountingDom {
            inner: &dom,
            reads: std::cell::Cell::new(0),
        };
        let prepared =
            prepared::PreparedInlineGroup::collect(&counting, &styles, &boxes, &roots, &parent);
        let reads_after_collect = counting.reads.get();
        assert!(reads_after_collect > 0);
        for width in [0.0, 100.0, 250.0] {
            for policy in [
                None,
                Some(IntrinsicSizeKind::MinContent),
                Some(IntrinsicSizeKind::MaxContent),
            ] {
                for (fragment, baseline) in [
                    (
                        Some(Fragment {
                            width: 13.0,
                            height: 8.0,
                            ..Fragment::default()
                        }),
                        3.0,
                    ),
                    (
                        Some(Fragment {
                            width: 29.0,
                            height: 12.0,
                            ..Fragment::default()
                        }),
                        6.0,
                    ),
                    (None, 0.0),
                ] {
                    let plane = Plane {
                        atom,
                        fragment,
                        baseline,
                    };
                    let fresh = prepared::PreparedInlineGroup::collect(
                        &dom, &styles, &boxes, &roots, &parent,
                    );
                    let inline_boxes = fresh
                        .materialize::<<StaticDocument as LayoutDom>::NodeId, _>(
                            &plane, width, policy,
                        );
                    let result = prepared.materialize::<<StaticDocument as LayoutDom>::NodeId, _>(
                        &plane, width, policy,
                    );
                    assert_eq!(counting.reads.get(), reads_after_collect);
                    assert_eq!(fresh.text, prepared.text);
                    assert_eq!(fresh.spans.len(), prepared.spans.len());
                    for (a, b) in fresh.spans.iter().zip(&prepared.spans) {
                        assert_eq!(
                            (a.selectable, a.source, &a.owners, &a.range),
                            (b.selectable, b.source, &b.owners, &b.range)
                        );
                    }
                    println!(
                        "width={width} policy={policy:?} fragment={fragment:?} baseline={baseline} fresh={:016x} materialized={:016x}",
                        digest(&inline_boxes),
                        digest(&result)
                    );
                    assert_eq!(digest(&inline_boxes), digest(&result));
                    assert_eq!(inline_boxes.len(), result.len());
                    for (a, b) in inline_boxes.iter().zip(&result) {
                        assert_eq!(
                            (
                                a.source,
                                &a.owners,
                                a.index,
                                a.fragment,
                                a.line_width,
                                a.line_box_height,
                                a.baseline,
                                a.margin_left,
                                a.margin_top
                            ),
                            (
                                b.source,
                                &b.owners,
                                b.index,
                                b.fragment,
                                b.line_width,
                                b.line_box_height,
                                b.baseline,
                                b.margin_left,
                                b.margin_top
                            )
                        );
                        assert_eq!(
                            (
                                a.edge,
                                a.paint,
                                a.marker,
                                a.empty_line,
                                a.vertical_align,
                                a.font_size,
                                a.line_height
                            ),
                            (
                                b.edge,
                                b.paint,
                                b.marker,
                                b.empty_line,
                                b.vertical_align,
                                b.font_size,
                                b.line_height
                            )
                        );
                    }
                    assert_eq!(
                        result.iter().any(|a| a.source == inner && a.edge),
                        width != 0.0
                    );
                    assert!(!result.iter().any(|a| a.source == outer && a.empty_line));
                    assert_eq!(
                        result
                            .iter()
                            .any(|a| a.source == positioned && a.marker && !a.empty_line),
                        true
                    );
                    assert_eq!(result.iter().any(|a| a.source == atom), fragment.is_some());
                    let mut expected = Vec::new();
                    if width != 0.0 {
                        expected.push((inner, true, false));
                    }
                    expected.push((inner, false, true));
                    expected.push((positioned, false, false));
                    expected.push((positioned, false, true));
                    if fragment.is_some() {
                        expected.push((atom, false, false));
                    }
                    assert_eq!(
                        result
                            .iter()
                            .map(|a| (a.source, a.edge, a.empty_line))
                            .collect::<Vec<_>>(),
                        expected
                    );
                    assert_eq!(prepared.text, "éok");
                    assert!(
                        result
                            .iter()
                            .filter(|a| a.source == inner)
                            .all(|a| a.index == 2 && a.owners == [outer])
                    );
                    assert!(
                        result
                            .iter()
                            .filter(|a| a.source == positioned || a.source == atom)
                            .all(|a| a.index == 4 && a.owners.is_empty())
                    );
                    if width != 0.0 {
                        assert_eq!(result[0].line_width, width * 0.1);
                        assert!(result[0].paint);
                    }
                    if let Some(rect) = fragment {
                        let a = result.iter().find(|a| a.source == atom).unwrap();
                        let expected_width = match policy {
                            None => rect.width,
                            Some(IntrinsicSizeKind::MinContent) => 7.0,
                            Some(IntrinsicSizeKind::MaxContent) => 19.0,
                        };
                        assert_eq!(a.line_width, expected_width);
                        assert_eq!(a.baseline, baseline);
                        assert!(a.paint && !a.marker);
                    }
                }
            }
        }
    }
}
