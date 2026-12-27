use css_flow::LogicalAxis;

use super::item::{GridItem, ItemArea, clamp, or_zero};
use super::lines::{LinePair, PerAxis};
use super::measure::{Available, ItemMeasure, SizeQuery};
use super::tracks::GridTrack;
use crate::alignment::{ContentAlignment, ContentPosition, SelfAlignment, SelfPosition};
use crate::block::BlockSizeValue;

fn with_fallback(free: f32, count: usize, alignment: ContentAlignment) -> ContentPosition {
    let mut position = match alignment.position {
        ContentPosition::Normal => ContentPosition::Stretch,
        position => position,
    };
    let mut safe = alignment.is_safe();
    if count <= 1 || free <= 0.0 {
        (position, safe) = match position {
            ContentPosition::Stretch | ContentPosition::SpaceBetween => {
                (ContentPosition::Start, true)
            },
            ContentPosition::SpaceAround | ContentPosition::SpaceEvenly => {
                (ContentPosition::Center, true)
            },
            other => (other, safe),
        };
    }
    if free <= 0.0 && safe {
        position = ContentPosition::Start;
    }
    position
}

fn offset(free: f32, count: usize, position: ContentPosition, first: bool) -> f32 {
    if first {
        return match position {
            ContentPosition::End => free,
            ContentPosition::Center => free / 2.0,
            ContentPosition::SpaceAround if free >= 0.0 => free / count as f32 / 2.0,
            ContentPosition::SpaceEvenly if free >= 0.0 => free / (count + 1) as f32,
            ContentPosition::SpaceAround | ContentPosition::SpaceEvenly => free / 2.0,
            _ => 0.0,
        };
    }
    let free = free.max(0.0);
    match position {
        ContentPosition::SpaceBetween => free / (count - 1) as f32,
        ContentPosition::SpaceAround => free / count as f32,
        ContentPosition::SpaceEvenly => free / (count + 1) as f32,
        _ => 0.0,
    }
}

pub(crate) fn align_tracks(
    content_size: f32,
    origin: f32,
    tracks: &mut [GridTrack],
    alignment: ContentAlignment,
) {
    let used: f32 = tracks.iter().map(|track| track.base_size).sum();
    let free = content_size - used;
    let count = tracks
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|track| !track.is_collapsed)
        .count();
    let position = with_fallback(free, count, alignment);
    let mut cursor = origin
        + if count == 0 {
            offset(free, count, position, true)
        } else {
            0.0
        };
    let mut seen_track = false;
    for (index, track) in tracks.iter_mut().enumerate() {
        let is_track = index % 2 == 1 && !track.is_collapsed;
        let gap = if is_track {
            offset(free, count, position, !seen_track)
        } else {
            0.0
        };
        track.offset = cursor + gap;
        cursor += gap + track.base_size;
        seen_track |= is_track;
    }
}

