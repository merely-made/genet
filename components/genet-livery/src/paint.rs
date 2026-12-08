// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Paint-list emission for Livery's bounded structural lane.

use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
    ops::{Deref, DerefMut},
};

use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};
use livery::{
    ComputedValues,
    values::{
        BackfaceVisibility, BackgroundAttachment, BackgroundBox, BackgroundImage, BackgroundSize,
        BackgroundSizeComponent, BorderCollapse, BorderStyle as CssBorderStyle,
        BoxShadow as CssBoxShadow, ComputedColor, Display, EmptyCells, Filter, FilterFunction,
        FontSize, Length, LengthPercentage, LengthUnit, Matrix3D, Overflow as CssOverflow,
        Position, Radius, RepeatStyle, Visibility,
    },
};
use paint_list_api::{
    AlphaType, BorderDetails, BorderItem, BorderRadius, BorderSide, BorderStyle, BoxShadowClipMode,
    ClipKind, ClipSpec, ColorF, CommonPlacement, DashPattern, DeviceIntSize, EngineId, ExtendMode,
    ExternalTextureItem, FilterOp, FontResource, GradientStop, IdNamespace, ImageItem, ImageKey,
    ImageRendering, ImageResource, LayerSpec, LayoutPoint, LayoutRect, LayoutSideOffsets,
    LayoutSize, LayoutTransform, LayoutVector2D, LinearGradientItem, LinearGradientPayload,
    NormalBorder, PaintCmd, PaintList, PathCommand, PathData, RectItem, ShadowItem, StrokeCap,
    StrokeItem, StrokeJoin, TextOptions, TextRunItem, TransformKind, TransformSpec,
};
use serde::{Deserialize, Serialize};

use crate::{
    LiveryLayout, StylePlane,
    box_tree::is_replaced_element,
    layout::{
        Fragment, TablePaintModel, border_width_px, length_percentage_px, order_modified_children,
        z_index_stacking_level,
    },
    text::{NativeOverlayText, TextFrame, TextSystem},
    transform_context::TransformContextFacts,
};
use buckram::{
    AnonymousBoxKind, BoxId, BoxOrigin, DisplayInside, DisplayOutside, FragmentId,
    GridEdgeOrientation, PhysicalSize, TableBorderStyle, TableFragmentRole,
};

mod backdrop;
mod legacy_clip;
mod nested_scroll;
mod retained_text;
use backdrop::{BackdropPaint, is_backdrop_blur};
pub use nested_scroll::NestedScrollSlot;
use retained_text::CommandStorage;
pub use retained_text::{RetainedPaintWork, RetainedTextPaint, RetainedTextPaintEdit};

/// Genet paint output produced by the Livery CSS/layout path.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LiveryPaintList {
    viewport: DeviceIntSize,
    generation: u64,
    commands: CommandStorage,
    #[serde(skip)]
    walked_nodes: usize,
    #[serde(skip)]
    queried_images: bool,
    /// The first command fills the CSS canvas, rather than a document box.
    /// Keep that colour in the viewport during document scroll. General
    /// placement and page zoom still transform the whole surface.
    #[serde(skip)]
    has_canvas_color: bool,
    #[serde(skip)]
    pub(crate) nested_scroll_slot: Option<NestedScrollSlot>,
    fonts: std::sync::Arc<Vec<FontResource>>,
    images: Vec<ImageResource>,
    #[serde(skip)]
    host_leaf_slots: Vec<HostLeafSlot>,
    #[serde(skip)]
    frame_slots: Vec<FrameSlot>,
    #[serde(skip)]
    text_paint_slots: Vec<TextPaintSlot>,
    #[serde(skip)]
    next_slot_order: u64,
    /// T1's named lowering gaps. The renderer is affine, so a perspective
    /// divide is reported here and approximated, never silently dropped.
    #[serde(skip)]
    transform_gaps: Vec<TransformGap>,
}

/// A transform this lane lowered with a stated loss of meaning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformGap {
    pub kind: TransformGapKind,
    /// The border box of the element whose transform could not be expressed.
    pub border_rect: LayoutRect,
    /// The offending fourth-row cells, in `matrix3d()` naming: m14, m24, m34.
    pub projection: [f32; 3],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransformGapKind {
    /// The accumulated matrix has a perspective divide. Vello reads the planar
    /// six cells, so the orthographic projection of the same matrix is used.
    PerspectiveDivide,
}

impl TransformGap {
    /// The single-line diagnostic a host prints for this gap.
    pub fn message(&self) -> String {
        match self.kind {
            TransformGapKind::PerspectiveDivide => format!(
                "css-transforms gap: perspective divide (m14 {}, m24 {}, m34 {}) on the box at                  ({}, {}) {}x{} is not affine; the orthographic projection was painted instead",
                self.projection[0],
                self.projection[1],
                self.projection[2],
                self.border_rect.min.x,
                self.border_rect.min.y,
                self.border_rect.width(),
                self.border_rect.height(),
            ),
        }
    }
}

/// A child browsing context's place in the parent document's paint order.
///
/// Recorded while the parent's clips, transforms and stacking context are
/// still live, exactly as [`HostLeafSlot`] is, so a spliced child scene is
/// clipped by the parent's `overflow` and travels under the parent's
/// transforms without either side rewriting a primitive.
///
/// It is a separate list from [`HostLeafSlot`] rather than another
/// `custom-leaf` key because the two key spaces are unrelated: a custom leaf's
/// key is an author attribute, and a frame's is the DOM node's `opaque_id`.
/// Sharing one `u64` space would let a page collide with a frame by writing an
/// integer into an attribute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSlot {
    /// `LayoutDom::opaque_id` of the `<iframe>` element.
    pub owner_node: u64,
    /// The element's content box, in the parent document's coordinates. This
    /// is the child's viewport: its origin is where the child's `(0, 0)` goes
    /// and its size is what the child lays out at.
    pub content_rect: LayoutRect,
    command_index: usize,
    order: u64,
}

/// A custom leaf's content position in the CSS paint order.
///
/// Livery records this while the DOM paint stack is live. The retained host
/// later replaces the slot with its command stream or fragment, so CSS clips,
/// transforms, and stacking contexts apply to host-painted content too.
#[derive(Clone, Copy, Debug)]
struct HostLeafSlot {
    key: u64,
    command_index: usize,
    content_rect: LayoutRect,
    order: u64,
}

/// The two paint phases available inside an element's CSS paint context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextPaintPhase {
    /// Host paint after the element's own decoration and before normal content.
    BeforeContent,
    /// Host paint after normal content and before positioned foreground items.
    /// It remains inside the element's clip, scroll, transform and layer scopes.
    AfterContent,
}

#[derive(Clone, Copy, Debug)]
struct TextPaintSlot {
    owner_node: u64,
    phase: TextPaintPhase,
    command_index: usize,
    order: u64,
}

impl LiveryPaintList {
    pub fn new(viewport: DeviceIntSize, generation: u64) -> Self {
        Self::empty(viewport, generation)
    }

    /// The named transform-lowering gaps this paint list carries.
    pub fn transform_gaps(&self) -> &[TransformGap] {
        &self.transform_gaps
    }

    /// Append a viewport-level inspection overlay after document content.
    ///
    /// Field selection and carets use [`Self::splice_text_paint_slots`] so they
    /// retain the field's CSS clipping, transforms, scroll and paint order.
    pub fn push_overlay_rect(&mut self, rect: LayoutRect, color: ColorF) {
        self.commands.edit().push(PaintCmd::DrawRect(RectItem {
            placement: CommonPlacement::new(rect),
            color,
        }));
    }

    /// Append a bounded host-owned validation notice after document paint.
    /// Text is shaped by this Livery session's retained font system and has no
    /// DOM source, selector state, hit target, or text-selection owner.
    pub fn push_native_text_overlay(
        &mut self,
        text_system: &mut TextSystem,
        text: &str,
    ) -> Option<LayoutRect> {
        const SIDE_MARGIN: f32 = 16.0;
        const HORIZONTAL_PADDING: f32 = 12.0;
        const VERTICAL_PADDING: f32 = 9.0;
        const MAX_LINES: usize = 8;
        let viewport_width = self.viewport.width.max(1) as f32;
        let viewport_height = self.viewport.height.max(1) as f32;
        let side_margin = SIDE_MARGIN.min(viewport_width * 0.1);
        let max_box_width = viewport_width - side_margin * 2.0;
        let horizontal_padding = HORIZONTAL_PADDING.min(max_box_width * 0.2);
        let max_text_width = (max_box_width - horizontal_padding * 2.0).max(1.0);
        let shaped: NativeOverlayText = text_system.shape_native_overlay(text, max_text_width)?;

        let mut line_y = Vec::new();
        for run in &shaped.runs {
            if !line_y.iter().any(|y: &f32| (*y - run.line_y).abs() < 0.25) {
                line_y.push(run.line_y);
            }
        }
        let line_height = shaped.bounds.height() / line_y.len().max(1) as f32;
        let side_margin_y = SIDE_MARGIN.min(viewport_height * 0.1);
        let vertical_padding = VERTICAL_PADDING.min(viewport_height * 0.1);
        let height_lines = ((viewport_height - side_margin_y * 2.0 - vertical_padding * 2.0)
            / line_height.max(1.0))
        .floor()
        .max(0.0) as usize;
        if height_lines == 0 {
            return None;
        }
        let keep_lines = MAX_LINES.min(height_lines);
        line_y.truncate(keep_lines);
        let visible = |run: &&crate::text::NativeOverlayTextRun| {
            line_y.iter().any(|y| (*y - run.line_y).abs() < 0.25)
        };
        let runs: Vec<_> = shaped.runs.iter().filter(visible).collect();
        let mut text_bounds: Option<LayoutRect> = None;
        for run in &runs {
            text_bounds = Some(match text_bounds {
                Some(current) => current.union(&run.fragment),
                None => run.fragment,
            });
        }
        let text_bounds = text_bounds?;
        let width = (text_bounds.width() + horizontal_padding * 2.0)
            .max(120.0_f32.min(max_box_width))
            .min(max_box_width);
        let height = text_bounds.height() + vertical_padding * 2.0;
        let bounds = LayoutRect::new(
            LayoutPoint::new(
                ((viewport_width - width) * 0.5).max(side_margin),
                (viewport_height - height - side_margin_y).max(side_margin_y),
            ),
            LayoutPoint::new(
                ((viewport_width - width) * 0.5).max(side_margin) + width,
                (viewport_height - height - side_margin_y).max(side_margin_y) + height,
            ),
        );
        self.push_overlay_rect(bounds, ColorF::new(0.12, 0.12, 0.12, 0.96));
        self.commands.edit().push(PaintCmd::PushClip(ClipSpec {
            kind: ClipKind::Rect(bounds),
        }));
        let dx = bounds.min.x + horizontal_padding - text_bounds.min.x;
        let dy = bounds.min.y + vertical_padding - text_bounds.min.y;
        for run in runs {
            if !self.fonts.iter().any(|font| font.key == run.font.key) {
                std::sync::Arc::make_mut(&mut self.fonts).push(run.font.clone());
            }
            let mut glyphs = run.glyphs.clone();
            for glyph in &mut glyphs {
                glyph.point.x += dx;
                glyph.point.y += dy;
            }
            let run_bounds = LayoutRect::new(
                LayoutPoint::new(run.fragment.min.x + dx, run.fragment.min.y + dy),
                LayoutPoint::new(run.fragment.max.x + dx, run.fragment.max.y + dy),
            );
            self.commands.edit().push(PaintCmd::DrawText(TextRunItem {
                placement: CommonPlacement::new(run_bounds),
                font_instance: run.font_instance,
                font_size: run.font_size,
                color: run.color,
                glyphs,
                options: TextOptions::default(),
            }));
        }
        self.commands.edit().push(PaintCmd::PopClip);
        Some(bounds)
    }

    /// Fill custom-leaf paint slots recorded during the CSS paint walk.
    ///
    /// A leaf's commands are inserted while its ancestors' clips, transforms,
    /// and stacking context remain active. `fragment` takes precedence because
    /// a renderer-owned lowering is the retained form of that same leaf.
    pub fn splice_host_leaf_slots<F, G>(&mut self, mut commands: F, mut fragment: G)
    where
        F: FnMut(u64) -> Option<Vec<PaintCmd>>,
        G: FnMut(u64) -> Option<u64>,
    {
        let slots = std::mem::take(&mut self.host_leaf_slots);
        let mut inserted = 0usize;
        for slot in slots {
            let replacement = if let Some(id) = fragment(slot.key) {
                vec![PaintCmd::PlaceRetainedFragment(
                    paint_list_api::RetainedFragmentRef {
                        id,
                        origin: slot.content_rect.min,
                    },
                )]
            } else if let Some(items) = commands(slot.key) {
                if items.is_empty() {
                    continue;
                }
                let mut replacement = Vec::with_capacity(items.len() + 2);
                replacement.push(PaintCmd::PushTransform(TransformSpec {
                    origin: slot.content_rect.min,
                    transform: LayoutTransform::identity(),
                    kind: TransformKind::Standard,
                }));
                replacement.extend(items);
                replacement.push(PaintCmd::PopTransform);
                replacement
            } else {
                continue;
            };
            let index = slot.command_index + inserted;
            inserted += replacement.len();
            let added = replacement.len();
            self.commands.edit().splice(index..index, replacement);
            self.shift_slots_after(index, added, Some(slot.order));
        }
    }

    /// Insert selection and caret commands in an element's CSS paint context.
    ///
    /// The caller supplies rectangles in unscrolled document layout coordinates.
    /// The recorded slots inherit the element's ancestor transforms, clips,
    /// scroll and stacking order; callers must not subtract viewport scroll.
    /// `owner_node` is [`LayoutDom::opaque_id`] of the field element.
    pub fn splice_text_paint_slots<F>(&mut self, mut commands: F)
    where
        F: FnMut(u64, TextPaintPhase) -> Option<Vec<PaintCmd>>,
    {
        let slots = std::mem::take(&mut self.text_paint_slots);
        let mut inserted = 0usize;
        for slot in slots {
            let Some(replacement) = commands(slot.owner_node, slot.phase) else {
                continue;
            };
            if replacement.is_empty() {
                continue;
            }
            let index = slot.command_index + inserted;
            inserted += replacement.len();
            let added = replacement.len();
            self.commands.edit().splice(index..index, replacement);
            self.shift_slots_after(index, added, Some(slot.order));
        }
    }

    /// Every child browsing context this frame painted, in paint order.
    ///
    /// A caller reads this *after* the parent frame is laid out and before it
    /// calls [`Self::splice_frame_slots`]: the child's viewport is the
    /// parent's used content box, so the parent must be laid out first.
    pub fn frame_slots(&self) -> &[FrameSlot] {
        &self.frame_slots
    }

    /// Take a child browsing context's commands into this list's resource
    /// tables, returning them with every resource key rewritten to this
    /// list's.
    ///
    /// The two resource kinds behave differently and both had to be checked:
    ///
    /// - **Font keys are content-hashed** (`text::content_key`), so the same
    ///   face has the same key in every list. Merging is a dedupe by key, and
    ///   a face the parent already uses costs nothing.
    /// - **Image keys are per-list ordinals** (`image_key_for` allocates
    ///   `images.len() + 1`), so the child's key 1 and the parent's key 1 are
    ///   different pictures. Every child image is re-keyed here, and every
    ///   command that names one is rewritten. Splicing without this does not
    ///   fail loudly: it draws the *parent's* image inside the frame.
    pub fn absorb_frame_commands(&mut self, child: &LiveryPaintList) -> Vec<PaintCmd> {
        for font in child.fonts.iter() {
            if !self.fonts.iter().any(|existing| existing.key == font.key) {
                std::sync::Arc::make_mut(&mut self.fonts).push(font.clone());
            }
        }
        let mut remap = HashMap::new();
        for image in &child.images {
            let key = ImageKey::new(IdNamespace(0), self.images.len() as u32 + 1);
            self.images.push(ImageResource {
                key,
                width: image.width,
                height: image.height,
                data: image.data.clone(),
            });
            remap.insert(image.key, key);
        }
        let mut commands = child.commands.to_vec();
        if !remap.is_empty() {
            for command in &mut commands {
                rewrite_image_keys(command, &remap);
            }
        }
        commands
    }

    /// Fill child-browsing-context slots with each child's own paint commands.
    ///
    /// The child's commands are in *its* document coordinates, so they are
    /// wrapped in a clip to the content box and a translation to its origin.
    /// The clip is what makes the child a viewport rather than a hole: a child
    /// document taller than the frame is cut off at the frame's edge, and its
    /// own scroll offset is a translation the child's paint list already
    /// carries.
    pub fn splice_frame_slots<F>(&mut self, mut child: F)
    where
        F: FnMut(u64) -> Option<Vec<PaintCmd>>,
    {
        let slots = std::mem::take(&mut self.frame_slots);
        let mut inserted = 0usize;
        for slot in slots {
            let Some(commands) = child(slot.owner_node) else {
                continue;
            };
            if commands.is_empty() || slot.content_rect.is_empty() {
                continue;
            }
            let mut replacement = Vec::with_capacity(commands.len() + 4);
            replacement.push(PaintCmd::PushClip(ClipSpec {
                kind: ClipKind::Rect(slot.content_rect),
            }));
            replacement.push(PaintCmd::PushTransform(TransformSpec {
                origin: slot.content_rect.min,
                transform: LayoutTransform::identity(),
                kind: TransformKind::Standard,
            }));
            // A flattened child cannot sample its own document backdrop
            // independently of the parent and its preceding paint.
            replacement.extend(commands.into_iter().filter(|cmd| !is_backdrop_blur(cmd)));
            replacement.push(PaintCmd::PopTransform);
            replacement.push(PaintCmd::PopClip);
            let index = slot.command_index + inserted;
            inserted += replacement.len();
            let added = replacement.len();
            self.commands.edit().splice(index..index, replacement);
            self.shift_slots_after(index, added, Some(slot.order));
        }
    }

    /// Shift recorded slot positions after a command insertion at `index`.
    ///
    /// Every recorded position is an index into `commands`, so any insertion
    /// before it invalidates it. The three splice methods and the two whole-list
    /// wrappers ([`Self::translated`], [`Self::scaled_to`]) are the only
    /// insertions that can happen while a slot is still outstanding.
    fn shift_slots_after(&mut self, index: usize, by: usize, inserted_after: Option<u64>) {
        let should_shift = |slot_index: usize, order: u64| {
            slot_index > index
                || (slot_index == index && inserted_after.is_none_or(|anchor| order > anchor))
        };
        for slot in &mut self.frame_slots {
            if should_shift(slot.command_index, slot.order) {
                slot.command_index += by;
            }
        }
        for slot in &mut self.host_leaf_slots {
            if should_shift(slot.command_index, slot.order) {
                slot.command_index += by;
            }
        }
        for slot in &mut self.text_paint_slots {
            if should_shift(slot.command_index, slot.order) {
                slot.command_index += by;
            }
        }
    }

    /// Splice host-painted commands at a retained document position.
    ///
    /// Custom widget interiors are host content rather than CSS paint. Their
    /// command stream stays local to the leaf and is translated as one stack
    /// frame so neither the host nor Livery rewrites individual primitives.
    pub fn push_host_commands_at(&mut self, origin: LayoutPoint, commands: &[PaintCmd]) {
        if commands.is_empty() {
            return;
        }
        self.commands
            .edit()
            .push(PaintCmd::PushTransform(TransformSpec {
                origin,
                transform: LayoutTransform::identity(),
                kind: TransformKind::Standard,
            }));
        self.commands.edit().extend_from_slice(commands);
        self.commands.edit().push(PaintCmd::PopTransform);
    }

    /// Place one renderer-retained host fragment at a document position.
    pub fn push_host_fragment_at(&mut self, origin: LayoutPoint, id: u64) {
        self.commands.edit().push(PaintCmd::PlaceRetainedFragment(
            paint_list_api::RetainedFragmentRef { id, origin },
        ));
    }

    fn empty(viewport: DeviceIntSize, generation: u64) -> Self {
        Self {
            viewport,
            generation,
            commands: CommandStorage::default(),
            walked_nodes: 0,
            queried_images: false,
            has_canvas_color: false,
            nested_scroll_slot: None,
            fonts: Default::default(),
            images: Vec::new(),
            host_leaf_slots: Vec::new(),
            frame_slots: Vec::new(),
            text_paint_slots: Vec::new(),
            next_slot_order: 0,
            transform_gaps: Vec::new(),
        }
    }

    fn image_size(&self, key: ImageKey) -> Option<(f32, f32)> {
        self.images
            .iter()
            .find(|image| image.key == key)
            .map(|image| (image.width as f32, image.height as f32))
    }

