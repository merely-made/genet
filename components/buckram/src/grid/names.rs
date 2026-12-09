// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! Named lines and areas (CSS Grid 2 §7.3, §8.3).
//!
//! Lines are stored as 1-based explicit line numbers. A named area's edges
//! are kept apart from the line map, so `grid-template-areas` makes no
//! `-start`/`-end` strings unless a template names such a line.

use std::collections::HashMap;

use crate::LogicalAxis;

use super::input::{GridAreas, GridName, GridPlacement, GridTemplate, RepeatCount, TemplateEntry};
use super::lines::{CssLine, LinePair, MAX_GRID_TRACKS, OriginZeroLine, PerAxis};
use super::placement::Placement;

/// The first line starting and ending an area in each axis; 0 is none.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct AreaEdges(PerAxis<LinePair<u32>>);

impl AreaEdges {
    fn line(&self, axis: LogicalAxis, end: bool) -> Option<u32> {
        let pair = self.0.get(axis);
        Some(if end { pair.end } else { pair.start }).filter(|line| *line != 0)
    }

    fn line_mut(&mut self, axis: LogicalAxis, end: bool) -> &mut u32 {
        let pair = self.0.get_mut(axis);
        if end { &mut pair.end } else { &mut pair.start }
    }
}

fn split_area_edge(name: &str) -> Option<(&str, bool)> {
    name.strip_suffix("-start")
        .map(|area| (area, false))
        .or_else(|| name.strip_suffix("-end").map(|area| (area, true)))
}

fn zero_based(line: u32) -> i32 {
    line as i32 - 1
}

#[derive(Clone, Debug, Default, PartialEq)]
struct AxisNames {
    /// Sorted, deduplicated lines per name.
    lines: HashMap<GridName, Vec<u32>>,
    /// Every (line, name) the template wrote, in source order.
    pairs: Vec<(u32, GridName)>,
    explicit_tracks: u16,
}

/// Resolves named placements against one container's templates and areas.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NamedLines {
    axes: PerAxis<AxisNames>,
    areas: HashMap<GridName, AreaEdges>,
    area_tracks: PerAxis<u16>,
}

impl NamedLines {
    /// Collect names from both templates, with `repetitions` copies of each
    /// axis's auto repeat.
    pub(crate) fn new(
        templates: &PerAxis<GridTemplate>,
        areas: Option<&GridAreas>,
        repetitions: PerAxis<u16>,
    ) -> Self {
        let mut named = Self::default();
        if let Some(areas) = areas {
            named.area_tracks = PerAxis::new(areas.column_count, areas.row_count);
            for area in areas.areas.iter() {
                let edges = PerAxis::new(area.columns.map(u32::from), area.rows.map(u32::from));
                named.areas.insert(area.name.clone(), AreaEdges(edges));
            }
        }
        for axis in [LogicalAxis::Inline, LogicalAxis::Block] {
            named.collect_axis(axis, templates.get(axis), repetitions.copied(axis));
        }
        for axis in [&mut named.axes.inline, &mut named.axes.block] {
            for lines in axis.lines.values_mut() {
                lines.sort_unstable();
                lines.dedup();
            }
        }
        named
    }

    fn collect_axis(&mut self, axis: LogicalAxis, template: &GridTemplate, auto_repetitions: u16) {
        let mut line = 0_u32;
        for index in 0..=template.entries.len() {
            line += 1;
            for name in template.names_before(index) {
                self.name_line(axis, name, line);
            }
            let Some(TemplateEntry::Repeat(repeat)) = template.entries.get(index) else {
                continue;
            };
            let count = match repeat.count {
                RepeatCount::Count(count) => count,
                RepeatCount::AutoFill | RepeatCount::AutoFit => auto_repetitions,
            };
            let per_repetition = repeat.tracks.len() as u32;
            for _ in 0..count {
                for (offset, names) in repeat.line_names.iter().enumerate() {
                    for name in names.iter() {
                        self.name_line(axis, name, line + offset as u32);
                    }
                }
                line += per_repetition;
                if line > u32::from(MAX_GRID_TRACKS) {
                    break;
                }
            }
            // A repetition's last line is the next entry's first; an empty
            // repeat leaves the next entry on the repeat's own line.
            line = line.saturating_sub(1);
        }
    }

    fn name_line(&mut self, axis: LogicalAxis, name: &GridName, line: u32) {
        let names = self.axes.get_mut(axis);
        names.pairs.push((line, name.clone()));
        // A line named `foo-start` also starts area `foo`; the first such
        // line wins, and an area's own edge line joins this name's lines.
        let mut area_line = 0;
        if let Some((area, end)) = split_area_edge(name) {
            let edges = self.areas.entry(area.into()).or_default();
            let edge = edges.line_mut(axis, end);
            area_line = *edge;
            *edge = if *edge == 0 { line } else { (*edge).min(line) };
        }
        let names = self.axes.get_mut(axis);
        names
            .lines
            .entry(name.clone())
            .and_modify(|lines| lines.push(line))
            .or_insert_with(|| {
                if area_line == 0 {
                    vec![line]
                } else {
                    vec![area_line, line]
                }
            });
    }

