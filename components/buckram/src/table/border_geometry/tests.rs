use super::*;
use crate::table::sample::Sample;
use crate::table::{ResolvedTableBorder, TableBorderOrderKey, TableBorderOrigin, TableBorderSide};
use GridEdgeOrientation::{BlockRunning, InlineRunning};
use TableBorderStyle::{Dashed, Double, Hidden, None as Missing, Ridge, Solid};

type Border = (TableBorderStyle, f32, u32);

fn edge(orientation: GridEdgeOrientation, line: usize, segment: usize) -> TableGridEdge {
    TableGridEdge {
        orientation,
        line,
        segment,
    }
}

fn segments(
    lines: &TableGridLines,
    borders: impl IntoIterator<Item = (TableGridEdge, Border)>,
) -> Vec<CollapsedBorderPaintSegment<()>> {
    let source = Sample::inline("table / row / cell").grid.grid;
    let segments = borders.into_iter().map(|(edge, (style, width, order))| {
        let winner = TableBorderCandidate {
            edge,
            source,
            source_side: TableBorderSide::InlineStart,
            origin: TableBorderOrigin::Cell,
            style,
            width,
            color: (),
            order: TableBorderOrderKey(order),
        };
        ResolvedTableBorder {
            edge,
            winner: Some(winner),
            suppressed_by_hidden: style == Hidden,
            ledger: Vec::new(),
        }
    });
    let resolved = ResolvedTableBorderGrid {
        segments: segments.collect(),
    };
    let geometry = resolve_collapsed_border_geometry(source, lines, &resolved);
    geometry.expect("a geometry").segments
}

fn overlap(a: LogicalRect, b: LogicalRect) -> f32 {
    let shared = |a: f32, a_size: f32, b: f32, b_size: f32| {
        ((a + a_size).min(b + b_size) - a.max(b)).max(0.0)
    };
    shared(a.inline_start, a.inline_size, b.inline_start, b.inline_size)
        * shared(a.block_start, a.block_size, b.block_start, b.block_size)
}

#[test]
fn the_strongest_border_takes_a_joint() {
    let lines = TableGridLines {
        inline: vec![0.0, 100.0, 200.0],
        block: vec![0.0, 100.0, 200.0],
    };
    let around = [
        edge(InlineRunning, 1, 0),
        edge(InlineRunning, 1, 1),
        edge(BlockRunning, 1, 0),
        edge(BlockRunning, 1, 1),
    ];
    let solid = (Solid, 10.0, 1);
    let none = (Missing, 0.0, 0);
    for (borders, owner, size) in [
        ([solid; 4], 0, (10.0, 10.0)),
        ([none, solid, solid, solid], 1, (10.0, 10.0)),
        ([none, none, solid, solid], 2, (10.0, 0.0)),
        ([none, solid, (Solid, 10.0, 0), solid], 2, (10.0, 10.0)),
        ([solid, solid, solid, (Solid, 12.0, 9)], 3, (12.0, 10.0)),
        ([solid, (Solid, 20.0, 9), solid, solid], 1, (10.0, 20.0)),
        ([(Hidden, 90.0, 0), solid, solid, none], 1, (10.0, 10.0)),
        ([solid, solid, (Double, 10.0, 9), solid], 2, (10.0, 10.0)),
        (
            [(Dashed, 10.0, 0), (Ridge, 10.0, 0), none, solid],
            3,
            (10.0, 10.0),
        ),
    ] {
        let found = segments(&lines, around.into_iter().zip(borders));
        let joint = LogicalRect {
            inline_start: 100.0 - size.0 / 2.0,
            block_start: 100.0 - size.1 / 2.0,
            inline_size: size.0,
            block_size: size.1,
        };
        for segment in &found {
            let covered = overlap(segment.rect, joint);
            let all = if segment.edge == around[owner] {
                size.0 * size.1
            } else {
                0.0
            };
            assert_eq!(covered, all, "{borders:?}: {segment:?}");
        }
    }
}

#[test]
fn borders_leave_no_gap_and_never_lie_over_each_other() {
    let lines = TableGridLines {
        inline: vec![5.0, 45.0, 90.0, 140.0],
        block: vec![5.0, 65.0, 95.0],
    };
    let mut state = 1u32;
    let mut random = |count: u32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 16) % count
    };
    let edges = (0..3)
        .flat_map(|line| (0..3).map(move |segment| edge(InlineRunning, line, segment)))
        .chain((0..4).flat_map(|line| (0..2).map(move |segment| edge(BlockRunning, line, segment))))
        .collect::<Vec<_>>();
    for _ in 0..500 {
        let borders = edges.iter().map(|edge| {
            let style = [Solid, Dashed, Ridge][random(3) as usize];
            (*edge, (style, random(6) as f32 * 2.0, random(4)))
        });
        let borders = borders.collect::<Vec<_>>();
        let found = segments(&lines, borders.iter().copied());
        for (index, one) in found.iter().enumerate() {
            for other in &found[index + 1..] {
                assert_eq!(overlap(one.rect, other.rect), 0.0, "{one:?} and {other:?}");
            }
        }
        for (block, block_line) in lines.block.iter().enumerate() {
            for (inline, inline_line) in lines.inline.iter().enumerate() {
                let widest = |orientation, line: usize, after: usize| {
                    let ends =
                        |edge: TableGridEdge| edge.segment == after || edge.segment + 1 == after;
                    borders
                        .iter()
                        .filter(|(edge, _)| edge.orientation == orientation && edge.line == line)
                        .filter(|(edge, _)| ends(*edge))
                        .fold(0.0f32, |widest, (_, (_, width, _))| widest.max(*width))
                };
                let across = widest(BlockRunning, inline, block);
                let along = widest(InlineRunning, block, inline);
                let joint = LogicalRect {
                    inline_start: inline_line - across / 2.0,
                    block_start: block_line - along / 2.0,
                    inline_size: across,
                    block_size: along,
                };
                let covered = found
                    .iter()
                    .map(|one| overlap(one.rect, joint))
                    .sum::<f32>();
                assert_eq!(covered, across * along, "{block} {inline}: {borders:?}");
            }
        }
    }
}

#[test]
fn a_border_without_room_between_its_joints_is_not_drawn() {
    let lines = TableGridLines {
        inline: vec![0.0, 100.0],
        block: vec![0.0, 4.0],
    };
    let borders = [
        (edge(InlineRunning, 0, 0), (Solid, 10.0, 0)),
        (edge(InlineRunning, 1, 0), (Solid, 10.0, 0)),
        (edge(BlockRunning, 0, 0), (Solid, 10.0, 0)),
    ];
    let found = segments(&lines, borders);
    let edges = found.iter().map(|segment| segment.edge).collect::<Vec<_>>();
    assert_eq!(edges, [borders[0].0, borders[1].0]);
}

#[test]
fn the_double_borders_of_one_box_cross() {
    let lines = TableGridLines {
        inline: vec![4.5, 100.0],
        block: vec![4.5, 100.0],
    };
    for (style, start) in [(Double, 0.0), (Solid, 9.0)] {
        let borders = [
            (edge(InlineRunning, 0, 0), (style, 9.0, 0)),
            (edge(BlockRunning, 0, 0), (style, 9.0, 0)),
        ];
        let found = segments(&lines, borders);
        assert_eq!(found[0].rect.inline_start, 0.0);
        assert_eq!(found[1].rect.block_start, start);
    }
}