    /// Fill a canvas the document left transparent. The fill becomes the
    /// canvas colour command, so it stays in the viewport during scroll.
    pub(crate) fn fill_transparent_canvas(&mut self, color: livery::values::Color) {
        let color = resolve_color(&ComputedColor::Absolute(color));
        if self.has_canvas_color || color.a <= 0.0 {
            return;
        }
        let canvas = LayoutRect::new(
            LayoutPoint::new(0.0, 0.0),
            LayoutPoint::new(
                self.viewport.width.max(0) as f32,
                self.viewport.height.max(0) as f32,
            ),
        );
        self.commands.edit().insert(
            0,
            PaintCmd::DrawRect(RectItem {
                placement: CommonPlacement::new(canvas),
                color,
            }),
        );
        self.shift_slots_after(0, 1, None);
        if let Some(slot) = &mut self.nested_scroll_slot {
            slot.shift_for_canvas();
        }
        self.has_canvas_color = true;
    }

    /// Whether the first command is a viewport-local canvas fill.
    pub fn has_canvas_color(&self) -> bool {
        self.has_canvas_color
    }

    /// Scroll the canonical document paint without moving its canvas colour.
    /// The cached list remains unmodified; ordinary element backgrounds and
    /// the retained frame/text/host slots stay inside the scroll transform.
    pub fn scrolled(self, x: f32, y: f32) -> Self {
        let start = usize::from(self.has_canvas_color);
        self.translated_from(start, x, y)
    }

    /// Place the complete surface, including its canvas, at another origin.
    pub fn translated(self, x: f32, y: f32) -> Self {
        self.translated_from(0, x, y)
    }

    fn translated_from(mut self, start: usize, x: f32, y: f32) -> Self {
        if x == 0.0 && y == 0.0 {
            return self;
        }
        self.omit_backdrop_blur();
        let transform = TransformSpec {
            origin: LayoutPoint::new(0.0, 0.0),
            transform: LayoutTransform::translation(x, y, 0.0),
            kind: TransformKind::Standard,
        };
        self.commands
            .edit()
            .insert(start, PaintCmd::PushTransform(transform));
        self.commands.edit().push(PaintCmd::PopTransform);
        self.shift_slots_after(start, 1, None);
        self
    }

    /// Scale an already-emitted frame out of the CSS viewport it was laid out
    /// at and into the larger presentation viewport the host asked for.
    ///
    /// This is the render half of user-agent page zoom: layout ran at
    /// `width / factor` by `height / factor`, so every painted primitive —
    /// including document scroll already applied by [`Self::scrolled`] —
    /// is composed under one root scale rather than rewritten. The presentation
    /// size is taken rather than derived so the frame keeps the host's exact
    /// pixel size across the rounding that CSS division introduced.
    pub fn scaled_to(mut self, factor: f32, width: u32, height: u32) -> Self {
        self.viewport = DeviceIntSize::new(width as i32, height as i32);
        if factor == 1.0 {
            return self;
        }
        self.omit_backdrop_blur();
        let transform = TransformSpec {
            origin: LayoutPoint::new(0.0, 0.0),
            transform: LayoutTransform::scale(factor, factor, 1.0),
            kind: TransformKind::Standard,
        };
        self.commands
            .edit()
            .insert(0, PaintCmd::PushTransform(transform));
        self.commands.edit().push(PaintCmd::PopTransform);
        self.shift_slots_after(0, 1, None);
        self
    }

    // The current rectangle pass reads the untransformed, top-level prefix.
    // Removing its one paint atom keeps all subsequent document content and
    // outstanding splice slots valid under a host or viewport transform.
    fn omit_backdrop_blur(&mut self) {
        let Some(index) = self.commands.iter().position(is_backdrop_blur) else {
            return;
        };
        self.commands.edit().remove(index);
        for i in self
            .frame_slots
            .iter_mut()
            .map(|slot| &mut slot.command_index)
            .chain(
                self.host_leaf_slots
                    .iter_mut()
                    .map(|slot| &mut slot.command_index),
            )
            .chain(
                self.text_paint_slots
                    .iter_mut()
                    .map(|slot| &mut slot.command_index),
            )
        {
            if *i > index {
                *i -= 1;
            }
        }
    }
}

/// The source lookup is borrowed only while emitting. The finished list owns
/// shared decoded pixels, never a copy of the document's encoded byte ledger.
pub(crate) struct PaintBuilder<'a> {
    list: LiveryPaintList,
    image_keys: HashMap<String, ImageKey>,
    image_sources: &'a dyn crate::ImageSourceLookup,
    document_base_url: Option<&'a str>,
    backdrop: BackdropPaint,
}

impl Deref for PaintBuilder<'_> {
    type Target = LiveryPaintList;

    fn deref(&self) -> &Self::Target {
        &self.list
    }
}

impl DerefMut for PaintBuilder<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.list
    }
}

impl PaintBuilder<'_> {
    fn image_key_for(&mut self, url: &str) -> Option<ImageKey> {
        if let Some(key) = self.image_keys.get(url) {
            return Some(*key);
        }
        self.queried_images = true;
        let image = self.image_sources.decoded(url)?;
        let key = ImageKey::new(IdNamespace(0), self.images.len() as u32 + 1);
        self.images.push(ImageResource {
            key,
            width: image.width,
            height: image.height,
            data: image.data,
        });
        self.image_keys.insert(url.to_owned(), key);
        Some(key)
    }

    /// What an `<img>` naming `authored` paints: a registered vector image,
    /// else its decoded raster.
    fn document_replaced_for(&mut self, authored: &str) -> Option<ReplacedSource> {
        let key = crate::image_resources::document_image_key(self.document_base_url, authored);
        self.queried_images = true;
        if let Some(vector) = self.image_sources.vector(&key) {
            return Some(ReplacedSource::Vector(vector));
        }
        self.image_key_for(&key).map(ReplacedSource::Raster)
    }

    /// What a CSS-declared image URL paints (no document base: computed CSS
    /// URLs already carry their sheet's): a registered vector image, else
    /// its decoded raster.
    pub(crate) fn replaced_for(&mut self, url: &str) -> Option<ReplacedSource> {
        self.queried_images = true;
        if let Some(vector) = self.image_sources.vector(url) {
            return Some(ReplacedSource::Vector(vector));
        }
        self.image_key_for(url).map(ReplacedSource::Raster)
    }

    /// Paint `source` filling `rect`.
    pub(crate) fn push_replaced(&mut self, source: &ReplacedSource, rect: LayoutRect) {
        match source {
            ReplacedSource::Vector(vector) => self.commands.edit().extend(vector.paint(rect)),
            ReplacedSource::Raster(image_key) => {
                self.commands.edit().push(PaintCmd::DrawImage(ImageItem {
                    placement: CommonPlacement::new(rect),
                    image_key: *image_key,
                    image_rendering: ImageRendering::Auto,
                    alpha_type: AlphaType::Alpha,
                    color: ColorF::WHITE,
                }))
            },
        }
    }
}

/// A replaced `<img>`'s content: the embedder's paths or decoded pixels.
pub(crate) enum ReplacedSource {
    Vector(std::sync::Arc<dyn crate::VectorImage>),
    Raster(ImageKey),
}

impl PaintList for LiveryPaintList {
    fn engine_id(&self) -> EngineId {
        EngineId::GENET
    }

    fn viewport(&self) -> DeviceIntSize {
        self.viewport
    }

    fn generation_id(&self) -> u64 {
        self.generation
    }

    fn commands(&self) -> &[PaintCmd] {
        &self.commands
    }

    fn fonts(&self) -> &[FontResource] {
        &self.fonts
    }

    fn images(&self) -> &[ImageResource] {
        &self.images
    }
}

/// One-shot convenience path. Retained sessions should use
/// [`emit_paint_list_with_text_system`] so font discovery, shaping scratch
/// space, and font resources survive between frames.
pub fn emit_paint_list<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    viewport: DeviceIntSize,
    generation: u64,
) -> LiveryPaintList
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    emit_paint_list_with_text_system(
        dom,
        styles,
        fragments,
        viewport,
        generation,
        &mut TextSystem::new(),
    )
}

/// Emit structural boxes and shared inline formatting through a retained text
/// system. `generation` is supplied by the document/session owner.
pub fn emit_paint_list_with_text_system<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    viewport: DeviceIntSize,
    generation: u64,
    text: &mut TextSystem,
) -> LiveryPaintList
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    emit_paint_list_with_text_system_scrolled(
        dom,
        styles,
        fragments,
        viewport,
        generation,
        text,
        &HashMap::new(),
    )
}

/// Emit a retained frame with per-element scroll offsets applied to descendant
/// paint. The public convenience path keeps this map empty; retained sessions
/// supply their wheel-owned offsets here.
pub(crate) fn emit_paint_list_with_text_system_scrolled<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    viewport: DeviceIntSize,
    generation: u64,
    text: &mut TextSystem,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
) -> LiveryPaintList
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    emit_paint_list_with_text_system_scrolled_with_images(
        dom,
        styles,
        fragments,
        viewport,
        generation,
        text,
        scroll_offsets,
        &HashMap::<String, Vec<u8>>::new(),
    )
}

#[allow(clippy::too_many_arguments)]
/// Emit a retained Livery frame with caller-owned shaped text, nested scroll
/// offsets, and image bytes. This is public for a live runtime that owns the
/// DOM outside `LiveryDocument`.
pub fn emit_paint_list_with_text_system_scrolled_with_images<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    viewport: DeviceIntSize,
    generation: u64,
    text: &mut TextSystem,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    image_sources: &dyn crate::ImageSourceLookup,
) -> LiveryPaintList
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    emit_paint_list_with_text_system_scrolled_with_images_and_external_textures(
        dom,
        styles,
        fragments,
        viewport,
        generation,
        text,
        scroll_offsets,
        image_sources,
        &HashMap::new(),
    )
}

/// Emit with a document base for replaced `<img>` sources.
#[allow(clippy::too_many_arguments)]
pub fn emit_paint_list_with_text_system_scrolled_with_images_and_document_base<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    viewport: DeviceIntSize,
    generation: u64,
    text: &mut TextSystem,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    image_sources: &dyn crate::ImageSourceLookup,
    document_base_url: Option<&str>,
) -> LiveryPaintList
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    emit_paint_list_with_text_system_scrolled_with_images_and_external_textures_with_document_base(
        dom,
        styles,
        fragments,
        viewport,
        generation,
        text,
        scroll_offsets,
        image_sources,
        &HashMap::new(),
        document_base_url,
    )
}

/// Emit a retained Livery frame and trusted WebGL canvas draws. The map is
/// supplied by the runtime owner, keyed by the canvas DOM node; authored DOM
/// attributes alone never authorize a compositor texture import.
#[allow(clippy::too_many_arguments)]
pub fn emit_paint_list_with_text_system_scrolled_with_images_and_external_textures<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    viewport: DeviceIntSize,
    generation: u64,
    text: &mut TextSystem,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    image_sources: &dyn crate::ImageSourceLookup,
    external_textures: &HashMap<D::NodeId, u64>,
) -> LiveryPaintList
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    emit_paint_list_with_text_system_scrolled_with_images_and_external_textures_with_document_base(
        dom,
        styles,
        fragments,
        viewport,
        generation,
        text,
        scroll_offsets,
        image_sources,
        external_textures,
        None,
    )
}

/// Emit with the document base used by `<img src>`. CSS backgrounds already
/// have source-resolved keys in their computed values.
#[allow(clippy::too_many_arguments)]
pub fn emit_paint_list_with_text_system_scrolled_with_images_and_external_textures_with_document_base<
    D,
>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    viewport: DeviceIntSize,
    generation: u64,
    text: &mut TextSystem,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    image_sources: &dyn crate::ImageSourceLookup,
    external_textures: &HashMap<D::NodeId, u64>,
    document_base_url: Option<&str>,
) -> LiveryPaintList
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    // C3: consumers receive a numeric view made with the exact retained
    // element scheme and host palette. Keep `styles` contextual for cascade
    // and CSSOM, but never let paint reach the old light-palette fallback.
    let styles = styles.with_used_colors();
    let mut list = PaintBuilder {
        list: LiveryPaintList::empty(viewport, generation),
        image_keys: HashMap::new(),
        image_sources,
        document_base_url,
        backdrop: BackdropPaint::default(),
    };
    let mut text_frame = fragments
        .text_frame()
        .cloned()
        .unwrap_or_else(|| text.begin_frame());
    let mut text_state = PaintText {
        system: text,
        frame: &mut text_frame,
    };
    let canvas_background_source = emit_canvas_background(dom, &styles, fragments, &mut list);
    emit_node(
        dom,
        &styles,
        fragments,
        dom.document(),
        None,
        &mut text_state,
        &mut list,
        scroll_offsets,
        canvas_background_source,
        external_textures,
    );
    list.fonts = text.fonts_for(&text_frame).into();
    list.list
}

struct PaintText<'a, Id> {
    system: &'a mut TextSystem,
    frame: &'a mut TextFrame<Id>,
}

#[allow(clippy::too_many_arguments)]
fn emit_node<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    inherited: Option<&ComputedValues>,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    canvas_background_source: Option<D::NodeId>,
    external_textures: &HashMap<D::NodeId, u64>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    // K4e4: `transform` and `opacity` anchor to `get`, the node's outermost
    // box. For a table element that is the wrapper, which carries both under
    // CSS Tables 3 section 3.6.1, so the layer and the coordinate space wrap
    // the captions along with the grid.
    // A box whose transformed normal faces away is not painted at all, so the
    // cull runs before any command is pushed for it.
    if culled_by_backface(dom, styles, fragments, id) {
        return;
    }
    let transform = styles
        .get(id)
        .filter(|style| style.display != Display::None && style.visibility == Visibility::Visible)
        .and_then(|style| {
            fragments.get(id).and_then(|fragment| {
                let parent = transform_parent(dom, styles, fragments, id);
                let context = transform_context_for_node(dom, styles, fragments, id)?;
                if let Some((_, unflattened)) = element_matrix(style, fragment, parent, context) {
                    record_transform_gap(&unflattened, fragment, list);
                }
                transform_spec(style, fragment, parent, context)
            })
        });
    if let Some(transform) = &transform {
        list.commands
            .edit()
            .push(PaintCmd::PushTransform(transform.clone()));
    }
    if let (Some(style), Some(fragment)) = (styles.get(id), fragments.get(id)) {
        list.backdrop.draw(&mut list.list, style, fragment);
    }
    let opacity = styles
        .get(id)
        .filter(|style| style.display != Display::None && style.visibility == Visibility::Visible)
        .map(|style| style.opacity.value())
        .filter(|opacity| *opacity < 1.0);
    let filters = styles
        .get(id)
        .filter(|style| style.display != Display::None && style.visibility == Visibility::Visible)
        .map(paint_filters)
        .unwrap_or_default();
    // The element's clip-path clips the filtered result, while overflow and
    // descendant clips remain in the filter input. Opacity composites last.
    let own_clip = styles
        .get(id)
        .filter(|style| style.display != Display::None && style.visibility == Visibility::Visible)
        .and_then(|style| {
            fragments
                .get(id)
                .filter(|fragment| paintable_fragment(fragment))
                .and_then(|fragment| legacy_clip::own_clip(style, fragment))
        });
    let has_filter = !filters.is_empty();
    let combined_layer = own_clip.is_none() && (opacity.is_some() || has_filter);
    if combined_layer {
        list.commands.edit().push(PaintCmd::PushLayer(LayerSpec {
            opacity: opacity.unwrap_or(1.0),
            filters,
            ..LayerSpec::default()
        }));
    } else {
        if let Some(opacity) = opacity {
            list.commands.edit().push(PaintCmd::PushLayer(LayerSpec {
                opacity,
                ..LayerSpec::default()
            }));
        }
        if let Some(clip) = &own_clip {
            list.commands.edit().push(PaintCmd::PushClip(clip.clone()));
        }
        if has_filter {
            list.commands.edit().push(PaintCmd::PushLayer(LayerSpec {
                filters,
                ..LayerSpec::default()
            }));
        }
    }
    let Some((inherited, clips_descendants)) = begin_node(
        dom,
        styles,
        fragments,
        id,
        PaintScope {
            inherited,
            stacking_roots: None,
            inline_owner: None,
            canvas_background_source,
            external_textures,
        },
        text,
        list,
    ) else {
        return;
    };
    record_host_leaf_slot(dom, styles, fragments, id, list);
    let scroll_start = list.commands.len();
    let scroll_transform = scroll_offsets.get(&id).copied().and_then(scroll_spec);
    if let Some(transform) = &scroll_transform {
        list.commands
            .edit()
            .push(PaintCmd::PushTransform(transform.clone()));
    }
    if let Some(style) = inherited {
        emit_column_rules(list, fragments, id, style);
    }
    record_text_paint_slot(dom, id, TextPaintPhase::BeforeContent, list);
    let table = fragments.table_paint_for_node(id);
    if let Some(table) = table {
        emit_table_backgrounds(dom, styles, fragments, table, list);
    }
    let mut deferred_collapsed = table
        .filter(|table| table.is_collapsed())
        .map(DeferredCollapsedBorders::new);
    record_frame_slot(dom, styles, fragments, id, list);
    emit_children_in_stacking_order(
        dom,
        styles,
        fragments,
        id,
        inherited,
        text,
        list,
        scroll_offsets,
        canvas_background_source,
        external_textures,
        deferred_collapsed.as_mut(),
    );
    if let Some(deferred) = deferred_collapsed.as_mut() {
        deferred.flush(styles, fragments, list);
    }
    if scroll_transform.is_some() {
        list.commands.edit().push(PaintCmd::PopTransform);
    }
    nested_scroll::record(
        list,
        dom,
        styles,
        id,
        clips_descendants,
        scroll_start,
        scroll_transform.is_some(),
    );
    for _ in 0..clips_descendants {
        list.commands.edit().push(PaintCmd::PopClip);
    }
    if combined_layer {
        list.commands.edit().push(PaintCmd::PopLayer);
    } else {
        if has_filter {
            list.commands.edit().push(PaintCmd::PopLayer);
        }
        if own_clip.is_some() {
            list.commands.edit().push(PaintCmd::PopClip);
        }
        if opacity.is_some() {
            list.commands.edit().push(PaintCmd::PopLayer);
        }
    }
    if transform.is_some() {
        list.commands.edit().push(PaintCmd::PopTransform);
    }
}

fn custom_leaf_key<D>(dom: &D, id: D::NodeId) -> Option<u64>
where
    D: LayoutDom,
{
    if dom.kind(id) != NodeKind::Element
        || !matches!(
            dom.element_name(id)?.local.as_str(),
            "custom-leaf" | "chisel-leaf"
        )
    {
        return None;
    }
    dom.attribute(id, &Namespace::default(), &LocalName::from("key"))?
        .parse()
        .ok()
}

/// Mark this replaced leaf's place in the current CSS paint phase.
///
/// A positioned leaf arrives through [`emit_node`], while an ordinary block
/// leaf arrives through [`emit_normal_node`]. Both paths must record the same
/// marker: leaving it only in the stacking-context path silently drops the
/// normal-flow leaves used by graph canvases and grid cells.
fn record_host_leaf_slot<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if let Some(key) = custom_leaf_key(dom, id)
        && let Some(style) = styles.get(id)
        && let Some(fragment) = fragments.get(id)
    {
        let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let command_index = list.commands.len();
        let order = list.next_slot_order;
        list.host_leaf_slots.push(HostLeafSlot {
            key,
            command_index,
            content_rect: LayoutRect::new(
                LayoutPoint::new(x, y),
                LayoutPoint::new(x + width, y + height),
            ),
            order,
        });
        list.next_slot_order += 1;
    }
}

fn record_text_paint_slot<D>(
    dom: &D,
    id: D::NodeId,
    phase: TextPaintPhase,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
{
    if dom.kind(id) == NodeKind::Element {
        let command_index = list.commands.len();
        let order = list.next_slot_order;
        list.text_paint_slots.push(TextPaintSlot {
            owner_node: dom.opaque_id(id),
            phase,
            command_index,
            order,
        });
        list.next_slot_order += 1;
    }
}

/// Point every image key in one command at its absorbed replacement.
fn rewrite_image_keys(command: &mut PaintCmd, remap: &HashMap<ImageKey, ImageKey>) {
    let swap = |key: &mut ImageKey| {
        if let Some(replacement) = remap.get(key) {
            *key = *replacement;
        }
    };
    match command {
        PaintCmd::DrawImage(item) => swap(&mut item.image_key),
        PaintCmd::DrawRepeatingImage(item) => swap(&mut item.image_key),
        PaintCmd::DrawBorder(item) => {
            if let paint_list_api::BorderDetails::NinePatch(nine) = &mut item.details
                && let paint_list_api::NinePatchSource::Image(key, _) = &mut nine.source
            {
                swap(key);
            }
        },
        PaintCmd::PushLayer(spec) => {
            if let Some(mask) = spec.mask.as_mut()
                && let Some(key) = mask.image_mask.as_mut()
            {
                swap(key);
            }
        },
        _ => {},
    }
}

/// Mark an `<iframe>`'s child browsing context in the current paint phase.
///
/// Recorded from the same two call sites as [`record_host_leaf_slot`], for the
/// same reason: a positioned frame arrives through `emit_node` and a
/// normal-flow one through `emit_normal_node`, and a marker left in only one
/// of them silently drops half the frames on a page.
///
/// The recorded rectangle is the element's **content box**, which is both the
/// child's viewport and the clip the composite applies. A frame with no
/// computed style, no fragment, or an empty content box records nothing, so a
/// `display: none` frame costs the composite nothing.
fn record_frame_slot<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if dom.kind(id) != NodeKind::Element
        || !dom
            .element_name(id)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("iframe"))
    {
        return;
    }
    let (Some(style), Some(fragment)) = (styles.get(id), fragments.get(id)) else {
        return;
    };
    let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let command_index = list.commands.len();
    let order = list.next_slot_order;
    list.frame_slots.push(FrameSlot {
        owner_node: dom.opaque_id(id),
        content_rect: LayoutRect::new(
            LayoutPoint::new(x, y),
            LayoutPoint::new(x + width, y + height),
        ),
        command_index,
        order,
    });
    list.next_slot_order += 1;
}