    /// Tracks `grid-template-areas` implies in `axis`.
    pub(crate) fn area_tracks(&self, axis: LogicalAxis) -> u16 {
        self.area_tracks.copied(axis)
    }

    pub(crate) fn set_explicit_tracks(&mut self, axis: LogicalAxis, tracks: u16) {
        self.axes.get_mut(axis).explicit_tracks = tracks;
    }

    /// Each explicit line's template names, in source order without
    /// repeats; area-made names are left out, as browsers do in resolved
    /// values. Empty when the axis names nothing.
    pub(crate) fn explicit_line_names(&self, axis: LogicalAxis) -> Vec<Vec<GridName>> {
        let names = self.axes.get(axis);
        if names.pairs.is_empty() {
            return Vec::new();
        }
        let mut lines = vec![Vec::new(); names.explicit_tracks as usize + 1];
        let mut pairs: Vec<&(u32, GridName)> = names.pairs.iter().collect();
        pairs.sort_by_key(|(line, _)| *line);
        for (line, name) in pairs {
            if let Some(slot) = lines.get_mut(*line as usize - 1)
                && !slot.contains(name)
            {
                slot.push(name.clone());
            }
        }
        lines
    }

    /// Resolve an item's edges in `axis` to origin-zero placements.
    pub(crate) fn resolve(
        &self,
        axis: LogicalAxis,
        placement: &LinePair<GridPlacement>,
    ) -> LinePair<Placement> {
        let resolver = AxisResolver {
            names: self.axes.get(axis),
            areas: &self.areas,
            axis,
        };
        resolver.resolve(placement)
    }
}

struct AxisResolver<'a> {
    names: &'a AxisNames,
    areas: &'a HashMap<GridName, AreaEdges>,
    axis: LogicalAxis,
}

