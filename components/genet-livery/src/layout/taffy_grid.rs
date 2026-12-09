// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Projection of Livery's grid values into Taffy's grid style, the backend
//! until Buckram's own grid formatting context lands (G3). Subgrid has no
//! Taffy form and lowers as `none`.

use livery::values::{
    GridAutoFlow as CssGridAutoFlow, GridAutoTracks, GridLine, GridTemplate, GridTemplateAreas,
    RepeatCount, TrackBreadth, TrackListEntry, TrackSize,
};
use taffy::style::{
    GridAutoFlow, GridPlacement, GridTemplateArea, GridTemplateAreas as TaffyAreas,
    GridTemplateComponent, GridTemplateRepetition, MaxTrackSizingFunction, MinTrackSizingFunction,
    RepetitionCount, Style, TrackSizingFunction,
};
use taffy::{MinMax, geometry::Line};

use super::ComputedValues;
use super::taffy_style::length_percentage;

/// Set every grid container and grid item field of `style`.
pub(in crate::layout) fn apply_grid_style(style: &mut Style, computed: &ComputedValues, em: f32) {
    (style.grid_template_rows, style.grid_template_row_names) =
        template(&computed.grid_template_rows, em);
    (
        style.grid_template_columns,
        style.grid_template_column_names,
    ) = template(&computed.grid_template_columns, em);
    style.grid_template_areas = areas(&computed.grid_template_areas);
    style.grid_auto_rows = auto_tracks(&computed.grid_auto_rows, em);
    style.grid_auto_columns = auto_tracks(&computed.grid_auto_columns, em);
    style.grid_auto_flow = auto_flow(computed.grid_auto_flow);
    style.grid_row = Line {
        start: placement(&computed.grid_row_start),
        end: placement(&computed.grid_row_end),
    };
    style.grid_column = Line {
        start: placement(&computed.grid_column_start),
        end: placement(&computed.grid_column_end),
    };
}

fn auto_flow(value: CssGridAutoFlow) -> GridAutoFlow {
    match value {
        CssGridAutoFlow::Row => GridAutoFlow::Row,
        CssGridAutoFlow::Column => GridAutoFlow::Column,
        CssGridAutoFlow::RowDense => GridAutoFlow::RowDense,
        CssGridAutoFlow::ColumnDense => GridAutoFlow::ColumnDense,
    }
}

fn clamp_i16(value: i32) -> i16 {
    value.clamp(i16::MIN.into(), i16::MAX.into()) as i16
}

fn clamp_u16(value: u32) -> u16 {
    value.min(u16::MAX.into()) as u16
}

fn placement(value: &GridLine) -> GridPlacement<String> {
    match value {
        GridLine::Auto => GridPlacement::Auto,
        GridLine::Ident(name) => GridPlacement::NamedLine(name.to_string(), 0),
        GridLine::Line { index, name: None } => GridPlacement::Line(clamp_i16(*index).into()),
        GridLine::Line {
            index,
            name: Some(name),
        } => GridPlacement::NamedLine(name.to_string(), clamp_i16(*index)),
        GridLine::Span { count, name: None } => GridPlacement::Span(clamp_u16(*count)),
        GridLine::Span {
            count,
            name: Some(name),
        } => GridPlacement::NamedSpan(name.to_string(), clamp_u16(*count)),
    }
}

fn min_breadth(value: TrackBreadth, em: f32) -> MinTrackSizingFunction {
    match value {
        TrackBreadth::Auto | TrackBreadth::Fr(_) => MinTrackSizingFunction::auto(),
        TrackBreadth::MinContent => MinTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => MinTrackSizingFunction::max_content(),
        TrackBreadth::LengthPercentage(value) => length_percentage(value, em).into(),
    }
}

fn max_breadth(value: TrackBreadth, em: f32) -> MaxTrackSizingFunction {
    match value {
        TrackBreadth::Auto => MaxTrackSizingFunction::auto(),
        TrackBreadth::Fr(value) => MaxTrackSizingFunction::fr(value),
        TrackBreadth::MinContent => MaxTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => MaxTrackSizingFunction::max_content(),
        TrackBreadth::LengthPercentage(value) => length_percentage(value, em).into(),
    }
}

fn track(value: TrackSize, em: f32) -> TrackSizingFunction {
    match value {
        TrackSize::Breadth(breadth) => MinMax {
            min: min_breadth(breadth, em),
            max: max_breadth(breadth, em),
        },
        TrackSize::MinMax(min, max) => MinMax {
            min: min_breadth(min, em),
            max: max_breadth(max, em),
        },
        TrackSize::FitContent(limit) => MinMax {
            min: MinTrackSizingFunction::auto(),
            max: taffy::style_helpers::fit_content(length_percentage(limit, em)),
        },
    }
}

/// Tracks and the names of the lines around them: one name set per gap
/// between components, both edges included, as Taffy positions them.
fn template(
    value: &GridTemplate,
    em: f32,
) -> (Vec<GridTemplateComponent<String>>, Vec<Vec<String>>) {
    let GridTemplate::Tracks(entries) = value else {
        return (Vec::new(), Vec::new());
    };
    let mut components = Vec::new();
    let mut line_names = vec![Vec::new()];
    for entry in entries.iter() {
        match entry {
            TrackListEntry::Names(names) => line_names
                .last_mut()
                .expect("one name set per gap")
                .extend(names.iter().map(ToString::to_string)),
            TrackListEntry::Track(size) => {
                components.push(GridTemplateComponent::Single(track(*size, em)));
                line_names.push(Vec::new());
            },
            TrackListEntry::Repeat(count, body) => {
                components.push(GridTemplateComponent::Repeat(repetition(*count, body, em)));
                line_names.push(Vec::new());
            },
        }
    }
    (components, line_names)
}

fn repetition(
    count: RepeatCount,
    body: &[TrackListEntry],
    em: f32,
) -> GridTemplateRepetition<String> {
    let mut tracks = Vec::new();
    let mut line_names = vec![Vec::new()];
    for entry in body {
        match entry {
            TrackListEntry::Track(size) => {
                tracks.push(track(*size, em));
                line_names.push(Vec::new());
            },
            TrackListEntry::Names(names) => line_names
                .last_mut()
                .expect("one name set per gap")
                .extend(names.iter().map(ToString::to_string)),
            TrackListEntry::Repeat(..) => {},
        }
    }
    if line_names.iter().all(Vec::is_empty) {
        line_names.clear();
    }
    GridTemplateRepetition {
        count: match count {
            RepeatCount::Count(count) => RepetitionCount::Count(clamp_u16(count)),
            RepeatCount::AutoFill => RepetitionCount::AutoFill,
            RepeatCount::AutoFit => RepetitionCount::AutoFit,
        },
        tracks,
        line_names,
    }
}

fn auto_tracks(value: &GridAutoTracks, em: f32) -> Vec<TrackSizingFunction> {
    value.0.iter().map(|size| track(*size, em)).collect()
}

fn areas(value: &GridTemplateAreas) -> Option<TaffyAreas<String>> {
    let GridTemplateAreas::Areas(areas) = value else {
        return None;
    };
    let line = |index: u32| clamp_u16(index + 1);
    Some(TaffyAreas {
        areas: areas
            .areas()
            .iter()
            .map(|area| GridTemplateArea {
                name: area.name.to_string(),
                row_start: line(area.rows.start),
                row_end: line(area.rows.end),
                column_start: line(area.columns.start),
                column_end: line(area.columns.end),
            })
            .collect(),
        row_count: clamp_u16(areas.row_count()),
        column_count: clamp_u16(areas.column_count()),
    })
}
