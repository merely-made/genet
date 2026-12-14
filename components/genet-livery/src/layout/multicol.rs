// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Flow into Buckram column fragmentainers.

use super::*;

mod input;
mod visit;
pub(super) use input::*;
pub(super) use visit::*;

pub(super) fn break_avoidance(style: &ComputedValues) -> buckram::ColumnBreakAvoidance {
    use livery::values::{BreakAfter, BreakBefore, BreakInside};
    buckram::ColumnBreakAvoidance {
        force_before: style.break_before == BreakBefore::Column,
        force_after: style.break_after == BreakAfter::Column,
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
        fill: match style.column_fill {
            ColumnFill::Auto => buckram::MulticolFill::Auto,
            ColumnFill::Balance => buckram::MulticolFill::Balance,
            ColumnFill::BalanceAll => buckram::MulticolFill::BalanceAll,
        },
        direct_inline: direct_inline.then_some((style.orphans.0 as usize, style.widows.0 as usize)),
        clone_block_edges: style.box_decoration_break == livery::values::BoxDecorationBreak::Clone,
    })
}

pub(super) fn measured_column_lines(
    context: &InlineMeasure,
    size: AlgorithmSize<f32>,
) -> buckram::ColumnLineMeasure {
    let tracks = context.measured_column_tracks;
    let width = tracks.map_or_else(
        || context.physical_inline_size(size.width, size.height),
        |tracks| tracks.inline_size,
    );
    let lines = context
        .layout_for_width(width)
        .map_or_else(Vec::new, InlineLayout::measured_column_lines);
    buckram::ColumnLineMeasure { lines, tracks }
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
    register_set(fragments, owned, 0.0, plan)
}

