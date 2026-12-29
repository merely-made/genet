use css_flow::LogicalAxis;

use crate::alignment::{ContentAlignment, ContentPosition, SelfAlignment, SelfPosition};

use super::align::{PlacedItem, align_tracks, place_item};
use super::explicit::{ExplicitSize, RepeatFit, explicit_size, initialize_tracks};
use super::frame::{Constants, ContainerFrame, constants};
use super::input::{CalcSlot, GridContainerInput, GridItemInput, GridName};
use super::item::{GridItem, ItemBox};
use super::lines::{LinePair, MAX_GRID_TRACKS, PerAxis, TrackCounts};
use super::measure::ItemMeasure;
use super::names::NamedLines;
use super::occupancy::Occupancy;
use super::placement::{ItemPlacement, estimate_counts, place_items};
use super::sizing::{AxisInput, Estimate, size_tracks};
use super::tracks::GridTrack;

#[derive(Clone, Copy, Debug)]
pub struct GridChild<'a> {
    pub input: &'a GridItemInput,
    pub boxed: ItemBox,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GridRequest {
    Size { inline_only: bool },
    Layout,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridAxis {
    pub tracks: Vec<LinePair<f32>>,
    pub counts: TrackCounts,
    pub line_names: Vec<Vec<GridName>>,
    pub origin: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GridLayout {
    pub size: PerAxis<f32>,
    pub axes: PerAxis<GridAxis>,
    pub items: Vec<PlacedItem>,
    pub first_baseline: Option<f32>,
    pub padding_box: PerAxis<LinePair<f32>>,
    pub content_box: PerAxis<LinePair<f32>>,
    pub(crate) names: NamedLines,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GridOutcome {
    Size(PerAxis<f32>),
    Layout(GridLayout),
}

const AXES: [LogicalAxis; 2] = [LogicalAxis::Inline, LogicalAxis::Block];

fn per_axis<T>(f: impl Fn(LogicalAxis) -> T) -> PerAxis<T> {
    PerAxis::new(f(LogicalAxis::Inline), f(LogicalAxis::Block))
}

pub(crate) fn resolve_self(alignment: SelfAlignment, items: SelfAlignment) -> SelfAlignment {
    let resolved = if alignment.position == SelfPosition::Auto {
        items
    } else {
        alignment
    };
    if resolved.position == SelfPosition::Auto {
        SelfAlignment {
            position: SelfPosition::Normal,
            ..resolved
        }
    } else {
        resolved
    }
}

fn content(alignment: ContentAlignment) -> ContentAlignment {
    match alignment.position {
        ContentPosition::Normal => ContentAlignment {
            position: ContentPosition::Stretch,
            ..alignment
        },
        _ => alignment,
    }
}

fn track_sum(tracks: &[GridTrack]) -> f32 {
    tracks.iter().map(|track| track.base_size).sum()
}

pub fn layout_grid(
    container: &GridContainerInput,
    frame: &ContainerFrame,
    children: &[GridChild<'_>],
    measure: &mut impl ItemMeasure,
    request: GridRequest,
) -> GridOutcome {
    let constants = constants(frame);
    if let GridRequest::Size { inline_only } = request {
        match (constants.outer.inline, constants.outer.block) {
            (Some(inline), Some(block)) => return GridOutcome::Size(PerAxis::new(inline, block)),
            (Some(inline), None) if inline_only => {
                return GridOutcome::Size(PerAxis::new(inline, 0.0));
            },
            _ => {},
        }
    }

    let explicit = per_axis(|axis| {
        let fit_size = constants
            .outer
            .copied(axis)
            .or(constants.max.copied(axis))
            .or(constants.min.copied(axis))
            .map(|size| constants.fit(axis, size) - constants.inset_sum(axis));
        let strategy = if constants
            .outer
            .copied(axis)
            .or(constants.max.copied(axis))
            .is_some()
        {
            RepeatFit::MostThatFit
        } else {
            RepeatFit::FewestThatFill
        };
        let calc = |slot: CalcSlot, basis| measure.calc(slot, basis);
        explicit_size(
            container.templates.get(axis),
            container.gaps.copied(axis),
            fit_size.map(|size| (size, strategy)),
            &calc,
        )
    });
    let mut names = NamedLines::new(
        &container.templates,
        container.areas.as_ref(),
        per_axis(|axis| explicit.get(axis).repetitions),
    );
    let explicit_tracks = per_axis(|axis| {
        explicit
            .get(axis)
            .tracks
            .max(names.area_tracks(axis))
            .min(MAX_GRID_TRACKS)
    });
    for axis in AXES {
        names.set_explicit_tracks(axis, explicit_tracks.copied(axis));
    }

    let placements: Vec<ItemPlacement> = children
        .iter()
        .map(|child| per_axis(|axis| names.resolve(axis, child.input.placement.get(axis))))
        .collect();
    let mut occupancy = Occupancy::with_counts(estimate_counts(explicit_tracks, &placements));
    let lines = place_items(&mut occupancy, &placements, container.auto_flow);
    let counts = per_axis(|axis| occupancy.counts(axis));
    let mut tracks = per_axis(|axis| {
        let ExplicitSize { repetitions, .. } = explicit.copied(axis);
        initialize_tracks(
            counts.copied(axis),
            container.templates.get(axis),
            container.auto_tracks.get(axis),
            container.gaps.copied(axis),
            repetitions,
            |index| occupancy.track_is_occupied(axis, index),
        )
    });

    let mut items: Vec<GridItem> = lines
        .iter()
        .enumerate()
        .map(|(index, lines)| {
            let child = &children[index];
            let alignment = per_axis(|axis| {
                resolve_self(
                    child.input.alignment.copied(axis),
                    container.items_alignment.copied(axis),
                )
            });
            let mut item = GridItem::new(index, *lines, child.boxed, alignment);
            item.line_indices = per_axis(|axis| {
                let counts = counts.copied(axis);
                lines.get(axis).map(|line| {
                    line.track_vec_index(counts)
                        .expect("placed inside the grid")
                })
            });
            for axis in AXES {
                let spanned = &tracks.get(axis)[item.track_range(axis)];
                *item.crosses_flexible.get_mut(axis) = spanned.iter().any(GridTrack::is_flexible);
                *item.crosses_intrinsic.get_mut(axis) =
                    spanned.iter().any(GridTrack::has_intrinsic_sizing_function);
            }
            item
        })
        .collect();
    let baselines = items
        .iter()
        .any(GridItem::participates_in_baseline_alignment);
    let intrinsic_inline_uses_rows = constants.outer.inline.is_none()
        && items.iter().any(|item| {
            (item.crosses_intrinsic.inline || item.crosses_flexible.inline)
                && measure.inline_depends_on_block(item.index)
        });
    let just_inline = request == GridRequest::Size { inline_only: true };

    let alignment = per_axis(|axis| content(container.content_alignment.copied(axis)));
    let mut inner = constants.inner;
    let axis_input =
        |axis: LogicalAxis, inner: PerAxis<Option<f32>>, estimate: Estimate| AxisInput {
            axis,
            min_size: constants.inner_min.copied(axis),
            max_size: constants.inner_max.copied(axis),
            alignment: alignment.get(axis).position,
            other_alignment: alignment.get(super::lines::other_axis(axis)).position,
            available: constants.available_grid,
            inner,
            estimate,
            baselines: baselines && axis == LogicalAxis::Block,
        };

    let PerAxis {
        inline: columns,
        block: rows,
    } = &mut tracks;
    size_tracks(
        measure,
        &axis_input(LogicalAxis::Inline, inner, Estimate::MaxFunction),
        columns,
        rows,
        &mut items,
    );
    let column_sum = track_sum(columns);
    inner.inline = inner.inline.or(Some(column_sum));
    if just_inline && !intrinsic_inline_uses_rows {
        return GridOutcome::Size(PerAxis::new(
            constants.border_box(LogicalAxis::Inline, column_sum),
            0.0,
        ));
    }
    for item in &mut items {
        item.area_cache = None;
    }

    size_tracks(
        measure,
        &axis_input(LogicalAxis::Block, inner, Estimate::BaseSize),
        rows,
        columns,
        &mut items,
    );
    let row_sum = track_sum(rows);
    let mut size = PerAxis::new(
        constants.border_box(LogicalAxis::Inline, column_sum),
        constants.border_box(LogicalAxis::Block, row_sum),
    );
    if matches!(request, GridRequest::Size { .. }) && !intrinsic_inline_uses_rows {
        return GridOutcome::Size(size);
    }
    let content_size = |size: PerAxis<f32>| {
        per_axis(|axis| (size.copied(axis) - constants.inset_sum(axis)).max(0.0))
    };
    let inner = {
        let content = content_size(size);
        PerAxis::new(Some(content.inline), Some(content.block))
    };

    let changed = rerun(
        measure,
        &constants,
        &mut tracks,
        &mut items,
        inner,
        &axis_input,
    );
    for axis in AXES {
        let has_percentage = tracks.get(axis).iter().any(GridTrack::uses_percentage);
        if changed.copied(axis) && !has_percentage {
            *size.get_mut(axis) = constants.border_box(axis, track_sum(tracks.get(axis)));
        }
    }
    if matches!(request, GridRequest::Size { .. }) {
        if just_inline {
            size.block = 0.0;
        }
        return GridOutcome::Size(size);
    }
    let content = content_size(size);

    for axis in AXES {
        align_tracks(
            content.copied(axis),
            constants.inset.get(axis).start,
            tracks.get_mut(axis),
            alignment.copied(axis),
        );
    }
    let mut placed = Vec::with_capacity(items.len());
    for item in &mut items {
        let area = per_axis(|axis| {
            let lines = item.line_indices.get(axis);
            let tracks = tracks.get(axis);
            LinePair::new(tracks[lines.start + 1].offset, tracks[lines.end].offset)
        });
        let result = place_item(measure, item, area);
        item.block_offset = result.offset.block;
        item.block_size = result.size.block;
        item.baseline = result.first_baseline;
        placed.push(result);
    }

    let first_baseline = container_baseline(&items);
    let axes = per_axis(|axis| {
        geometry(
            tracks.get(axis),
            counts.copied(axis),
            names.explicit_line_names(axis),
        )
    });
    GridOutcome::Layout(GridLayout {
        size,
        axes,
        items: placed,
        first_baseline,
        padding_box: per_axis(|axis| {
            let border = constants.border.get(axis);
            let scrollbar = constants.scrollbar.get(axis);
            LinePair::new(
                border.start + scrollbar.start,
                size.copied(axis) - border.end - scrollbar.end,
            )
        }),
        content_box: per_axis(|axis| {
            let inset = constants.inset.get(axis);
            LinePair::new(inset.start, size.copied(axis) - inset.end)
        }),
        names,
    })
}

fn rerun<M: ItemMeasure>(
    measure: &mut M,
    constants: &Constants,
    tracks: &mut PerAxis<Vec<GridTrack>>,
    items: &mut [GridItem],
    inner: PerAxis<Option<f32>>,
    axis_input: &impl Fn(LogicalAxis, PerAxis<Option<f32>>, Estimate) -> AxisInput,
) -> PerAxis<bool> {
    let guessed = |axis: LogicalAxis, tracks: &[GridTrack]| {
        constants.outer.copied(axis).is_none()
            && tracks
                .iter()
                .any(|track| track.uses_percentage() || track.is_flexible())
    };
    let mut changed = PerAxis::new(false, false);
    let mut rerun_columns = guessed(LogicalAxis::Inline, &tracks.inline);
    let mut rerun_rows = guessed(LogicalAxis::Block, &tracks.block);
    if rerun_columns {
        forget(items, LogicalAxis::Inline);
    } else {
        changed.inline = contributions_changed(measure, LogicalAxis::Inline, tracks, items, inner);
        rerun_columns = changed.inline;
    }
    if rerun_rows {
        forget(items, LogicalAxis::Block);
    }
    let PerAxis {
        inline: columns,
        block: rows,
    } = tracks;
    if rerun_columns {
        size_tracks(
            measure,
            &axis_input(LogicalAxis::Inline, inner, Estimate::BaseSize),
            columns,
            rows,
            items,
        );
        if !rerun_rows {
            changed.block =
                contributions_changed(measure, LogicalAxis::Block, tracks, items, inner);
            rerun_rows = changed.block;
        }
    }
    let PerAxis {
        inline: columns,
        block: rows,
    } = tracks;
    if rerun_rows {
        size_tracks(
            measure,
            &axis_input(LogicalAxis::Block, inner, Estimate::BaseSize),
            rows,
            columns,
            items,
        );
    }
    changed
}

fn forget(items: &mut [GridItem], axis: LogicalAxis) {
    for item in items {
        item.area_cache = None;
        *item.min_content_cache.get_mut(axis) = None;
        *item.max_content_cache.get_mut(axis) = None;
        *item.minimum_cache.get_mut(axis) = None;
    }
}

fn contributions_changed(
    measure: &mut impl ItemMeasure,
    axis: LogicalAxis,
    tracks: &PerAxis<Vec<GridTrack>>,
    items: &mut [GridItem],
    inner: PerAxis<Option<f32>>,
) -> bool {
    let other = super::lines::other_axis(axis);
    let mut changed = false;
    for item in items
        .iter_mut()
        .filter(|item| item.crosses_intrinsic.copied(axis))
    {
        let area = {
            let calc = |slot: CalcSlot, basis| measure.calc(slot, basis);
            item.area_size(
                axis,
                tracks.get(axis),
                tracks.get(other),
                inner,
                |track, _| Some(track.base_size),
                &calc,
            )
        };
        let mut available = area;
        *available.get_mut(axis) = None;
        let contribution = item.min_content(measure, axis, area, available);
        changed |= item.min_content_cache.copied(axis) != Some(contribution);
        item.area_cache = Some(area);
        *item.min_content_cache.get_mut(axis) = Some(contribution);
        *item.max_content_cache.get_mut(axis) = None;
        *item.minimum_cache.get_mut(axis) = None;
    }
    changed
}

fn container_baseline(items: &[GridItem]) -> Option<f32> {
    let first_row = items.iter().map(|item| item.lines.block.start).min()?;
    let mut row = items
        .iter()
        .filter(|item| item.lines.block.start == first_row);
    let first = row.next()?;
    let item = if first.participates_in_baseline_alignment() {
        first
    } else {
        row.find(|item| item.participates_in_baseline_alignment())
            .unwrap_or(first)
    };
    Some(item.block_offset + item.baseline.unwrap_or(item.block_size))
}

fn geometry(
    tracks: &[GridTrack],
    counts: TrackCounts,
    explicit_names: Vec<Vec<GridName>>,
) -> GridAxis {
    let tracks_out = tracks
        .iter()
        .skip(1)
        .step_by(2)
        .map(|track| LinePair::new(track.offset, track.offset + track.base_size))
        .collect::<Vec<_>>();
    let before = counts.negative_implicit as usize;
    let line_names = (0..=tracks_out.len())
        .map(|line| {
            line.checked_sub(before)
                .and_then(|explicit| explicit_names.get(explicit))
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    let origin = tracks
        .first()
        .map_or(0.0, |gutter| gutter.offset + gutter.base_size);
    GridAxis {
        tracks: tracks_out,
        counts,
        line_names,
        origin,
    }
}
