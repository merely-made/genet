// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Flow into Buckram column fragmentainers.

use super::*;

pub(super) fn break_avoidance(style: &ComputedValues) -> buckram::ColumnBreakAvoidance {
    use livery::values::{BreakAfter, BreakBefore, BreakInside};
    buckram::ColumnBreakAvoidance {
        before: matches!(
            style.break_before,
            BreakBefore::Avoid | BreakBefore::AvoidColumn
        ),
        after: matches!(
            style.break_after,
            BreakAfter::Avoid | BreakAfter::AvoidColumn
        ),
        inside: matches!(
            style.break_inside,
            BreakInside::Avoid | BreakInside::AvoidColumn
        ),
    }
}

pub(super) fn block_column_input(
    style: &ComputedValues,
    direct_inline: bool,
) -> Option<buckram::BlockColumnInput> {
    let count = match style.column_count {
        ColumnCount::Auto => None,
        ColumnCount::Count(count) => Some(count as usize),
    };
    if count.is_none() && style.column_width == ColumnWidth::Auto {
        return None;
    }
    let em = font_size_px(&style.font_size, 16.0);
    let width = match style.column_width {
        ColumnWidth::Auto => None,
        ColumnWidth::Length(length) => Some(length_percentage_px(length, em, 0.0)),
    };
    let gap = match style.column_gap {
        CssGap::Normal => FlowLength::px(em),
        CssGap::Length(value) => {
            let px = signed_length_percentage_px(value, em, 0.0);
            let percentage = signed_length_percentage_px(value, em, 1.0) - px;
            FlowLength { px, percentage }
        },
    };
    Some(buckram::BlockColumnInput {
        count,
        width,
        gap,
        balance: style.column_fill != ColumnFill::Auto,
        direct_inline,
    })
}

pub(super) fn measured_column_lines(
    context: &InlineMeasure,
    size: AlgorithmSize<f32>,
) -> Vec<(f32, f32)> {
    let width = context.physical_inline_size(size.width, size.height);
    context
        .layout_for_width(width)
        .map_or_else(Vec::new, InlineLayout::measured_column_lines)
}

pub(super) fn column_tracks<Id>(
    boxes: &GeneratedBoxTree<Id>,
    context: &InlineMeasure,
    inline_size: f32,
) -> Option<buckram::ColumnTracks>
where
    Id: Copy + Eq + Hash,
{
    let style = &context.style;
    let count = match style.column_count {
        ColumnCount::Auto => None,
        ColumnCount::Count(count) => Some(count as usize),
    };
    let em = font_size_px(&style.font_size, 16.0);
    let width = match style.column_width {
        ColumnWidth::Auto => None,
        ColumnWidth::Length(value) => Some(length_percentage_px(value, em, inline_size)),
    };
    if count.is_none() && width.is_none() {
        return None;
    }
    let owner = &boxes[context.formatting_owner];
    // A single direct inline formatting context supplies actual line breaks.
    // Block-child and mixed flows need block continuation before admission.
    if !matches!(owner.origin, BoxOrigin::Element(_))
        || !matches!(
            owner.display.inside,
            Some(DisplayInside::Flow | DisplayInside::FlowRoot)
        )
        || !owner
            .children()
            .iter()
            .copied()
            .filter(|child| boxes[*child].positioning.is_in_flow())
            .eq(context
                .roots
                .iter()
                .copied()
                .filter(|root| boxes[*root].positioning.is_in_flow()))
    {
        return None;
    }
    let gap = match style.column_gap {
        CssGap::Normal => em,
        CssGap::Length(value) => length_percentage_px(value, em, inline_size).max(0.0),
    };
    buckram::ColumnTracks::resolve(inline_size, gap, count, width)
}

pub(super) fn line_columns(
    context: &InlineMeasure,
    layout: &InlineLayout<BoxId>,
    tracks: buckram::ColumnTracks,
) -> Option<buckram::LineColumns> {
    let style = &context.style;
    let em = font_size_px(&style.font_size, 16.0);
    let vertical = style.writing_mode.is_vertical();
    let mut block_limit =
        resolved_explicit_size(if vertical { style.width } else { style.height }, em, None);
    if let Some(height) = &mut block_limit
        && style.box_sizing == livery::values::BoxSizing::BorderBox
    {
        let basis =
            tracks.inline_size * tracks.count as f32 + tracks.gap * (tracks.count - 1) as f32;
        let sides = if vertical {
            [
                (
                    style.padding_left,
                    style.border_left_style,
                    style.border_left_width,
                ),
                (
                    style.padding_right,
                    style.border_right_style,
                    style.border_right_width,
                ),
            ]
        } else {
            [
                (
                    style.padding_top,
                    style.border_top_style,
                    style.border_top_width,
                ),
                (
                    style.padding_bottom,
                    style.border_bottom_style,
                    style.border_bottom_width,
                ),
            ]
        };
        let edges: f32 = sides
            .into_iter()
            .map(|(padding, style, width)| {
                length_percentage_px(padding.0, em, basis) + border_width_px(style, width, em)
            })
            .sum();
        *height = (*height - edges).max(0.0);
    }
    let lines = layout.column_line_extents();
    if lines.is_empty() {
        return None;
    }
    Some(buckram::LineColumns::format(
        tracks,
        lines,
        block_limit,
        style.column_fill != ColumnFill::Auto,
        style.orphans.0 as usize,
        style.widows.0 as usize,
    ))
}