fn register_set(
    fragments: &mut FragmentTree,
    owned: buckram::FragmentationContextId,
    block_start: f32,
    plan: &buckram::LineColumns,
) -> Vec<buckram::FragmentainerId> {
    plan.columns
        .iter()
        .enumerate()
        .map(|(index, _)| {
            fragments.create_fragmentainer(
                owned,
                LogicalRect {
                    inline_start: plan.tracks.inline_start(index),
                    block_start,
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
    direct_group: Option<AlgorithmNodeId>,
}

impl ColumnVisit {
    pub fn direct_group_rect(self, node: AlgorithmNodeId) -> Option<Fragment> {
        (self.direct_group == Some(node)).then_some(Fragment {
            x: self.source_origin.x,
            y: self.source_origin.y,
            width: self.source_size.width,
            height: self.source_size.height,
        })
    }

    pub fn resumes_direct_group(
        self,
        fragments: &FragmentTree,
        box_id: BoxId,
        owner: FragmentId,
    ) -> bool {
        fragments
            .get(owner)
            .is_some_and(|piece| piece.continuation.is_some())
            || self.previous_piece(fragments, box_id).is_some_and(|piece| {
                matches!(
                    piece.continuation,
                    Some(buckram::BreakToken::ColumnFlow {
                        nested_content: Some(_),
                        ..
                    })
                )
            })
    }

    pub fn resume(mut self, fragments: &FragmentTree, box_id: BoxId, source: LogicalRect) -> Self {
        if let Some(buckram::BreakToken::ColumnFlow { block_offset, .. }) = self
            .previous_piece(fragments, box_id)
            .and_then(|piece| piece.continuation.as_ref())
        {
            self.start = (source.block_start + block_offset).max(self.start);
        }
        self
    }

    fn previous_piece(self, fragments: &FragmentTree, box_id: BoxId) -> Option<&TreeFragment> {
        let context = fragments
            .fragmentainer(self.id)
            .expect("live column")
            .context();
        fragments
            .fragment_ids_for_box(box_id)
            .iter()
            .rev()
            .filter_map(|id| fragments.get(*id))
            .find(|fragment| {
                fragment.fragmentation_context() == context
                    && fragment.fragmentainer() != Some(self.id)
            })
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
    let outer = output.column;
    let fragment = output.fragments.get(owner).expect("live column owner");
    let target_rect = fragment.physical_rect();
    let block_offset = match fragment.continuation.as_ref() {
        Some(buckram::BreakToken::ColumnFlow { block_offset, .. }) => Some(*block_offset),
        _ => None,
    };
    let continued_from = outer
        .and_then(|column| column.previous_piece(output.fragments, box_id))
        .and_then(|piece| match piece.continuation.as_ref() {
            Some(buckram::BreakToken::ColumnFlow { nested_content, .. }) => *nested_content,
            _ => None,
        });
    let mut content_offset = layout.content_offset;
    let mut source_end = f32::INFINITY;
    let mut resumed = None;
    let mut section_size = layout.plan.block_size;
    if block_offset.is_some() || continued_from.is_some() {
        let mut edges = layout.block_edges;
        if continued_from.is_some() && !layout.clone_block_edges {
            edges.block_start = 0.0;
        }
        if block_offset.is_some() && !layout.clone_block_edges {
            edges.block_end = 0.0;
        }
        let physical_edges = flow.physical_sides(edges);
        content_offset = buckram::PhysicalOffset {
            x: physical_edges.left,
            y: physical_edges.top,
        };
        let block_size = flow
            .logical_size(PhysicalSize {
                width: target_rect.width,
                height: target_rect.height,
            })
            .block;
        section_size = (block_size - edges.block_start - edges.block_end).max(0.0);
        let next = if layout.sections.is_empty() {
            let (plan, next) = layout.resume_in_outer_column(
                continued_from.unwrap_or(0.0),
                section_size,
                block_offset.is_some(),
            );
            resumed = Some(plan);
            next
        } else {
            // A spanned flow resumes in its *formatted* block coordinate.
            // The retained column sets already contain their source cursors.
            continued_from.unwrap_or(0.0) + section_size
        };
        if let Some(block_offset) = block_offset {
            source_end = next;
            output.fragments.set_continuation(
                owner,
                buckram::BreakToken::ColumnFlow {
                    block_offset,
                    nested_content: Some(next),
                },
            );
        }
    }
    let plan = resumed.as_ref().unwrap_or(&layout.plan);
    if plan.columns.is_empty() && layout.sections.is_empty() {
        return Ok(());
    }
    let owned = output
        .fragments
        .create_owned_fragmentation_context(owner, flow);
    let source_origin = Point {
        x: rect.x + layout.content_offset.x,
        y: rect.y + layout.content_offset.y,
    };
    let content = Point {
        x: target_rect.x + content_offset.x,
        y: target_rect.y + content_offset.y,
    };
    let size = flow.physical_size(buckram::LogicalSize {
        inline: layout.available_inline,
        block: if layout.sections.is_empty() {
            plan.block_size
        } else {
            section_size
        },
    });
    let direct_group = layout.is_direct_inline().then(|| tree.children(node)[0]);
    // Spanners follow the outer flow, outside their own multicol tracks.
    // Only visit siblings from the current set, even for empty spanners or
    // negative margins that put two sets at the same source offset.
    let siblings = tree.children(node);
    let sets = layout
        .sections
        .iter()
        .map(|section| {
            (
                &siblings[section.children.clone()],
                section.block_start,
                section.source_start,
                section.source_end,
                section.columns.as_ref(),
            )
        })
        .chain(
            layout
                .sections
                .is_empty()
                .then_some((siblings, 0.0, 0.0, source_end, Some(plan))),
        );
    for (children, block_start, source_start, piece_end, set) in sets {
        let Some(plan) = set else {
            output.column = outer.map(|column| ColumnVisit {
                container: owner,
                ..column
            });
            for &child in children {
                let result = collect_inline_fragments(
                    tree,
                    boxes,
                    child,
                    FragmentCursor {
                        origin: Point {
                            x: rect.x,
                            y: rect.y,
                        },
                        containing: rect,
                        parent: Some(owner),
                    },
                    tables,
                    output,
                    text,
                    styles,
                );
                if let Err(error) = result {
                    output.column = outer;
                    return Err(error);
                }
            }
            continue;
        };
        let block_start = if layout.sections.is_empty() {
            block_start
        } else {
            if continued_from.is_some_and(|start| block_start < start) || block_start >= source_end
            {
                continue;
            }
            block_start - continued_from.unwrap_or(0.0)
        };
        let columns = register_set(output.fragments, owned, block_start, plan);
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
                source_origin,
                source_size: layout.source_size,
                target,
                start: if i == 0 && (continued_from.is_none() || !layout.sections.is_empty()) {
                    source_start
                } else {
                    plan.columns[i].source_block_start
                },
                end: plan
                    .columns
                    .get(i + 1)
                    .map_or(piece_end, |next| next.source_block_start),
                direct_group,
            });
            for &child in children {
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
    }
    output.column = outer;
    Ok(())
}