/// Flex and grid items are blockified for layout and paint even when their
/// computed outside display was inline. Keep decoration selection aligned with
/// the generated box tree, rather than treating a canvas flex item as an IFC
/// fragment that has no line-owned decoration record.
pub(crate) fn is_blockified_item<Id>(fragments: &LiveryLayout<Id>, id: Id) -> bool
where
    Id: Copy + Eq + Hash,
{
    let boxes = fragments.boxes();
    boxes
        .principal_box(id)
        .and_then(|box_id| boxes[box_id].parent())
        .is_some_and(|parent| {
            matches!(
                boxes[parent].display.inside,
                Some(DisplayInside::Flex | DisplayInside::Grid)
            )
        })
}

/// The generated box decides whether an inline element owns line decorations.
/// Positioned, floated, and flex/grid item boxes have already been blockified
/// here, even when their computed `display` is still `inline`.
pub(crate) fn paints_as_inline_box<Id>(
    fragments: &LiveryLayout<Id>,
    id: Id,
    style: &ComputedValues,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    if !matches!(
        style.display,
        Display::Inline | Display::InlineBlock | Display::InlineGrid
    ) {
        return false;
    }
    let boxes = fragments.boxes();
    boxes
        .principal_box(id)
        .is_some_and(|box_id| boxes[box_id].display.outside == Some(DisplayOutside::Inline))
}

/// Nearest ancestor element in the generated flat box tree. Most anonymous
/// fixup boxes carry no style; the owned table wrapper carries its table's
/// transform context around both the grid and captions. `display: contents`
/// contributes no box at all.
fn generated_parent_node<Id>(fragments: &LiveryLayout<Id>, id: Id) -> Option<Id>
where
    Id: Copy + Eq + Hash,
{
    let boxes = fragments.boxes();
    let mut cursor = boxes
        .principal_box(id)
        .and_then(|box_id| boxes[box_id].parent());
    while let Some(box_id) = cursor {
        let owner = match boxes[box_id].origin {
            BoxOrigin::Element(owner)
            | BoxOrigin::Anonymous {
                owner: Some(owner),
                kind: AnonymousBoxKind::TableWrapper,
            } => Some(owner),
            _ => None,
        };
        if let Some(owner) = owner.filter(|owner| *owner != id) {
            return Some(owner);
        }
        cursor = boxes[box_id].parent();
    }
    None
}

/// Whether `id`'s principal box is an inline box, which owns the text under
/// it in its parent's inline formatting context. A span that a flex or grid
/// container, a float or absolute positioning blockifies roots its own
/// formatting context instead, so its text has no inline owner.
fn generates_inline_box<Id>(fragments: &LiveryLayout<Id>, id: Id) -> bool
where
    Id: Copy + Eq + Hash,
{
    let boxes = fragments.boxes();
    boxes.principal_box(id).is_some_and(|box_id| {
        let display = &boxes[box_id].display;
        display.outside == Some(DisplayOutside::Inline)
            && display.inside == Some(DisplayInside::Flow)
    })
}

fn begin_node<'a, D>(
    dom: &D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    scope: PaintScope<'a, D::NodeId>,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
) -> Option<(Option<&'a ComputedValues>, usize)>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    list.walked_nodes += 1;
    let mut clips_descendants = 0;
    let inherited = match dom.kind(id) {
        NodeKind::Element => {
            text.frame.note_walked(id);
            let style = styles.get(id)?;
            if style.display == Display::None || style.visibility != Visibility::Visible {
                return None;
            }
            text.system
                .prepare_inline_children(text.frame, dom, styles, fragments, id, style);
            let background_propagated = scope.canvas_background_source == Some(id);
            let paints_as_inline = paints_as_inline_box(fragments, id, style);
            if paints_as_inline {
                if !background_propagated && !fragments.table_paint_manages_node(id) {
                    emit_inline_element_decoration(text.frame, fragments, id, style, list);
                }
                emit_inline_replaced_image(dom, styles, text.frame, fragments, id, style, list);
            } else if !fragments.table_paint_manages_node(id)
                && let Some(first) = fragments.principal_fragment(id)
            {
                // The principal CSS box can have several structural pieces.
                // Table decorations still use the grid rather than its wrapper.
                let tree = fragments.fragments();
                let in_column = |piece: &buckram::Fragment| {
                    piece
                        .fragmentainer()
                        .and_then(|id| tree.fragmentainer(id))
                        .is_some_and(|fragmentainer| {
                            fragmentainer.kind() == buckram::FragmentainerKind::Column
                        })
                };
                // Each outer piece of a nested multicol owns a distinct inner
                // context, even when the CSS box continues across those sets.
                let continued = in_column(first)
                    .then(|| tree.fragments_for_box(first.box_id()).skip(1))
                    .into_iter()
                    .flatten()
                    .filter(|piece| in_column(piece));
                for fragment in std::iter::once(first)
                    .chain(continued)
                    .filter(|fragment| paintable_fragment(fragment))
                {
                    emit_shadow(list, style, fragment, BoxShadowClipMode::Outset);
                    if !background_propagated {
                        emit_background(list, style, fragment);
                    }
                    emit_shadow(list, style, fragment, BoxShadowClipMode::Inset);
                    emit_replaced_image(dom, styles, fragments, list, id, style, fragment);
                    if !fragments.table_paint_uses_collapsed_borders(id) {
                        emit_border_on_edges(list, style, fragment, fragment.decoration_edges());
                    }
                }
            }
            emit_canvas_contents(dom, fragments, id, style, scope.external_textures, list);
            // The overflow clip stays on the outer box: CSS Tables 3 section
            // 3.6.1 puts `overflow` on the table wrapper box, so a clipping
            // table clips at the box that contains its captions.
            // The viewport takes the propagated overflow; its source does
            // not clip (CSS Overflow 3 section 3.3).
            if !paints_as_inline
                && let Some(fragment) = fragments.get(id)
                && let Some(clip) = descendant_clip(style, fragment, list.viewport)
                && crate::principal_flow::viewport_overflow_source(dom, styles) != Some(id)
            {
                list.commands.edit().push(PaintCmd::PushClip(clip));
                clips_descendants += 1;
            }
            // CSS Tables 3 clips a cell that crosses a collapsed track at the
            // accepted, post-collapse cell edge. The table layout model marks
            // precisely those cells; a generic overflow rule cannot infer it.
            if fragments.table_cell_requires_clip(id)
                && let Some(fragment) = fragments.principal_fragment(id)
                && paintable_fragment(fragment)
            {
                list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
                    kind: ClipKind::Rect(bounds(fragment)),
                }));
                clips_descendants += 1;
            }
            if is_text_control_projection(dom, id)
                && let Some(fragment) = fragments.principal_fragment(id)
                && paintable_fragment(fragment)
            {
                let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
                if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
                    list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
                        kind: ClipKind::Rect(LayoutRect::new(
                            LayoutPoint::new(x, y),
                            LayoutPoint::new(x + width, y + height),
                        )),
                    }));
                    text.frame
                        .drain(id, None, scope.stacking_roots, list.commands.edit());
                    list.commands.edit().push(PaintCmd::PopClip);
                }
            }
            crate::generated_image::paint::<D>(styles, fragments, id, list);
            if style.display == Display::ListItem
                || styles
                    .generated_text(id, buckram::PseudoElement::Before)
                    .is_some()
                || styles
                    .generated_text(id, buckram::PseudoElement::After)
                    .is_some()
            {
                // A generated marker is shaped against its Buckram pseudo box,
                // then attributed to the owning list-item DOM node. Normal text
                // drains at its text node, but a marker has no DOM text node of
                // its own. Drain this prepared group before child content so an
                // inside marker keeps the pseudo's inline-before-item order.
                text.frame.drain(
                    id,
                    scope.inline_owner,
                    scope.stacking_roots,
                    list.commands.edit(),
                );
            }
            Some(style)
        },
        NodeKind::Text => {
            if let (Some(style), Some(value)) = (scope.inherited, dom.text(id)) {
                let first_command = list.commands.len();
                let drained = text.frame.drain(
                    id,
                    scope.inline_owner,
                    scope.stacking_roots,
                    list.commands.edit(),
                );
                if !drained
                    && let Some(fragment) = fragments.get(id)
                    && paintable_fragment(fragment)
                {
                    text.system.emit_single(
                        text.frame,
                        value,
                        style,
                        fragment,
                        list.commands.edit(),
                    );
                }
                if style.background_clip == BackgroundBox::Text
                    && matches!(style.background_image, BackgroundImage::None)
                {
                    let color = resolve_color(&style.background_color);
                    if color.a > 0.0 {
                        for command in &mut list.commands.edit()[first_command..] {
                            if let PaintCmd::DrawText(run) = command {
                                run.color = color;
                            }
                        }
                    }
                }
            }
            scope.inherited
        },
        _ => scope.inherited,
    };
    Some((inherited, clips_descendants))
}

fn emit_canvas_contents<D>(
    dom: &D,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    style: &ComputedValues,
    trusted: &HashMap<D::NodeId, u64>,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if dom.kind(id) != NodeKind::Element
        || !dom
            .element_name(id)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("canvas"))
    {
        return;
    }
    let texture_key = trusted.get(&id).copied().filter(|&key| {
        dom.attribute(
            id,
            &Namespace::default(),
            &LocalName::from("data-genet-external-texture-key"),
        )
        .and_then(|value| value.parse::<u64>().ok())
            == Some(key)
    });
    list.queried_images = true;
    let bitmap = list.image_sources.canvas_bitmap(dom.opaque_id(id));
    if bitmap.is_none() && texture_key.is_none() {
        return;
    }
    let Some(fragment) = fragments
        .get(id)
        .filter(|fragment| paintable_fragment(fragment))
    else {
        return;
    };
    let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let rect = LayoutRect::new(
        LayoutPoint::new(x, y),
        LayoutPoint::new(x + width, y + height),
    );
    if let Some(bitmap) = bitmap {
        let key = ImageKey::new(IdNamespace(0), list.images.len() as u32 + 1);
        list.images.push(ImageResource {
            key,
            width: bitmap.width,
            height: bitmap.height,
            data: bitmap.data,
        });
        list.push_replaced(&ReplacedSource::Raster(key), rect);
    } else if let Some(texture_key) = texture_key {
        list.commands
            .edit()
            .push(PaintCmd::DrawExternalTexture(ExternalTextureItem {
                // Canvas pixels paint in the replaced element's content box.
                // Border and padding remain ordinary Livery commands around it.
                placement: CommonPlacement::new(rect),
                texture_key,
                // `emit_node` already brackets this element in the matching
                // `PushLayer`; adding the same opacity to the source would apply
                // element opacity twice.
                opacity: 1.0,
                content_generation: None,
            }));
    }
}

fn emit_table_backgrounds<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    table: &TablePaintModel,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    for phase in 0..6 {
        for table_fragment in table.fragments() {
            let belongs_to_phase = match phase {
                0 => table.is_collapsed() && matches!(table_fragment.role, TableFragmentRole::Grid),
                1 => matches!(table_fragment.role, TableFragmentRole::ColumnGroup),
                2 => matches!(table_fragment.role, TableFragmentRole::Column),
                3 => matches!(table_fragment.role, TableFragmentRole::RowGroup(_)),
                4 => matches!(table_fragment.role, TableFragmentRole::Row),
                5 => matches!(table_fragment.role, TableFragmentRole::Cell),
                _ => false,
            };
            if !belongs_to_phase {
                continue;
            }
            let Some(box_id) = table_fragment.box_id else {
                continue;
            };
            let Some(node) = fragments.boxes().origin_node(box_id) else {
                continue;
            };
            let Some(style) = styles.get(node) else {
                continue;
            };
            if style.display == Display::None || style.visibility != Visibility::Visible {
                continue;
            }
            let Some(fragment) = fragments.fragments().fragments_for_box(box_id).next() else {
                continue;
            };
            if !paintable_fragment(fragment) {
                continue;
            }
            let empty_hidden = matches!(table_fragment.role, TableFragmentRole::Cell)
                && style.border_collapse == BorderCollapse::Separate
                && style.empty_cells == EmptyCells::Hide
                && !table_cell_has_visible_content(dom, styles, node, true);
            if empty_hidden {
                continue;
            }
            let is_grid = matches!(table_fragment.role, TableFragmentRole::Grid);
            if is_grid {
                emit_shadow(list, style, fragment, BoxShadowClipMode::Outset);
            }
            emit_background(list, style, fragment);
            if is_grid {
                emit_shadow(list, style, fragment, BoxShadowClipMode::Inset);
            }
            // In the separated model `empty-cells: hide` hides the complete
            // cell box. Structural tracks have background layers but no
            // independently painted borders; the table and cell boxes own
            // their borders.
            if table.is_separated() && matches!(table_fragment.role, TableFragmentRole::Cell) {
                emit_border(list, style, fragment);
            }
        }
    }
}

/// Emit K4g5's already-resolved atomic border winners. Logical strip geometry
/// reaches this boundary unchanged; `FlowAxes` performs the one physical
/// conversion against the table fragment, and the paint list keeps fractional
/// CSS pixels rather than device-rounding them.
fn emit_collapsed_table_borders<Id>(
    styles: &StylePlane<Id>,
    fragments: &LiveryLayout<Id>,
    table: &TablePaintModel,
    list: &mut LiveryPaintList,
) where
    Id: Copy + Eq + Hash,
{
    if !crate::TABLE_LAYOUT {
        return;
    }
    let Some(segments) = table.collapsed_segments() else {
        return;
    };
    let table_box = table
        .collapsed_table()
        .expect("a collapsed table paint model owns its grid box");
    let grid_fragment = fragments
        .fragments()
        .fragments_for_box(table_box)
        .next()
        .expect("a painted collapsed table owns its grid fragment");
    let table_fragment = grid_fragment.id();
    let grid_rect = grid_fragment.physical_rect();
    let flow = grid_fragment.flow();
    let grid_size = PhysicalSize {
        width: grid_rect.width,
        height: grid_rect.height,
    };

    for segment in segments {
        debug_assert_eq!(segment.table, table_box);
        let source = fragments
            .boxes()
            .origin_node(segment.winner)
            .or_else(|| fragments.boxes().origin_node(table_box))
            .expect("a collapsed-border winner or its table originates at a source node");
        let context = styles
            .used_color_context(source)
            .expect("a collapsed-border winner has a retained used color context");
        let color = resolve_color(&ComputedColor::Absolute(
            segment.color.resolve_used(context),
        ));
        let local = flow.physical_rect(segment.rect, grid_size);
        let rect = LayoutRect::new(
            LayoutPoint::new(grid_rect.x + local.x, grid_rect.y + local.y),
            LayoutPoint::new(
                grid_rect.x + local.x + local.width,
                grid_rect.y + local.y + local.height,
            ),
        );
        let segment = FinalCollapsedBorderPaintSegment {
            winner: segment.winner,
            table_fragment,
            rect,
            orientation: segment.edge.orientation,
            style: segment.style,
            color,
        };
        emit_collapsed_border_style(list, &segment);
    }
}

/// One final paint-owned segment. Its `winner` and `table_fragment` make the
/// command's source explicit without teaching the neutral command stream CSS
/// table ownership.
#[derive(Clone, Debug)]
struct FinalCollapsedBorderPaintSegment {
    winner: BoxId,
    table_fragment: FragmentId,
    rect: LayoutRect,
    orientation: GridEdgeOrientation,
    style: TableBorderStyle,
    color: ColorF,
}

fn emit_collapsed_border_style(
    list: &mut LiveryPaintList,
    segment: &FinalCollapsedBorderPaintSegment,
) {
    // Retain the source pair through the exact lowerer that emits commands.
    let _provenance = (segment.winner, segment.table_fragment);
    emit_collapsed_border_style_at(
        list,
        segment.rect,
        segment.orientation,
        segment.style,
        segment.color,
    );
}

fn emit_collapsed_border_style_at(
    list: &mut LiveryPaintList,
    rect: LayoutRect,
    orientation: GridEdgeOrientation,
    style: TableBorderStyle,
    color: ColorF,
) {
    match style {
        TableBorderStyle::Solid => push_rect(list, rect, color),
        TableBorderStyle::Double => {
            let (first, second) = split_cross_axis(rect, orientation, 3.0);
            push_rect(list, first, color);
            push_rect(list, second, color);
        },
        TableBorderStyle::Dashed => {
            push_stroke(
                list,
                rect,
                orientation,
                color,
                StrokeCap::Butt,
                Some(DashPattern {
                    intervals: vec![
                        cross_axis_width(rect, orientation) * 3.0,
                        cross_axis_width(rect, orientation),
                    ],
                    offset: 0.0,
                }),
            );
        },
        TableBorderStyle::Dotted => {
            let width = cross_axis_width(rect, orientation);
            push_stroke(
                list,
                rect,
                orientation,
                color,
                StrokeCap::Round,
                Some(DashPattern {
                    // A near-zero dash plus a round cap makes each dash a
                    // circle without requiring a new neutral primitive.
                    intervals: vec![f32::EPSILON, (width * 2.0).max(f32::EPSILON)],
                    offset: 0.0,
                }),
            );
        },
        TableBorderStyle::Ridge => {
            let (first, second) = split_cross_axis(rect, orientation, 2.0);
            push_rect(list, first, lighten(color));
            push_rect(list, second, darken(color));
        },
        TableBorderStyle::Groove => {
            let (first, second) = split_cross_axis(rect, orientation, 2.0);
            push_rect(list, first, darken(color));
            push_rect(list, second, lighten(color));
        },
        TableBorderStyle::Hidden
        | TableBorderStyle::None
        | TableBorderStyle::Inset
        | TableBorderStyle::Outset => {
            unreachable!("K4g5 removes suppressed styles and maps inset/outset before paint")
        },
    }
}

fn split_cross_axis(
    rect: LayoutRect,
    orientation: GridEdgeOrientation,
    parts: f32,
) -> (LayoutRect, LayoutRect) {
    match orientation {
        GridEdgeOrientation::InlineRunning => {
            let size = (rect.max.y - rect.min.y) / parts;
            (
                LayoutRect::new(rect.min, LayoutPoint::new(rect.max.x, rect.min.y + size)),
                LayoutRect::new(LayoutPoint::new(rect.min.x, rect.max.y - size), rect.max),
            )
        },
        GridEdgeOrientation::BlockRunning => {
            let size = (rect.max.x - rect.min.x) / parts;
            (
                LayoutRect::new(rect.min, LayoutPoint::new(rect.min.x + size, rect.max.y)),
                LayoutRect::new(LayoutPoint::new(rect.max.x - size, rect.min.y), rect.max),
            )
        },
    }
}

fn push_stroke(
    list: &mut LiveryPaintList,
    rect: LayoutRect,
    orientation: GridEdgeOrientation,
    color: ColorF,
    cap: StrokeCap,
    dash: Option<DashPattern>,
) {
    let (start, end) = match orientation {
        GridEdgeOrientation::InlineRunning => (
            LayoutPoint::new(rect.min.x, (rect.min.y + rect.max.y) * 0.5),
            LayoutPoint::new(rect.max.x, (rect.min.y + rect.max.y) * 0.5),
        ),
        GridEdgeOrientation::BlockRunning => (
            LayoutPoint::new((rect.min.x + rect.max.x) * 0.5, rect.min.y),
            LayoutPoint::new((rect.min.x + rect.max.x) * 0.5, rect.max.y),
        ),
    };
    list.commands.edit().push(PaintCmd::DrawStroke(StrokeItem {
        placement: CommonPlacement::new(rect),
        path: PathData {
            commands: vec![PathCommand::MoveTo(start), PathCommand::LineTo(end)],
        },
        color,
        width: cross_axis_width(rect, orientation),
        cap,
        join: StrokeJoin::Miter,
        dash,
    }));
}

fn cross_axis_width(rect: LayoutRect, orientation: GridEdgeOrientation) -> f32 {
    match orientation {
        GridEdgeOrientation::InlineRunning => rect.max.y - rect.min.y,
        GridEdgeOrientation::BlockRunning => rect.max.x - rect.min.x,
    }
}

fn push_rect(list: &mut LiveryPaintList, rect: LayoutRect, color: ColorF) {
    list.commands.edit().push(PaintCmd::DrawRect(RectItem {
        placement: CommonPlacement::new(rect),
        color,
    }));
}

