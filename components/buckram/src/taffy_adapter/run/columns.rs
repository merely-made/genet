// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Source-coordinate break opportunities for an interrupted column flow.

use super::*;

impl AlgorithmRun<'_> {
    pub(super) fn supports_column_children(
        &self,
        node: AlgorithmNodeId,
        flow: FlowAxes,
        width: f32,
    ) -> bool {
        let mut pending: Vec<_> = self.tree.nodes[node.index()]
            .children
            .iter()
            .map(|&child| (node, child))
            .collect();
        while let Some((parent, id)) = pending.pop() {
            let child = &self.tree.nodes[id.index()];
            if child.kind == AlgorithmKind::Hidden {
                continue;
            }
            if child.block_style.is_out_of_flow() {
                // An explicit inset is relative to the actual containing
                // block, not a column's static-position coordinate system.
                if std::iter::successors(Some(node), |id| self.tree.nodes[id.index()].parent)
                    .any(|id| self.tree.nodes[id.index()].block_style.is_out_of_flow())
                    || child.block_style.replaced
                    || child.block_style.inset != PhysicalSides::splat(FlowLengthAuto::Auto)
                {
                    return false;
                }
                continue;
            }
            if child.block_style.float != FloatSide::None {
                // Direct floats share the owner's exclusion state. A float
                // exported through a non-BFC ancestor needs to carry that
                // ancestor's line constraints, including orphan and widow
                // counts, across the break before it can join those runs.
                let owner = &self.tree.nodes[parent.index()];
                if (parent != node && !owner.block_style.establishes_bfc)
                    || owner
                        .children
                        .iter()
                        .take_while(|&&other| other != id)
                        .any(|other| self.tree.nodes[other.index()].has_context)
                {
                    return false;
                }
            }
            // K4d measures table percentages before the column pass. Repeating
            // an overwide group would tile content measured for the entire
            // multicol box rather than for this track.
            if child
                .table_wrapper_inline_size
                .is_some_and(|measured| measured > width + f32::EPSILON)
            {
                return false;
            }
            if child.kind == AlgorithmKind::Table
                && child.table_rows.is_some()
                && flow.is_horizontal()
            {
                continue;
            }
            if child.block_style.flow.is_horizontal() != flow.is_horizontal()
                || !matches!(child.kind, AlgorithmKind::Block | AlgorithmKind::Leaf)
            {
                return false;
            }
            pending.extend(child.children.iter().map(|&item| (id, item)));
        }
        true
    }

    pub(super) fn collect_column_siblings(
        &self,
        siblings: impl IntoIterator<Item = (AlgorithmNodeId, LogicalRect)>,
        flow: FlowAxes,
        keep_avoided_breaks: bool,
        nested: bool,
        out: &mut Vec<crate::multicol::ColumnRun>,
    ) {
        let mut avoid_next = false;
        let first = out.len();
        for (id, rect) in siblings {
            let current = out.len();
            self.collect_column_runs(id, rect, flow, keep_avoided_breaks, nested, out);
            if out.len() == current {
                continue;
            }
            let avoidance = self.tree.nodes[id.index()].column_break_avoidance;
            out[current].force_before |= avoidance.force_before;
            out.last_mut().unwrap().force_after |= avoidance.force_after;
            if keep_avoided_breaks
                && current > first
                && (avoid_next || avoidance.before)
                && !out[current].force_before
                && !out[current - 1].force_after
            {
                let next = out.remove(current);
                let previous = &mut out[current - 1];
                previous.start = previous.start.min(next.start);
                previous.end = previous.end.max(next.end);
                previous.kind = crate::multicol::ColumnRunKind::Atomic;
                previous.force_after = next.force_after;
            }
            avoid_next = avoidance.after;
        }
    }

    fn collect_column_runs(
        &self,
        id: AlgorithmNodeId,
        rect: LogicalRect,
        flow: FlowAxes,
        keep_avoided_breaks: bool,
        nested: bool,
        out: &mut Vec<crate::multicol::ColumnRun>,
    ) {
        crate::box_tree::with_box_tree_stack(|| {
            self.collect_column_runs_on_this_stack(
                id,
                rect,
                flow,
                keep_avoided_breaks,
                nested,
                out,
            );
        });
    }

    fn collect_column_runs_on_this_stack(
        &self,
        id: AlgorithmNodeId,
        rect: LogicalRect,
        flow: FlowAxes,
        keep_avoided_breaks: bool,
        nested: bool,
        out: &mut Vec<crate::multicol::ColumnRun>,
    ) {
        use crate::multicol::{ColumnRun, ColumnRunKind};
        let node = &self.tree.nodes[id.index()];
        if node.kind == AlgorithmKind::Hidden
            || node.block_style.is_out_of_flow()
            || (rect.block_size <= 0.0 && node.children.is_empty())
        {
            return;
        }
        let run = |kind| ColumnRun {
            force_before: false,
            force_after: false,
            start: rect.block_start,
            end: rect.block_start + rect.block_size,
            kind,
        };
        if let Some(rows) = node.table_rows.as_ref() {
            let mut start = rect.block_start;
            for &offset in &rows.ends {
                let end = rect.block_start + offset;
                out.push(ColumnRun {
                    start,
                    end,
                    force_before: start > rect.block_start,
                    ..run(ColumnRunKind::Atomic)
                });
                start = end;
            }
            if rows.ends.is_empty() {
                out.push(run(ColumnRunKind::Atomic));
            }
            return;
        }
        if node.block_style.float != FloatSide::None
            && node.children.is_empty()
            && !node.has_context
            && node.columns.is_none()
        {
            out.push(run(if node.column_break_avoidance.inside {
                ColumnRunKind::Atomic
            } else {
                ColumnRunKind::Divisible
            }));
            return;
        }
        if let Some(layout) = node.column_layout.as_ref()
            && !layout.sections.is_empty()
        {
            self.collect_section_runs(id, rect, flow, layout, keep_avoided_breaks, out);
            return;
        }
        if let Some(layout) = node.column_layout.as_ref()
            && let Some((_, breaks)) = layout.direct_outer_breaks().split_last()
        {
            let mut start = rect.block_start;
            let rect_end = rect.block_start + rect.block_size;
            for &offset in breaks {
                let end = rect.block_start + offset;
                if end >= rect_end {
                    break;
                }
                out.push(ColumnRun {
                    force_before: false,
                    force_after: false,
                    start,
                    end,
                    kind: ColumnRunKind::Atomic,
                });
                start = end;
            }
            out.push(ColumnRun {
                force_before: false,
                force_after: false,
                start,
                end: rect_end,
                kind: ColumnRunKind::Atomic,
            });
            return;
        }
        if !node.column_lines.lines.is_empty() {
            out.extend(
                node.column_lines
                    .lines
                    .iter()
                    .map(|(start, end)| ColumnRun {
                        force_before: false,
                        force_after: false,
                        start: rect.block_start + start,
                        end: rect.block_start + end,
                        kind: ColumnRunKind::Atomic,
                    }),
            );
            return;
        }
        if node.columns.is_some()
            || node.children.is_empty()
            || (node.block_style.establishes_bfc && node.table_wrapper_inline_size.is_none())
        {
            let kind = if node.column_break_avoidance.inside {
                ColumnRunKind::Atomic
            } else if node
                .column_layout
                .as_ref()
                .is_some_and(|layout| !layout.plan.columns.is_empty())
            {
                ColumnRunKind::Nested
            } else if node.columns.is_none()
                && (nested || node.block_style.border == PhysicalSides::splat(0.0))
                && !node.has_context
                && !node.block_style.establishes_bfc
            {
                ColumnRunKind::Divisible
            } else {
                ColumnRunKind::Atomic
            };
            out.push(run(kind));
            return;
        }
        let parent = flow.physical_size(LogicalSize {
            inline: rect.inline_size,
            block: rect.block_size,
        });
        let first = out.len();
        let children = node.children.iter().map(|&child| {
            let child_layout = self.tree.nodes[child.index()].unrounded_layout;
            let mut child_rect = flow.logical_rect(
                PhysicalRect {
                    x: child_layout.location.x,
                    y: child_layout.location.y,
                    width: child_layout.size.width,
                    height: child_layout.size.height,
                },
                parent,
            );
            child_rect.block_start += rect.block_start;
            (child, child_rect)
        });
        self.collect_column_siblings(children, flow, keep_avoided_breaks, nested, out);
        if first == out.len()
            || (node.column_break_avoidance.inside
                && !out[first..]
                    .windows(2)
                    .any(|runs| runs[0].force_after || runs[1].force_before))
        {
            out.truncate(first);
            if rect.block_size > 0.0 {
                out.push(run(ColumnRunKind::Atomic));
            }
        } else {
            out[first].start = out[first].start.min(rect.block_start);
            let last = out.last_mut().expect("a descendant supplied a column run");
            let end = rect.block_start + rect.block_size;
            let specified = if flow.is_horizontal() {
                node.block_style.size.height
            } else {
                node.block_style.size.width
            };
            if last.end < end && (nested || matches!(specified, BlockSizeValue::Length(_))) {
                // Trailing space from a specified size is breakable in any
                // column set. Do not make the last shaped line as tall as
                // its containing box simply because there is no spanner.
                let start = last.end;
                out.push(ColumnRun {
                    force_before: false,
                    force_after: false,
                    start,
                    end,
                    kind: ColumnRunKind::Divisible,
                });
            } else {
                last.end = last.end.max(end);
            }
        }
    }
}
