// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The whole algorithm against text-like stand-in items.

use css_flow::LogicalAxis;

use super::frame::ContainerFrame;
use super::input::{
    CalcSlot, GridContainerInput, GridItemInput, GridLength, GridTemplate, MaxTrackBreadth,
    MinTrackBreadth, SelfAlignment, SelfPosition, TemplateEntry, TrackSize,
};
use super::item::ItemBox;
use super::layout::{GridChild, GridLayout, GridOutcome, GridRequest, layout_grid};
use super::lines::PerAxis;
use super::measure::{Available, ItemMeasure, ItemOutput, SizeQuery};

/// Text that wraps between `min` and `max` inline, `block` tall.
#[derive(Clone, Copy)]
struct Text {
    min: f32,
    max: f32,
    block: f32,
    baseline: Option<f32>,
}

struct Texts(Vec<Text>);

impl Texts {
    fn inline(&self, item: usize, available: Available) -> f32 {
        let text = self.0[item];
        match available {
            Available::MinContent => text.min,
            Available::MaxContent => text.max,
            Available::Definite(size) => size.clamp(text.min, text.max),
        }
    }
}

impl ItemMeasure for Texts {
    fn measure(&mut self, item: usize, axis: LogicalAxis, query: SizeQuery) -> f32 {
        match axis {
            LogicalAxis::Inline => self.inline(item, query.available.inline),
            LogicalAxis::Block => self.0[item].block,
        }
    }

    fn layout(&mut self, item: usize, query: SizeQuery) -> ItemOutput {
        ItemOutput {
            size: PerAxis::new(
                query
                    .known
                    .inline
                    .unwrap_or_else(|| self.inline(item, query.available.inline)),
                query.known.block.unwrap_or(self.0[item].block),
            ),
            first_baseline: self.0[item].baseline,
            last_baseline: None,
        }
    }

    fn calc(&self, _: CalcSlot, _: f32) -> f32 {
        0.0
    }
}

fn tracks(sizes: &[TrackSize]) -> GridTemplate {
    GridTemplate {
        entries: sizes.iter().copied().map(TemplateEntry::Track).collect(),
        line_names: Box::new([]),
    }
}

fn frame(inline: Option<f32>) -> ContainerFrame {
    ContainerFrame {
        boxed: ItemBox::default(),
        padding_basis: None,
        parent: PerAxis::default(),
        known: PerAxis::new(inline, None),
        available: PerAxis::new(
            inline.map_or(Available::MaxContent, Available::Definite),
            Available::MaxContent,
        ),
        use_preferred_size: true,
        scrollbar: PerAxis::default(),
        size_containment: PerAxis::default(),
    }
}

fn run(
    container: &GridContainerInput,
    frame: &ContainerFrame,
    items: &[GridItemInput],
    texts: Vec<Text>,
) -> GridLayout {
    let children: Vec<GridChild<'_>> = items
        .iter()
        .map(|input| GridChild {
            input,
            boxed: ItemBox::default(),
        })
        .collect();
    match layout_grid(
        container,
        frame,
        &children,
        &mut Texts(texts),
        GridRequest::Layout,
    ) {
        GridOutcome::Layout(layout) => layout,
        GridOutcome::Size(_) => unreachable!("asked for layout"),
    }
}

const WORD: Text = Text {
    min: 20.0,
    max: 40.0,
    block: 10.0,
    baseline: None,
};

#[test]
fn fixed_and_flexible_columns_share_a_definite_width() {
    let container = GridContainerInput {
        templates: PerAxis::new(
            tracks(&[
                TrackSize::fixed(GridLength::Px(100.0)),
                TrackSize {
                    min: MinTrackBreadth::Auto,
                    max: MaxTrackBreadth::Fraction(1.0),
                },
            ]),
            GridTemplate::default(),
        ),
        ..GridContainerInput::default()
    };
    let items = vec![GridItemInput::default(); 3];
    let layout = run(&container, &frame(Some(300.0)), &items, vec![WORD; 3]);
    assert_eq!(layout.size, PerAxis::new(300.0, 20.0));
    let columns: Vec<_> = layout
        .axes
        .inline
        .tracks
        .iter()
        .map(|track| (track.start, track.end))
        .collect();
    assert_eq!(columns, vec![(0.0, 100.0), (100.0, 300.0)]);
    let placed: Vec<_> = layout
        .items
        .iter()
        .map(|item| (item.offset.inline, item.offset.block, item.size.inline))
        .collect();
    assert_eq!(
        placed,
        vec![(0.0, 0.0, 100.0), (100.0, 0.0, 200.0), (0.0, 10.0, 100.0)]
    );
}

#[test]
fn auto_columns_take_max_content_under_a_max_content_constraint() {
    let container = GridContainerInput {
        templates: PerAxis::new(
            tracks(&[TrackSize::AUTO, TrackSize::AUTO]),
            GridTemplate::default(),
        ),
        ..GridContainerInput::default()
    };
    let wide = Text { max: 50.0, ..WORD };
    let layout = run(
        &container,
        &frame(None),
        &vec![GridItemInput::default(); 2],
        vec![WORD, wide],
    );
    assert_eq!(layout.size.inline, 90.0);
    assert_eq!(layout.items[1].offset.inline, 40.0);
}

#[test]
fn baseline_aligned_items_in_a_row_are_shimmed_to_meet() {
    let container = GridContainerInput {
        templates: PerAxis::new(
            tracks(&[TrackSize::AUTO, TrackSize::AUTO]),
            GridTemplate::default(),
        ),
        ..GridContainerInput::default()
    };
    let baseline = SelfAlignment {
        position: SelfPosition::Baseline,
        safe: false,
    };
    let item = GridItemInput {
        alignment: PerAxis::new(SelfAlignment::default(), baseline),
        ..GridItemInput::default()
    };
    let low = Text {
        baseline: Some(5.0),
        ..WORD
    };
    let high = Text {
        baseline: Some(8.0),
        block: 12.0,
        ..WORD
    };
    let layout = run(
        &container,
        &frame(Some(100.0)),
        &[item.clone(), item],
        vec![low, high],
    );
    // The first is pushed down 3px so both baselines sit at 8px.
    assert_eq!(layout.items[0].offset.block, 3.0);
    assert_eq!(layout.items[1].offset.block, 0.0);
    assert_eq!(layout.size.block, 13.0);
    assert_eq!(layout.first_baseline, Some(8.0));
}