impl AxisResolver<'_> {
    fn explicit(&self) -> u16 {
        self.names.explicit_tracks
    }

    fn last_explicit_line(&self) -> OriginZeroLine {
        OriginZeroLine(self.explicit() as i16)
    }

    fn area_line(&self, area: &str, end: bool) -> Option<u32> {
        self.areas.get(area)?.line(self.axis, end)
    }

    fn lines_named(&self, name: &str) -> Vec<u32> {
        match self.names.lines.get(name) {
            Some(lines) => lines.clone(),
            None => split_area_edge(name)
                .and_then(|(area, end)| self.area_line(area, end))
                .into_iter()
                .collect(),
        }
    }

    fn resolve(&self, placement: &LinePair<GridPlacement>) -> LinePair<Placement> {
        let edge = |value: &GridPlacement, end: bool| match value {
            GridPlacement::NamedLine(name, index) => {
                GridPlacement::Line(self.named_line(name, *index, end).0)
            },
            other => other.clone(),
        };
        let start = edge(&placement.start, false);
        let end = edge(&placement.end, true);
        let line = |css: i16| CssLine(css).to_origin_zero(self.explicit());
        // A named span counts named lines from the other edge's line
        // (§8.3.1); without a line there it is a span of one.
        if let (GridPlacement::Line(css), GridPlacement::NamedSpan(name, count)) = (&start, &end)
            && let Some(start) = line(*css)
        {
            let end = self.nth_forwards(&self.lines_named(name), start + 1, (*count).max(1));
            return LinePair::new(Placement::Line(start), Placement::Line(end));
        }
        if let (GridPlacement::NamedSpan(name, count), GridPlacement::Line(css)) = (&start, &end)
            && let Some(end) = line(*css)
        {
            let start = self.nth_backwards(&self.lines_named(name), end - 1, (*count).max(1));
            return LinePair::new(Placement::Line(start), Placement::Line(end));
        }
        LinePair::new(self.unnamed(&start), self.unnamed(&end))
    }

    fn unnamed(&self, value: &GridPlacement) -> Placement {
        match value {
            GridPlacement::Auto => Placement::Auto,
            GridPlacement::Line(css) => CssLine(*css)
                .to_origin_zero(self.explicit())
                .map_or(Placement::Auto, Placement::Line),
            GridPlacement::Span(count) => Placement::span(*count),
            GridPlacement::NamedSpan(..) => Placement::span(1),
            GridPlacement::NamedLine(..) => unreachable!("named lines resolve first"),
        }
    }

    /// `<integer>? <custom-ident>` (§8.3.1). A lone ident first tries the
    /// area edge `<ident>-start` or `<ident>-end`.
    fn named_line(&self, name: &str, index: i16, end: bool) -> CssLine {
        if index == 0
            && let Some(line) = self.area_line(name, end)
        {
            return OriginZeroLine::clamped(zero_based(line)).to_css(self.explicit());
        }
        let lines = self.lines_named(name);
        let line = if index >= 0 {
            self.nth_forwards(&lines, OriginZeroLine(0), index.max(1) as u16)
        } else {
            self.nth_backwards(&lines, self.last_explicit_line(), index.unsigned_abs())
        };
        line.to_css(self.explicit())
    }

    /// The `n`th of `lines` at or after `first`; when too few, every
    /// implicit line after the explicit grid counts as named.
    fn nth_forwards(&self, lines: &[u32], first: OriginZeroLine, n: u16) -> OriginZeroLine {
        let first = i32::from(first.0.max(0));
        let lines = &lines[lines.partition_point(|line| zero_based(*line) < first)..];
        let n = i32::from(n);
        let line = match lines.get(n as usize - 1) {
            Some(line) => zero_based(*line),
            None => {
                first.max(i32::from(self.last_explicit_line().0) + 1) + (n - lines.len() as i32) - 1
            },
        };
        OriginZeroLine::clamped(line)
    }

    /// The `n`th of `lines` at or before `last`, counting back; when too
    /// few, every implicit line before the explicit grid counts as named.
    fn nth_backwards(&self, lines: &[u32], last: OriginZeroLine, n: u16) -> OriginZeroLine {
        let last = i32::from(last.0.min(self.last_explicit_line().0));
        let lines = &lines[..lines.partition_point(|line| zero_based(*line) <= last)];
        let n = i32::from(n);
        let line = match lines.len().checked_sub(n as usize) {
            Some(index) => zero_based(lines[index]),
            None => last.min(-1) - (n - lines.len() as i32) + 1,
        };
        OriginZeroLine::clamped(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::input::{NamedArea, Repetition, TrackSize};

    fn names(list: &[&str]) -> Box<[GridName]> {
        list.iter().map(|name| GridName::from(*name)).collect()
    }

    fn resolved(
        named: &NamedLines,
        start: GridPlacement,
        end: GridPlacement,
    ) -> LinePair<Placement> {
        named.resolve(LogicalAxis::Inline, &LinePair::new(start, end))
    }

    fn line(index: i16) -> Placement {
        Placement::Line(OriginZeroLine(index))
    }

    /// `[a] 10px [b] repeat(2, [c] 10px [d]) [e]`: lines a=1, b=2, c=2,3,
    /// d=3,4, e=4; line 3 reads `[d c]`, as the expanded repeat does.
    fn template() -> GridTemplate {
        GridTemplate {
            entries: Box::new([
                TemplateEntry::Track(TrackSize::AUTO),
                TemplateEntry::Repeat(Repetition {
                    count: RepeatCount::Count(2),
                    tracks: Box::new([TrackSize::AUTO]),
                    line_names: Box::new([names(&["c"]), names(&["d"])]),
                }),
            ]),
            line_names: Box::new([names(&["a"]), names(&["b"]), names(&["e"])]),
        }
    }

    fn resolver() -> NamedLines {
        let mut named = NamedLines::new(
            &PerAxis::new(template(), GridTemplate::default()),
            None,
            PerAxis::new(0, 0),
        );
        named.set_explicit_tracks(LogicalAxis::Inline, 3);
        named
    }

    #[test]
    fn repeated_names_expand_and_collapse_at_the_seam() {
        let named = resolver();
        let lines = named.explicit_line_names(LogicalAxis::Inline);
        let text: Vec<Vec<&str>> = lines
            .iter()
            .map(|line| line.iter().map(|name| &**name).collect())
            .collect();
        assert_eq!(
            text,
            vec![vec!["a"], vec!["b", "c"], vec!["d", "c"], vec!["d", "e"]]
        );
    }

    #[test]
    fn named_lines_count_forwards_backwards_and_into_the_implicit_grid() {
        let named = resolver();
        assert_eq!(
            resolved(&named, named_ln("c", 2), GridPlacement::Auto).start,
            line(2)
        );
        assert_eq!(
            resolved(&named, named_ln("d", -1), GridPlacement::Auto).start,
            line(3)
        );
        // Only one `a`: the second counts the first implicit line after.
        assert_eq!(
            resolved(&named, named_ln("a", 2), GridPlacement::Auto).start,
            line(4)
        );
        assert_eq!(
            resolved(&named, named_ln("nope", 0), GridPlacement::Auto).start,
            line(4)
        );
        let span = resolved(
            &named,
            GridPlacement::Line(1),
            GridPlacement::NamedSpan("d".into(), 1),
        );
        assert_eq!(span, LinePair::new(line(0), line(2)));
    }

    #[test]
    fn area_edges_resolve_lone_idents() {
        let areas = GridAreas {
            areas: Box::new([NamedArea {
                name: "main".into(),
                columns: LinePair::new(2, 4),
                rows: LinePair::new(1, 2),
            }]),
            column_count: 3,
            row_count: 1,
        };
        let mut named = NamedLines::new(&PerAxis::default(), Some(&areas), PerAxis::new(0, 0));
        named.set_explicit_tracks(LogicalAxis::Inline, 3);
        let area = resolved(&named, named_ln("main", 0), named_ln("main", 0));
        assert_eq!(area, LinePair::new(line(1), line(3)));
        let edge = resolved(&named, named_ln("main-end", 0), GridPlacement::Auto);
        assert_eq!(edge.start, line(3));
    }

    fn named_ln(name: &str, index: i16) -> GridPlacement {
        GridPlacement::NamedLine(name.into(), index)
    }
}
