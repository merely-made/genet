// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Livery's grid values lowered into Buckram's grid inputs, in each grid
//! container's own axes: columns inline, rows block. Subgrid has no form
//! yet and lowers as `none` (G4).

use std::hash::Hash;

use crate::box_tree::GeneratedBoxTree;
use buckram::{
    AlgorithmNodeId, AlgorithmTree, BoxId, CalcSlot, ContentAlignment, ContentPosition, FlowAxes,
    GridAreas, GridAutoFlow, GridContainerInput, GridItemInput, GridLength, GridName,
    GridPlacement, GridTemplate, LinePair, MaxTrackBreadth, MinTrackBreadth, NamedArea, PerAxis,
    PhysicalSide, RepeatCount, Repetition, SelfAlignment, SelfPosition, TemplateEntry, TrackSize,
};
use livery::values::{
    Alignment as CssAlignment, Gap as CssGap, GridAutoFlow as CssGridAutoFlow, GridAutoTracks,
    GridLine, GridTemplate as CssGridTemplate, GridTemplateAreas,
    LengthPercentage as CssLengthPercentage, RepeatCount as CssRepeatCount, TrackBreadth,
    TrackListEntry, TrackSize as CssTrackSize,
};

use super::taffy_style::{
    DirectBoxSource, absolute_length_percentage, calc_slot, element_origin_node,
    subject_side_on_axis,
};
use super::{ComputedValues, StylePlane};

fn name(ident: &str) -> GridName {
    GridName::from(ident)
}

fn length(value: CssLengthPercentage, em: f32) -> GridLength {
    match value {
        CssLengthPercentage::Percentage(value) => GridLength::Percent(value),
        CssLengthPercentage::Calc(_) | CssLengthPercentage::Math(_) if value.has_percentage() => {
            GridLength::Calc(CalcSlot(calc_slot(value, em) as usize))
        },
        _ => GridLength::Px(absolute_length_percentage(value, em, 16.0, 0.0)),
    }
}

fn gap(value: CssGap, em: f32) -> GridLength {
    match value {
        CssGap::Normal => GridLength::ZERO,
        CssGap::Length(value) => length(value, em),
    }
}

fn min_breadth(value: TrackBreadth, em: f32) -> MinTrackBreadth {
    match value {
        TrackBreadth::Auto | TrackBreadth::Fr(_) => MinTrackBreadth::Auto,
        TrackBreadth::MinContent => MinTrackBreadth::MinContent,
        TrackBreadth::MaxContent => MinTrackBreadth::MaxContent,
        TrackBreadth::LengthPercentage(value) => MinTrackBreadth::Length(length(value, em)),
    }
}

fn max_breadth(value: TrackBreadth, em: f32) -> MaxTrackBreadth {
    match value {
        TrackBreadth::Auto => MaxTrackBreadth::Auto,
        TrackBreadth::Fr(value) => MaxTrackBreadth::Fraction(value),
        TrackBreadth::MinContent => MaxTrackBreadth::MinContent,
        TrackBreadth::MaxContent => MaxTrackBreadth::MaxContent,
        TrackBreadth::LengthPercentage(value) => MaxTrackBreadth::Length(length(value, em)),
    }
}

fn track(value: CssTrackSize, em: f32) -> TrackSize {
    match value {
        CssTrackSize::Breadth(breadth) => TrackSize {
            min: min_breadth(breadth, em),
            max: max_breadth(breadth, em),
        },
        CssTrackSize::MinMax(min, max) => TrackSize {
            min: min_breadth(min, em),
            max: max_breadth(max, em),
        },
        CssTrackSize::FitContent(limit) => TrackSize {
            min: MinTrackBreadth::Auto,
            max: MaxTrackBreadth::FitContent(length(limit, em)),
        },
    }
}

fn clamp_u16(value: u32) -> u16 {
    value.min(u16::MAX.into()) as u16
}

fn clamp_i16(value: i32) -> i16 {
    value.clamp(i16::MIN.into(), i16::MAX.into()) as i16
}

/// Tracks of a list or a repeat body, with one name set per gap, both
/// edges included.
fn tracks_and_names<T>(
    entries: &[TrackListEntry],
    mut entry: impl FnMut(&TrackListEntry) -> Option<T>,
) -> (Vec<T>, Vec<Vec<GridName>>) {
    let mut out = Vec::new();
    let mut names = vec![Vec::new()];
    for item in entries {
        if let TrackListEntry::Names(list) = item {
            names
                .last_mut()
                .expect("one name set per gap")
                .extend(list.iter().map(|ident| name(ident)));
        } else if let Some(value) = entry(item) {
            out.push(value);
            names.push(Vec::new());
        }
    }
    (out, names)
}

