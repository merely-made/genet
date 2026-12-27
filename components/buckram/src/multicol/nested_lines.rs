use super::*;

impl BlockColumnLayout {
    pub(crate) fn from_direct_lines(
        measured: &ColumnLineMeasure,
        input: BlockColumnInput,
        block_limit: Option<f32>,
        flow: crate::FlowAxes,
        available_inline: f32,
        block_edges: crate::LogicalSides<f32>,
        outer_block_limit: Option<f32>,
    ) -> Option<Self> {
        let tracks = measured.tracks?;
        let (orphans, widows) = input.direct_inline?;
        let &(_, end) = measured.lines.last()?;
        if measured.lines.len() < 2 {
            return None;
        }
        let mut plan = LineColumns::format(
            tracks,
            &measured.lines,
            block_limit,
            input.fill != crate::MulticolFill::Auto,
            orphans,
            widows,
        );
        let mut outer_breaks = Vec::new();
        let decoration = block_edges.block_start + block_edges.block_end;
        if let Some(outer) = outer_block_limit
            .filter(|&outer| outer > decoration && outer < plan.block_size + decoration)
        {
            if let Some(block_limit) = block_limit {
                if input.clone_block_edges && decoration > 0.0 {
                    outer_breaks = cloned_fixed_breaks(block_limit, outer, decoration);
                }
            } else {
                let (breaks, last) = auto_breaks(
                    tracks,
                    &measured.lines,
                    input,
                    (orphans, widows),
                    outer,
                    block_edges,
                );
                outer_breaks = breaks;
                if outer_breaks.len() == 1 {
                    plan = last;
                }
            }
        }
        let edges = flow.physical_sides(block_edges);
        Some(Self {
            plan,
            sections: Vec::new(),
            content_offset: crate::PhysicalOffset {
                x: edges.left,
                y: edges.top,
            },
            source_size: flow.physical_size(crate::LogicalSize {
                inline: tracks.inline_size,
                block: end,
            }),
            available_inline,
            block_edges,
            clone_block_edges: input.clone_block_edges,
            content: ColumnContent::Lines {
                lines: measured.lines.clone(),
                orphans,
                widows,
                outer_breaks,
            },
            fill: input.fill,
        })
    }
}

impl BlockColumnLayout {
    pub(crate) fn tallest_column(&self) -> f32 {
        if !self.sections.is_empty() {
            return self.plan.block_size;
        }
        match &self.content {
            ColumnContent::Blocks(runs) => self.plan.tallest(|index| runs[index].end),
            ColumnContent::Lines { lines, .. } => self.plan.tallest(|index| lines[index].1),
        }
    }
}

fn cloned_fixed_breaks(content: f32, outer: f32, decoration: f32) -> Vec<f32> {
    let space = outer - decoration;
    let full = ((content / space).ceil() as usize)
        .saturating_sub(1)
        .min(MAX_SPLITS_PER_RUN);
    let mut ends: Vec<_> = (1..=full).map(|index| index as f32 * outer).collect();
    let remainder = content - full as f32 * space;
    ends.push(full as f32 * outer + remainder + decoration);
    ends
}

fn auto_breaks(
    tracks: ColumnTracks,
    lines: &[(f32, f32)],
    input: BlockColumnInput,
    (orphans, widows): (usize, usize),
    outer: f32,
    edges: crate::LogicalSides<f32>,
) -> (Vec<f32>, LineColumns) {
    let mut ends = Vec::new();
    let mut first = 0;
    let mut used = 0.0;
    loop {
        let start = if first == 0 || input.clone_block_edges {
            edges.block_start
        } else {
            0.0
        };
        let remaining = &lines[first..];
        let final_limit = outer - start - edges.block_end;
        let final_plan = LineColumns::format_with_limit(
            tracks,
            remaining,
            Some(final_limit),
            false,
            orphans,
            widows,
            tracks.count,
        );
        let last = final_plan
            .columns
            .last()
            .map_or(0, |column| column.lines.end);
        if last == remaining.len() && used_line_height(&final_plan, remaining) <= final_limit {
            let mut final_plan = if input.fill == crate::MulticolFill::Auto {
                final_plan
            } else {
                LineColumns::format_with_limit(
                    tracks,
                    remaining,
                    Some(final_limit),
                    true,
                    orphans,
                    widows,
                    tracks.count,
                )
            };
            final_plan.block_size = used_line_height(&final_plan, remaining);
            ends.push(used + start + final_plan.block_size + edges.block_end);
            return (ends, final_plan);
        }
        let end = if input.clone_block_edges {
            edges.block_end
        } else {
            0.0
        };
        let plan = LineColumns::format_with_limit(
            tracks,
            remaining,
            Some(outer - start - end),
            input.fill == crate::MulticolFill::BalanceAll,
            orphans,
            widows,
            tracks.count,
        );
        first += plan
            .columns
            .last()
            .expect("a nonempty line set advances")
            .lines
            .end;
        used += outer;
        ends.push(used);
    }
}

fn used_line_height(plan: &LineColumns, lines: &[(f32, f32)]) -> f32 {
    plan.columns
        .iter()
        .map(|column| lines[column.lines.end - 1].1 - column.source_block_start)
        .fold(0.0_f32, f32::max)
}
