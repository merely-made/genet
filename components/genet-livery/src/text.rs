mod atoms;
mod authoring;
mod bidi;
mod breaker;
mod cache;
mod cell_images;
mod clusters;
mod collect;
mod decorations;
mod first_letter;
mod fonts;
mod format;
mod frame_splice;
mod hanging_punctuation;
mod instances;
mod line_alignment;
mod line_box;
mod line_content;
mod line_ends;
mod lines;
mod metrics;
mod opportunities;
mod outlines;
mod overflow;
mod overflow_paint;
mod painting;
mod paragraph;
mod placement;
#[cfg(test)]
mod sample;
mod selection;
mod shape_batch;
mod shape_input;
mod shape_style;
mod shaped;
mod tape;
mod visual_order;
mod white_space;
use atoms::{AtomKind, AtomicSize, InlineAtom};
pub(crate) use authoring::DisplayOffsets;
pub(crate) use decorations::{Decorators, InDocument};
use decorations::{Dress, LineBase, RunLines};
pub(crate) use fonts::FontKey;
pub(crate) use frame_splice::MovedText;
use instances::MadeUp;
use lines::LineRequest;
use metrics::FontBoxMetrics;
pub(crate) use metrics::FontState;
pub(crate) use outlines::Letters;
use overflow::{ClusterInk, LineKey, OverflowLine, OverflowText, PaintLine};
pub(crate) use painting::{OwnText, TextPainting, TextScope};
use paragraph::{Paragraph, ParagraphFacts};
pub(crate) use selection::GeometryRange;
pub(crate) use shadows::{Blur, REACH};
use white_space::{Before, append_inline_text, content_before, is_css_whitespace, transform_text};
#[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
mod parallel;
pub(crate) mod prepared;
mod rendered;
mod search;
mod shadows;
mod shaping;
mod stats;
pub use clusters::TextCluster;
pub use rendered::rendered_text;
pub use stats::{TextShapingOptions, TextShapingStats};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    hash::Hash,
    ops::Range,
    sync::Arc,
};

use buckram::{
    BoxId, BoxOrigin, CssBoxTree, DisplayInside, DisplayOutside, FloatLineConstraints,
    FormattingContextKind, InternalTableRole, IntrinsicSizeKind, IntrinsicSizes,
};
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind, QuirksMode};
use livery::{
    ComputedValues,
    values::{
        Color as CssColor, ComputedColor, Direction, Display, FontFamily as CssFontFamily, Hyphens,
        LineBreak as CssLineBreak, LineHeight as CssLineHeight, ListStylePosition, ListStyleType,
        Margin, OverflowWrap as CssOverflowWrap, Position, Spacing, TabSize, TextAlign,
        TextAlignLast, TextIndent, TextJustify, TextTransformCase, TextWrapMode, VerticalAlign,
        WhiteSpaceCollapse, WordBreak as CssWordBreak,
    },
};
use paint_list_api::{
    ColorF, CommonPlacement, FontInstanceKey, FontResource, GlyphInstance, IdNamespace,
    LayoutPoint, LayoutRect, LayoutTransform, PaintCmd, TextOptions, TextRunItem, TransformKind,
    TransformSpec,
};
use parley::{
    FontFamily, FontFeature, FontFeatures, FontStyle, FontWeight, GenericFamily, LayoutContext,
    StyleProperty,
};

use crate::{
    FontFaceRule, LiveryLayout, StylePlane, TextDirective,
    layout::Fragment,
    paint::resolve_color,
    shown_children::shown_children,
    table_wrapper::{wrapped_table_style, wrapper_style},
};

pub(crate) trait FragmentLookup<Id> {
    fn rect(&self, id: Id) -> Option<&Fragment>;

    fn atomic_rect(&self, id: Id) -> Option<&Fragment> {
        self.rect(id)
    }