pub(crate) fn align_in_area(
    area: LinePair<f32>,
    alignment: SelfAlignment,
    size: f32,
    margin: LinePair<Option<f32>>,
    shim: f32,
) -> (f32, LinePair<f32>) {
    let fixed = LinePair::new(
        margin.start.unwrap_or(0.0) + shim,
        margin.end.unwrap_or(0.0),
    );
    let area_size = (area.end - area.start).max(0.0);
    let free = (area_size - size - fixed.start - fixed.end).max(0.0);
    let autos = u8::from(margin.start.is_none()) + u8::from(margin.end.is_none());
    let auto = if autos > 0 {
        free / f32::from(autos)
    } else {
        0.0
    };
    let used = LinePair::new(
        margin.start.unwrap_or(auto) + shim,
        margin.end.unwrap_or(auto),
    );
    let overflows = size + fixed.start + fixed.end > area_size;
    let position = if autos > 0 || (alignment.is_safe() && overflows) {
        SelfPosition::Start
    } else {
        alignment.position
    };
    let start = match position {
        SelfPosition::End | SelfPosition::LastBaseline => area_size - size - used.end,
        SelfPosition::Center => (area_size - size + used.start - used.end) / 2.0,
        _ => used.start,
    };
    (area.start + start, used)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedItem {
    pub index: usize,
    pub offset: PerAxis<f32>,
    pub size: PerAxis<f32>,
    pub margin: PerAxis<LinePair<f32>>,
    pub first_baseline: Option<f32>,
    pub area: PerAxis<LinePair<f32>>,
}

pub(crate) fn place_item(
    measure: &mut impl ItemMeasure,
    item: &GridItem,
    area: PerAxis<LinePair<f32>>,
) -> PlacedItem {
    let boxed = &item.boxed;
    let area_size = PerAxis::new(
        area.inline.end - area.inline.start,
        area.block.end - area.block.start,
    );
    let basis = PerAxis::new(Some(area_size.inline), Some(area_size.block));
    let alignment = item.alignment;
    let margins = PerAxis::new(
        boxed.margins(LogicalAxis::Inline, basis.inline),
        boxed.margins(LogicalAxis::Block, basis.inline),
    );
    let fixed = |axis: LogicalAxis| {
        let margin = margins.get(axis);
        margin.start.unwrap_or(0.0) + margin.end.unwrap_or(0.0)
    };
    let room = PerAxis::new(
        (area_size.inline - fixed(LogicalAxis::Inline)).max(0.0),
        (area_size.block - fixed(LogicalAxis::Block) - item.baseline_shim).max(0.0),
    );
    let keyword_space = |axis: LogicalAxis| match boxed.size.copied(axis) {
        BlockSizeValue::MinContent => Some(Available::MinContent),
        BlockSizeValue::MaxContent => Some(Available::MaxContent),
        BlockSizeValue::FitContent => Some(Available::Definite(room.copied(axis))),
        BlockSizeValue::FitContentWithin(limit) => {
            Some(Available::Definite(or_zero(limit, basis.copied(axis))))
        },
        _ => None,
    };
    let own_area = ItemArea {
        size: basis,
        margins: PerAxis::new(
            fixed(LogicalAxis::Inline),
            fixed(LogicalAxis::Block) + item.baseline_shim,
        ),
    };
    let (sizes, [min, max]) = item.known_sizes(measure, own_area);
    let mut known = sizes;
    if known.inline.is_none()
        && let Some(space) = keyword_space(LogicalAxis::Inline)
    {
        let query = SizeQuery {
            known: PerAxis::default(),
            basis,
            available: PerAxis::new(space, Available::Definite(room.block)),
            content_sized: PerAxis::default(),
        };
        let size = measure.measure(item.index, LogicalAxis::Inline, query);
        known.inline = Some(clamp(size, min.inline, max.inline));
    }
    if known.block.is_none()
        && let Some(space) = keyword_space(LogicalAxis::Block)
    {
        let inline = known.inline.unwrap_or(room.inline);
        let query = SizeQuery {
            known: PerAxis::new(known.inline, None),
            basis,
            available: PerAxis::new(Available::Definite(inline), space),
            content_sized: PerAxis::default(),
        };
        let size = measure.measure(item.index, LogicalAxis::Block, query);
        known.block = Some(clamp(size, min.block, max.block));
    }
    let content_sized = PerAxis::new(
        sizes.inline.is_none() && known.inline.is_some(),
        sizes.block.is_none() && known.block.is_some(),
    );
    let output = measure.layout(
        item.index,
        SizeQuery {
            known,
            basis,
            available: PerAxis::new(
                Available::Definite(room.inline),
                Available::Definite(room.block),
            ),
            content_sized,
        },
    );
    let size = PerAxis::new(
        clamp(
            known.inline.unwrap_or(output.size.inline),
            min.inline,
            max.inline,
        ),
        clamp(
            known.block.unwrap_or(output.size.block),
            min.block,
            max.block,
        ),
    );
    let (inline_start, inline_margin) = align_in_area(
        area.inline,
        alignment.inline,
        size.inline,
        margins.inline,
        0.0,
    );
    let (block_start, block_margin) = align_in_area(
        area.block,
        alignment.block,
        size.block,
        margins.block,
        item.baseline_shim,
    );
    let first_baseline = if boxed.scroll_container.block {
        Some(
            output
                .first_baseline
                .unwrap_or(size.block)
                .clamp(0.0, size.block),
        )
    } else {
        output.first_baseline
    };
    PlacedItem {
        index: item.index,
        offset: PerAxis::new(inline_start, block_start),
        size,
        margin: PerAxis::new(inline_margin, block_margin),
        first_baseline,
        area,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alignment::OverflowAlignment;
    use crate::grid::input::{GridLength, TrackSize};

    fn track(size: f32) -> GridTrack {
        let mut track = GridTrack::track(TrackSize::fixed(GridLength::Px(size)));
        track.base_size = size;
        track
    }

    fn gutter() -> GridTrack {
        GridTrack::gutter(GridLength::ZERO)
    }

    fn aligned(position: ContentPosition) -> Vec<f32> {
        let mut tracks = vec![gutter(), track(10.0), gutter(), track(10.0), gutter()];
        align_tracks(100.0, 5.0, &mut tracks, ContentAlignment::of(position));
        tracks
            .iter()
            .skip(1)
            .step_by(2)
            .map(|track| track.offset)
            .collect()
    }

    #[test]
    fn tracks_distribute_free_space() {
        assert_eq!(aligned(ContentPosition::Start), vec![5.0, 15.0]);
        assert_eq!(aligned(ContentPosition::End), vec![85.0, 95.0]);
        assert_eq!(aligned(ContentPosition::Center), vec![45.0, 55.0]);
        assert_eq!(aligned(ContentPosition::SpaceBetween), vec![5.0, 95.0]);
        assert_eq!(aligned(ContentPosition::SpaceAround), vec![25.0, 75.0]);
        assert_eq!(
            aligned(ContentPosition::SpaceEvenly),
            vec![5.0 + 80.0 / 3.0, 15.0 + 160.0 / 3.0]
        );
    }

    #[test]
    fn auto_margins_absorb_free_space_and_safe_falls_back_to_start() {
        let area = LinePair::new(10.0, 110.0);
        let center = SelfAlignment::of(SelfPosition::Center);
        let (start, margin) =
            align_in_area(area, center, 20.0, LinePair::new(None, Some(0.0)), 0.0);
        assert_eq!((start, margin.start), (90.0, 80.0));
        let end = |overflow| SelfAlignment {
            position: SelfPosition::End,
            overflow,
        };
        let unsafe_end = end(OverflowAlignment::Unsafe);
        let one_auto = LinePair::new(None, Some(0.0));
        let (start, margin) = align_in_area(area, unsafe_end, 200.0, one_auto, 0.0);
        assert_eq!((start, margin.start), (10.0, 0.0));
        let safe = end(OverflowAlignment::Safe);
        let (start, _) = align_in_area(area, safe, 200.0, LinePair::new(Some(0.0), Some(0.0)), 0.0);
        assert_eq!(start, 10.0);
    }
}