pub(super) fn register_columns(
    fragments: &mut FragmentTree,
    owner: FragmentId,
    flow: FlowAxes,
    plan: &buckram::LineColumns,
) -> Vec<buckram::FragmentainerId> {
    let owned = fragments.create_owned_fragmentation_context(owner, flow);
    plan.columns
        .iter()
        .enumerate()
        .map(|(index, _)| {
            fragments.create_fragmentainer(
                owned,
                LogicalRect {
                    inline_start: plan.tracks.inline_start(index),
                    block_start: 0.0,
                    inline_size: plan.tracks.inline_size,
                    block_size: plan.block_size,
                },
                buckram::FragmentainerKind::Column,
            )
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) struct ColumnVisit {
    pub id: buckram::FragmentainerId,
    pub container: FragmentId,
    pub flow: FlowAxes,
    pub source_origin: Point<f32>,
    pub source_size: PhysicalSize,
    pub target: Fragment,
    pub start: f32,
    pub end: f32,
}

impl ColumnVisit {
    pub fn resume(mut self, fragments: &FragmentTree, box_id: BoxId, source: LogicalRect) -> Self {
        let context = fragments
            .fragmentainer(self.id)
            .expect("live column")
            .context();
        if let Some(previous) = fragments
            .fragment_ids_for_box(box_id)
            .iter()
            .rev()
            .filter_map(|id| fragments.get(*id))
            .find(|fragment| fragment.fragmentation_context() == context)
            && let Some(buckram::BreakToken::ColumnFlow { block_offset }) =
                previous.continuation.as_ref()
        {
            self.start = (source.block_start + block_offset).max(self.start);
        }
        self
    }

    pub fn logical(self, mut rect: Fragment) -> LogicalRect {
        rect.x -= self.source_origin.x;
        rect.y -= self.source_origin.y;
        self.flow.logical_rect(rect, self.source_size)
    }

    pub fn contains_start(self, start: f32) -> bool {
        start < self.end && (start >= self.start || self.start == 0.0)
    }

    pub fn overlaps(self, rect: LogicalRect) -> bool {
        if rect.block_size == 0.0 {
            return self.contains_start(rect.block_start);
        }
        rect.block_start < self.end && rect.block_start + rect.block_size > self.start
    }

    pub fn project(self, mut rect: LogicalRect, clip_block: bool) -> Fragment {
        if clip_block {
            let end = (rect.block_start + rect.block_size).min(self.end);
            rect.block_start = rect.block_start.max(self.start);
            rect.block_size = (end - rect.block_start).max(0.0);
        }
        rect.block_start -= self.start;
        let mut projected = self.flow.physical_rect(
            rect,
            PhysicalSize {
                width: self.target.width,
                height: self.target.height,
            },
        );
        projected.x += self.target.x;
        projected.y += self.target.y;
        projected
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "column walk shares the existing fragment collector inputs"
)]
pub(super) fn collect_block_columns<Id>(
    tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    boxes: &GeneratedBoxTree<Id>,
    node: AlgorithmNodeId,
    box_id: BoxId,
    owner: FragmentId,
    rect: Fragment,
    layout: &buckram::BlockColumnLayout,
    tables: &TableFragmentPlane,
    output: &mut FragmentOutput<'_>,
    text: &mut TextFrame<Id>,
    styles: &StylePlane<Id>,
) -> Result<(), LayoutError>
where
    Id: Copy + Eq + Hash,
{
    let flow = boxes[box_id].flow;
    let columns = register_columns(output.fragments, owner, flow, &layout.plan);
    let outer = output.column;
    let content = Point {
        x: rect.x + layout.content_offset.x,
        y: rect.y + layout.content_offset.y,
    };
    let size = flow.physical_size(buckram::LogicalSize {
        inline: layout.available_inline,
        block: layout.plan.block_size,
    });
    for (i, id) in columns.into_iter().enumerate() {
        let logical = output
            .fragments
            .fragmentainer(id)
            .expect("registered column")
            .logical_rect();
        let mut target = flow.physical_rect(logical, size);
        target.x += content.x;
        target.y += content.y;
        let column = TreeFragment::from_physical_with_logical(box_id, target, logical, flow);
        let container = output.fragments.push_column_container(column, owner, id);
        output.column = Some(ColumnVisit {
            id,
            container,
            flow,
            source_origin: content,
            source_size: layout.source_size,
            target,
            start: if i == 0 {
                0.0
            } else {
                layout.plan.columns[i].source_block_start
            },
            end: layout
                .plan
                .columns
                .get(i + 1)
                .map_or(f32::INFINITY, |next| next.source_block_start),
        });
        for &child in tree.children(node) {
            if let Err(error) = collect_inline_fragments(
                tree,
                boxes,
                child,
                FragmentCursor {
                    origin: Point {
                        x: rect.x,
                        y: rect.y,
                    },
                    containing: rect,
                    parent: Some(container),
                },
                tables,
                output,
                text,
                styles,
            ) {
                output.column = outer;
                return Err(error);
            }
        }
    }
    output.column = outer;
    Ok(())
}