fn lighten(color: ColorF) -> ColorF {
    ColorF::new(
        (color.r + (1.0 - color.r) * 0.33).min(1.0),
        (color.g + (1.0 - color.g) * 0.33).min(1.0),
        (color.b + (1.0 - color.b) * 0.33).min(1.0),
        color.a,
    )
}

fn darken(color: ColorF) -> ColorF {
    ColorF::new(color.r * 0.67, color.g * 0.67, color.b * 0.67, color.a)
}

#[cfg(test)]
mod collapsed_border_style_tests {
    use super::*;

    fn rect() -> LayoutRect {
        LayoutRect::new(LayoutPoint::new(10.0, 20.0), LayoutPoint::new(70.0, 26.0))
    }

    fn commands_for(style: TableBorderStyle) -> Vec<PaintCmd> {
        let mut list = LiveryPaintList::new(DeviceIntSize::new(80, 40), 1);
        emit_collapsed_border_style_at(
            &mut list,
            rect(),
            GridEdgeOrientation::InlineRunning,
            style,
            ColorF::new(0.3, 0.4, 0.5, 1.0),
        );
        list.commands.to_vec()
    }

    #[test]
    fn collapsed_border_styles_lower_to_rectangles_or_styled_strokes() {
        assert!(matches!(
            commands_for(TableBorderStyle::Solid).as_slice(),
            [PaintCmd::DrawRect(_)]
        ));
        assert!(matches!(
            commands_for(TableBorderStyle::Double).as_slice(),
            [PaintCmd::DrawRect(_), PaintCmd::DrawRect(_)]
        ));
        assert!(matches!(
            commands_for(TableBorderStyle::Ridge).as_slice(),
            [PaintCmd::DrawRect(_), PaintCmd::DrawRect(_)]
        ));
        assert!(matches!(
            commands_for(TableBorderStyle::Groove).as_slice(),
            [PaintCmd::DrawRect(_), PaintCmd::DrawRect(_)]
        ));

        let dashed = commands_for(TableBorderStyle::Dashed);
        let [PaintCmd::DrawStroke(dashed)] = dashed.as_slice() else {
            panic!("dashed collapsed borders use the neutral stroke primitive");
        };
        assert_eq!(dashed.cap, StrokeCap::Butt);
        assert_eq!(dashed.width, 6.0);
        assert_eq!(
            dashed.dash.as_ref().map(|dash| dash.intervals.as_slice()),
            Some(&[18.0, 6.0][..])
        );

        let dotted = commands_for(TableBorderStyle::Dotted);
        let [PaintCmd::DrawStroke(dotted)] = dotted.as_slice() else {
            panic!("dotted collapsed borders use round-capped neutral strokes");
        };
        assert_eq!(dotted.cap, StrokeCap::Round);
        assert_eq!(dotted.width, 6.0);
        assert!(dotted.dash.is_some());
    }
}

#[cfg(test)]
mod collapsed_border_paint_tests {
    use super::*;
    use crate::{Device, InteractionStates, LiveryDocument, StyleSet, layout, resolve_styles};
    use genet_static_dom::StaticDocument;

    fn render(html: &str, css: &str) -> LiveryPaintList {
        let document = StaticDocument::parse(html);
        let styles = resolve_styles(
            &document,
            &StyleSet::cambium(&[css]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let fragments = layout(&document, &styles, 320.0, 240.0).expect("collapsed table layout");
        emit_paint_list(
            &document,
            &styles,
            &fragments,
            DeviceIntSize::new(320, 240),
            1,
        )
    }

    /// Reproduce the retained route used by the WPT renderer. The stateless
    /// helper above is still useful for small paint units, but WPT documents
    /// arrive as full HTML trees and shape their preceding text first.
    fn render_wpt(html: &str) -> LiveryPaintList {
        let document = StaticDocument::parse(html);
        let mut session = LiveryDocument::new(
            document,
            StyleSet::cambium(&[]),
            Device::screen(800.0, 600.0),
        );
        session.frame(800, 600).expect("collapsed table WPT layout")
    }

    /// The winning cell's `currentcolor` proves that paint resolves the
    /// retained C3 context from the winner source, rather than table color.
    #[test]
    fn collapsed_table_paints_atomic_winners_once_without_generic_cell_borders() {
        let list = render(
            "<table><tr><td></td><td></td></tr><tr><td></td><td></td></tr></table>",
            "table { display: table; table-layout: fixed; width: 100px; border-collapse: collapse; \
                      color: #0000ff; } \
             tr { display: table-row; height: 20px; } \
             td { display: table-cell; padding: 0; border: 3px solid currentcolor; color: #ff0000; }",
        );
        let red = ColorF::new(1.0, 0.0, 0.0, 1.0);
        let winner_rects = list
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCmd::DrawRect(rect) if rect.color == red => Some(rect.placement.bounds),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(
            winner_rects.len(),
            12,
            "two rows and columns have twelve atomic collapsed-border edges"
        );
        assert!(winner_rects.iter().all(|rect| {
            ((rect.max.x - rect.min.x) - 3.0).abs() < 0.01
                || ((rect.max.y - rect.min.y) - 3.0).abs() < 0.01
        }));
        assert!(
            !list
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCmd::DrawBorder(_))),
            "collapsed cells and the table must not fall through to generic borders"
        );
    }

    #[test]
    fn hidden_collapsed_winner_suppresses_its_atomic_edge() {
        let list = render(
            "<table><tr><td></td></tr></table>",
            "table { display: table; table-layout: fixed; width: 100px; border-collapse: collapse; } \
             tr { display: table-row; height: 20px; } \
             td { display: table-cell; padding: 0; border: 3px solid #ff0000; border-top: hidden; }",
        );
        let red = ColorF::new(1.0, 0.0, 0.0, 1.0);
        let winner_rects = list
            .commands()
            .iter()
            .filter(|command| matches!(command, PaintCmd::DrawRect(rect) if rect.color == red))
            .count();

        assert_eq!(
            winner_rects, 3,
            "the hidden top winner paints no replacement"
        );
        assert!(
            !list
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCmd::DrawBorder(_))),
            "the hidden winner does not reactivate generic cell border paint"
        );
    }

    /// The inner foreground overflows its 50px parent in
    /// `collapsed-border-paint-phase-001`. The right collapsed edge remains
    /// beneath that foreground instead of escaping as a visible strip.
    #[test]
    fn collapsed_outer_edge_stays_inside_the_cell_foreground_coverage() {
        let list = render_wpt(
            r#"<!DOCTYPE html>
<p>Test passes if there is a filled green square and <strong>no red</strong>.</p>
<table style="border-collapse: collapse; border-spacing: 0;">
  <td style="border-right: 50px solid red; padding: 0;">
    <div style="width: 50px; line-height: 0;">
      <div style="display: inline-block; width: 100px; height: 100px; background: green;"></div>
    </div>
  </td>
</table>"#,
        );
        let red = ColorF::new(1.0, 0.0, 0.0, 1.0);
        let green = ColorF::new(0.0, 128.0 / 255.0, 0.0, 1.0);
        let mut red_rects = Vec::new();
        let mut green_index = None;
        let mut last_red_index = None;
        for (index, command) in list.commands().iter().enumerate() {
            let PaintCmd::DrawRect(rect) = command else {
                continue;
            };
            if rect.color == red {
                red_rects.push(rect.placement.bounds);
                last_red_index = Some(index);
            }
            if rect.color == green {
                green_index = Some(index);
            }
        }
        let green_index = green_index.expect("the cell foreground paints");
        let last_red_index = last_red_index.expect("the collapsed edge paints");
        assert!(
            last_red_index < green_index,
            "collapsed borders stay in the table background phase: {last_red_index} >= {green_index}"
        );
        let green_rect = match &list.commands()[green_index] {
            PaintCmd::DrawRect(rect) => rect.placement.bounds,
            _ => unreachable!("green index names a rectangle"),
        };
        assert!(
            red_rects.iter().all(|rect| {
                rect.min.x >= green_rect.min.x
                    && rect.max.x <= green_rect.max.x
                    && rect.min.y >= green_rect.min.y
                    && rect.max.y <= green_rect.max.y
            }),
            "the phase-001 foreground covers every collapsed outer strip: {red_rects:?} vs {green_rect:?}"
        );
    }

    /// `collapsed-border-paint-phase-002` has block foreground content. Its
    /// collapsed outer edge paints after that content, so the winning border
    /// covers the whole overflowing red rectangle.
    #[test]
    fn collapsed_outer_edge_covers_block_foreground_in_the_later_table_phase() {
        let list = render_wpt(
            r#"<!DOCTYPE html>
<p>Test passes if there is a filled green square and <strong>no red</strong>.</p>
<table style="border-collapse: collapse; border-spacing: 0;">
  <td style="border-right: solid 100px green; height: 100px; padding: 0;">
    <div style="width: 0;">
      <div style="width: 100px; height: 100px; background: red;"></div>
    </div>
  </td>
</table>"#,
        );
        let red = ColorF::new(1.0, 0.0, 0.0, 1.0);
        let green = ColorF::new(0.0, 128.0 / 255.0, 0.0, 1.0);
        let mut red_index = None;
        let mut green_rects = Vec::new();
        let mut last_green_index = None;
        for (index, command) in list.commands().iter().enumerate() {
            let PaintCmd::DrawRect(rect) = command else {
                continue;
            };
            if rect.color == red {
                red_index = Some(index);
            }
            if rect.color == green {
                green_rects.push(rect.placement.bounds);
                last_green_index = Some(index);
            }
        }
        let red_index = red_index.expect("the overflowing block foreground paints");
        let last_green_index = last_green_index.expect("the collapsed edge paints");
        assert!(
            red_index < last_green_index,
            "the phase-002 border follows block foreground content: {red_index} >= {last_green_index}"
        );
        let red_rect = match &list.commands()[red_index] {
            PaintCmd::DrawRect(rect) => rect.placement.bounds,
            _ => unreachable!("red index names a rectangle"),
        };
        assert!(
            green_rects.iter().any(|rect| {
                rect.min.x <= red_rect.min.x
                    && rect.max.x >= red_rect.max.x
                    && rect.min.y <= red_rect.min.y
                    && rect.max.y >= red_rect.max.y
            }),
            "the phase-002 collapsed edge covers the foreground: {green_rects:?} vs {red_rect:?}"
        );
    }
}

#[cfg(test)]
mod native_validation_overlay_tests {
    use super::*;

    #[test]
    fn native_validation_overlay_stays_within_narrow_viewport() {
        let mut text = TextSystem::new();
        for width in [1, 4, 24, 40, 320] {
            let mut list = LiveryPaintList::new(DeviceIntSize::new(width, 120), 0);
            let bounds = list
                .push_native_text_overlay(&mut text, "Required value")
                .expect("notice text");
            assert!(
                bounds.min.x >= 0.0 && bounds.max.x <= width as f32,
                "{bounds:?}"
            );
            assert!(bounds.min.y >= 0.0 && bounds.max.y <= 120.0, "{bounds:?}");
            let mut clip = None;
            let mut painted = false;
            for command in list.commands() {
                match command {
                    PaintCmd::PushClip(ClipSpec {
                        kind: ClipKind::Rect(rect),
                    }) => clip = Some(*rect),
                    PaintCmd::DrawText(run) => {
                        assert_eq!(clip, Some(bounds), "native glyphs need the notice clip");
                        assert!(run.placement.bounds.min.x >= bounds.min.x);
                        assert!(run.placement.bounds.min.x < bounds.max.x);
                        painted = true;
                    },
                    PaintCmd::PopClip => clip = None,
                    _ => {},
                }
            }
            assert!(painted);
            assert!(clip.is_none(), "balanced clip");
        }
    }
}

#[cfg(test)]
mod frame_slot_tests {
    use super::*;
    use crate::{Device, LiveryDocument, StyleSet};
    use genet_static_dom::StaticDocument;

    fn render(html: &str) -> LiveryPaintList {
        let document = StaticDocument::parse(html);
        let mut session = LiveryDocument::new(
            document,
            StyleSet::cambium(&[]),
            Device::screen(800.0, 600.0),
        );
        session.frame(800, 600).expect("frame layout")
    }