    fn atomic_box(&self, _index: usize, _source: BoxId) -> Option<AtomicBox> {
        None
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AtomicBox {
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) contribution: Option<IntrinsicSizes>,
    pub(crate) baseline: Option<f32>,
}

pub(crate) fn is_line_box<Id>(boxes: &CssBoxTree<Id>, box_id: BoxId) -> bool {
    let css_box = &boxes[box_id];
    let display = css_box.display;
    css_box.replaced
        || (display.outside == Some(DisplayOutside::Inline)
            && (display.internal_table == Some(InternalTableRole::Wrapper)
                || matches!(
                    display.inside,
                    Some(DisplayInside::FlowRoot | DisplayInside::Flex | DisplayInside::Grid)
                )))
}

impl<Id> FragmentLookup<Id> for LiveryLayout<Id>
where
    Id: Copy + Eq + Hash,
{
    fn rect(&self, id: Id) -> Option<&Fragment> {
        self.get(id).map(|fragment| &**fragment)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl From<Fragment> for TextRect {
    fn from(fragment: Fragment) -> Self {
        Self {
            x: fragment.x,
            y: fragment.y,
            width: fragment.width,
            height: fragment.height,
        }
    }
}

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

#[derive(Clone, Debug)]
pub(crate) struct NativeOverlayText {
    pub runs: Vec<NativeOverlayTextRun>,
    pub bounds: LayoutRect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange<Id> {
    pub anchor_node: Id,
    pub anchor_offset: usize,
    pub focus_node: Id,
    pub focus_offset: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextSelection<Id> {
    pub range: TextRange<Id>,
    pub source_nodes: Vec<Id>,
    pub rects: Vec<TextRect>,
    pub text: String,
}

pub struct TextSystem {
    worker: shaping::ShapeWorker,
    #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
    parallel: parallel::ParallelShaping,
    cache: cache::ShapeCache,
    key_seed: std::collections::hash_map::RandomState,
    id: u64,
    font_generation: u64,
    fonts: HashMap<FontInstanceKey, FontResource>,
    font_instances: instances::FontInstances,
    advances: HashMap<(FontKey, char), f32>,
    box_metrics: HashMap<FontKey, FontBoxMetrics>,
    letters: Letters,
    line_central_baseline: Option<bool>,
    shape_count: u64,
    shaping_stats: TextShapingStats,
    shaping_options: TextShapingOptions,
}

pub use genet_fonts::{FontLedger, GenericFontError};

impl Default for TextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl TextSystem {
    pub fn new() -> Self {
        Self::over(genet_fonts::FontSet::new())
    }

    fn over(fonts: genet_fonts::FontSet) -> Self {
        Self {
            worker: shaping::ShapeWorker::over(fonts),
            #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
            parallel: parallel::ParallelShaping::default(),
            cache: cache::ShapeCache::default(),
            key_seed: std::collections::hash_map::RandomState::new(),
            id: metrics::next_text_system(),
            font_generation: 0,
            fonts: HashMap::new(),
            font_instances: instances::FontInstances::default(),
            advances: HashMap::new(),
            box_metrics: HashMap::new(),
            letters: Letters::default(),
            line_central_baseline: None,
            shape_count: 0,
            shaping_stats: TextShapingStats::default(),
            shaping_options: TextShapingOptions::default(),
        }
    }

    pub fn with_font_faces(
        &self,
        ledger: &genet_fonts::FontLedger,
        faces: &[FontFaceRule],
    ) -> Self {
        let requests = faces.iter().map(fonts::face_request);
        self.with_fonts(ledger.build(requests))
    }

    pub fn wanted_font_files(&self) -> std::collections::BTreeSet<&str> {
        self.worker.fonts.wanted_sources()
    }

    pub(crate) fn with_fonts(&self, fonts: genet_fonts::FontSet) -> Self {
        let mut fresh = Self::over(fonts);
        fresh.shape_count = self.shape_count;
        fresh.shaping_stats = self.shaping_stats;
        fresh.set_shaping_options(self.shaping_options);
        #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
        fresh.set_shaping_pool(self.shaping_pool());
        fresh
    }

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

    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) {
        if self.worker.fonts.register_bytes(bytes) {
            self.fonts_changed();
        }
    }

    pub fn register_generic_font_bytes(
        &mut self,
        bytes: Vec<u8>,
        generic: &str,
    ) -> Result<usize, GenericFontError> {
        let count = self.worker.fonts.register_generic(bytes, generic)?;
        self.fonts_changed();
        Ok(count)
    }

    pub fn register_font_face_bytes(
        &mut self,
        bytes: Vec<u8>,
        family: &str,
        declaration: genet_fonts::FaceDeclaration,
    ) {
        if self.worker.fonts.register_face(bytes, family, declaration) {
            self.fonts_changed();
        }
    }

    fn fonts_changed(&mut self) {
        self.invalidate_shapes();
        self.advances.clear();
        self.box_metrics.clear();
    }

    pub(crate) fn fonts_for<Id>(&self, painting: &TextPainting<'_, Id>) -> Vec<FontResource>
    where
        Id: Copy + Eq + Hash,
    {
        let mut fonts = painting
            .fonts()
            .filter_map(|key| self.fonts.get(key).cloned())
            .collect::<Vec<_>>();
        fonts.sort_by_key(|font| (font.key.0.0, font.key.1));
        fonts
    }

    pub(crate) fn prepare_form_control_text<D>(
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
        if frame.prepared_controls.contains(&node) {
            return true;
        }
        let state = dom.form_control_state(node);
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
        control_style.writing_mode = livery::values::WritingMode::HorizontalTb;
        if is_textarea {
            if style.white_space_collapse != WhiteSpaceCollapse::BreakSpaces {
                control_style.white_space_collapse = WhiteSpaceCollapse::Preserve;
            }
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
            kind: if selectable {
                SpanKind::Text
            } else {
                SpanKind::Generated(None)
            },
            source: Some(node),
            owners: vec![node],
            style: control_style.clone(),
            range: 0..text.len(),
        }];
        if selectable && !text.is_empty() {
            frame.record_text_group(&text, [(node, 0..text.len())]);
            if let Some(offsets) = password_offsets {
                frame.password_offsets.insert(node, offsets);
            }
        }
        let shaped = self.shape_alone(&text, &spans, &control_style, width);
        let mut commands = Vec::new();
        let mut origin = (origin_x, origin_y);
        if !is_textarea {
            let line = shaped.items.iter().find_map(|item| match item {
                ShapedItem::Text(run) => Some(run.line_fragment.height),
                _ => None,
            });
            origin.1 += line.map_or(0.0, |line| (height - line) / 2.0);
        }
        overflow::record_ink(
            frame,
            Some(node),
            &shaped.overflow_lines,
            &shaped.items,
            None,
            |_| origin,
            |_| true,
            Some,
        );
        for item in shaped.items {
            let ShapedItem::Text(mut run) = item else {
                continue;
            };
            let mut line = run.line_fragment;
            translate_fragment(&mut line, origin);
            frame.record_line_bounds(node, line);
            let line_y = run.line_y + origin.1;
            for cluster in &run.clusters {
                let cluster = cluster.retained(node, &run, |mut fragment| {
                    translate_fragment(&mut fragment, origin);
                    fragment
                });
                frame.record_text_cluster(cluster);
            }
            translate_fragment(&mut run.fragment, origin);
            frame.used_fonts.insert(run.font_instance);
            commands.push(PreparedCommand {
                source: node,
                own_text: OwnText::of(&run.kind),
                owners: vec![node],
                line_y,
                rotation: None,
                dress: run.dress,
                made_up: run.made_up,
                lines: run.lines,
                glyph_origin: (origin.0.into(), origin.1.into()),
                bounds: Fragment {
                    x: origin_x,
                    y: origin_y,
                    width,
                    height,
                },
                font_instance: run.font_instance,
                font_size: run.font_size,
                color: run.color,
                overflow: (!run.overflow_ink.is_empty()).then(|| OverflowText {
                    line: LineKey::new(node, origin, run.line_y),
                    clusters: run.overflow_ink,
                }),
                glyphs: run.glyphs,
            });
        }
        if frame.prepared_controls.insert(node) {
            frame.prepared_sources.insert(node);
            frame.record_prepared_group(vec![(node, OwnText::BeforeChildren)], commands);
        }
        true
    }

    fn prepare_inline_children<D>(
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
        if parent_style.display.is_list_item()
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
            let in_a_line =
                parent_style.display.is_atomic_inline() && !parent_style.display.is_table();
            if frame.prepared_sources.contains(&parent)
                && (!in_a_line || frame.groups_of(parent).next().is_some())
            {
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
        for child in shown_children(dom, parent, dom.flat_children(parent)) {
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
        painting: &mut TextPainting<'_, Id>,
        source: &str,
        style: &ComputedValues,
        fragment: &Fragment,
        commands: &mut Vec<PaintCmd>,
    ) where
        Id: Copy + Eq + Hash,
    {
        let mut text = String::new();
        append_inline_text(&mut text, source, style, Before::Nothing);
        if text.is_empty() {
            return;
        }
        let spans = [SourceSpan::<Id> {
            first_letter: false,
            kind: SpanKind::Text,
            source: None,
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        for item in self.shape_alone(&text, &spans, style, fragment.width).items {
            let ShapedItem::Text(mut run) = item else {
                continue;
            };
            if run.glyphs.is_empty() {
                continue;
            }
            for glyph in &mut run.glyphs {
                glyph.point.x += fragment.x;
                glyph.point.y += fragment.y;
            }
            painting.uses(run.font_instance);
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

    pub(crate) fn emit_outside_marker<Id>(
        &mut self,
        painting: &mut TextPainting<'_, Id>,
        marker: &str,
        style: &ComputedValues,
        fragment: &buckram::Fragment,
        commands: &mut Vec<PaintCmd>,
    ) where
        Id: Copy + Eq + Hash,
    {
        if marker.is_empty() || style.writing_mode.is_vertical() {
            return;
        }
        let mut style = style.clone();
        style.white_space_collapse = WhiteSpaceCollapse::Preserve;
        style.text_wrap_mode = TextWrapMode::Nowrap;
        style.text_align = TextAlign::Left;
        style.text_indent = TextIndent::ZERO;
        let mut text = String::new();
        let mut spans: Vec<SourceSpan<Id>> = Vec::new();
        append_outside_marker(&mut text, &mut spans, &style, marker);
        let shaped = self.shape_alone(&text, &spans, &style, f32::INFINITY);
        let runs = shaped
            .items
            .into_iter()
            .filter_map(|item| match item {
                ShapedItem::Text(run) => Some(run),
                _ => None,
            })
            .collect::<Vec<_>>();
        let start = runs
            .iter()
            .map(|run| run.fragment.x)
            .fold(f32::INFINITY, f32::min);
        let end = runs
            .iter()
            .map(|run| run.fragment.x + run.fragment.width)
            .fold(f32::NEG_INFINITY, f32::max);
        if start > end {
            return;
        }
        let (above, height) = self.line_box(&style);
        let own_baseline = shaped.baselines.map_or(above, |(first, _)| first);
        let rect = fragment.physical_rect();
        let baseline = fragment.baselines.first.unwrap_or_else(|| {
            let edges = inline_decoration_edges(&style, rect.width);
            edges.top + above
        });
        let x = if style.direction == Direction::Rtl {
            rect.x + rect.width - start
        } else {
            rect.x - end
        };
        let y = rect.y + baseline - own_baseline;
        let placement = Fragment {
            x: x + start,
            y,
            width: end - start,
            height,
        };
        for mut run in runs {
            for glyph in &mut run.glyphs {
                glyph.point.x += x;
                glyph.point.y += y;
            }
            painting.uses(run.font_instance);
            commands.push(PaintCmd::DrawText(TextRunItem {
                placement: CommonPlacement::new(super::paint::bounds(&placement)),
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
        let content_geometry = (!parent_style.writing_mode.is_vertical())
            .then(|| fragments.get(owner))
            .flatten()
            .map(|fragment| {
                let edges = inline_decoration_edges(parent_style, fragment.width);
                (
                    crate::content_box_size(parent_style, fragment).0,
                    fragment.x + edges.left,
                )
            });
        let available_width = content_geometry.map_or(parent_fragment.width, |(width, _)| width);
        let mut text = String::new();
        let mut spans = Vec::new();
        let mut inline_boxes = Vec::new();
        let mut inline_styles = HashMap::new();
        {
            let mut collector = InlineCollector {
                dom,
                styles,
                fragments,
                already_prepared: &frame.prepared_sources,
                owners: vec![owner],
                text: &mut text,
                spans: &mut spans,
                inline_boxes: &mut inline_boxes,
                inline_styles: &mut inline_styles,
                percentage_basis: available_width,
                atomics: 0,
                last_box: None,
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
        if parent_style.direction == Direction::Rtl
            && let Some((_, content_x)) = content_geometry
        {
            origin.0 = content_x;
        }
        let mut visual_commands = Vec::new();
        let mut prepared_sources = Vec::new();
        let text_sources = spans
            .iter()
            .filter(|span| matches!(span.kind, SpanKind::Text))
            .filter_map(|span| Some((span.source?, span.range.clone())));
        frame.record_text_group(&text, text_sources);
        let shaped = self.shape(
            &Paragraph {
                text: &text,
                spans: &spans,
                inline_styles: &inline_styles,
                style: parent_style,
                quirks: line_height_quirk(dom.quirks_mode(), parent_style),
            },
            &inline_boxes,
            LineRequest::within(available_width),
        );
        overflow::record_ink(
            frame,
            Some(owner),
            &shaped.overflow_lines,
            &shaped.items,
            None,
            |_| origin,
            |_| true,
            Some,
        );
        for &(top, bottom) in &shaped.lines {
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
            let mut line = match &item {
                ShapedItem::Text(run) => run.line_fragment,
                ShapedItem::Box(shown) => shown.line_fragment,
            };
            translate_fragment(&mut line, origin);
            frame.record_line_bounds(owner, line);
            match item {
                ShapedItem::Text(mut run) => {
                    let Some(source) = run.source else {
                        continue;
                    };
                    for cluster in &run.clusters {
                        let cluster = cluster.retained(cluster.source, &run, |mut fragment| {
                            translate_fragment(&mut fragment, origin);
                            fragment
                        });
                        frame.record_text_cluster(cluster);
                    }
                    translate_fragment(&mut run.fragment, origin);
                    let line_y = run.line_y + origin.1;
                    if run.kind == SpanKind::Text {
                        frame.record_inline_fragment(source, run.fragment, line_y);
                    }
                    frame.used_fonts.insert(run.font_instance);
                    if frame.prepared_sources.insert(source) {
                        prepared_sources.push((source, OwnText::of(&run.kind)));
                    }
                    if run.glyphs.is_empty() {
                        continue;
                    }
                    visual_commands.push(PreparedCommand {
                        source,
                        own_text: OwnText::of(&run.kind),
                        owners: run.owners,
                        line_y,
                        rotation: None,
                        dress: run.dress,
                        made_up: run.made_up,
                        lines: run.lines,
                        glyph_origin: (origin.0.into(), origin.1.into()),
                        bounds: *parent_fragment,
                        font_instance: run.font_instance,
                        font_size: run.font_size,
                        color: run.color,
                        overflow: (!run.overflow_ink.is_empty()).then(|| OverflowText {
                            line: LineKey::new(owner, origin, run.line_y),
                            clusters: run.overflow_ink,
                        }),
                        glyphs: run.glyphs,
                    });
                },
                ShapedItem::Box(mut shown) => {
                    frame.prepared_sources.insert(shown.source);
                    translate_fragment(&mut shown.fragment, origin);
                    if shown.kind == BoxKind::Inline {
                        shown.fragment = decorated_inline_fragment(
                            styles,
                            shown.source,
                            shown.fragment,
                            available_width,
                            false,
                        );
                    }
                    frame.record_inline_fragment(
                        shown.source,
                        shown.fragment,
                        shown.line_y + origin.1,
                    );
                },
            }
        }
        frame.record_prepared_group(prepared_sources, visual_commands);
    }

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
        let spans = [SourceSpan::<u64> {
            first_letter: false,
            kind: SpanKind::Generated(None),
            source: None,
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        }];
        let shaped = self.shape_alone(text, &spans, &style, max_width);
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
    first_line_width: Option<f32>,
    lines: Vec<(f32, f32)>,
    overflow_lines: Vec<PaintLine>,
    baselines: Option<(f32, f32)>,
    items: Vec<ShapedItem<Source>>,
    text: Arc<str>,
    text_sources: Arc<[TextSource<Source>]>,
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
    pub(crate) block_size: f32,
    pub(crate) flow: buckram::FlowAxes,
}

impl InlineColumnPlacement<'_> {
    fn offset(&self, line: f32) -> (f32, f32) {
        let index = self.plan.column_at_block_offset(line);
        let at = self.plan.tracks.inline_start(index);
        let physical = self.flow.physical_size(buckram::LogicalSize {
            inline: self.available_inline,
            block: self.block_size,
        });
        let rect = self.flow.physical_rect(
            buckram::LogicalRect {
                inline_start: at,
                block_start: -self.plan.columns[index].source_block_start,
                inline_size: self.plan.tracks.inline_size,
                block_size: self.block_size,
            },
            physical,
        );
        (rect.x, rect.y)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct VerticalTextPlacement {
    pub(crate) width: f32,
    pub(crate) columns_start_on_right: bool,
    pub(crate) turned_left: bool,
    pub(crate) inline_size: f32,
}

impl VerticalTextPlacement {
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
        (self.width, self.height())
    }

    fn height(&self) -> f32 {
        self.lines.last().map_or(0.0, |(_, bottom)| bottom.max(0.0))
    }

    fn line_bounds(&self) -> Option<Fragment> {
        let (top, _) = *self.lines.first()?;
        let (_, bottom) = *self.lines.last()?;
        Some(Fragment {
            x: 0.0,
            y: top,
            width: self.width,
            height: (bottom - top).max(0.0),
        })
    }

    pub(crate) fn first_line_width(&self) -> Option<f32> {
        self.first_line_width
    }

    pub(crate) fn lines(&self) -> &[(f32, f32)] {
        &self.lines
    }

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
        if let (Some(owner), Some(bounds)) = (owner, self.line_bounds()) {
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
                        block: columns.block_size,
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
            height: self.height(),
        };
        let mut visual_commands = Vec::new();
        let mut prepared_sources = Vec::new();
        overflow::record_ink(
            frame,
            owner,
            &self.overflow_lines,
            &self.items,
            vertical,
            offset,
            within_slice,
            &mut node_for,
        );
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
            .filter_map(|source| Some((node_for(source.source)?, source.range.clone())));
        frame.record_text_group(&self.text, text_sources);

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
                    let turned = vertical.map(|vertical| TransformSpec {
                        origin: LayoutPoint::new(0.0, 0.0),
                        transform: vertical.run_transform(run.line_fragment, glyph_origin),
                        kind: TransformKind::Standard,
                    });
                    let (rotation, turn) = if run.upright {
                        (None, turned)
                    } else {
                        (turned, None)
                    };
                    placement.record(source, fragment, run.line_y);
                    let Some(source_node) = node_for(source) else {
                        continue;
                    };
                    if run.kind == SpanKind::Text {
                        frame.record_inline_fragment(source_node, fragment, line_y);
                    }
                    for cluster in &run.clusters {
                        let Some(cluster_node) = node_for(cluster.source) else {
                            continue;
                        };
                        let place = |fragment| physical(fragment, run.line_y, run.line_fragment);
                        frame.record_text_cluster(cluster.retained(cluster_node, run, place));
                    }
                    frame.used_fonts.insert(run.font_instance);
                    frame.prepared_sources.insert(source_node);
                    let prepared = (source_node, OwnText::of(&run.kind));
                    let is_new =
                        line_slice.is_some() || !frame.source_groups.contains_key(&prepared);
                    if is_new && !prepared_sources.contains(&prepared) {
                        prepared_sources.push(prepared);
                    }
                    if run.glyphs.is_empty() && run.lines.from >= run.lines.to {
                        continue;
                    }
                    let column_container = columns.as_ref().map(|columns| Fragment {
                        x: glyph_origin.0,
                        height: columns.block_size,
                        ..container
                    });
                    visual_commands.push(PreparedCommand {
                        source: source_node,
                        own_text: OwnText::of(&run.kind),
                        owners: run
                            .owners
                            .iter()
                            .copied()
                            .filter_map(&mut node_for)
                            .collect(),
                        line_y,
                        rotation,
                        dress: run.dress,
                        made_up: run.made_up,
                        lines: run.lines.placed(&mut node_for, turn),
                        glyph_origin: (glyph_origin.0.into(), glyph_origin.1.into()),
                        bounds: if vertical.is_some() {
                            run.fragment
                        } else {
                            column_container.unwrap_or(container)
                        },
                        font_instance: run.font_instance,
                        font_size: run.font_size,
                        color: run.color,
                        overflow: owner.filter(|_| !run.overflow_ink.is_empty()).map(|owner| {
                            OverflowText {
                                line: LineKey::new(owner, glyph_origin, run.line_y),
                                clusters: run.overflow_ink.clone(),
                            }
                        }),
                        glyphs: upright.unwrap_or_else(|| run.glyphs.clone()),
                    });
                },
                ShapedItem::Box(shown) if within_slice(shown.line_y) => {
                    let mut fragment = physical(shown.fragment, shown.line_y, shown.line_fragment);
                    let node = node_for(shown.source);
                    if let Some(node) = node.filter(|_| shown.kind == BoxKind::Inline) {
                        fragment = decorated_inline_fragment(
                            styles,
                            node,
                            fragment,
                            percentage_basis,
                            vertical.is_some(),
                        );
                    }
                    placement.record(shown.source, fragment, shown.line_y);
                    if let Some(node) = node {
                        frame.prepared_sources.insert(node);
                        frame.record_inline_fragment(node, fragment, shown.line_y + origin.1);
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
    source_groups: HashMap<(Id, OwnText), usize>,
    prepared_sources: HashSet<Id>,
    prepared_controls: HashSet<Id>,
    inline_fragments: HashMap<Id, Vec<Fragment>>,
    inline_line_keys: HashMap<Id, Vec<f32>>,
    line_bounds: HashMap<Id, Fragment>,
    overflow_lines: HashMap<Id, Vec<OverflowLine<Id>>>,
    used_fonts: HashSet<FontInstanceKey>,
    text_order: Vec<Id>,
    text_values: HashMap<Id, String>,
    password_offsets: HashMap<Id, PasswordOffsets>,
    text_groups: HashMap<Id, usize>,
    text_clusters: Vec<RetainedTextCluster<Id>>,
    cluster_sources: HashSet<Id>,
    next_text_group: usize,
}

impl<Id> PreparedCommand<Id> {
    fn translate(&mut self, offset: (f32, f32)) {
        self.line_y += offset.1;
        if let Some(turn) = &mut self.lines.turn {
            turn.transform.m41 += offset.0;
            turn.transform.m42 += offset.1;
        }
        if let Some(rotation) = &mut self.rotation {
            rotation.transform.m41 += offset.0;
            rotation.transform.m42 += offset.1;
        } else {
            self.glyph_origin.0 += f64::from(offset.0);
            self.glyph_origin.1 += f64::from(offset.1);
            translate_fragment(&mut self.bounds, offset);
        }
    }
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
            overflow_lines: HashMap::new(),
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
    fn record_prepared_group(
        &mut self,
        sources: Vec<(Id, OwnText)>,
        commands: Vec<PreparedCommand<Id>>,
    ) {
        if sources.is_empty() {
            return;
        }
        let group = self.prepared_groups.len();
        self.prepared_groups.push(commands);
        for source in sources {
            self.source_groups.insert(source, group);
        }
    }

    pub(crate) fn isolated_glyphs(
        &self,
        source: Id,
        decorators: &Decorators<'_, Id>,
    ) -> Option<Vec<PaintCmd>> {
        let group = self.group_of(source, OwnText::BeforeChildren)?;
        let group = self.prepared_groups.get(group)?;
        if group.is_empty()
            || !group
                .iter()
                .all(|cmd| cmd.source == source && cmd.rotation.is_none())
        {
            return None;
        }
        let mut commands = Vec::with_capacity(group.len());
        for command in group {
            command.clone().emit(decorators, &mut commands);
        }
        Some(commands)
    }

    pub(crate) fn same_source_membership(&self, fresh: &Self, replaced: &HashSet<Id>) -> bool {
        replaced
            .iter()
            .all(|id| self.text_values.contains_key(id) == fresh.text_values.contains_key(id))
    }

    fn rebuild_used_fonts(&mut self) {
        self.used_fonts.clear();
        for command in self.prepared_groups.iter().flatten() {
            self.used_fonts.insert(command.font_instance);
        }
    }

    pub(crate) fn translate_subtree<D>(&mut self, dom: &D, root: Id, offset: (f32, f32))
    where
        D: LayoutDom<NodeId = Id>,
    {
        let mut moved = MovedText::default();
        moved.add_subtree(dom, root, offset);
        self.shift(&moved);
    }

    pub(crate) fn subtree_has_prepared_text<D>(&self, dom: &D, root: Id) -> bool
    where
        D: LayoutDom<NodeId = Id>,
    {
        let mut nodes = HashSet::new();
        collect_subtree_nodes(dom, root, &mut nodes);
        if !nodes
            .iter()
            .any(|node| self.groups_of(*node).next().is_some())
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

    pub(crate) fn inline_boxes(&self, source: Id) -> InlineBoxes {
        InlineBoxes {
            fragments: self.inline_fragments.get(&source).cloned(),
            line_keys: self.inline_line_keys.get(&source).cloned(),
        }
    }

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

    fn record_text_group(
        &mut self,
        text: &str,
        sources: impl IntoIterator<Item = (Id, Range<usize>)>,
    ) {
        let mut previous_end = None;
        let mut group = self.next_text_group;
        for (source, range) in sources {
            let Some(value) = text.get(range.clone()) else {
                continue;
            };
            if previous_end.is_none_or(|end| {
                text.get(end..range.start)
                    .is_some_and(|gap| gap.contains('\n'))
            }) {
                group = self.next_text_group;
                self.next_text_group = self.next_text_group.saturating_add(1);
            }
            previous_end = Some(range.end);
            if self.text_values.contains_key(&source) {
                continue;
            }
            self.text_order.push(source);
            self.text_values.insert(source, value.to_owned());
            self.text_groups.insert(source, group);
        }
    }

    fn record_text_cluster(&mut self, cluster: RetainedTextCluster<Id>) {
        self.cluster_sources.insert(cluster.source);
        self.text_clusters.push(cluster);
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
}

#[derive(Clone, Debug)]
struct PreparedCommand<Id> {
    made_up: MadeUp,
    source: Id,
    own_text: OwnText,
    owners: Vec<Id>,
    line_y: f32,
    rotation: Option<TransformSpec>,
    dress: Dress,
    lines: RunLines<Id>,
    glyph_origin: (f64, f64),
    // Keep the size until paint. Translating a rounded far edge can give
    // a different result from adding the width at the new origin.
    bounds: Fragment,
    font_instance: FontInstanceKey,
    font_size: f32,
    color: ColorF,
    overflow: Option<OverflowText<Id>>,
    glyphs: Vec<GlyphInstance>,
}

#[derive(Clone, Debug)]
struct RetainedTextCluster<Id> {
    source: Id,
    range: Range<usize>,
    fragment: Fragment,
    area: Fragment,
    rtl: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpanKind<Id> {
    Text,
    Generated(Option<buckram::PseudoElement>),
    Break(Id),
    Opportunity(Id),
}

#[derive(Clone)]
struct SourceSpan<Id> {
    first_letter: bool,
    kind: SpanKind<Id>,
    source: Option<Id>,
    owners: Vec<Id>,
    style: ComputedValues,
    range: Range<usize>,
}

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

fn append_outside_marker<Id>(
    text: &mut String,
    spans: &mut Vec<SourceSpan<Id>>,
    style: &ComputedValues,
    marker: &str,
) {
    if style.direction == Direction::Rtl {
        text.push('\u{2067}');
        text.push_str(marker);
        text.push('\u{2069}');
    } else {
        text.push_str(marker);
    }
    spans.push(SourceSpan {
        first_letter: false,
        kind: SpanKind::Text,
        source: None,
        owners: Vec::new(),
        style: style.clone(),
        range: 0..text.len(),
    });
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
    let isolate = matches!(style.list_style_type, ListStyleType::Style(_))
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
            kind: SpanKind::Text,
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
        kind: SpanKind::Text,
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

struct Shaped<Id> {
    items: Vec<ShapedItem<Id>>,
    lines: Vec<(f32, f32)>,
    overflow_lines: Vec<PaintLine>,
    baselines: Option<(f32, f32)>,
    positioned_anchors: Vec<(Id, Fragment)>,
    right: f32,
    content_inline_extent: f32,
    first_line_extent: Option<f32>,
}

impl<Id> Default for Shaped<Id> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            lines: Vec::new(),
            overflow_lines: Vec::new(),
            baselines: None,
            positioned_anchors: Vec::new(),
            right: 0.0,
            content_inline_extent: 0.0,
            first_line_extent: None,
        }
    }
}

enum ShapedItem<Id> {
    Text(ShapedRun<Id>),
    Box(ShapedBox<Id>),
}

impl<Id> ShapedItem<Id> {
    fn line_top(&self) -> f32 {
        match self {
            Self::Text(run) => run.line_y,
            Self::Box(shown) => shown.line_y,
        }
    }
}

struct ShapedBox<Id> {
    source: Id,
    kind: BoxKind,
    line_y: f32,
    fragment: Fragment,
    line_fragment: Fragment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BoxKind {
    Inline,
    Atomic,
    Break,
}

struct ShapedRun<Id> {
    made_up: MadeUp,
    source: Option<Id>,
    kind: SpanKind<Id>,
    owners: Vec<Id>,
    line_y: f32,
    fragment: Fragment,
    line_fragment: Fragment,
    font_instance: FontInstanceKey,
    font_size: f32,
    color: ColorF,
    dress: Dress,
    lines: RunLines<Id>,
    glyphs: Vec<GlyphInstance>,
    overflow_ink: Vec<ClusterInk>,
    clusters: Vec<ShapedCluster<Id>>,
    upright: bool,
}

#[derive(Clone)]
struct ShapedCluster<Id> {
    source: Id,
    range: Range<usize>,
    fragment: Fragment,
    rtl: bool,
}

impl<Id> ShapedCluster<Id> {
    fn retained<Node>(
        &self,
        source: Node,
        run: &ShapedRun<Id>,
        place: impl Fn(Fragment) -> Fragment,
    ) -> RetainedTextCluster<Node> {
        RetainedTextCluster {
            source,
            range: self.range.clone(),
            fragment: place(self.fragment),
            area: place(Fragment {
                y: run.fragment.y,
                height: run.fragment.height,
                ..self.fragment
            }),
            rtl: self.rtl,
        }
    }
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

fn moved_glyphs(mut run: TextRunItem, origin: (f64, f64)) -> TextRunItem {
    for glyph in &mut run.glyphs {
        glyph.point.x = (f64::from(glyph.point.x) + origin.0) as f32;
        glyph.point.y = (f64::from(glyph.point.y) + origin.1) as f32;
    }
    run
}

fn is_inline<D>(dom: &D, styles: &StylePlane<D::NodeId>, id: D::NodeId) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    match dom.kind(id) {
        NodeKind::Text | NodeKind::CdataSection => true,
        NodeKind::Element => styles.get(id).is_some_and(|style| {
            (style.display.is_inline_level() && !style.display.is_table())
                && !matches!(style.position, Position::Absolute | Position::Fixed)
                && !(style.display.is_inline_flow()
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

fn break_character<D>(dom: &D, id: D::NodeId) -> Option<char>
where
    D: LayoutDom,
{
    let name = dom.element_name(id)?;
    let name = name.local.as_str();
    if name.eq_ignore_ascii_case("br") {
        Some('\n')
    } else {
        name.eq_ignore_ascii_case("wbr").then_some('\u{200b}')
    }
}

fn push_break<Id: Copy>(
    text: &mut String,
    spans: &mut Vec<SourceSpan<Id>>,
    source: Id,
    owners: &[Id],
    style: &ComputedValues,
    character: char,
) {
    let start = text.len();
    text.push(character);
    spans.push(SourceSpan {
        first_letter: false,
        kind: if character == '\n' {
            SpanKind::Break(source)
        } else {
            SpanKind::Opportunity(source)
        },
        source: None,
        owners: owners.to_vec(),
        style: style.clone(),
        range: start..text.len(),
    });
}

fn descendant_text<D: LayoutDom>(dom: &D, node: D::NodeId) -> String {
    fn append<D: LayoutDom>(dom: &D, node: D::NodeId, out: &mut String) {
        if dom.kind(node).is_text() {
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

struct InlineCollector<'a, D, F>
where
    D: LayoutDom,
    F: FragmentLookup<D::NodeId>,
{
    dom: &'a D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &'a F,
    already_prepared: &'a HashSet<D::NodeId>,
    owners: Vec<D::NodeId>,
    text: &'a mut String,
    spans: &'a mut Vec<SourceSpan<D::NodeId>>,
    inline_boxes: &'a mut Vec<InlineAtom<D::NodeId>>,
    inline_styles: &'a mut HashMap<D::NodeId, ComputedValues>,
    percentage_basis: f32,
    atomics: usize,
    last_box: Option<usize>,
}

impl<D, F> InlineCollector<'_, D, F>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    F: FragmentLookup<D::NodeId>,
{
    fn collect(&mut self, id: D::NodeId, inherited: &ComputedValues) {
        match self.dom.kind(id) {
            NodeKind::Text | NodeKind::CdataSection => {
                if self.already_prepared.contains(&id) {
                    return;
                }
                let start = self.text.len();
                let before = content_before(self.text, self.spans, self.last_box);
                let source = self.dom.text(id).unwrap_or("");
                append_inline_text(self.text, source, inherited, before);
                if self.text.len() == start {
                    return;
                }
                self.spans.push(SourceSpan {
                    first_letter: false,
                    kind: SpanKind::Text,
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
                if let Some(character) = break_character(self.dom, id) {
                    push_break(self.text, self.spans, id, &self.owners, &style, character);
                    return;
                }
                if is_replaced_element(self.dom, id)
                    || (style.display.is_atomic_inline() && !style.display.is_table())
                {
                    self.push_line_box(id, &style);
                    return;
                }
                let owners = self.owners.clone();
                let start = self.text.len();
                self.push_edges(id, &owners, &style, true);
                let first = self.inline_boxes.len();
                self.owners.push(id);
                for child in self.dom.flat_children(id) {
                    if is_inline(self.dom, self.styles, child) {
                        self.collect(child, &style);
                    }
                }
                self.owners.pop();
                if self.text.len() == start && self.inline_boxes.len() == first {
                    let empty = InlineAtom::empty(id, &owners, start, &style);
                    self.inline_boxes.push(empty);
                }
                self.push_edges(id, &owners, &style, false);
                self.inline_styles.insert(id, style);
            },
            _ => {},
        }
    }

    fn push_line_box(&mut self, id: D::NodeId, style: &ComputedValues) {
        let Some(fragment) = self.fragments.atomic_rect(id).copied() else {
            return;
        };
        let index = self.text.len();
        self.inline_boxes.push(InlineAtom::atomic(
            id,
            &self.owners,
            index,
            self.atomics,
            style,
            AtomicSize {
                fragment,
                baseline: None,
                mode: livery::values::WritingMode::HorizontalTb,
                central_baseline: false,
            },
            self.percentage_basis,
        ));
        self.atomics += 1;
        self.last_box = Some(index);
    }

    fn push_edges(
        &mut self,
        id: D::NodeId,
        owners: &[D::NodeId],
        style: &ComputedValues,
        opening: bool,
    ) {
        self.inline_boxes.extend(InlineAtom::edges(
            id,
            owners,
            self.text.len(),
            style,
            atoms::EdgeSide {
                opening,
                is_cloned: false,
            },
            self.percentage_basis,
        ));
    }
}

#[derive(Clone, Copy)]
struct InlineDecorationEdges {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

fn inline_axis_margin(style: &ComputedValues, left: bool, percentage_basis: f32) -> f32 {
    let margins = [
        style.margin_top,
        style.margin_right,
        style.margin_bottom,
        style.margin_left,
    ];
    let margin = margins[line_relative_sides(style.writing_mode)[usize::from(!left)]];
    inline_margin_px(
        margin,
        super::paint::used_font_size(style),
        percentage_basis,
    )
}

fn inline_axis_decoration(style: &ComputedValues, edges: InlineDecorationEdges, left: bool) -> f32 {
    let sides = [edges.top, edges.right, edges.bottom, edges.left];
    sides[line_relative_sides(style.writing_mode)[usize::from(!left)]]
}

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

fn used_line_height(style: &ComputedValues, metrics: FontBoxMetrics) -> f32 {
    match style.line_height {
        CssLineHeight::Normal => {
            normal_line_height(metrics.ascent, metrics.descent, metrics.line_gap)
        },
        _ => super::layout::line_height_px(&style.line_height, super::paint::used_font_size(style)),
    }
}

fn normal_line_height(ascent: f32, descent: f32, line_gap: f32) -> f32 {
    ascent.round() + descent.round() + line_gap.round()
}

fn leading_extent(ascent: f32, descent: f32, line_height: f32) -> (f32, f32) {
    let (ascent, descent) = (ascent.round(), descent.round());
    let leading = line_height - (ascent + descent);
    let above = (leading * 0.5).floor();
    (ascent + above, descent + leading - above)
}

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

fn line_height_quirk(mode: QuirksMode, root: &ComputedValues) -> bool {
    mode != QuirksMode::NoQuirks && !root.display.is_list_item()
}

fn spacing_px(spacing: Spacing, font_size: f32) -> Option<f32> {
    match spacing {
        Spacing::Normal => None,
        Spacing::Length(length) => Some(length.to_px(font_size, 16.0, font_size)),
    }
}

fn text_color(style: &ComputedValues) -> ColorF {
    let color = resolve_color(&style.color);
    if style.visibility == livery::values::Visibility::Visible {
        color
    } else {
        ColorF { a: 0.0, ..color }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_generic_font_shapes_without_system_and_invalid_replace_preserves_face() {
        let bytes = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf").to_vec();
        let mut system = TextSystem::new();
        system.worker.fonts = genet_fonts::FontSet::without_system_fonts();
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

    #[test]
    fn malformed_woff2_is_rejected_before_font_registration() {
        assert!(genet_fonts::normalized_font_bytes(b"wOF2not-a-font".to_vec()).is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn valid_woff2_is_decoded_to_sfnt_with_its_nko_glyph() {
        use read_fonts::TableProvider;

        let woff2 = include_bytes!("../tests/data/NotoSansNko-regular-webfont.woff2");
        assert!(woff2.starts_with(b"wOF2"));
        let sfnt =
            genet_fonts::normalized_font_bytes(woff2.to_vec()).expect("valid WOFF2 must sanitize");
        assert!(sfnt.starts_with(b"\0\x01\0\0"));
        let font = read_fonts::FontRef::new(&sfnt).expect("sanitized SFNT must parse");
        let glyph = font
            .cmap()
            .expect("NKo font must have a character map")
            .map_codepoint(0x07cau32)
            .expect("NKo letter A must retain its glyph");
        assert_ne!(glyph.to_u32(), 0);
        assert!(glyph.to_u32() < u32::from(font.maxp().unwrap().num_glyphs()));
        assert_eq!(genet_fonts::normalized_font_bytes(sfnt.clone()), Some(sfnt));
    }

    #[cfg(target_arch = "wasm32")]
    #[test]
    fn wasm_rejects_woff2_without_native_sanitizer() {
        assert!(genet_fonts::normalized_font_bytes(b"wOF2opaque".to_vec()).is_none());
    }

    #[test]
    fn sfnt_font_bytes_keep_their_existing_identity() {
        let bytes = b"\0\x01\0\0existing-sfnt".to_vec();
        assert_eq!(
            genet_fonts::normalized_font_bytes(bytes.clone()),
            Some(bytes)
        );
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
}