fn boxed_names(names: Vec<Vec<GridName>>) -> Box<[Box<[GridName]>]> {
    names.into_iter().map(Vec::into_boxed_slice).collect()
}

fn template(value: &CssGridTemplate, em: f32) -> GridTemplate {
    let CssGridTemplate::Tracks(entries) = value else {
        return GridTemplate::default();
    };
    let (entries, names) = tracks_and_names(entries, |entry| match entry {
        TrackListEntry::Track(size) => Some(TemplateEntry::Track(track(*size, em))),
        TrackListEntry::Repeat(count, body) => {
            Some(TemplateEntry::Repeat(repetition(*count, body, em)))
        },
        TrackListEntry::Names(_) => None,
    });
    let named = names.iter().any(|names| !names.is_empty());
    GridTemplate {
        entries: entries.into_boxed_slice(),
        line_names: if named {
            boxed_names(names)
        } else {
            Box::new([])
        },
    }
}

fn repetition(count: CssRepeatCount, body: &[TrackListEntry], em: f32) -> Repetition {
    let (tracks, names) = tracks_and_names(body, |entry| match entry {
        TrackListEntry::Track(size) => Some(track(*size, em)),
        _ => None,
    });
    Repetition {
        count: match count {
            CssRepeatCount::Count(count) => RepeatCount::Count(clamp_u16(count)),
            CssRepeatCount::AutoFill => RepeatCount::AutoFill,
            CssRepeatCount::AutoFit => RepeatCount::AutoFit,
        },
        tracks: tracks.into_boxed_slice(),
        line_names: boxed_names(names),
    }
}

fn auto_tracks(value: &GridAutoTracks, em: f32) -> Box<[TrackSize]> {
    value.0.iter().map(|size| track(*size, em)).collect()
}

fn areas(value: &GridTemplateAreas) -> Option<GridAreas> {
    let GridTemplateAreas::Areas(areas) = value else {
        return None;
    };
    let line = |index: u32| clamp_u16(index + 1);
    Some(GridAreas {
        areas: areas
            .areas()
            .iter()
            .map(|area| NamedArea {
                name: name(&area.name),
                columns: LinePair::new(line(area.columns.start), line(area.columns.end)),
                rows: LinePair::new(line(area.rows.start), line(area.rows.end)),
            })
            .collect(),
        column_count: clamp_u16(areas.column_count()),
        row_count: clamp_u16(areas.row_count()),
    })
}

fn placement(value: &GridLine) -> GridPlacement {
    match value {
        GridLine::Auto => GridPlacement::Auto,
        GridLine::Ident(ident) => GridPlacement::NamedLine(name(ident), 0),
        GridLine::Line { index, name: None } => GridPlacement::Line(clamp_i16(*index)),
        GridLine::Line {
            index,
            name: Some(ident),
        } => GridPlacement::NamedLine(name(ident), clamp_i16(*index)),
        GridLine::Span { count, name: None } => GridPlacement::Span(clamp_u16(*count)),
        GridLine::Span {
            count,
            name: Some(ident),
        } => GridPlacement::NamedSpan(name(ident), clamp_u16(*count)),
    }
}

fn content(value: CssAlignment) -> ContentAlignment {
    let position = match value {
        CssAlignment::Normal | CssAlignment::Auto => ContentPosition::Normal,
        CssAlignment::End | CssAlignment::FlexEnd | CssAlignment::SelfEnd => ContentPosition::End,
        CssAlignment::Center => ContentPosition::Center,
        CssAlignment::Stretch => ContentPosition::Stretch,
        CssAlignment::SpaceBetween => ContentPosition::SpaceBetween,
        CssAlignment::SpaceAround => ContentPosition::SpaceAround,
        CssAlignment::SpaceEvenly => ContentPosition::SpaceEvenly,
        // Baseline content alignment falls back to `start` (CSS Align 3 §4.2).
        CssAlignment::Start
        | CssAlignment::FlexStart
        | CssAlignment::SelfStart
        | CssAlignment::Baseline => ContentPosition::Start,
    };
    ContentAlignment {
        position,
        safe: false,
    }
}