    /// The user-agent default: 300x150 content, inside the 2px inset border
    /// the user-agent sheet gives an `<iframe>`. That the *content* box is
    /// recorded (not the 304x154 border box) is the whole point — the child's
    /// viewport is its content box.
    #[test]
    fn a_default_frame_records_a_three_hundred_by_one_fifty_content_box() {
        let list = render(r#"<!DOCTYPE html><iframe></iframe>"#);
        let slots = list.frame_slots();
        assert_eq!(slots.len(), 1, "one slot per frame: {slots:?}");
        let rect = slots[0].content_rect;
        assert!(
            (rect.width() - 300.0).abs() < 0.5 && (rect.height() - 150.0).abs() < 0.5,
            "default object size reaches the slot: {rect:?}"
        );
    }

    /// The two axes are independent because a frame has no natural ratio: a
    /// specified width does not transfer to the height.
    #[test]
    fn a_specified_width_does_not_transfer_to_the_frames_height() {
        let list = render(
            r#"<!DOCTYPE html><iframe style="width: 600px; border: 0; padding: 0"></iframe>"#,
        );
        let rect = list.frame_slots()[0].content_rect;
        assert!((rect.width() - 600.0).abs() < 0.5, "{rect:?}");
        assert!(
            (rect.height() - 150.0).abs() < 0.5,
            "no natural ratio, so the height stays at the default: {rect:?}"
        );
    }

    /// Borders and padding are removed, and the recorded origin is the content
    /// box's, not the fragment's.
    #[test]
    fn the_slot_is_inset_by_the_frames_own_border_and_padding() {
        let list = render(
            r#"<!DOCTYPE html><body style="margin: 0">
               <iframe style="width: 100px; height: 80px; border: 5px solid black;
                              padding: 10px; box-sizing: border-box"></iframe></body>"#,
        );
        let rect = list.frame_slots()[0].content_rect;
        assert!(
            (rect.width() - 70.0).abs() < 0.5,
            "100 - 2*(5+10): {rect:?}"
        );
        assert!(
            (rect.height() - 50.0).abs() < 0.5,
            "80 - 2*(5+10): {rect:?}"
        );
        assert!(
            rect.min.x >= 15.0 && rect.min.y >= 15.0,
            "the origin moves inside the border and padding: {rect:?}"
        );
    }

    /// A `display: none` frame has no fragment, so it records no slot and the
    /// composite costs nothing.
    #[test]
    fn a_display_none_frame_records_no_slot() {
        let list = render(r#"<!DOCTYPE html><iframe style="display: none"></iframe>"#);
        assert!(list.frame_slots().is_empty());
    }

    /// Fallback children never become boxes, so nothing of them paints.
    #[test]
    fn frame_fallback_content_generates_no_boxes() {
        let list = render(
            r#"<!DOCTYPE html><iframe><span style="background: rgb(255, 0, 0)">fallback</span></iframe>"#,
        );
        assert_eq!(list.frame_slots().len(), 1);
        let red = ColorF::new(1.0, 0.0, 0.0, 1.0);
        assert!(
            !list.commands().iter().any(|command| matches!(
                command,
                PaintCmd::DrawRect(rect) if rect.color == red
            )),
            "the fallback subtree paints nothing"
        );
    }

    /// The splice puts the child's commands inside a clip to the content box
    /// and under a translation to its origin, and leaves the parent's own
    /// commands in order around them.
    #[test]
    fn splicing_a_child_clips_and_translates_it_into_the_content_box() {
        let mut list = render(
            r#"<!DOCTYPE html><body style="margin: 0">
               <iframe style="width: 200px; height: 100px; border: 0; padding: 0"></iframe>
               <div style="background: rgb(0, 0, 255); width: 10px; height: 10px"></div></body>"#,
        );
        let owner = list.frame_slots()[0].owner_node;
        let child_marker = ColorF::new(0.0, 1.0, 0.0, 1.0);
        let before = list.commands().len();
        list.splice_frame_slots(|node| {
            (node == owner).then(|| {
                vec![PaintCmd::DrawRect(RectItem {
                    placement: CommonPlacement::new(LayoutRect::new(
                        LayoutPoint::new(0.0, 0.0),
                        LayoutPoint::new(400.0, 400.0),
                    )),
                    color: child_marker,
                })]
            })
        });
        assert_eq!(
            list.commands().len(),
            before + 5,
            "clip, transform, one draw, pop, pop"
        );
        let index = list
            .commands()
            .iter()
            .position(
                |command| matches!(command, PaintCmd::DrawRect(rect) if rect.color == child_marker),
            )
            .expect("the child's command is spliced in");
        let clip = match &list.commands()[index - 2] {
            PaintCmd::PushClip(spec) => &spec.kind,
            other => panic!("expected a clip before the child: {other:?}"),
        };
        match clip {
            ClipKind::Rect(rect) => {
                assert!((rect.width() - 200.0).abs() < 0.5, "{rect:?}");
                assert!((rect.height() - 100.0).abs() < 0.5, "{rect:?}");
            },
            other => panic!("the frame clip is a plain rectangle: {other:?}"),
        }
        assert!(matches!(
            &list.commands()[index - 1],
            PaintCmd::PushTransform(_)
        ));
        assert!(matches!(
            &list.commands()[index + 1],
            PaintCmd::PopTransform
        ));
        assert!(matches!(&list.commands()[index + 2], PaintCmd::PopClip));
        // A second splice finds no slots left, so nothing doubles.
        let after = list.commands().len();
        list.splice_frame_slots(|_| Some(vec![PaintCmd::PopClip]));
        assert_eq!(list.commands().len(), after);
    }

    /// A frame with no child scene leaves the parent's command stream
    /// untouched, so an unfetched or lazy frame is a hole, not a panic.
    #[test]
    fn a_frame_with_no_child_scene_splices_nothing() {
        let mut list = render(r#"<!DOCTYPE html><iframe></iframe>"#);
        let before = list.commands().len();
        list.splice_frame_slots(|_| None);
        assert_eq!(list.commands().len(), before);
    }

    /// `translated` and `scaled_to` each insert one command at the head, so a
    /// slot recorded before them must move with it or the child lands in the
    /// wrong place.
    #[test]
    fn wrapping_the_list_keeps_the_slot_pointing_at_the_same_command() {
        let list = render(r#"<!DOCTYPE html><p>x</p><iframe></iframe>"#);
        let original = list.frame_slots()[0].command_index;
        let mut wrapped = list.translated(0.0, -40.0).scaled_to(2.0, 1600, 1200);
        assert_eq!(wrapped.frame_slots()[0].command_index, original + 2);
        let marker = ColorF::new(0.0, 1.0, 0.0, 1.0);
        wrapped.splice_frame_slots(|_| {
            Some(vec![PaintCmd::DrawRect(RectItem {
                placement: CommonPlacement::new(LayoutRect::new(
                    LayoutPoint::new(0.0, 0.0),
                    LayoutPoint::new(1.0, 1.0),
                )),
                color: marker,
            })])
        });
        let index = wrapped
            .commands()
            .iter()
            .position(|command| matches!(command, PaintCmd::DrawRect(rect) if rect.color == marker))
            .expect("the child still splices in");
        // The two wrappers' `PushTransform`s are commands 0 and 1; the child
        // must land after both of them, inside the scroll and zoom frames.
        assert!(index > 2, "the child stays inside both wrappers: {index}");
    }
}

#[cfg(test)]
mod positioned_paint_tests {
    use super::*;
    use crate::{Device, InteractionStates, StyleSet, layout, resolve_styles};
    use genet_static_dom::StaticDocument;

    fn render(html: &str, css: &str) -> LiveryPaintList {
        let document = StaticDocument::parse(html);
        let styles = resolve_styles(
            &document,
            &StyleSet::cambium(&[css]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let fragments = layout(&document, &styles, 320.0, 240.0).expect("positioned layout");
        emit_paint_list(
            &document,
            &styles,
            &fragments,
            DeviceIntSize::new(320, 240),
            1,
        )
    }

    fn first_rect(list: &LiveryPaintList, color: ColorF) -> usize {
        list.commands()
            .iter()
            .position(|command| matches!(command, PaintCmd::DrawRect(rect) if rect.color == color))
            .expect("the fixture color paints")
    }

    #[test]
    fn custom_leaf_stays_below_a_later_stacking_overlay_and_inside_its_clip() {
        let document = StaticDocument::parse(
            "<div id=canvas><custom-leaf key=7></custom-leaf><div id=card></div></div>",
        );
        let styles = resolve_styles(
            &document,
            &StyleSet::cambium(&["html, body, div { margin: 0; padding: 0; } \
                 #canvas { position: relative; width: 80px; height: 80px; overflow: hidden; } \
                 custom-leaf { display: block; width: 120px; height: 120px; } \
                 #card { position: absolute; left: 10px; top: 10px; width: 50px; height: 50px; \
                         z-index: 4; background: #ff0000; }"]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let fragments = layout(&document, &styles, 320.0, 240.0).expect("leaf fixture layout");
        let mut list = emit_paint_list(
            &document,
            &styles,
            &fragments,
            DeviceIntSize::new(320, 240),
            1,
        );
        let blue = ColorF::new(0.0, 0.0, 1.0, 1.0);
        list.splice_host_leaf_slots(
            |key| {
                assert_eq!(key, 7);
                Some(vec![PaintCmd::DrawRect(RectItem {
                    placement: CommonPlacement::new(LayoutRect::new(
                        LayoutPoint::new(0.0, 0.0),
                        LayoutPoint::new(120.0, 120.0),
                    )),
                    color: blue,
                })])
            },
            |_| None,
        );

        let leaf = first_rect(&list, blue);
        let card = first_rect(&list, ColorF::new(1.0, 0.0, 0.0, 1.0));
        let clip_start = list.commands()[..leaf]
            .iter()
            .rposition(|command| matches!(command, PaintCmd::PushClip(_)))
            .expect("the canvas clip encloses its custom leaf");
        let clip_end = list.commands()[leaf + 1..]
            .iter()
            .position(|command| matches!(command, PaintCmd::PopClip))
            .map(|index| leaf + index + 1)
            .expect("the canvas clip closes after its custom leaf");

        assert!(
            clip_start < leaf && leaf < clip_end,
            "the leaf stays in the canvas overflow stack"
        );
        assert!(
            leaf < card,
            "a custom leaf paints in its DOM stacking phase before the later card overlay"
        );
    }

    #[test]
    fn absolute_card_subtree_translates_its_shaped_text_with_its_fragment() {
        let list = render(
            "<div id=canvas><div id=layer><div id=card><div id=editor>Card controls</div></div></div></div>",
            "html, body, div { margin: 0; padding: 0; } \
             #canvas { position: relative; width: 520px; height: 260px; } \
             #layer { position: absolute; left: 100px; top: 60px; width: 150px; height: 160px; } \
             #card { position: absolute; left: 0; top: 0; width: 100%; height: 100%; \
                     box-sizing: border-box; overflow: hidden; padding: 10px; } \
             #editor { display: flex; flex-wrap: wrap; }",
        );
        let run = list
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCmd::DrawText(run) if !run.glyphs.is_empty() => Some(run),
                _ => None,
            })
            .expect("the card editor's text paints");
        let glyph = &run.glyphs[0];

        assert!(
            glyph.point.x >= 110.0 && glyph.point.y >= 70.0,
            "the shaped text follows the absolute card's 100px, 60px translation: {:?}",
            glyph.point
        );
    }

    #[test]
    fn relative_subtree_translates_its_shaped_text_with_its_fragment() {
        let list = render(
            "<div id=relative>Moved text</div>",
            "html, body, div { margin: 0; padding: 0; } \
             #relative { position: relative; left: 80px; top: 50px; width: 120px; }",
        );
        let run = list
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCmd::DrawText(run) if !run.glyphs.is_empty() => Some(run),
                _ => None,
            })
            .expect("the relative box's text paints");
        let glyph = &run.glyphs[0];

        assert!(
            glyph.point.x >= 80.0 && glyph.point.y >= 50.0,
            "the shaped text follows the relative box's 80px, 50px translation: {:?}",
            glyph.point
        );
    }

    #[test]
    fn positioned_numeric_z_indices_wrap_the_normal_paint_phase() {
        let list = render(
            "<div id=host><div id=behind></div><div id=normal></div><div id=front></div></div>",
            "html, body, div { margin: 0; padding: 0; } \
             #host { position: relative; width: 100px; height: 100px; } \
             #behind, #front { position: absolute; left: 0; top: 0; width: 80px; height: 80px; } \
             #behind { z-index: -1; background: #f00; } \
             #normal { width: 80px; height: 80px; background: #00f; } \
             #front { z-index: 1; background: #0f0; }",
        );
        let behind = first_rect(&list, ColorF::new(1.0, 0.0, 0.0, 1.0));
        let normal = first_rect(&list, ColorF::new(0.0, 0.0, 1.0, 1.0));
        let front = first_rect(&list, ColorF::new(0.0, 1.0, 0.0, 1.0));

        assert!(
            behind < normal && normal < front,
            "negative positioned content paints before normal flow and positive content after it: {behind}, {normal}, {front}"
        );
    }

    #[test]
    fn static_grid_item_z_indices_wrap_the_normal_paint_phase() {
        let list = render(
            "<div id=grid><div id=front></div><div id=normal></div><div id=behind></div></div>",
            "html, body, div { margin: 0; padding: 0; } \
             #grid { display: grid; width: 80px; height: 80px; \
                     grid-template-columns: 80px; grid-template-rows: 80px; } \
             #behind, #normal, #front { grid-area: 1 / 1 / 2 / 2; width: 80px; height: 80px; } \
             #behind { z-index: -1; background: #f00; } \
             #normal { background: #00f; } \
             #front { z-index: 1; background: #0f0; }",
        );
        let behind = first_rect(&list, ColorF::new(1.0, 0.0, 0.0, 1.0));
        let normal = first_rect(&list, ColorF::new(0.0, 0.0, 1.0, 1.0));
        let front = first_rect(&list, ColorF::new(0.0, 1.0, 0.0, 1.0));

        assert!(
            behind < normal && normal < front,
            "negative static grid items paint before normal items and positive items after them: {behind}, {normal}, {front}"
        );
    }

    #[test]
    fn static_flex_item_z_indices_wrap_the_normal_paint_phase() {
        let list = render(
            "<div id=flex><div id=front></div><div id=normal></div><div id=behind></div></div>",
            "html, body, div { margin: 0; padding: 0; } \
             #flex { display: flex; flex-direction: column; width: 80px; height: 80px; } \
             #behind, #normal, #front { width: 80px; height: 80px; flex-shrink: 0; margin-bottom: -80px; } \
             #behind { z-index: -1; background: #f00; } \
             #normal { background: #00f; } \
             #front { z-index: 1; background: #0f0; }",
        );
        let behind = first_rect(&list, ColorF::new(1.0, 0.0, 0.0, 1.0));
        let normal = first_rect(&list, ColorF::new(0.0, 0.0, 1.0, 1.0));
        let front = first_rect(&list, ColorF::new(0.0, 1.0, 0.0, 1.0));

        assert!(
            behind < normal && normal < front,
            "negative static flex items paint before normal items and positive items after them: {behind}, {normal}, {front}"
        );
    }

    #[test]
    fn grid_items_paint_in_order_modified_document_order() {
        let list = render(
            "<div id=grid><div id=later></div><div id=earlier></div></div>",
            "html, body, div { margin: 0; padding: 0; } \
             #grid { display: grid; width: 80px; height: 80px; \
                     grid-template-columns: 80px; grid-template-rows: 80px; } \
             #later, #earlier { grid-area: 1 / 1 / 2 / 2; width: 80px; height: 80px; } \
             #later { order: 1; background: #0f0; } \
             #earlier { order: -1; background: #f00; }",
        );
        let earlier = first_rect(&list, ColorF::new(1.0, 0.0, 0.0, 1.0));
        let later = first_rect(&list, ColorF::new(0.0, 1.0, 0.0, 1.0));

        assert!(
            earlier < later,
            "grid item order changes normal-phase paint order: {earlier}, {later}"
        );
    }

    #[test]
    fn flex_items_paint_in_order_modified_document_order() {
        let list = render(
            "<div id=flex><div id=later></div><div id=earlier></div></div>",
            "html, body, div { margin: 0; padding: 0; } \
             #flex { display: flex; flex-direction: column; width: 80px; height: 80px; } \
             #later, #earlier { width: 80px; height: 80px; flex-shrink: 0; margin-bottom: -80px; } \
             #later { order: 1; background: #0f0; } \
             #earlier { order: -1; background: #f00; }",
        );
        let earlier = first_rect(&list, ColorF::new(1.0, 0.0, 0.0, 1.0));
        let later = first_rect(&list, ColorF::new(0.0, 1.0, 0.0, 1.0));

        assert!(
            earlier < later,
            "flex item order changes normal-phase paint order: {earlier}, {later}"
        );
    }

    #[test]
    fn positioned_stacking_item_keeps_its_overflow_clip() {
        let list = render(
            "<div id=clip><div id=overlay></div></div>",
            "html, body, div { margin: 0; padding: 0; } \
             #clip { position: relative; width: 50px; height: 50px; overflow: hidden; } \
             #overlay { position: absolute; left: 0; top: 0; width: 100px; height: 100px; \
                        z-index: 1; background: #f00; }",
        );
        let overlay = first_rect(&list, ColorF::new(1.0, 0.0, 0.0, 1.0));
        let push = list.commands()[..overlay]
            .iter()
            .rposition(|command| matches!(command, PaintCmd::PushClip(_)))
            .expect("the overflow clip encloses the positioned paint");
        let pop = list.commands()[overlay + 1..]
            .iter()
            .position(|command| matches!(command, PaintCmd::PopClip))
            .map(|index| overlay + index + 1)
            .expect("the positioned paint closes the overflow clip");

        assert!(push < overlay && overlay < pop);
    }

    /// A pane of absolutely positioned children under one `overflow: hidden`
    /// ancestor opens a fixed number of clip scopes, not one per child.
    ///
    /// The regression: every flattened stacking item re-pushed its whole
    /// ancestor clip stack, so a 24x24 isometric board emitted ~700 clip
    /// scopes for a single `overflow: hidden` pane. A clip scope is a
    /// compositing layer downstream and the frame came back empty. The
    /// sibling panel painted before the pane must stay outside them.
    #[test]
    fn one_overflow_scope_wraps_a_run_of_flattened_items() {
        fn pane_of(tiles: usize) -> LiveryPaintList {
            let mut html = String::from("<div id=app><div id=side></div><div id=pane>");
            for index in 0..tiles {
                html.push_str(&format!(
                    "<div class=tile style=\"z-index: {index}\"></div>"
                ));
            }
            html.push_str("</div></div>");
            render(
                &html,
                "html, body, div { margin: 0; padding: 0; }                  #app { display: flex; width: 320px; height: 240px; }                  #side { width: 80px; height: 100%; background: #00f; }                  #pane { position: relative; flex: 1; overflow: hidden; background: #0f0; }                  .tile { position: absolute; left: 4px; top: 4px; width: 8px; height: 8px;                          background: #f00; }",
            )
        }
        fn clips(list: &LiveryPaintList) -> (usize, usize) {
            list.commands()
                .iter()
                .fold((0, 0), |(push, pop), command| match command {
                    PaintCmd::PushClip(_) => (push + 1, pop),
                    PaintCmd::PopClip => (push, pop + 1),
                    _ => (push, pop),
                })
        }

        let few = pane_of(4);
        let many = pane_of(64);
        assert_eq!(
            clips(&few).0,
            clips(&few).1,
            "the clip stack stays balanced"
        );
        assert_eq!(
            clips(&many).0,
            clips(&many).1,
            "the clip stack stays balanced"
        );
        assert_eq!(
            clips(&many).0,
            clips(&few).0,
            "clip scopes count runs of flattened items, not the items in them"
        );

        // The run's scope is the pane's padding box, and it holds every tile.
        let push = many
            .commands()
            .iter()
            .rposition(|command| matches!(command, PaintCmd::PushClip(_)))
            .expect("the flattened run opens a scope");
        let pop = many.commands()[push..]
            .iter()
            .position(|command| matches!(command, PaintCmd::PopClip))
            .map(|index| push + index)
            .expect("the flattened run closes its scope");
        let PaintCmd::PushClip(ClipSpec {
            kind: ClipKind::Rect(rect),
        }) = &many.commands()[push]
        else {
            panic!("an `overflow: hidden` pane clips to a rectangle");
        };
        assert_eq!(
            (rect.min.x, rect.min.y, rect.max.x, rect.max.y),
            (80.0, 0.0, 320.0, 240.0),
            "the clip is the pane's padding box in viewport coordinates"
        );
        let red = ColorF::new(1.0, 0.0, 0.0, 1.0);
        let tiles = many.commands()[push..pop]
            .iter()
            .filter(|command| matches!(command, PaintCmd::DrawRect(rect) if rect.color == red))
            .count();
        assert_eq!(tiles, 64, "every tile paints inside the one scope");
        assert!(
            first_rect(&many, ColorF::new(0.0, 0.0, 1.0, 1.0)) < push,
            "the sibling panel paints before the run opens its clip"
        );
    }
}

/// A blank `<td>` is not inferred from its rectangle. Text, replacement
/// content, and visible descendant decoration make it non-empty; whitespace
/// and empty inline wrappers do not.
fn table_cell_has_visible_content<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    id: D::NodeId,
    is_root: bool,
) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    match dom.kind(id) {
        // A CDATA section is character data like a text node.
        NodeKind::Text | NodeKind::CdataSection => {
            dom.text(id).is_some_and(|text| !text.trim().is_empty())
        },
        NodeKind::Element => {
            let Some(style) = styles.get(id) else {
                return false;
            };
            if style.display == Display::None || style.visibility != Visibility::Visible {
                return false;
            }
            let replaced = dom.element_name(id).is_some_and(|name| {
                matches!(
                    name.local.as_str(),
                    "audio"
                        | "canvas"
                        | "embed"
                        | "iframe"
                        | "img"
                        | "input"
                        | "object"
                        | "svg"
                        | "video"
                )
            });
            if replaced || (!is_root && has_visible_box_decoration(style)) {
                return true;
            }
            dom.flat_children(id)
                .any(|child| table_cell_has_visible_content(dom, styles, child, false))
        },
        NodeKind::Document
        | NodeKind::DocumentFragment
        | NodeKind::ShadowRoot
        | NodeKind::Comment => dom
            .flat_children(id)
            .any(|child| table_cell_has_visible_content(dom, styles, child, false)),
        NodeKind::Doctype | NodeKind::ProcessingInstruction | NodeKind::Attribute => false,
    }
}

fn has_visible_box_decoration(style: &ComputedValues) -> bool {
    if has_background(style) || matches!(style.box_shadow, CssBoxShadow::Value(_)) {
        return true;
    }
    let em = used_font_size(style);
    [
        (style.border_top_style, style.border_top_width),
        (style.border_right_style, style.border_right_width),
        (style.border_bottom_style, style.border_bottom_width),
        (style.border_left_style, style.border_left_width),
    ]
    .into_iter()
    .any(|(border_style, width)| border_width_px(border_style, width, em) > 0.0)
}

struct StackingItem<Id> {
    id: Id,
    pseudo: Option<buckram::PseudoElement>,
    level: i32,
    // A positioned box with z-index: auto paints its own in-flow content
    // here. These descendants have their own entries in the enclosing phase.
    positioned_descendants: Option<HashSet<Id>>,
    covered_inline: bool,
    // Flattening moves the subtree outside these ancestors' normal paint
    // walk, so overflow clips and content scroll must travel together.
    ancestor_scopes: Vec<StackingScope>,
}

#[derive(Clone)]
enum StackingScope {
    Clip(ClipSpec),
    Scroll(TransformSpec),
}

impl StackingScope {
    fn push(&self) -> PaintCmd {
        match self {
            Self::Clip(clip) => PaintCmd::PushClip(clip.clone()),
            Self::Scroll(transform) => PaintCmd::PushTransform(transform.clone()),
        }
    }

    fn pop(&self) -> PaintCmd {
        match self {
            Self::Clip(_) => PaintCmd::PopClip,
            Self::Scroll(_) => PaintCmd::PopTransform,
        }
    }
}

#[derive(Clone, Copy)]
struct PaintScope<'a, Id> {
    inherited: Option<&'a ComputedValues>,
    stacking_roots: Option<&'a HashSet<Id>>,
    inline_owner: Option<Id>,
    canvas_background_source: Option<Id>,
    external_textures: &'a HashMap<Id, u64>,
}

/// A collapsed table's border phase sits between block descendant backgrounds
/// and inline foreground. The structural table fragments have no DOM walk of
/// their own, so the phase stays explicit instead of becoming an incidental
/// child traversal order.
struct DeferredCollapsedBorders<'a> {
    table: &'a TablePaintModel,
    emitted: bool,
}

impl<'a> DeferredCollapsedBorders<'a> {
    fn new(table: &'a TablePaintModel) -> Self {
        Self {
            table,
            emitted: false,
        }
    }

    fn flush<Id>(
        &mut self,
        styles: &StylePlane<Id>,
        fragments: &LiveryLayout<Id>,
        list: &mut PaintBuilder<'_>,
    ) where
        Id: Copy + Eq + Hash,
    {
        if !self.emitted {
            emit_collapsed_table_borders(styles, fragments, self.table, &mut list.list);
            self.emitted = true;
        }
    }
}

