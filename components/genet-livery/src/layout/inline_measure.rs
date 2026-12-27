use std::sync::Arc;

use buckram::{InlineContent, LineBox};

use crate::text::prepared::PreparedInlineGroup;

use super::{
    line_boxes::{AtomicBoxes, control_line_baseline},
    *,
};

pub(in crate::layout) struct InlineMeasure {
    pub(in crate::layout) formatting_owner: BoxId,
    pub(in crate::layout) roots: Vec<BoxId>,
    pub(in crate::layout) style: Box<ComputedValues>,
    pub(in crate::layout) replaced_size: Option<(f32, f32)>,
    pub(in crate::layout) fills_columns: bool,
    pub(in crate::layout) measured_column_tracks: Option<buckram::ColumnTracks>,
    pub(in crate::layout) placement_constraints: Option<FloatLineConstraints>,
    pub(in crate::layout) prepared: Option<Arc<PreparedInlineGroup>>,
    pub(in crate::layout) shape_error: Option<LayoutError>,
    pub(in crate::layout) layouts: Vec<InlineLayoutEntry>,
    marker_line: Option<(f32, f32)>,
    atomics: AtomicBoxes,
}

pub(in crate::layout) struct InlineLayoutEntry {
    width: f32,
    intrinsic: Option<IntrinsicSizeKind>,
    constraints: Option<FloatLineConstraints>,
    line_boxes: Vec<LineBox>,
    layout: InlineLayout<BoxId>,
}

#[derive(Clone, Copy)]
pub(in crate::layout) struct InlineMeasureGeometry<'a> {
    pub(in crate::layout) width: f32,
    pub(in crate::layout) intrinsic_kind: Option<IntrinsicSizeKind>,
    pub(in crate::layout) line_constraints: Option<&'a FloatLineConstraints>,
}

impl InlineMeasureGeometry<'static> {
    const MIN_CONTENT: Self = Self {
        width: 0.01,
        intrinsic_kind: Some(IntrinsicSizeKind::MinContent),
        line_constraints: None,
    };
    const MAX_CONTENT: Self = Self {
        width: f32::INFINITY,
        intrinsic_kind: Some(IntrinsicSizeKind::MaxContent),
        line_constraints: None,
    };

    fn of(available: AlgorithmAvailableSpace) -> Self {
        match available {
            AlgorithmAvailableSpace::Definite(width) => Self {
                width,
                intrinsic_kind: None,
                line_constraints: None,
            },
            AlgorithmAvailableSpace::MinContent => Self::MIN_CONTENT,
            AlgorithmAvailableSpace::MaxContent => Self::MAX_CONTENT,
        }
    }
}

pub(in crate::layout) fn inline_width_distance(left: f32, right: f32) -> f32 {
    if left == right {
        0.0
    } else {
        (left - right).abs()
    }
}

pub(in crate::layout) fn inline_measure_matches(
    entry_width: f32,
    entry_policy: Option<IntrinsicSizeKind>,
    width: f32,
    policy: Option<IntrinsicSizeKind>,
) -> bool {
    entry_policy == policy && inline_width_distance(entry_width, width) <= 0.01
}

impl InlineMeasure {
    pub(in crate::layout) fn lines(
        formatting_owner: BoxId,
        roots: Vec<BoxId>,
        style: ComputedValues,
        atomics: AtomicBoxes,
        prepared: Option<Arc<PreparedInlineGroup>>,
    ) -> Self {
        Self {
            formatting_owner,
            roots,
            style: Box::new(style),
            replaced_size: None,
            fills_columns: false,
            measured_column_tracks: None,
            placement_constraints: None,
            prepared,
            shape_error: None,
            layouts: Vec::new(),
            marker_line: None,
            atomics,
        }
    }

    pub(in crate::layout) fn replaced(
        box_id: BoxId,
        style: ComputedValues,
        size: (f32, f32),
    ) -> Self {
        Self {
            replaced_size: Some(size),
            ..Self::lines(box_id, vec![box_id], style, AtomicBoxes::default(), None)
        }
    }

    pub(in crate::layout) fn hold_marker_line(&mut self) {
        self.marker_line = Some((0.0, 0.0));
    }

    pub(in crate::layout) fn uses_vertical_text(&self) -> bool {
        self.prepared
            .as_ref()
            .is_some_and(|prepared| prepared.supports_vertical_text())
    }