/// A self-alignment value in the container axis whose start edge is
/// `side`; `self-start` and `self-end` resolve against `subject`'s own
/// writing mode, or the container's when there is no subject.
fn self_alignment(
    value: CssAlignment,
    side: PhysicalSide,
    subject: Option<FlowAxes>,
) -> SelfAlignment {
    let position = match value {
        CssAlignment::Auto => SelfPosition::Auto,
        CssAlignment::Normal
        | CssAlignment::SpaceBetween
        | CssAlignment::SpaceAround
        | CssAlignment::SpaceEvenly => SelfPosition::Normal,
        CssAlignment::Start | CssAlignment::FlexStart => SelfPosition::Start,
        CssAlignment::End | CssAlignment::FlexEnd => SelfPosition::End,
        CssAlignment::Center => SelfPosition::Center,
        CssAlignment::Baseline => SelfPosition::Baseline,
        CssAlignment::Stretch => SelfPosition::Stretch,
        CssAlignment::SelfStart | CssAlignment::SelfEnd => {
            let start = value == CssAlignment::SelfStart;
            match subject {
                Some(flow) if subject_side_on_axis(flow, side, start) == side => {
                    SelfPosition::Start
                },
                Some(_) => SelfPosition::End,
                None if start => SelfPosition::Start,
                None => SelfPosition::End,
            }
        },
    };
    SelfAlignment {
        position,
        safe: false,
    }
}

fn container_input(computed: &ComputedValues, flow: FlowAxes, em: f32) -> GridContainerInput {
    GridContainerInput {
        templates: PerAxis::new(
            template(&computed.grid_template_columns, em),
            template(&computed.grid_template_rows, em),
        ),
        auto_tracks: PerAxis::new(
            auto_tracks(&computed.grid_auto_columns, em),
            auto_tracks(&computed.grid_auto_rows, em),
        ),
        areas: areas(&computed.grid_template_areas),
        auto_flow: match computed.grid_auto_flow {
            CssGridAutoFlow::Row => GridAutoFlow::Row,
            CssGridAutoFlow::Column => GridAutoFlow::Column,
            CssGridAutoFlow::RowDense => GridAutoFlow::RowDense,
            CssGridAutoFlow::ColumnDense => GridAutoFlow::ColumnDense,
        },
        gaps: PerAxis::new(gap(computed.column_gap, em), gap(computed.row_gap, em)),
        content_alignment: PerAxis::new(
            content(computed.justify_content),
            content(computed.align_content),
        ),
        items_alignment: PerAxis::new(
            self_alignment(computed.justify_items, flow.inline_start(), None),
            self_alignment(computed.align_items, flow.block_start(), None),
        ),
    }
}

/// `auto` defers to the container's `*-items`, whose `self-start` and
/// `self-end` still name the item's own sides.
fn item_value(item: CssAlignment, items: CssAlignment) -> CssAlignment {
    match (item, items) {
        (CssAlignment::Auto, CssAlignment::SelfStart | CssAlignment::SelfEnd) => items,
        _ => item,
    }
}

fn item_input(
    computed: &ComputedValues,
    container: &ComputedValues,
    flow: FlowAxes,
    subject: FlowAxes,
) -> GridItemInput {
    GridItemInput {
        placement: PerAxis::new(
            LinePair::new(
                placement(&computed.grid_column_start),
                placement(&computed.grid_column_end),
            ),
            LinePair::new(
                placement(&computed.grid_row_start),
                placement(&computed.grid_row_end),
            ),
        ),
        alignment: PerAxis::new(
            self_alignment(
                item_value(computed.justify_self, container.justify_items),
                flow.inline_start(),
                Some(subject),
            ),
            self_alignment(
                item_value(computed.align_self, container.align_items),
                flow.block_start(),
                Some(subject),
            ),
        ),
    }
}

/// Give a grid container node and each of its element children their grid
/// inputs. Anonymous children keep the all-`auto` default.
pub(in crate::layout) fn lower_grid<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    styles: &StylePlane<Id>,
    boxes: &GeneratedBoxTree<Id>,
    container: BoxId,
    container_node: AlgorithmNodeId,
) where
    Id: Copy + Eq + Hash,
    Source: DirectBoxSource,
{
    let Some(computed) =
        element_origin_node(boxes[container].origin).and_then(|node| styles.get(node))
    else {
        return;
    };
    let flow = boxes[container].flow;
    let em = crate::paint::used_font_size(computed);
    tree.set_grid_container(container_node, container_input(computed, flow, em));
    for child in tree.children(container_node).to_vec() {
        let Some(child_box) = tree.source(child).direct_box() else {
            continue;
        };
        let css_box = &boxes[child_box];
        let Some(child_computed) =
            element_origin_node(css_box.origin).and_then(|node| styles.get(node))
        else {
            continue;
        };
        let input = item_input(child_computed, computed, flow, css_box.flow);
        if input != GridItemInput::default() {
            tree.set_grid_item(child, input);
        }
    }
}