/// A 3D rendering context paints its participating boxes by transformed
/// depth, farthest first. Depth replaces the z-order key inside the context
/// rather than refining it, which is what CSS Transforms 2 asks for.
///
/// Items reach this list already flattened out of their DOM parents, so the
/// context is keyed off each item's own `preserve-3d` parent rather than off
/// the walk's parent: a context whose own box establishes no stacking context
/// still owns its children's depth order.
fn sort_preserve_3d_runs<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    items: &mut [StackingItem<D::NodeId>],
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let context = |id: D::NodeId| {
        generated_parent_node(fragments, id).filter(|parent| {
            transform_context_for_node(dom, styles, fragments, *parent)
                .is_some_and(TransformContextFacts::preserves_3d)
        })
    };
    let mut start = 0;
    while start < items.len() {
        let key = (items[start].level, context(items[start].id));
        let mut end = start + 1;
        while end < items.len() && (items[end].level, context(items[end].id)) == key {
            end += 1;
        }
        if key.1.is_some() && end - start > 1 {
            items[start..end].sort_by(|left, right| {
                let left = transformed_depth(dom, styles, fragments, left.id);
                let right = transformed_depth(dom, styles, fragments, right.id);
                left.partial_cmp(&right)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        start = end;
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_children_in_stacking_order<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    parent: D::NodeId,
    inherited: Option<&ComputedValues>,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    canvas_background_source: Option<D::NodeId>,
    external_textures: &HashMap<D::NodeId, u64>,
    mut deferred_collapsed: Option<&mut DeferredCollapsedBorders<'_>>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut items = Vec::new();
    collect_stacking_items(
        dom,
        styles,
        fragments,
        parent,
        list.viewport,
        scroll_offsets,
        &mut Vec::new(),
        &mut items,
        None,
    );
    items.sort_by_key(|item| item.level);
    sort_preserve_3d_runs(dom, styles, fragments, &mut items);
    let roots = items
        .iter()
        .filter(|item| item.pseudo.is_none())
        .map(|item| item.id)
        .collect::<HashSet<_>>();

    if !items.is_empty()
        && let Some(deferred) = deferred_collapsed.as_deref_mut()
    {
        deferred.flush(styles, fragments, list);
    }
    emit_stacking_items(
        dom,
        styles,
        fragments,
        items.iter().filter(|item| item.level < 0),
        text,
        list,
        scroll_offsets,
        canvas_background_source,
        external_textures,
    );

    emit_normal_children(
        dom,
        styles,
        fragments,
        parent,
        PaintScope {
            inherited,
            stacking_roots: Some(&roots),
            inline_owner: generates_inline_box(fragments, parent).then_some(parent),
            canvas_background_source,
            external_textures,
        },
        text,
        list,
        scroll_offsets,
        deferred_collapsed,
    );

    record_text_paint_slot(dom, parent, TextPaintPhase::AfterContent, list);

    emit_stacking_items(
        dom,
        styles,
        fragments,
        items.iter().filter(|item| item.level >= 0),
        text,
        list,
        scroll_offsets,
        canvas_background_source,
        external_textures,
    );
}

#[allow(clippy::too_many_arguments)]
fn collect_stacking_items<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    parent: D::NodeId,
    viewport: DeviceIntSize,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    ancestor_scopes: &mut Vec<StackingScope>,
    items: &mut Vec<StackingItem<D::NodeId>>,
    positioned_ancestor: Option<usize>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let add_pseudo =
        |items: &mut Vec<StackingItem<D::NodeId>>, pseudo, scopes: &[StackingScope]| {
            if let Some((style, _)) = fragments.positioned_pseudo(styles, parent, pseudo) {
                items.push(StackingItem {
                    id: parent,
                    pseudo: Some(pseudo),
                    level: positioned_pseudo_order(style).level(),
                    positioned_descendants: None,
                    covered_inline: false,
                    ancestor_scopes: scopes.to_vec(),
                });
            }
        };
    add_pseudo(items, buckram::PseudoElement::Before, ancestor_scopes);
    let children = order_modified_children(dom, styles, parent);
    for (index, child) in children.iter().copied().enumerate() {
        let mut positioned_parent = positioned_ancestor;
        if let Some(order) =
            stacking_order(dom, styles, child, is_blockified_item(fragments, child))
        {
            if let Some(ancestor) = positioned_ancestor {
                items[ancestor]
                    .positioned_descendants
                    .as_mut()
                    .expect("positioned ancestor has a descendant set")
                    .insert(child);
            }
            let positioned = order == StackingOrder::Positioned;
            let item_index = items.len();
            items.push(StackingItem {
                id: child,
                pseudo: None,
                level: order.level(),
                positioned_descendants: positioned.then(HashSet::new),
                covered_inline: positioned
                    && positioned_inline_overlay_is_covered(
                        dom, styles, fragments, &children, index, child,
                    ),
                ancestor_scopes: ancestor_scopes.clone(),
            });
            if !positioned {
                // A real context collects its descendants when it paints.
                continue;
            }
            positioned_parent = Some(item_index);
        }

        let added_clip = match dom.kind(child) {
            NodeKind::Element => {
                let Some(style) = styles.get(child) else {
                    continue;
                };
                if style.display == Display::None || style.visibility != Visibility::Visible {
                    continue;
                }
                if paints_as_inline_box(fragments, child, style) {
                    None
                } else {
                    fragments
                        .get(child)
                        .and_then(|fragment| descendant_clip(style, fragment, viewport))
                        .filter(|_| {
                            crate::principal_flow::viewport_overflow_source(dom, styles)
                                != Some(child)
                        })
                }
            },
            NodeKind::Text => continue,
            _ => None,
        };
        let previous_len = ancestor_scopes.len();
        if let Some(clip) = added_clip {
            ancestor_scopes.push(StackingScope::Clip(clip));
        }
        if let Some(transform) = scroll_offsets.get(&child).copied().and_then(scroll_spec) {
            ancestor_scopes.push(StackingScope::Scroll(transform));
        }
        collect_stacking_items(
            dom,
            styles,
            fragments,
            child,
            viewport,
            scroll_offsets,
            ancestor_scopes,
            items,
            positioned_parent,
        );
        ancestor_scopes.truncate(previous_len);
    }
    add_pseudo(items, buckram::PseudoElement::After, ancestor_scopes);
}

/// Emit one z-order phase of flattened stacking items, holding each run of
/// items that flattened out of the same ancestors inside a single clip scope.
///
/// A clip scope is a compositing group in every renderer this list reaches, so
/// re-pushing an identical stack per item is not free bookkeeping: a board of a
/// few hundred `position: absolute` children under one `overflow: hidden`
/// ancestor emitted one clip layer each, and a compositor whose per-frame
/// allocation is sized against the layer count drew nothing at all. Coalescing
/// is sound because nothing paints between two adjacent items of a phase, and
/// a clip is an intersection: one scope around the run means what a scope
/// around each member meant.
#[allow(clippy::too_many_arguments)]
fn emit_stacking_items<'items, D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    items: impl Iterator<Item = &'items StackingItem<D::NodeId>>,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    canvas_background_source: Option<D::NodeId>,
    external_textures: &HashMap<D::NodeId, u64>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash + 'items,
{
    let mut open: Option<&'items [StackingScope]> = None;
    for item in items {
        if item.covered_inline {
            continue;
        }
        let reuse = open.is_some_and(|current| scope_stacks_match(current, &item.ancestor_scopes));
        if !reuse {
            if let Some(current) = open {
                for scope in current.iter().rev() {
                    list.commands.edit().push(scope.pop());
                }
            }
            for scope in &item.ancestor_scopes {
                list.commands.edit().push(scope.push());
            }
            open = Some(&item.ancestor_scopes);
        }
        if let Some(pseudo) = item.pseudo {
            if let Some((style, fragment)) = fragments.positioned_pseudo(styles, item.id, pseudo) {
                emit_positioned_pseudo(
                    style,
                    fragment,
                    styles.generated_text(item.id, pseudo).unwrap_or_default(),
                    text,
                    list,
                );
            }
        } else if let Some(descendants) = &item.positioned_descendants {
            // A positioned box outside a stacking context of its own still
            // honours legacy `clip`; `clip-path` would have made it a context.
            let clip = legacy_clip::positioned_clip(styles, fragments, item.id);
            if let Some(clip) = &clip {
                list.commands.edit().push(PaintCmd::PushClip(clip.clone()));
            }
            emit_normal_node(
                dom,
                styles,
                fragments,
                item.id,
                PaintScope {
                    inherited: None,
                    stacking_roots: Some(descendants),
                    inline_owner: generates_inline_box(fragments, item.id).then_some(item.id),
                    canvas_background_source,
                    external_textures,
                },
                text,
                list,
                scroll_offsets,
                None,
            );
            if clip.is_some() {
                list.commands.edit().push(PaintCmd::PopClip);
            }
        } else {
            emit_node(
                dom,
                styles,
                fragments,
                item.id,
                None,
                text,
                list,
                scroll_offsets,
                canvas_background_source,
                external_textures,
            );
        }
    }
    if let Some(current) = open {
        for scope in current.iter().rev() {
            list.commands.edit().push(scope.pop());
        }
    }
}

fn paint_filters(style: &ComputedValues) -> Vec<FilterOp> {
    match &style.filter {
        Filter::None => Vec::new(),
        Filter::Functions(functions) => functions
            .iter()
            .map(|function| match function {
                FilterFunction::Invert(value) => FilterOp::Invert(*value),
                FilterFunction::Blur(value) => FilterOp::Blur(*value),
            })
            .collect(),
    }
}

pub(crate) fn positioned_pseudo_order(style: &ComputedValues) -> StackingOrder {
    match style.z_index {
        livery::values::ZIndex::Integer(level) => StackingOrder::Context(level),
        _ => StackingOrder::Positioned,
    }
}

fn emit_positioned_pseudo<Id: Copy + Eq + Hash>(
    style: &ComputedValues,
    fragment: &buckram::Fragment,
    content: &str,
    text: &mut PaintText<'_, Id>,
    list: &mut PaintBuilder<'_>,
) {
    let context = TransformContextFacts::for_box(style, false, false);
    let transform = transform_spec(style, fragment, None, context);
    if let Some(transform) = &transform {
        list.commands
            .edit()
            .push(PaintCmd::PushTransform(transform.clone()));
    }
    let clip = legacy_clip::own_clip(style, fragment);
    if let Some(clip) = &clip {
        list.commands.edit().push(PaintCmd::PushClip(clip.clone()));
    }
    let opacity = style.opacity.value();
    let filters = paint_filters(style);
    let layer = opacity < 1.0 || !filters.is_empty();
    if layer {
        list.commands.edit().push(PaintCmd::PushLayer(LayerSpec {
            opacity,
            filters,
            ..LayerSpec::default()
        }));
    }
    emit_shadow(list, style, fragment, BoxShadowClipMode::Outset);
    emit_background(list, style, fragment);
    emit_shadow(list, style, fragment, BoxShadowClipMode::Inset);
    emit_border(list, style, fragment);
    let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
    text.system.emit_single(
        text.frame,
        content,
        style,
        &Fragment {
            x,
            y,
            width,
            height,
        },
        list.commands.edit(),
    );
    if layer {
        list.commands.edit().push(PaintCmd::PopLayer);
    }
    if clip.is_some() {
        list.commands.edit().push(PaintCmd::PopClip);
    }
    if transform.is_some() {
        list.commands.edit().push(PaintCmd::PopTransform);
    }
}

/// Whether two flattened items carry the same ancestor clip stack, and may
/// therefore share one scope. Deliberately conservative: only rectangular
/// clips compare, so a rounded or path clip simply opens its own scope rather
/// than risking a wrong match on geometry this does not compare.
fn scope_stacks_match(left: &[StackingScope], right: &[StackingScope]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| match (left, right) {
                (StackingScope::Clip(left), StackingScope::Clip(right)) =>
                    matches!((&left.kind, &right.kind), (ClipKind::Rect(left), ClipKind::Rect(right)) if left == right),
                (StackingScope::Scroll(left), StackingScope::Scroll(right)) =>
                    left.origin == right.origin && left.transform == right.transform,
                _ => false,
            })
}

#[allow(clippy::too_many_arguments)]
fn emit_normal_node<'a, D>(
    dom: &D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    scope: PaintScope<'a, D::NodeId>,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    mut deferred_collapsed: Option<&mut DeferredCollapsedBorders<'_>>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    // The backface cull applies to a box that paints in its ancestor's walk
    // as well as to one that starts its own stacking context.
    if culled_by_backface(dom, styles, fragments, id) {
        return;
    }
    let Some((inherited, clips_descendants)) =
        begin_node(dom, styles, fragments, id, scope, text, list)
    else {
        return;
    };
    record_host_leaf_slot(dom, styles, fragments, id, list);
    let scroll_start = list.commands.len();
    let scroll_transform = scroll_offsets.get(&id).copied().and_then(scroll_spec);
    if let Some(transform) = &scroll_transform {
        list.commands
            .edit()
            .push(PaintCmd::PushTransform(transform.clone()));
    }
    record_text_paint_slot(dom, id, TextPaintPhase::BeforeContent, list);
    if let Some(style) = inherited {
        emit_column_rules(list, fragments, id, style);
    }
    record_frame_slot(dom, styles, fragments, id, list);
    if let Some(table) = fragments.table_paint_for_node(id) {
        if let Some(deferred) = deferred_collapsed.as_deref_mut() {
            deferred.flush(styles, fragments, list);
        }
        emit_table_backgrounds(dom, styles, fragments, table, list);
        let mut nested_deferred = table
            .is_collapsed()
            .then(|| DeferredCollapsedBorders::new(table));
        emit_normal_children(
            dom,
            styles,
            fragments,
            id,
            PaintScope { inherited, ..scope },
            text,
            list,
            scroll_offsets,
            nested_deferred.as_mut(),
        );
        if let Some(deferred) = nested_deferred.as_mut() {
            deferred.flush(styles, fragments, list);
        }
    } else {
        emit_normal_children(
            dom,
            styles,
            fragments,
            id,
            PaintScope { inherited, ..scope },
            text,
            list,
            scroll_offsets,
            deferred_collapsed,
        );
    }
    record_text_paint_slot(dom, id, TextPaintPhase::AfterContent, list);
    if scroll_transform.is_some() {
        list.commands.edit().push(PaintCmd::PopTransform);
    }
    nested_scroll::record(
        list,
        dom,
        styles,
        id,
        clips_descendants,
        scroll_start,
        scroll_transform.is_some(),
    );
    for _ in 0..clips_descendants {
        list.commands.edit().push(PaintCmd::PopClip);
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_normal_children<'a, D>(
    dom: &D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    parent: D::NodeId,
    scope: PaintScope<'a, D::NodeId>,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    mut deferred_collapsed: Option<&mut DeferredCollapsedBorders<'_>>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if dom.form_control_state(parent).is_some()
        && dom
            .element_name(parent)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("textarea"))
    {
        return;
    }
    let child_ids = order_modified_children(dom, styles, parent);

    let mut inline_group = Vec::new();
    for child in child_ids {
        if scope
            .stacking_roots
            .is_some_and(|roots| roots.contains(&child))
        {
            continue;
        }
        if is_inline_node(dom, styles, child) {
            inline_group.push(child);
            continue;
        }
        emit_inline_group(
            dom,
            styles,
            fragments,
            &inline_group,
            scope,
            text,
            list,
            scroll_offsets,
            deferred_collapsed.as_deref_mut(),
        );
        inline_group.clear();
        emit_normal_node(
            dom,
            styles,
            fragments,
            child,
            scope,
            text,
            list,
            scroll_offsets,
            deferred_collapsed.as_deref_mut(),
        );
    }
    emit_inline_group(
        dom,
        styles,
        fragments,
        &inline_group,
        scope,
        text,
        list,
        scroll_offsets,
        deferred_collapsed,
    );
}

fn positioned_inline_overlay_is_covered<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    siblings: &[D::NodeId],
    index: usize,
    child: D::NodeId,
) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    // The retained text backend blends glyph edges.  When a later positioned
    // inline occupies the same rectangle, keeping the earlier text underneath
    // leaks its color through those anti-aliased edge pixels.  CSS paints the
    // later overlay as the visible result, so drop the covered earlier run.
    let Some(style) = styles.get(child) else {
        return false;
    };
    if !matches!(style.position, Position::Absolute | Position::Fixed) {
        return false;
    }
    // This shortcut exists only for overlapping positioned inline text runs.
    // A table is a structural paint root: its text and column backgrounds must
    // remain available for normal stacking and glyph-edge compositing.
    if fragments.table_paint_for_node(child).is_some() {
        return false;
    }
    if subtree_has_visible_box_decoration(dom, styles, child) {
        return false;
    }
    let Some(fragment) = fragments.get(child) else {
        return false;
    };
    siblings[index.saturating_add(1)..].iter().any(|later| {
        let Some(later_style) = styles.get(*later) else {
            return false;
        };
        if later_style.display == Display::None
            || !matches!(later_style.position, Position::Absolute | Position::Fixed)
            || !has_text_descendant(dom, *later)
        {
            return false;
        }
        let Some(later_fragment) = fragments.get(*later) else {
            return false;
        };
        same_fragment(fragment, later_fragment)
    })
}

fn subtree_has_visible_box_decoration<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    id: D::NodeId,
) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if dom.kind(id) == NodeKind::Element {
        let Some(style) = styles.get(id) else {
            return false;
        };
        if style.display == Display::None || style.visibility != Visibility::Visible {
            return false;
        }
        if has_visible_box_decoration(style) {
            return true;
        }
    }
    dom.flat_children(id)
        .any(|child| subtree_has_visible_box_decoration(dom, styles, child))
}

fn has_text_descendant<D>(dom: &D, id: D::NodeId) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy,
{
    dom.kind(id) == NodeKind::Text && dom.text(id).is_some_and(|text| !text.trim().is_empty())
        || dom
            .flat_children(id)
            .any(|child| has_text_descendant(dom, child))
}

fn same_fragment(left: &Fragment, right: &Fragment) -> bool {
    (left.x - right.x).abs() <= 0.5
        && (left.y - right.y).abs() <= 0.5
        && (left.width - right.width).abs() <= 0.5
        && (left.height - right.height).abs() <= 0.5
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StackingOrder {
    Positioned,
    Context(i32),
}

impl StackingOrder {
    pub(crate) fn level(self) -> i32 {
        match self {
            Self::Positioned => 0,
            Self::Context(level) => level,
        }
    }
}

pub(crate) fn stacking_order<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    id: D::NodeId,
    flex_grid_item: bool,
) -> Option<StackingOrder>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let style = styles.get(id)?;
    if matches!(style.display, Display::None | Display::Contents)
        || style.visibility != Visibility::Visible
    {
        return None;
    }
    if let Some(level) = z_index_stacking_level(styles, id, flex_grid_item) {
        return Some(StackingOrder::Context(level));
    }
    let context =
        TransformContextFacts::for_box(style, is_replaced_element(dom, id), flex_grid_item);
    if style.opacity.value() < 1.0
        || !style.filter.is_none()
        || context.establishes_stacking_context()
        || !style.clip_path.is_none()
        || matches!(style.position, Position::Fixed | Position::Sticky)
    {
        Some(StackingOrder::Context(0))
    } else {
        matches!(style.position, Position::Absolute | Position::Relative)
            .then_some(StackingOrder::Positioned)
    }
}

/// The perspective an element establishes for its children, in the document
/// coordinates every fragment already uses.
fn perspective_matrix(
    style: &ComputedValues,
    fragment: &Fragment,
    context: TransformContextFacts,
) -> Option<Matrix3D> {
    if !context.provides_perspective() {
        return None;
    }
    let em = used_font_size(style);
    let depth = style.perspective.depth_px(em)?;
    let (x, y) = style
        .perspective_origin
        .used(em, fragment.width, fragment.height);
    let origin = (fragment.x + x, fragment.y + y);
    let perspective = Matrix3D::perspective(depth)?;
    Some(
        Matrix3D::translation(origin.0, origin.1, 0.0)
            .multiply(&perspective)
            .multiply(&Matrix3D::translation(-origin.0, -origin.1, 0.0)),
    )
}

/// Whether a parent extends its 3D rendering context to its children.
fn extends_3d_context(parent: Option<TransformParent<'_>>) -> bool {
    parent.is_some_and(|(_, _, context)| context.preserves_3d())
}

/// Whether this element's own matrix is projected into its parent's plane
/// before the renderer composes it.
///
/// Flattening is defined on the *accumulated* matrix at a `flat` boundary,
/// not per element. The renderer composes the pushed 4x4s and projects the
/// product, so projecting here reproduces that: a box that neither extends a
/// 3D context nor sits inside one is the boundary, and everything above and
/// below it keeps composing in 3D.
fn flattens_own_matrix(
    context: TransformContextFacts,
    parent: Option<TransformParent<'_>>,
) -> bool {
    !context.preserves_3d() && !extends_3d_context(parent)
}

/// The element's own accumulated 4x4 in document coordinates: the parent's
/// perspective over `transform-origin` over the spec's individual-property
/// order — translate, rotate, scale, then the `transform` list.
///
/// The result is unflattened. `transform_spec` flattens it when the element is
/// outside a 3D rendering context, and the perspective gap is read from the
/// unflattened form because flattening is what discards the divide.
pub(crate) fn element_matrix(
    style: &ComputedValues,
    fragment: &Fragment,
    parent: Option<TransformParent<'_>>,
    context: TransformContextFacts,
) -> Option<(LayoutPoint, Matrix3D)> {
    if !context.paints_own_transform() {
        return None;
    }
    let em = used_font_size(style);
    let reference_box = (fragment.width, fragment.height);
    let mut authored = Matrix3D::IDENTITY;
    for step in [
        style.translate.to_matrix_3d(em, reference_box),
        style.rotate.to_matrix_3d(),
        style.scale.to_matrix_3d(),
        style.transform.to_matrix_3d(em, reference_box),
    ]
    .into_iter()
    .flatten()
    {
        authored = authored.multiply(&step);
    }

    let (origin_x, origin_y) = style
        .transform_origin
        .used_2d(em, fragment.width, fragment.height);
    let origin_z = {
        let z = style.transform_origin.z;
        z.unit.to_px(z.value, em, 16.0)
    };
    let origin = LayoutPoint::new(fragment.x + origin_x, fragment.y + origin_y);
    let mut matrix = Matrix3D::translation(origin.x, origin.y, origin_z)
        .multiply(&authored)
        .multiply(&Matrix3D::translation(-origin.x, -origin.y, -origin_z));
    if let Some(perspective) =
        parent.and_then(|(style, fragment, context)| perspective_matrix(style, fragment, context))
    {
        matrix = perspective.multiply(&matrix);
    }
    matrix.is_finite().then_some((origin, matrix))
}

fn layout_transform(matrix: &Matrix3D) -> LayoutTransform {
    let c = matrix.0;
    LayoutTransform::new(
        c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], c[8], c[9], c[10], c[11], c[12], c[13],
        c[14], c[15],
    )
}

fn scroll_spec(offset: (f32, f32)) -> Option<TransformSpec> {
    if offset.0 == 0.0 && offset.1 == 0.0 {
        return None;
    }
    Some(TransformSpec {
        origin: LayoutPoint::new(0.0, 0.0),
        transform: LayoutTransform::translation(-offset.0, -offset.1, 0.0),
        kind: TransformKind::Standard,
    })
}

/// The element's transform as the shared paint and hit-test command.
///
/// `TransformSpec` applies its matrix and then its placement origin, so the
/// origin translation is factored back out of the accumulated matrix here.
/// Both consumers read the same cells, which is what keeps paint and input
/// agreeing about where a transformed box is.
pub(crate) fn transform_spec(
    style: &ComputedValues,
    fragment: &Fragment,
    parent: Option<TransformParent<'_>>,
    context: TransformContextFacts,
) -> Option<TransformSpec> {
    let (origin, matrix) = element_matrix(style, fragment, parent, context)?;
    // CSS Transforms 2: a box that is not part of a 3D rendering context has
    // its transform flattened. The renderer composes the pushed 4x4s, so the
    // flattening has to happen here rather than at rasterization.
    let matrix = if flattens_own_matrix(context, parent) {
        Matrix3D::from(matrix.to_affine_2d())
    } else {
        matrix
    };
    let transform = Matrix3D::translation(-origin.x, -origin.y, 0.0).multiply(&matrix);
    Some(TransformSpec {
        origin,
        transform: layout_transform(&transform),
        kind: TransformKind::Standard,
    })
}

/// The product of every transform-establishing ancestor's matrix down to and
/// including `id`, in document coordinates. Depth sorting and backface culling
/// both need the accumulated space rather than the element's own.
pub(crate) fn accumulated_matrix<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    scope: MatrixScope,
) -> Matrix3D
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut chain = Vec::new();
    let mut cursor = Some(id);
    while let Some(node) = cursor {
        chain.push(node);
        let parent = generated_parent_node(fragments, node);
        cursor = match scope {
            MatrixScope::Document => parent,
            // Only the transforms inside the element's own 3D rendering
            // context count; the walk stops at the flat boundary above it.
            MatrixScope::RenderingContext => parent.filter(|parent| {
                transform_context_for_node(dom, styles, fragments, *parent)
                    .is_some_and(TransformContextFacts::preserves_3d)
            }),
        };
    }
    let mut accumulated = Matrix3D::IDENTITY;
    // Outermost first, so an ancestor's matrix wraps its descendants'.
    for node in chain.into_iter().rev() {
        let Some(style) = styles.get(node) else {
            continue;
        };
        let Some(fragment) = fragments.get(node) else {
            continue;
        };
        let fragment: &Fragment = fragment;
        let parent = transform_parent(dom, styles, fragments, node);
        let Some(context) = transform_context_for_node(dom, styles, fragments, node) else {
            continue;
        };
        if let Some((_, matrix)) = element_matrix(style, fragment, parent, context) {
            let matrix = if flattens_own_matrix(context, parent) {
                Matrix3D::from(matrix.to_affine_2d())
            } else {
                matrix
            };
            accumulated = accumulated.multiply(&matrix);
        }
    }
    accumulated
}