    pub(in crate::layout) fn physical_inline_size(&self, width: f32, height: f32) -> f32 {
        if self.uses_vertical_text() {
            height
        } else {
            width
        }
    }

    pub(in crate::layout) fn column_tracks(
        &self,
        inline_size: f32,
    ) -> Option<buckram::ColumnTracks> {
        (!self.style.writing_mode.is_vertical() || self.uses_vertical_text())
            .then(|| multicol::column_tracks(self, inline_size))
            .flatten()
    }

    fn cached_size(
        &self,
        width: f32,
        intrinsic: Option<IntrinsicSizeKind>,
        constraints: Option<&FloatLineConstraints>,
    ) -> Option<(f32, f32)> {
        self.layouts
            .iter()
            .find(|entry| {
                inline_measure_matches(entry.width, entry.intrinsic, width, intrinsic)
                    && entry.constraints.as_ref() == constraints
                    && entry.line_boxes == self.atomics.laid_out()
            })
            .map(|entry| entry.layout.size())
    }

    fn remember(
        &mut self,
        width: f32,
        intrinsic: Option<IntrinsicSizeKind>,
        constraints: Option<&FloatLineConstraints>,
        layout: InlineLayout<BoxId>,
    ) -> (f32, f32) {
        let size = layout.size();
        self.layouts.push(InlineLayoutEntry {
            width,
            intrinsic,
            constraints: constraints.cloned(),
            line_boxes: self.atomics.laid_out().to_vec(),
            layout,
        });
        size
    }

    pub(in crate::layout) fn layout_for_width(&self, width: f32) -> Option<&InlineLayout<BoxId>> {
        self.layouts
            .iter()
            .filter(|entry| {
                entry.constraints.as_ref() == self.placement_constraints.as_ref()
                    && entry.line_boxes == self.atomics.laid_out()
            })
            .min_by(|left, right| {
                inline_width_distance(left.width, width)
                    .total_cmp(&inline_width_distance(right.width, width))
                    .then(left.intrinsic.is_some().cmp(&right.intrinsic.is_some()))
            })
            .map(|entry| &entry.layout)
    }

    fn unformatted_size(&self) -> (f32, f32) {
        (0.0, self.marker_line.map_or(0.0, |(_, height)| height))
    }
}

impl InlineContent for InlineMeasure {
    fn settle(&mut self, line_constraints: Option<&FloatLineConstraints>) {
        self.placement_constraints = line_constraints.cloned();
    }

    fn line_inline_size(&self, inline_size: f32) -> f32 {
        self.column_tracks(inline_size)
            .map_or(inline_size, |tracks| tracks.inline_size)
    }

    fn swap_line_boxes(&mut self, boxes: Vec<LineBox>) -> Vec<LineBox> {
        self.atomics.swap(boxes)
    }

    fn baselines(&self, size: AlgorithmSize<f32>) -> Baselines {
        self.layout_for_width(self.physical_inline_size(size.width, size.height))
            .and_then(InlineLayout::baselines)
            .or(self.marker_line.map(|(above, _)| (above, above)))
            .and_then(|(first, last)| Baselines::new(Some(first), Some(last)))
            .unwrap_or_default()
    }

    fn column_lines(&self, size: AlgorithmSize<f32>) -> buckram::ColumnLineMeasure {
        multicol::measured_column_lines(self, size)
    }

    fn first_line_inline_size(&self, widest: f32) -> Option<f32> {
        if self.replaced_size.is_some() || self.marker_line.is_some() {
            return Some(widest);
        }
        self.layouts
            .iter()
            .find(|entry| {
                entry.intrinsic == Some(IntrinsicSizeKind::MaxContent)
                    && entry.line_boxes == self.atomics.laid_out()
            })
            .and_then(|entry| entry.layout.first_line_width())
    }
}

