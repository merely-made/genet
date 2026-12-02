// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Inline flow into Buckram column fragmentainers.

use super::*;

pub(super) fn column_tracks<Id>(
    boxes: &GeneratedBoxTree<Id>,
    context: &InlineMeasure,
    inline_size: f32,
) -> Option<buckram::ColumnTracks>
where
    Id: Copy + Eq + Hash,
{
    let style = &context.style;
    let count = match style.column_count {
        ColumnCount::Auto => None,
        ColumnCount::Count(count) => Some(count as usize),
    };
    let em = font_size_px(&style.font_size, 16.0);
    let width = match style.column_width {
        ColumnWidth::Auto => None,
        ColumnWidth::Length(value) => Some(length_percentage_px(value, em, inline_size)),
    };
    if count.is_none() && width.is_none() {
        return None;
    }
    let owner = &boxes[context.formatting_owner];
    // A single direct inline formatting context supplies actual line breaks.
    // Block-child and mixed flows need block continuation before admission.
    if !matches!(owner.origin, BoxOrigin::Element(_))
        || style.writing_mode.is_vertical()
        || !matches!(
            owner.display.inside,
            Some(DisplayInside::Flow | DisplayInside::FlowRoot)
        )
        || !owner
            .children()
            .iter()
            .copied()
            .filter(|child| boxes[*child].positioning.is_in_flow())
            .eq(context
                .roots
                .iter()
                .copied()
                .filter(|root| boxes[*root].positioning.is_in_flow()))
    {
        return None;
    }
    let gap = match style.column_gap {
        CssGap::Normal => em,
        CssGap::Length(value) => length_percentage_px(value, em, inline_size).max(0.0),
    };
    buckram::ColumnTracks::resolve(inline_size, gap, count, width)
}

pub(super) fn line_columns(
    context: &InlineMeasure,
    layout: &InlineLayout<BoxId>,
    tracks: buckram::ColumnTracks,
) -> Option<buckram::LineColumns> {
    let style = &context.style;
    let em = font_size_px(&style.font_size, 16.0);
    let mut block_limit = resolved_explicit_size(style.height, em, None);
    if let Some(height) = &mut block_limit
        && style.box_sizing == livery::values::BoxSizing::BorderBox
    {
        let basis =
            tracks.inline_size * tracks.count as f32 + tracks.gap * (tracks.count - 1) as f32;
        let top = length_percentage_px(style.padding_top.0, em, basis)
            + border_width_px(style.border_top_style, style.border_top_width, em);
        let bottom = length_percentage_px(style.padding_bottom.0, em, basis)
            + border_width_px(style.border_bottom_style, style.border_bottom_width, em);
        *height = (*height - top - bottom).max(0.0);
    }
    let lines = layout.column_line_extents();
    if lines.is_empty() {
        return None;
    }
    Some(buckram::LineColumns::format(
        tracks,
        lines,
        block_limit,
        style.column_fill != ColumnFill::Auto,
        style.orphans.0 as usize,
        style.widows.0 as usize,
    ))
}

pub(super) fn register_columns(
    fragments: &mut FragmentTree,
    owner: FragmentId,
    flow: FlowAxes,
    plan: &buckram::LineColumns,
) -> Vec<buckram::FragmentainerId> {
    let owned = fragments.create_owned_fragmentation_context(owner, flow);
    plan.columns
        .iter()
        .enumerate()
        .map(|(index, _)| {
            fragments.create_fragmentainer(
                owned,
                LogicalRect {
                    inline_start: plan.tracks.inline_start(index),
                    block_start: 0.0,
                    inline_size: plan.tracks.inline_size,
                    block_size: plan.block_size,
                },
                buckram::FragmentainerKind::Column,
            )
        })
        .collect()
}
