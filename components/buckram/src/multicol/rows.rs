// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! An inner set can occupy several outer tracks. Each outer piece owns a
//! prefix of the remaining measured runs and a fresh set of inline tracks.

use super::*;

pub(crate) struct SetInput<'a> {
    pub children: Range<usize>,
    pub block_start: f32,
    pub source: f32,
    pub runs: &'a [ColumnRun],
    pub block_limit: Option<f32>,
    pub outer_limit: Option<(f32, f32)>,
    pub before_span: bool,
}

impl BlockColumnLayout {
    pub(crate) fn balances_columns(&self) -> bool {
        self.fill != crate::MulticolFill::Auto
    }

    pub(crate) fn push_column_rows(&mut self, set: SetInput<'_>) -> f32 {
        let mut block = set.block_start;
        let mut cursor = set.source;
        let tracks = self.plan.tracks;
        let end = set.runs.last().map_or(cursor, |last| last.end);
        let balance = set.before_span || self.balances_columns();
        let outer = set
            .outer_limit
            .filter(|(limit, _)| *limit > 0.0 && limit.is_finite());

        for piece in 0..=MAX_SPLITS_PER_RUN {
            let remaining = set.block_limit.map(|limit| (limit - block).max(0.0));
            let available = outer.map(|(limit, start)| {
                let position = start + self.block_edges.block_start + block;
                limit - position.rem_euclid(limit)
            });
            let format = |height, balancing, continues| {
                format_block_runs(tracks, set.runs, cursor, height, balancing, continues)
            };
            // A definite inner size can exhaust its block space before the
            // outer flow ends. Only then permit inline overflow tracks.
            if let Some(capacity) = available
                && remaining.is_none_or(|left| left > capacity)
                && piece < MAX_SPLITS_PER_RUN
            {
                let (plan, next) = format(Some(capacity), false, true);
                if next > cursor && next < end {
                    self.sections.push(ColumnSection {
                        children: set.children.clone(),
                        source_start: cursor,
                        source_end: next,
                        block_start: block,
                        columns: Some(plan),
                    });
                    block += capacity;
                    cursor = next;
                    continue;
                }
            }

            // The final occupied set balances before every spanner, even
            // under column-fill:auto. Do not spend the entire definite
            // block limit on that set: later rows still have to fit.
            let mut plan = format(
                if set.before_span { None } else { remaining },
                balance,
                false,
            )
            .0;
            let limit = match (remaining, available) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            if let Some(capacity) = limit
                && plan.block_size > capacity
            {
                plan = format(Some(capacity), balance, false).0;
            }
            let height = plan.block_size;
            self.sections.push(ColumnSection {
                children: set.children,
                source_start: cursor,
                source_end: f32::INFINITY,
                block_start: block,
                columns: Some(plan),
            });
            return block + height;
        }
        unreachable!("the final pass retains overflow in the last piece")
    }
}