/// How far up the tree an accumulated matrix reaches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MatrixScope {
    /// Every ancestor, which is what the renderer composes.
    Document,
    /// Only the element's own 3D rendering context, which is what CSS
    /// Transforms 2 defines `backface-visibility` against.
    RenderingContext,
}

/// Supported transform facts for the node's normalized generated box.
pub(crate) fn transform_context_for_node<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
) -> Option<TransformContextFacts>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let style = styles.get(id)?;
    Some(TransformContextFacts::for_box(
        style,
        is_replaced_element(dom, id),
        is_blockified_item(fragments, id),
    ))
}

/// The parent style and fragment a transform needs for its perspective.
type TransformParent<'a> = (&'a ComputedValues, &'a Fragment, TransformContextFacts);

pub(crate) fn transform_parent<'a, D>(
    dom: &D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &'a LiveryLayout<D::NodeId>,
    id: D::NodeId,
) -> Option<TransformParent<'a>>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let parent = generated_parent_node(fragments, id)?;
    // `fragments.get` yields a tree fragment; the deref is the physical rect
    // every transform helper here reads.
    let fragment: &Fragment = fragments.get(parent)?;
    let style = styles.get(parent)?;
    let context = transform_context_for_node(dom, styles, fragments, parent)?;
    Some((style, fragment, context))
}

/// Whether `backface-visibility: hidden` culls this box.
///
/// The test is the Z of the cross product of the accumulated X and Y axes,
/// which is the determinant of the projected affine part: negative means the
/// box's front face has turned away from the viewer.
pub(crate) fn culled_by_backface<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let Some(style) = styles.get(id) else {
        return false;
    };
    if style.backface_visibility != BackfaceVisibility::Hidden {
        return false;
    }
    accumulated_matrix(dom, styles, fragments, id, MatrixScope::RenderingContext).front_facing_z()
        < 0.0
}

/// The depth of a box's transform origin in its 3D rendering context. A
/// `preserve-3d` parent paints its participating boxes in this order.
fn transformed_depth<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
) -> f32
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let Some(fragment) = fragments.get(id) else {
        return 0.0;
    };
    let fragment: &Fragment = fragment;
    let matrix = accumulated_matrix(dom, styles, fragments, id, MatrixScope::Document);
    let (x, y) = (
        fragment.x + fragment.width / 2.0,
        fragment.y + fragment.height / 2.0,
    );
    let depth = matrix.at(2, 0) * x + matrix.at(2, 1) * y + matrix.at(2, 3);
    if depth.is_finite() { depth } else { 0.0 }
}

/// Record the affine approximation of a non-affine matrix as a named gap.
fn record_transform_gap(matrix: &Matrix3D, fragment: &Fragment, list: &mut PaintBuilder<'_>) {
    if matrix.is_affine() {
        return;
    }
    let gap = TransformGap {
        kind: TransformGapKind::PerspectiveDivide,
        border_rect: LayoutRect::new(
            LayoutPoint::new(fragment.x, fragment.y),
            LayoutPoint::new(fragment.x + fragment.width, fragment.y + fragment.height),
        ),
        projection: [matrix.at(3, 0), matrix.at(3, 1), matrix.at(3, 2)],
    };
    if !list.transform_gaps.contains(&gap) {
        list.transform_gaps.push(gap);
    }
}

pub(crate) fn descendant_clip(
    style: &ComputedValues,
    fragment: &Fragment,
    viewport: DeviceIntSize,
) -> Option<ClipSpec> {
    let clips_x = clips_overflow(style.overflow_x);
    let clips_y = clips_overflow(style.overflow_y);
    if !clips_x && !clips_y {
        return None;
    }
    let em = used_font_size(style);
    let left = border_width_px(style.border_left_style, style.border_left_width, em);
    let right = border_width_px(style.border_right_style, style.border_right_width, em);
    let top = border_width_px(style.border_top_style, style.border_top_width, em);
    let bottom = border_width_px(style.border_bottom_style, style.border_bottom_width, em);
    let min_x = if clips_x { fragment.x + left } else { 0.0 };
    let max_x = if clips_x {
        (fragment.x + fragment.width - right).max(min_x)
    } else {
        viewport.width as f32
    };
    let min_y = if clips_y { fragment.y + top } else { 0.0 };
    let max_y = if clips_y {
        (fragment.y + fragment.height - bottom).max(min_y)
    } else {
        viewport.height as f32
    };
    Some(ClipSpec {
        kind: ClipKind::Rect(LayoutRect::new(
            LayoutPoint::new(min_x, min_y),
            LayoutPoint::new(max_x, max_y),
        )),
    })
}

pub(crate) fn polygon_clip(style: &ComputedValues, fragment: &Fragment) -> Option<ClipSpec> {
    let points = style
        .clip_path
        .polygon_points(fragment.width, fragment.height)?;
    let (first, rest) = points.split_first()?;
    let mut commands = Vec::with_capacity(points.len() + 1);
    commands.push(PathCommand::MoveTo(LayoutPoint::new(
        fragment.x + first.0,
        fragment.y + first.1,
    )));
    commands.extend(
        rest.iter()
            .map(|(x, y)| PathCommand::LineTo(LayoutPoint::new(fragment.x + x, fragment.y + y))),
    );
    commands.push(PathCommand::Close);
    Some(ClipSpec {
        kind: ClipKind::Path(PathData { commands }),
    })
}

fn clips_overflow(overflow: CssOverflow) -> bool {
    overflow != CssOverflow::Visible
}

#[allow(clippy::too_many_arguments)]
fn emit_inline_group<'a, D>(
    dom: &D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    roots: &[D::NodeId],
    scope: PaintScope<'a, D::NodeId>,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    mut deferred_collapsed: Option<&mut DeferredCollapsedBorders<'_>>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if roots.is_empty() {
        return;
    }
    if inline_group_enters_foreground(dom, fragments, roots)
        && let Some(deferred) = deferred_collapsed.as_deref_mut()
    {
        deferred.flush(styles, fragments, list);
    }
    if let Some(first_line) = roots
        .iter()
        .filter_map(|root| text.frame.first_inline_line(*root))
        .min_by(|left, right| left.total_cmp(right))
    {
        for root in roots {
            emit_inline_descendant_decorations(
                dom,
                styles,
                fragments,
                *root,
                scope.stacking_roots,
                first_line,
                text.frame,
                list,
            );
        }
    }
    // A decoration that begins on a later line paints at its source-order walk
    // (so its border can bleed over the preceding line box). The group's text
    // stream drains at the first text node, so it must hold back the runs on
    // and after that line until the walk reaches the decoration; otherwise the
    // later background would paint over its own line's text.
    let mut deferred_scope = false;
    if let Some(first_line) = roots
        .iter()
        .filter_map(|root| text.frame.first_inline_line(*root))
        .min_by(|left, right| left.total_cmp(right))
    {
        let mut elements = Vec::new();
        let mut sources = Vec::new();
        for root in roots {
            collect_deferred_inline_decorations(
                dom,
                styles,
                *root,
                scope.stacking_roots,
                first_line,
                text.frame,
                &mut elements,
                &mut sources,
            );
        }
        deferred_scope = text.frame.begin_deferred_decorations(&sources, elements);
    }
    for root in roots {
        if scope
            .stacking_roots
            .is_some_and(|excluded| excluded.contains(root))
        {
            continue;
        }
        emit_normal_node(
            dom,
            styles,
            fragments,
            *root,
            scope,
            text,
            list,
            scroll_offsets,
            deferred_collapsed.as_deref_mut(),
        );
    }
    if deferred_scope {
        text.frame.end_deferred_decorations(list.commands.edit());
    }
}

/// Collect the inline elements whose decoration the prepass skips because it
/// begins after `first_line`, and the text nodes in the same inline run.
/// Mirrors the traversal of [`emit_inline_descendant_decorations`].
#[allow(clippy::too_many_arguments)]
fn collect_deferred_inline_decorations<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    id: D::NodeId,
    stacking_roots: Option<&HashSet<D::NodeId>>,
    first_line: f32,
    frame: &TextFrame<D::NodeId>,
    elements: &mut Vec<(D::NodeId, f32)>,
    sources: &mut Vec<D::NodeId>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if stacking_roots.is_some_and(|roots| roots.contains(&id)) {
        return;
    }
    match dom.kind(id) {
        NodeKind::Text => sources.push(id),
        NodeKind::Element => {
            let Some(style) = styles.get(id) else {
                return;
            };
            if style.display == Display::None {
                return;
            }
            if let Some(line) = frame.first_inline_line(id)
                && (line - first_line).abs() > 0.5
            {
                elements.push((id, line));
            }
            if style.display == Display::Inline {
                for child in dom.flat_children(id) {
                    if is_inline_node(dom, styles, child) {
                        collect_deferred_inline_decorations(
                            dom,
                            styles,
                            child,
                            stacking_roots,
                            first_line,
                            frame,
                            elements,
                            sources,
                        );
                    }
                }
            }
        },
        _ => {},
    }
}

/// Table fixup retains row and cell boxes in the structural paint model, even
/// where the DOM-side cascade has not supplied their table display keyword.
/// They can therefore arrive in an inline group. Those structural nodes and
/// their formatting whitespace must not advance the collapsed-border phase;
/// the first real inline foreground descendant does.
fn inline_group_enters_foreground<D>(
    dom: &D,
    fragments: &LiveryLayout<D::NodeId>,
    roots: &[D::NodeId],
) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    roots.iter().copied().any(|root| {
        if fragments.table_paint_manages_node(root) {
            return false;
        }
        match dom.kind(root) {
            NodeKind::Text => dom.text(root).is_some_and(|text| !text.trim().is_empty()),
            NodeKind::Element => true,
            _ => false,
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_inline_descendant_decorations<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    stacking_roots: Option<&HashSet<D::NodeId>>,
    first_line: f32,
    frame: &mut TextFrame<D::NodeId>,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if stacking_roots.is_some_and(|roots| roots.contains(&id))
        || frame
            .first_inline_line(id)
            .is_some_and(|line| (line - first_line).abs() > 0.5)
    {
        return;
    }
    let NodeKind::Element = dom.kind(id) else {
        return;
    };
    let Some(style) = styles.get(id) else {
        return;
    };
    if style.display == Display::None {
        return;
    }
    emit_inline_element_decoration(frame, fragments, id, style, list);
    if style.display == Display::Inline {
        for child in dom.flat_children(id) {
            if is_inline_node(dom, styles, child) {
                emit_inline_descendant_decorations(
                    dom,
                    styles,
                    fragments,
                    child,
                    stacking_roots,
                    first_line,
                    frame,
                    list,
                );
            }
        }
    }
}

fn emit_inline_element_decoration<Id>(
    frame: &mut TextFrame<Id>,
    fragments: &LiveryLayout<Id>,
    id: Id,
    style: &ComputedValues,
    list: &mut PaintBuilder<'_>,
) where
    Id: Copy + Eq + Hash,
{
    let paintable = frame
        .inline_fragments(id)
        .map(|inline_fragments| {
            inline_fragments
                .iter()
                .copied()
                .filter(paintable_fragment)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !paintable.is_empty() {
        if !frame.mark_decoration_painted(id) {
            return;
        }
        let last = paintable.len().saturating_sub(1);
        for (index, fragment) in paintable.iter().enumerate() {
            emit_shadow(list, style, fragment, BoxShadowClipMode::Outset);
            emit_background(list, style, fragment);
            emit_shadow(list, style, fragment, BoxShadowClipMode::Inset);
            emit_inline_border(list, style, fragment, index == 0, index == last);
        }
    } else if matches!(style.display, Display::InlineBlock | Display::InlineGrid)
        && let Some(fragment) = fragments
            .get(id)
            .filter(|fragment| paintable_fragment(fragment))
        && frame.mark_decoration_painted(id)
    {
        emit_shadow(list, style, fragment, BoxShadowClipMode::Outset);
        emit_background(list, style, fragment);
        emit_shadow(list, style, fragment, BoxShadowClipMode::Inset);
        emit_border(list, style, fragment);
    }
}

fn emit_inline_replaced_image<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    frame: &TextFrame<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    style: &ComputedValues,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let Some(url) = replaced_image_url(dom, id) else {
        return;
    };
    let Some(source) = list.document_replaced_for(&url) else {
        return;
    };
    let basis = padding_percentage_basis(dom, styles, fragments, id);
    let paintable = frame
        .inline_fragments(id)
        .map(|fragments| fragments.to_vec())
        .or_else(|| {
            fragments
                .get(id)
                .map(|fragment| vec![fragment.physical_rect()])
        })
        .unwrap_or_default();
    for fragment in paintable
        .iter()
        .filter(|fragment| paintable_fragment(fragment))
    {
        list.push_replaced(
            &source,
            replaced_content_rect(style, bounds(fragment), basis),
        );
    }
}

/// Replaced content fills the content box, inside padding and border.
fn replaced_content_rect(
    style: &ComputedValues,
    border_rect: LayoutRect,
    percentage_basis: Option<f32>,
) -> LayoutRect {
    let Some(basis) = percentage_basis else {
        return background_box_rect(style, border_rect, BackgroundBox::ContentBox);
    };
    let em = used_font_size(style);
    let side = |border_style, border_width, padding: livery::values::LengthPercentage| {
        border_width_px(border_style, border_width, em) + length_percentage_px(padding, em, basis)
    };
    inset_rect(
        border_rect,
        side(
            style.border_left_style,
            style.border_left_width,
            style.padding_left.0,
        ),
        side(
            style.border_top_style,
            style.border_top_width,
            style.padding_top.0,
        ),
        side(
            style.border_right_style,
            style.border_right_width,
            style.padding_right.0,
        ),
        side(
            style.border_bottom_style,
            style.border_bottom_width,
            style.padding_bottom.0,
        ),
    )
}

/// Padding percentages resolve against the containing block's inline size
/// (CSS Writing Modes 4): the parent's content box on its inline axis, the
/// basis Buckram's block lane lays the box out with.
fn padding_percentage_basis<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
) -> Option<f32>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let parent = dom.parent(id)?;
    let style = styles.get(parent)?;
    let rect = fragments.principal_fragment(parent)?;
    let vertical = style.writing_mode.is_vertical();
    let outer = if vertical { rect.height } else { rect.width };
    let em = used_font_size(style);
    // The parent's own percentage edges take the same basis from its
    // containing block; its border box is the closest known stand-in.
    let edge = |border_style, border_width, padding: livery::values::LengthPercentage| {
        border_width_px(border_style, border_width, em) + length_percentage_px(padding, em, outer)
    };
    let edges = if vertical {
        edge(
            style.border_top_style,
            style.border_top_width,
            style.padding_top.0,
        ) + edge(
            style.border_bottom_style,
            style.border_bottom_width,
            style.padding_bottom.0,
        )
    } else {
        edge(
            style.border_left_style,
            style.border_left_width,
            style.padding_left.0,
        ) + edge(
            style.border_right_style,
            style.border_right_width,
            style.padding_right.0,
        )
    };
    Some((outer - edges).max(0.0))
}

fn emit_replaced_image<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    list: &mut PaintBuilder<'_>,
    id: D::NodeId,
    style: &ComputedValues,
    fragment: &Fragment,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let Some(url) = replaced_image_url(dom, id) else {
        return;
    };
    let Some(source) = list.document_replaced_for(&url) else {
        return;
    };
    let basis = padding_percentage_basis(dom, styles, fragments, id);
    let radius = border_radius(style, fragment);
    if !radius.is_zero() {
        list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
            kind: ClipKind::RoundedRect {
                rect: bounds(fragment),
                radius,
                clip_out: false,
            },
        }));
    }
    list.push_replaced(
        &source,
        replaced_content_rect(style, bounds(fragment), basis),
    );
    if !radius.is_zero() {
        list.commands.edit().push(PaintCmd::PopClip);
    }
}

fn replaced_image_url<D>(dom: &D, id: D::NodeId) -> Option<String>
where
    D: LayoutDom,
    D::NodeId: Copy,
{
    if dom.kind(id) != NodeKind::Element
        || !dom
            .element_name(id)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("img"))
    {
        return None;
    }
    dom.attributes(id).find_map(|attribute| {
        (attribute.name.ns.as_str().is_empty()
            && attribute.name.local.as_str().eq_ignore_ascii_case("src"))
        .then(|| attribute.value.to_owned())
    })
}

fn is_inline_node<D>(dom: &D, styles: &StylePlane<D::NodeId>, id: D::NodeId) -> bool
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
                        !is_inline_node(dom, styles, child)
                            && !styles
                                .get(child)
                                .is_some_and(|child_style| child_style.display == Display::None)
                    }))
        }),
        _ => false,
    }
}

fn paintable_fragment(fragment: &Fragment) -> bool {
    fragment.width.is_finite()
        && fragment.height.is_finite()
        && fragment.width > 0.0
        && fragment.height > 0.0
}

fn is_text_control_projection<D: LayoutDom>(dom: &D, id: D::NodeId) -> bool {
    let Some(name) = dom.element_name(id) else {
        return false;
    };
    if name.ns.as_str() != "http://www.w3.org/1999/xhtml" {
        return false;
    }
    match name.local.as_str().to_ascii_lowercase().as_str() {
        "textarea" => dom.form_control_state(id).is_some(),
        "input" => {
            let raw_type = dom
                .attribute(id, &Namespace::default(), &LocalName::from("type"))
                .map(str::to_ascii_lowercase);
            let input_type = raw_type
                .as_deref()
                .filter(|value| {
                    matches!(
                        *value,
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
                .unwrap_or("text");
            matches!(
                input_type,
                "text" | "search" | "email" | "url" | "tel" | "password" | "number"
            )
        },
        _ => false,
    }
}

pub(crate) fn bounds(fragment: &Fragment) -> LayoutRect {
    LayoutRect::new(
        LayoutPoint::new(fragment.x, fragment.y),
        LayoutPoint::new(fragment.x + fragment.width, fragment.y + fragment.height),
    )
}

/// Paint the CSS canvas background before the document tree and return the
/// element whose used background becomes transparent.
///
/// CSS Backgrounds 3 section 2.11 selects the document element, except that
/// an HTML document with a transparent, image-free `html` background takes the
/// first `body` child's background instead. The painting area is the viewport;
/// image sizing and positioning still use the root element's box.
fn emit_canvas_background<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    list: &mut PaintBuilder<'_>,
) -> Option<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let root = crate::principal_flow::document_element(dom)?;

    let root_style = styles.get(root)?;
    // CSS Backgrounds 3 section 2.11: if the element selected as the
    // canvas-background source has `display: none`, the canvas background is
    // transparent. There is no generated box whose absence may be replaced by
    // the viewport here.
    if root_style.display == Display::None {
        return None;
    }
    let html_body = crate::principal_flow::html_body(dom, root);
    let (source, source_style) = if has_background(root_style) {
        (root, root_style)
    } else if let Some(body) = html_body {
        let body_style = styles.get(body)?;
        if root_style.contain.is_active()
            || body_style.contain.is_active()
            || !generates_visible_box(body_style)
            || !has_background(body_style)
        {
            return None;
        }
        (body, body_style)
    } else {
        return None;
    };

    let canvas = Fragment {
        x: 0.0,
        y: 0.0,
        width: list.viewport.width.max(0) as f32,
        height: list.viewport.height.max(0) as f32,
    };
    let positioning = fragments
        .get(root)
        .map(|fragment| fragment.physical_rect())
        .unwrap_or(canvas);
    let canvas_rect = bounds(&canvas);
    let positioning = bounds(&positioning);
    let positioning = if source_style.background_attachment == BackgroundAttachment::Fixed {
        canvas_rect
    } else {
        background_box_rect(source_style, positioning, source_style.background_origin)
    };
    let color = resolve_color(&source_style.background_color);
    if color.a > 0.0 {
        debug_assert!(
            list.commands.is_empty(),
            "canvas colour precedes document paint"
        );
        list.commands.edit().push(PaintCmd::DrawRect(RectItem {
            placement: CommonPlacement::new(bounds(&canvas)),
            color,
        }));
        list.has_canvas_color = true;
    }
    emit_background_image_in(list, source_style, positioning, canvas_rect);
    Some(source)
}

fn generates_visible_box(style: &ComputedValues) -> bool {
    !matches!(style.display, Display::None | Display::Contents)
        && style.visibility == Visibility::Visible
}

fn has_background(style: &ComputedValues) -> bool {
    !matches!(style.background_image, BackgroundImage::None)
        || resolve_color(&style.background_color).a > 0.0
}

fn emit_background(list: &mut PaintBuilder<'_>, style: &ComputedValues, fragment: &Fragment) {
    if style.background_clip == BackgroundBox::Text {
        return;
    }
    let color = resolve_color(&style.background_color);
    let radius = border_radius(style, fragment);
    let has_image = !matches!(&style.background_image, BackgroundImage::None);
    if color.a <= 0.0 && !has_image {
        return;
    }
    if !radius.is_zero() {
        list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
            kind: ClipKind::RoundedRect {
                rect: bounds(fragment),
                radius,
                clip_out: false,
            },
        }));
    }
    let painting_rect = background_box_rect(style, bounds(fragment), style.background_clip);
    if style.background_clip != BackgroundBox::BorderBox {
        list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
            kind: ClipKind::Rect(painting_rect),
        }));
    }
    if color.a > 0.0 && !painting_rect.is_empty() {
        list.commands.edit().push(PaintCmd::DrawRect(RectItem {
            placement: CommonPlacement::new(painting_rect),
            color,
        }));
    }
    emit_background_image_in(
        list,
        style,
        if style.background_attachment == BackgroundAttachment::Fixed {
            LayoutRect::new(
                LayoutPoint::zero(),
                LayoutPoint::new(list.viewport.width as f32, list.viewport.height as f32),
            )
        } else {
            background_box_rect(style, bounds(fragment), style.background_origin)
        },
        painting_rect,
    );
    if style.background_clip != BackgroundBox::BorderBox {
        list.commands.edit().push(PaintCmd::PopClip);
    }
    if !radius.is_zero() {
        list.commands.edit().push(PaintCmd::PopClip);
    }
}

