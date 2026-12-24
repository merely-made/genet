use css_flow::LogicalAxis;

use super::input::GridPlacement;
use super::layout::GridLayout;
use super::lines::{LinePair, PerAxis};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedArea {
    pub area: PerAxis<LinePair<f32>>,
    pub auto: PerAxis<LinePair<bool>>,
}

impl GridLayout {
    pub fn positioned_area(&self, placement: &PerAxis<LinePair<GridPlacement>>) -> PositionedArea {
        let axis_area = |axis: LogicalAxis| {
            let geometry = self.axes.get(axis);
            let lines = self
                .names
                .resolve(axis, placement.get(axis))
                .positioned_lines()
                .map(|line| {
                    line.and_then(|line| line.track_vec_index(geometry.counts))
                        .map(|at| at / 2)
                });
            let tracks = &geometry.tracks;
            let padding = self.padding_box.copied(axis);
            let start = lines.start.and_then(|line| match tracks.get(line) {
                Some(track) => Some(track.start),
                None => Some(tracks.last().map_or(geometry.origin, |track| track.end)),
            });
            let end = lines.end.and_then(|line| match line.checked_sub(1) {
                Some(before) => tracks.get(before).map(|track| track.end),
                None => Some(tracks.first().map_or(geometry.origin, |track| track.start)),
            });
            (
                LinePair::new(start.unwrap_or(padding.start), end.unwrap_or(padding.end)),
                LinePair::new(start.is_none(), end.is_none()),
            )
        };
        let (inline, inline_auto) = axis_area(LogicalAxis::Inline);
        let (block, block_auto) = axis_area(LogicalAxis::Block);
        PositionedArea {
            area: PerAxis::new(inline, block),
            auto: PerAxis::new(inline_auto, block_auto),
        }
    }
}