pub(in crate::layout) fn measure_inline_context<D>(
    text: &mut TextSystem,
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    boxes: &GeneratedBoxTree<D::NodeId>,
    context: &mut InlineMeasure,
    geometry: InlineMeasureGeometry<'_>,
) -> (f32, f32)
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if let Some(size) = context.replaced_size {
        return size;
    }
    let InlineMeasureGeometry {
        width,
        intrinsic_kind,
        line_constraints: constraints,
    } = geometry;
    if let Some(size) = context.cached_size(width, intrinsic_kind, constraints) {
        return size;
    }
    context.atomics.align(|source, height| {
        let computed = styles.get(boxes[source].origin.node()?)?;
        let line = text.line_box(&ComputedValues {
            writing_mode: livery::values::WritingMode::HorizontalTb,
            ..computed.clone()
        });
        let basis = if intrinsic_kind.is_some() { 0.0 } else { width };
        Some(control_line_baseline(computed, basis, height, line))
    });
    let Some(prepared) = context.prepared.clone() else {
        return context.unformatted_size();
    };
    if let Some(atom) = prepared.missing_atom::<D::NodeId, _>(&context.atomics) {
        context.shape_error.get_or_insert_with(|| {
            LayoutError::retained_state(format!("missing inline atom geometry: {atom:?}"))
        });
        return context.unformatted_size();
    }
    let formatted = text.format_prepared_inline_group::<D::NodeId, _>(
        &prepared,
        &context.atomics,
        dom.quirks_mode(),
        InlineRequest {
            roots: &context.roots,
            parent_style: &context.style,
            width,
            intrinsic_kind,
            line_constraints: constraints,
        },
    );
    if let Some(layout) = formatted {
        return context.remember(width, intrinsic_kind, constraints, layout);
    }
    if let Some(line) = &mut context.marker_line {
        *line = text.line_box(&context.style);
    }
    context.unformatted_size()
}

pub(in crate::layout) fn measure_inline_algorithm_node<D>(
    text: &mut TextSystem,
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    boxes: &GeneratedBoxTree<D::NodeId>,
    available: AlgorithmSize<AlgorithmAvailableSpace>,
    context: Option<&mut InlineMeasure>,
    line_constraints: Option<&FloatLineConstraints>,
) -> AlgorithmSize<f32>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let Some(context) = context else {
        return AlgorithmSize::new(0.0, 0.0);
    };
    if let Some((width, height)) = context.replaced_size {
        return AlgorithmSize::new(width, height);
    }
    let vertical = context.uses_vertical_text();
    let physical = |inline, block| {
        if vertical {
            AlgorithmSize::new(block, inline)
        } else {
            AlgorithmSize::new(inline, block)
        }
    };
    let space = InlineMeasureGeometry::of(if vertical {
        available.height
    } else {
        available.width
    });
    let definite = space.intrinsic_kind.is_none();
    let tracks = definite
        .then(|| context.column_tracks(space.width))
        .flatten();
    let line_width = tracks.map_or(space.width, |tracks| tracks.inline_size);
    context.measured_column_tracks = None;
    let (inline, block) = measure_inline_context(
        text,
        dom,
        styles,
        boxes,
        context,
        InlineMeasureGeometry {
            width: line_width,
            line_constraints: line_constraints.filter(|_| definite),
            ..space
        },
    );
    if let Some(tracks) = tracks
        && let Some(layout) = context.layout_for_width(line_width)
        && let Some(columns) = multicol::line_columns(context, layout, tracks)
    {
        let tallest = columns.tallest(|index| layout.lines()[index].1);
        context.measured_column_tracks = Some(tracks).filter(|_| {
            context
                .roots
                .iter()
                .all(|&root| boxes[root].positioning.is_in_flow())
        });
        return physical(space.width, tallest);
    }
    physical(inline, block)
}

pub(in crate::layout) fn populate_inline_baselines(
    tree: &mut AlgorithmTree<InlineMeasure, Vec<BoxId>>,
) {
    let direct = tree
        .node_ids()
        .filter_map(|node| {
            let rect = tree.layout(node);
            let baselines =
                (tree.context(node)?).baselines(AlgorithmSize::new(rect.width, rect.height));
            (baselines != Baselines::default()).then_some((node, baselines))
        })
        .collect::<Vec<_>>();
    for node in tree.node_ids().collect::<Vec<_>>() {
        let empty = matches!(tree.kind(node), AlgorithmKind::Block | AlgorithmKind::Leaf)
            && tree.layout(node).height == 0.0;
        if empty {
            tree.set_baselines(node, Baselines::default());
        }
    }
    for (node, baselines) in direct {
        tree.set_baselines(node, baselines);
    }
    tree.propagate_declared_baselines();
}
