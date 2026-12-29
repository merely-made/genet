use std::ops::Range;

use livery::{ComputedValues, values::Overflow};

use super::{BoxKind, PreparedCommand, ShapedItem, TextFrame, VerticalTextPlacement};
use crate::layout::Fragment;

#[derive(Clone, Copy, Debug)]
pub(super) struct PaintLine {
    pub(super) bounds: Fragment,
    pub(super) baseline: f32,
    pub(super) float_insets: [f32; 2],
}

#[derive(Clone, Debug)]
pub(super) struct OverflowLine<Id> {
    pub(super) origin: (f32, f32),
    pub(super) line: PaintLine,
    pub(super) vertical: Option<VerticalTextPlacement>,
    pub(super) units: Vec<InkUnit<Id>>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct InkUnit<Id> {
    pub(super) span: InkSpan,
    pub(super) atomic: Option<Id>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct LineKey<Id> {
    owner: Id,
    origin: (u32, u32),
    top: u32,
}

impl<Id: Copy> LineKey<Id> {
    pub(super) fn new(owner: Id, origin: (f32, f32), top: f32) -> Self {
        Self {
            owner,
            origin: (origin.0.to_bits(), origin.1.to_bits()),
            top: top.to_bits(),
        }
    }

    pub(super) fn shift(&mut self, moved: &std::collections::HashMap<Id, (f32, f32)>)
    where
        Id: Eq + std::hash::Hash,
    {
        if let Some(offset) = moved.get(&self.owner) {
            self.origin.0 = (f32::from_bits(self.origin.0) + offset.0).to_bits();
            self.origin.1 = (f32::from_bits(self.origin.1) + offset.1).to_bits();
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct OverflowText<Id> {
    pub(super) line: LineKey<Id>,
    pub(super) clusters: Vec<ClusterInk>,
}

impl<Id> PreparedCommand<Id> {
    pub(super) fn keep_overflow_ink(&mut self, keep: InkSpan) -> bool {
        let Some(ink) = self.overflow.as_ref() else {
            return true;
        };
        if ink
            .clusters
            .iter()
            .all(|cluster| keep.contains(cluster.span))
        {
            return true;
        }
        let mut from = f32::INFINITY;
        let mut to = f32::NEG_INFINITY;
        let glyphs = ink
            .clusters
            .iter()
            .filter(|cluster| keep.contains(cluster.span))
            .flat_map(|cluster| {
                from = from.min(cluster.span.start);
                to = to.max(cluster.span.end);
                self.glyphs[cluster.glyphs.clone()].iter().copied()
            })
            .collect();
        if !from.is_finite() {
            return false;
        }
        self.glyphs = glyphs;
        self.lines.from = from;
        self.lines.to = to;
        self.lines.said = self.lines.said.and_then(|(start, end)| {
            let start = start.max(from);
            let end = end.min(to);
            (start < end).then_some((start, end))
        });
        true
    }
}

pub(super) fn has_inline_clip(style: &ComputedValues) -> bool {
    let overflow = if style.writing_mode.is_vertical() {
        style.overflow_y
    } else {
        style.overflow_x
    };
    overflow != Overflow::Visible
}

pub(super) fn record_ink<Id, Source>(
    frame: &mut TextFrame<Id>,
    owner: Option<Id>,
    lines: &[PaintLine],
    items: &[ShapedItem<Source>],
    vertical: Option<VerticalTextPlacement>,
    origin_at: impl Fn(f32) -> (f32, f32),
    included: impl Fn(f32) -> bool,
    mut node_for: impl FnMut(Source) -> Option<Id>,
) where
    Id: Copy + Eq + std::hash::Hash,
    Source: Copy,
{
    let Some(owner) = owner.filter(|_| !lines.is_empty()) else {
        return;
    };
    let mut items = items.iter().peekable();
    for &line in lines {
        let top = line.bounds.y;
        let included = included(top);
        let mut units = Vec::new();
        while let Some(item) = items.next_if(|item| item.line_top() <= top) {
            if !included || item.line_top() != top {
                continue;
            }
            match item {
                ShapedItem::Text(run) => {
                    units.extend(run.overflow_ink.iter().map(|cluster| InkUnit {
                        span: cluster.span,
                        atomic: None,
                    }))
                },
                ShapedItem::Box(shown) if shown.kind == BoxKind::Atomic => units.push(InkUnit {
                    span: InkSpan {
                        start: shown.line_fragment.x,
                        end: shown.line_fragment.x + shown.line_fragment.width,
                    },
                    atomic: node_for(shown.source),
                }),
                _ => {},
            }
        }
        if !units.is_empty() {
            frame
                .overflow_lines
                .entry(owner)
                .or_default()
                .push(OverflowLine {
                    origin: origin_at(top),
                    line,
                    vertical,
                    units,
                });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct InkSpan {
    pub(super) start: f32,
    pub(super) end: f32,
}

impl InkSpan {
    pub(super) fn contains(self, item: Self) -> bool {
        item.start >= self.start - 0.001 && item.end <= self.end + 0.001
    }
}

#[derive(Clone, Debug)]
pub(super) struct ClusterInk {
    pub(super) span: InkSpan,
    pub(super) glyphs: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct OverflowMark {
    pub(super) origin: f32,
    pub(super) clip: InkSpan,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct LineCut {
    pub(super) keep: InkSpan,
    pub(super) marks: [Option<OverflowMark>; 2],
}

pub(super) fn cut_line(
    units: &[InkSpan],
    port: InkSpan,
    widths: [Option<f32>; 2],
    starts_at_right: bool,
) -> Option<LineCut> {
    let first = units.first()?;
    let last = units.last()?;
    let mut left = widths[0].filter(|_| first.start < port.start - 0.001);
    let mut right = widths[1].filter(|_| last.end > port.end + 0.001);
    if let (Some(left_width), Some(right_width)) = (left, right)
        && left_width + right_width >= port.end - port.start
    {
        if starts_at_right {
            right = None;
        } else {
            left = None;
        }
    }
    if left.is_none() && right.is_none() {
        return None;
    }

    let start_unit = units
        .iter()
        .find(|unit| unit.end > port.start)
        .unwrap_or(first);
    let end_unit = units
        .iter()
        .rev()
        .find(|unit| unit.start < port.end)
        .unwrap_or(last);
    let (left_limit, left_edge) = if let Some(width) = left {
        let edge = units
            .iter()
            .find(|unit| unit.start >= port.start + width)
            .map_or(port.end, |unit| unit.start);
        let edge = if starts_at_right {
            edge.min(end_unit.start)
        } else {
            edge
        };
        (edge, edge.min(port.end).max(port.start))
    } else {
        (f32::NEG_INFINITY, port.start)
    };
    let (right_limit, right_edge) = if let Some(width) = right {
        let edge = units
            .iter()
            .rev()
            .find(|unit| unit.end <= port.end - width)
            .map_or(port.start, |unit| unit.end);
        let edge = if starts_at_right {
            edge
        } else {
            edge.max(start_unit.end)
        };
        (edge, edge.min(port.end).max(port.start))
    } else {
        (f32::INFINITY, port.end)
    };
    let left_mark = left
        .filter(|_| left_edge > port.start)
        .map(|width| OverflowMark {
            origin: left_edge - width,
            clip: InkSpan {
                start: port.start,
                end: left_edge,
            },
        });
    let right_mark = right
        .filter(|_| right_edge < port.end)
        .map(|_| OverflowMark {
            origin: right_edge,
            clip: InkSpan {
                start: right_edge,
                end: port.end,
            },
        });
    Some(LineCut {
        keep: InkSpan {
            start: left_limit,
            end: right_limit,
        },
        marks: [left_mark, right_mark],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(edges: &[f32]) -> Vec<InkSpan> {
        edges
            .windows(2)
            .map(|edge| InkSpan {
                start: edge[0],
                end: edge[1],
            })
            .collect()
    }

    #[test]
    fn overflow_follows_the_scrolled_clip_and_keeps_whole_units() {
        let units = spans(&[0.0, 10.0, 20.0, 40.0, 50.0]);
        let mark = [None, Some(10.0)];
        let cut = cut_line(
            &units,
            InkSpan {
                start: 0.0,
                end: 38.0,
            },
            mark,
            false,
        )
        .unwrap();
        assert_eq!(cut.keep.end, 20.0);
        assert_eq!(cut.marks[1].unwrap().origin, 20.0);
        let cut = cut_line(
            &units,
            InkSpan {
                start: 8.0,
                end: 46.0,
            },
            mark,
            false,
        )
        .unwrap();
        assert_eq!(cut.keep.end, 20.0);
        assert!(
            cut_line(
                &units,
                InkSpan {
                    start: 12.0,
                    end: 50.0
                },
                mark,
                false
            )
            .is_none()
        );
    }

    #[test]
    fn the_first_atomic_unit_is_not_replaced() {
        let units = spans(&[0.0, 60.0, 110.0]);
        let mark = [None, Some(50.0)];
        let cut = cut_line(
            &units,
            InkSpan {
                start: 0.0,
                end: 100.0,
            },
            mark,
            false,
        )
        .unwrap();
        assert_eq!(cut.keep.end, 60.0);
        assert_eq!(
            cut.marks[1].unwrap().clip,
            InkSpan {
                start: 60.0,
                end: 100.0
            }
        );
        let cut = cut_line(
            &units,
            InkSpan {
                start: 0.0,
                end: 35.0,
            },
            mark,
            false,
        )
        .unwrap();
        assert_eq!(cut.keep.end, 60.0);
        assert_eq!(cut.marks[1], None);
    }
}
