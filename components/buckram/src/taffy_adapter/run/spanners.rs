// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Format independently balanced sets in the retained block flow.

use super::*;
use crate::multicol::{ColumnRun, ColumnRunKind};

pub(super) fn merge_runs(mut runs: Vec<ColumnRun>) -> Vec<ColumnRun> {
    runs.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut merged: Vec<ColumnRun> = Vec::with_capacity(runs.len());
    for run in runs {
        if let Some(last) = merged.last_mut()
            && run.start < last.end
        {
            last.end = last.end.max(run.end);
            last.force_before |= run.force_before;
            last.force_after |= run.force_after;
            if run.kind != ColumnRunKind::Divisible || last.kind != ColumnRunKind::Divisible {
                last.kind = ColumnRunKind::Atomic;
            }
        } else {
            merged.push(run);
        }
    }
    merged
}

impl AlgorithmRun<'_> {
    /// In an outer flow, completed inner sets have their balanced extent.
    /// Spanners between them are normal full-width blocks and can themselves
    /// continue into the next outer track. Never expose their pre-balancing
    /// source coordinates as break opportunities here.
    pub(super) fn collect_section_runs(
        &self,
        id: AlgorithmNodeId,
        rect: LogicalRect,
        flow: FlowAxes,
        layout: &crate::BlockColumnLayout,
        keep_avoided_breaks: bool,
        out: &mut Vec<ColumnRun>,
    ) {
        let first = out.len();
        let parent = flow.physical_size(LogicalSize {
            inline: rect.inline_size,
            block: rect.block_size,
        });
        let node = &self.tree.nodes[id.index()];
        for section in &layout.sections {
            if let Some(plan) = &section.columns {
                let start = rect.block_start + layout.block_edges.block_start + section.block_start;
                out.push(ColumnRun {
                    force_before: false,
                    force_after: false,
                    start,
                    end: start + plan.block_size,
                    kind: ColumnRunKind::Atomic,
                });
                continue;
            }
            let children = node.children[section.children.clone()]
                .iter()
                .map(|&child| {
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
            let mut runs = Vec::new();
            self.collect_column_siblings(children, flow, keep_avoided_breaks, true, &mut runs);
            for run in runs {
                // Adjacent freely divisible blocks can fill the remainder
                // of an outer column even when each fits an empty column.
                if out.len() > first
                    && let Some(previous) = out.last_mut()
                    && previous.kind == ColumnRunKind::Divisible
                    && run.kind == ColumnRunKind::Divisible
                    && previous.end == run.start
                    && !previous.force_after
                    && !run.force_before
                {
                    previous.end = run.end;
                    previous.force_after = run.force_after;
                } else {
                    out.push(run);
                }
            }
        }
        let end = rect.block_start + rect.block_size;
        if first == out.len() {
            out.push(ColumnRun {
                force_before: false,
                force_after: false,
                start: rect.block_start,
                end,
                kind: ColumnRunKind::Atomic,
            });
        } else {
            out[first].start = out[first].start.min(rect.block_start);
            let last = out.last_mut().expect("a section supplied a run");
            last.end = last.end.max(end);
        }
    }

    pub(super) fn format_column_sections(
        &self,
        layout: &mut crate::BlockColumnLayout,
        children: &mut [PendingBlockChildLayout],
        flow: FlowAxes,
        block_limit: Option<f32>,
        outer_limit: Option<(f32, f32)>,
        boundaries: Vec<(usize, f32)>,
    ) {
        let mut first = 0;
        let mut source = 0.0;
        let mut block = 0.0;
        for (last, end) in boundaries {
            if first == last {
                continue;
            }
            let before_span = last < children.len();
            let group = &mut children[first..last];
            let block_start = block;
            if self.tree.nodes[group[0].child.index()].spans_columns {
                // Consecutive spanners have already collapsed margins with
                // one another. Translate the whole group by the block space
                // saved by its preceding balanced sets.
                for child in group {
                    child.logical_rect.block_start += block - source;
                }
                block += end - source;
                layout.sections.push(crate::ColumnSection {
                    children: first..last,
                    source_start: source,
                    source_end: end,
                    block_start,
                    columns: None,
                });
            } else {
                let mut runs = Vec::new();
                let balance = before_span || layout.balances_columns();
                self.collect_column_siblings(
                    group.iter().map(|child| (child.child, child.logical_rect)),
                    flow,
                    balance,
                    true,
                    &mut runs,
                );
                let mut runs = merge_runs(runs);
                if let Some(first) = runs.first_mut() {
                    first.start = first.start.min(source);
                }
                if let Some(last) = runs.last_mut() {
                    last.end = last.end.max(end);
                }
                block = layout.push_column_rows(crate::multicol::rows::SetInput {
                    children: first..last,
                    block_start,
                    source,
                    runs: &runs,
                    block_limit,
                    outer_limit,
                    before_span,
                });
            }
            first = last;
            source = end;
        }
        layout.plan.block_size = block_limit.unwrap_or(block.max(0.0));
    }
}