fn emit_background_image_in(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    positioning_rect: LayoutRect,
    painting_rect: LayoutRect,
) {
    match &style.background_image {
        BackgroundImage::None => {},
        BackgroundImage::LinearGradient { from, to } => {
            let em = used_font_size(style);
            let (mut tile_width, mut tile_height) =
                used_gradient_size(style.background_size, positioning_rect.size(), em);
            if tile_width <= 0.0 || tile_height <= 0.0 {
                return;
            }
            if style.background_repeat.x == RepeatStyle::Round {
                tile_width = rounded_tile_size(positioning_rect.width(), tile_width);
            }
            if style.background_repeat.y == RepeatStyle::Round {
                tile_height = rounded_tile_size(positioning_rect.height(), tile_height);
            }
            let offset_x = resolve_length_percentage(
                style.background_position.x,
                positioning_rect.width() - tile_width,
                em,
            );
            let offset_y = resolve_length_percentage(
                style.background_position.y,
                positioning_rect.height() - tile_height,
                em,
            );
            let xs = background_axis_tiles(
                positioning_rect.min.x,
                positioning_rect.width(),
                painting_rect.min.x,
                painting_rect.max.x,
                tile_width,
                offset_x,
                style.background_repeat.x,
            );
            let ys = background_axis_tiles(
                positioning_rect.min.y,
                positioning_rect.height(),
                painting_rect.min.y,
                painting_rect.max.y,
                tile_height,
                offset_y,
                style.background_repeat.y,
            );
            list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
                kind: ClipKind::Rect(painting_rect),
            }));
            for x in xs {
                for &y in &ys {
                    let tile = LayoutRect::new(
                        LayoutPoint::new(x, y),
                        LayoutPoint::new(x + tile_width, y + tile_height),
                    );
                    list.commands
                        .edit()
                        .push(PaintCmd::DrawLinearGradient(LinearGradientItem {
                            placement: CommonPlacement::new(tile),
                            gradient: LinearGradientPayload {
                                start_point: LayoutPoint::new(x + tile_width * 0.5, y),
                                end_point: LayoutPoint::new(x + tile_width * 0.5, y + tile_height),
                                extend_mode: ExtendMode::Clamp,
                                stops: vec![
                                    GradientStop {
                                        offset: 0.0,
                                        color: resolve_color(from),
                                    },
                                    GradientStop {
                                        offset: 1.0,
                                        color: resolve_color(to),
                                    },
                                ],
                            },
                            tile_size: tile.size(),
                            tile_spacing: LayoutSize::zero(),
                        }));
                }
            }
            list.commands.edit().push(PaintCmd::PopClip);
        },
        BackgroundImage::Url(url) => {
            let Some(image_key) = list.image_key_for(url) else {
                return;
            };
            let Some((image_width, image_height)) = list.image_size(image_key) else {
                return;
            };
            let em = used_font_size(style);
            let (mut tile_width, mut tile_height) = used_background_size(
                style.background_size,
                positioning_rect.size(),
                image_width,
                image_height,
                em,
            );
            if tile_width <= 0.0 || tile_height <= 0.0 {
                return;
            }
            if style.background_repeat.x == RepeatStyle::Round {
                tile_width = rounded_tile_size(positioning_rect.width(), tile_width);
            }
            if style.background_repeat.y == RepeatStyle::Round {
                tile_height = rounded_tile_size(positioning_rect.height(), tile_height);
            }
            let offset_x = resolve_length_percentage(
                style.background_position.x,
                positioning_rect.size().width - tile_width,
                em,
            );
            let offset_y = resolve_length_percentage(
                style.background_position.y,
                positioning_rect.size().height - tile_height,
                em,
            );
            let xs = background_axis_tiles(
                positioning_rect.min.x,
                positioning_rect.width(),
                painting_rect.min.x,
                painting_rect.max.x,
                tile_width,
                offset_x,
                style.background_repeat.x,
            );
            let ys = background_axis_tiles(
                positioning_rect.min.y,
                positioning_rect.height(),
                painting_rect.min.y,
                painting_rect.max.y,
                tile_height,
                offset_y,
                style.background_repeat.y,
            );
            list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
                kind: ClipKind::Rect(painting_rect),
            }));
            for x in xs {
                for &y in &ys {
                    let placement = LayoutRect::new(
                        LayoutPoint::new(x, y),
                        LayoutPoint::new(x + tile_width, y + tile_height),
                    );
                    list.commands.edit().push(PaintCmd::DrawImage(ImageItem {
                        placement: CommonPlacement::new(placement),
                        image_key,
                        image_rendering: ImageRendering::Auto,
                        alpha_type: AlphaType::Alpha,
                        color: ColorF::WHITE,
                    }));
                }
            }
            list.commands.edit().push(PaintCmd::PopClip);
        },
    }
}

fn background_box_rect(
    style: &ComputedValues,
    border_rect: LayoutRect,
    background_box: BackgroundBox,
) -> LayoutRect {
    if background_box == BackgroundBox::BorderBox {
        return border_rect;
    }
    let em = used_font_size(style);
    let border_left = border_width_px(style.border_left_style, style.border_left_width, em);
    let border_right = border_width_px(style.border_right_style, style.border_right_width, em);
    let border_top = border_width_px(style.border_top_style, style.border_top_width, em);
    let border_bottom = border_width_px(style.border_bottom_style, style.border_bottom_width, em);
    let mut left = border_left;
    let mut right = border_right;
    let mut top = border_top;
    let mut bottom = border_bottom;
    if background_box == BackgroundBox::ContentBox {
        let basis = border_rect.width();
        left += length_percentage_px(style.padding_left.0, em, basis);
        right += length_percentage_px(style.padding_right.0, em, basis);
        top += length_percentage_px(style.padding_top.0, em, basis);
        bottom += length_percentage_px(style.padding_bottom.0, em, basis);
    }
    inset_rect(border_rect, left, top, right, bottom)
}

fn inset_rect(rect: LayoutRect, left: f32, top: f32, right: f32, bottom: f32) -> LayoutRect {
    let min = LayoutPoint::new(rect.min.x + left.max(0.0), rect.min.y + top.max(0.0));
    let max = LayoutPoint::new(
        (rect.max.x - right.max(0.0)).max(min.x),
        (rect.max.y - bottom.max(0.0)).max(min.y),
    );
    LayoutRect::new(min, max)
}

fn used_background_size(
    size: BackgroundSize,
    area: LayoutSize,
    intrinsic_width: f32,
    intrinsic_height: f32,
    em: f32,
) -> (f32, f32) {
    let intrinsic_width = intrinsic_width.max(f32::EPSILON);
    let intrinsic_height = intrinsic_height.max(f32::EPSILON);
    match size {
        BackgroundSize::Cover | BackgroundSize::Contain => {
            let x = area.width / intrinsic_width;
            let y = area.height / intrinsic_height;
            let scale = if size == BackgroundSize::Cover {
                x.max(y)
            } else {
                x.min(y)
            };
            (intrinsic_width * scale, intrinsic_height * scale)
        },
        BackgroundSize::Explicit { width, height } => {
            let width = used_background_size_component(width, area.width, em);
            let height = used_background_size_component(height, area.height, em);
            match (width, height) {
                (Some(width), Some(height)) => (width, height),
                (Some(width), None) => (width, intrinsic_height * width / intrinsic_width),
                (None, Some(height)) => (intrinsic_width * height / intrinsic_height, height),
                (None, None) => (intrinsic_width, intrinsic_height),
            }
        },
    }
}

fn used_gradient_size(size: BackgroundSize, area: LayoutSize, em: f32) -> (f32, f32) {
    match size {
        BackgroundSize::Cover | BackgroundSize::Contain => (area.width, area.height),
        BackgroundSize::Explicit { width, height } => (
            used_background_size_component(width, area.width, em).unwrap_or(area.width),
            used_background_size_component(height, area.height, em).unwrap_or(area.height),
        ),
    }
}

fn used_background_size_component(
    component: BackgroundSizeComponent,
    basis: f32,
    em: f32,
) -> Option<f32> {
    match component {
        BackgroundSizeComponent::Auto => None,
        BackgroundSizeComponent::Value(value) => {
            Some(resolve_length_percentage(value, basis, em).max(0.0))
        },
    }
}

fn rounded_tile_size(area: f32, tile: f32) -> f32 {
    let count = (area / tile).round().max(1.0);
    area / count
}

fn background_axis_tiles(
    positioning_min: f32,
    positioning_size: f32,
    painting_min: f32,
    painting_max: f32,
    tile: f32,
    offset: f32,
    repeat: RepeatStyle,
) -> Vec<f32> {
    let positioned = positioning_min + offset;
    match repeat {
        RepeatStyle::NoRepeat => vec![positioned],
        RepeatStyle::Repeat | RepeatStyle::Round => {
            let first = tile_origin(positioned, painting_min, tile, true);
            let count = tile_count(first, painting_max, tile, true);
            (0..count)
                .map(|index| first + index as f32 * tile)
                .collect()
        },
        RepeatStyle::Space => {
            let count = (positioning_size / tile).floor() as usize;
            if count < 2 {
                return vec![positioned];
            }
            let spacing = (positioning_size - count as f32 * tile) / (count - 1) as f32;
            (0..count)
                .map(|index| positioning_min + index as f32 * (tile + spacing))
                .collect()
        },
    }
}

fn resolve_length_percentage(value: LengthPercentage, basis: f32, em: f32) -> f32 {
    match value {
        LengthPercentage::Zero => 0.0,
        LengthPercentage::Length(length) => length.unit.to_px(length.value, em, 16.0),
        LengthPercentage::Percentage(value) => basis * value,
        LengthPercentage::Calc(calc) => {
            calc.percentage * basis + calc.px + calc.em * em + calc.rem * 16.0
        },
        LengthPercentage::Math(math) => LengthPercentage::Math(math).to_px(em, 16.0, basis),
    }
}

fn tile_origin(origin: f32, painting_min: f32, tile: f32, repeated: bool) -> f32 {
    if repeated && tile > 0.0 {
        origin - ((origin - painting_min) / tile).ceil() * tile
    } else {
        origin
    }
}

fn tile_count(first: f32, max: f32, tile: f32, repeated: bool) -> usize {
    if !repeated || tile <= 0.0 {
        return 1;
    }
    ((max - first) / tile).ceil().max(0.0) as usize
}

fn emit_shadow(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    fragment: &Fragment,
    clip_mode: BoxShadowClipMode,
) {
    let CssBoxShadow::Value(shadow) = &style.box_shadow else {
        return;
    };
    if shadow.inset != (clip_mode == BoxShadowClipMode::Inset) {
        return;
    }

    let em = used_font_size(style);
    let length = |value: Length| value.unit.to_px(value.value, em, 16.0);
    let mut box_bounds = bounds(fragment);
    let mut radii = border_radius(style, fragment);
    if shadow.inset {
        let padding = background_box_rect(style, box_bounds, BackgroundBox::PaddingBox);
        let left = padding.min.x - box_bounds.min.x;
        let right = box_bounds.max.x - padding.max.x;
        let top = padding.min.y - box_bounds.min.y;
        let bottom = box_bounds.max.y - padding.max.y;
        let inner = |radius: LayoutSize, x: f32, y: f32| {
            LayoutSize::new((radius.width - x).max(0.0), (radius.height - y).max(0.0))
        };
        radii.top_left = inner(radii.top_left, left, top);
        radii.top_right = inner(radii.top_right, right, top);
        radii.bottom_right = inner(radii.bottom_right, right, bottom);
        radii.bottom_left = inner(radii.bottom_left, left, bottom);
        box_bounds = padding;
    }
    list.commands.edit().push(PaintCmd::DrawShadow(ShadowItem {
        placement: CommonPlacement::new(box_bounds),
        box_bounds,
        offset: LayoutVector2D::new(length(shadow.offset_x), length(shadow.offset_y)),
        color: resolve_color(&shadow.color),
        blur_radius: length(shadow.blur_radius).max(0.0),
        spread_radius: length(shadow.spread_radius),
        border_radius: radii,
        clip_mode,
    }));
}

fn emit_border(list: &mut PaintBuilder<'_>, style: &ComputedValues, fragment: &Fragment) {
    emit_inline_border(list, style, fragment, true, true);
}

fn emit_column_rules<Id>(
    list: &mut LiveryPaintList,
    layout: &LiveryLayout<Id>,
    id: Id,
    style: &ComputedValues,
) where
    Id: Copy + Eq + Hash,
{
    if matches!(
        style.column_rule_style,
        CssBorderStyle::None | CssBorderStyle::Hidden
    ) {
        return;
    }
    let em = used_font_size(style);
    let width = border_width_px(style.column_rule_style, style.column_rule_width, em);
    if width <= 0.0 {
        return;
    }
    // Rules snap like border widths. A positive subpixel width remains
    // visible, while wider rules round down in the CSS-pixel paint space.
    let width = width.floor().max(1.0);
    let tree = layout.fragments();
    let Some(first) = layout.principal_fragment(id) else {
        return;
    };
    let color = resolve_color(&style.column_rule_color);
    for fragment in tree.fragments_for_box(first.box_id()) {
        emit_fragment_column_rules(list, tree, fragment, style, width, color);
    }
}

fn emit_fragment_column_rules(
    list: &mut LiveryPaintList,
    tree: &buckram::FragmentTree,
    fragment: &buckram::Fragment,
    style: &ComputedValues,
    width: f32,
    color: ColorF,
) {
    let Some(context) = fragment
        .owned_fragmentation_context()
        .and_then(|id| tree.fragmentation_context(id))
    else {
        return;
    };
    let (x, y, content_width, content_height) = crate::layout::content_box_rect(style, fragment);
    let flow = context.flow();
    for pair in context.fragmentainers().windows(2) {
        let (Some(first), Some(second)) =
            (tree.fragmentainer(pair[0]), tree.fragmentainer(pair[1]))
        else {
            continue;
        };
        let first = first.logical_rect();
        let second = second.logical_rect();
        let gap_middle = (first.inline_start + first.inline_size).midpoint(second.inline_start);
        let physical = flow.physical_rect(
            buckram::LogicalRect {
                inline_start: gap_middle - width * 0.5,
                inline_size: width,
                block_start: first.block_start,
                block_size: first.block_size,
            },
            buckram::PhysicalSize {
                width: content_width,
                height: content_height,
            },
        );
        if physical.width <= 0.0 || physical.height <= 0.0 {
            continue;
        }
        let rect = LayoutRect::new(
            LayoutPoint::new(x + physical.x, y + physical.y),
            LayoutPoint::new(
                x + physical.x + physical.width,
                y + physical.y + physical.height,
            ),
        );
        let orientation = if flow.is_horizontal() {
            GridEdgeOrientation::BlockRunning
        } else {
            GridEdgeOrientation::InlineRunning
        };
        let segment_style = match style.column_rule_style {
            CssBorderStyle::None | CssBorderStyle::Hidden => return,
            CssBorderStyle::Solid => TableBorderStyle::Solid,
            CssBorderStyle::Dotted => TableBorderStyle::Dotted,
            CssBorderStyle::Dashed => TableBorderStyle::Dashed,
            CssBorderStyle::Double => TableBorderStyle::Double,
            CssBorderStyle::Inset | CssBorderStyle::Ridge => TableBorderStyle::Ridge,
            CssBorderStyle::Groove | CssBorderStyle::Outset => {
                let side = BorderSide {
                    color,
                    style: BorderStyle::Groove,
                };
                let mut border = NormalBorder {
                    do_aa: true,
                    ..NormalBorder::default()
                };
                let widths = if flow.is_horizontal() {
                    border.left = side;
                    LayoutSideOffsets::new(0.0, 0.0, 0.0, width)
                } else {
                    border.top = side;
                    LayoutSideOffsets::new(width, 0.0, 0.0, 0.0)
                };
                list.commands.edit().push(PaintCmd::DrawBorder(BorderItem {
                    placement: CommonPlacement::new(rect),
                    widths,
                    details: BorderDetails::Normal(border),
                }));
                continue;
            },
        };
        emit_collapsed_border_style_at(list, rect, orientation, segment_style, color);
    }
}

fn emit_inline_border(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    fragment: &Fragment,
    paint_left: bool,
    paint_right: bool,
) {
    emit_border_on_edges(list, style, fragment, [true, paint_right, true, paint_left]);
}

fn emit_border_on_edges(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    fragment: &Fragment,
    [top, right, bottom, left]: [bool; 4],
) {
    let em = used_font_size(style);
    let width = |present, style, width| {
        if present {
            border_width_px(style, width, em)
        } else {
            0.0
        }
    };
    let widths = LayoutSideOffsets::new(
        width(top, style.border_top_style, style.border_top_width),
        width(right, style.border_right_style, style.border_right_width),
        width(bottom, style.border_bottom_style, style.border_bottom_width),
        width(left, style.border_left_style, style.border_left_width),
    );
    if widths.top == 0.0 && widths.right == 0.0 && widths.bottom == 0.0 && widths.left == 0.0 {
        return;
    }
    list.commands.edit().push(PaintCmd::DrawBorder(BorderItem {
        placement: CommonPlacement::new(bounds(fragment)),
        widths,
        details: BorderDetails::Normal(NormalBorder {
            left: border_side(style.border_left_style, &style.border_left_color),
            right: border_side(style.border_right_style, &style.border_right_color),
            top: border_side(style.border_top_style, &style.border_top_color),
            bottom: border_side(style.border_bottom_style, &style.border_bottom_color),
            radius: border_radius(style, fragment),
            do_aa: true,
        }),
    }));
}

fn border_radius(style: &ComputedValues, fragment: &Fragment) -> BorderRadius {
    let em = used_font_size(style);
    let corner = |x: Radius, y: Radius| {
        LayoutSize::new(
            super::layout::length_percentage_px(x.0, em, fragment.width),
            super::layout::length_percentage_px(y.0, em, fragment.height),
        )
    };
    BorderRadius {
        top_left: corner(style.border_top_left_radius, style.border_top_left_radius),
        top_right: corner(style.border_top_right_radius, style.border_top_right_radius),
        bottom_left: corner(
            style.border_bottom_left_radius,
            style.border_bottom_left_radius,
        ),
        bottom_right: corner(
            style.border_bottom_right_radius,
            style.border_bottom_right_radius,
        ),
    }
}

fn border_side(style: CssBorderStyle, color: &ComputedColor) -> BorderSide {
    BorderSide {
        color: resolve_color(color),
        style: match style {
            CssBorderStyle::None => BorderStyle::None,
            CssBorderStyle::Hidden => BorderStyle::Hidden,
            CssBorderStyle::Dotted => BorderStyle::Dotted,
            CssBorderStyle::Dashed => BorderStyle::Dashed,
            CssBorderStyle::Solid => BorderStyle::Solid,
            CssBorderStyle::Double => BorderStyle::Double,
            CssBorderStyle::Groove => BorderStyle::Groove,
            CssBorderStyle::Ridge => BorderStyle::Ridge,
            CssBorderStyle::Inset => BorderStyle::Inset,
            CssBorderStyle::Outset => BorderStyle::Outset,
        },
    }
}

pub(crate) fn resolve_color(color: &ComputedColor) -> ColorF {
    let (red, green, blue, alpha) = color.to_srgb().unwrap_or_else(|| {
        panic!("C3 resolves every paint color before emission, but {color:?} is unresolved")
    });
    ColorF::new(
        red.clamp(0.0, 1.0),
        green.clamp(0.0, 1.0),
        blue.clamp(0.0, 1.0),
        alpha.clamp(0.0, 1.0),
    )
}

pub(crate) fn used_font_size(style: &ComputedValues) -> f32 {
    match style.font_size {
        FontSize::Value(LengthPercentage::Length(Length {
            value,
            unit: LengthUnit::Px,
        })) => value,
        _ => 16.0,
    }
}
