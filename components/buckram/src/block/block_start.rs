use super::*;

const TOLERANCE: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct AssumedStart {
    margins: CollapsedMargin,
    lowest: f32,
    offset: f32,
}

impl AssumedStart {
    fn shift(self, margins: CollapsedMargin) -> f32 {
        let start = self.margins.collapse_with(margins).resolve();
        start.max(self.lowest) - self.offset
    }
}

pub(crate) struct SharingChild {
    style: BlockStyle,
    used_inline: UsedInlineSize,
    content_start: LogicalOffset,
    content_inline_size: f32,
    pulls_up: bool,
}

impl SharingChild {
    pub(crate) fn new(style: BlockStyle, used_inline: UsedInlineSize, pulls_up: bool) -> Self {
        let inside = style.logical_padding_border(0.0);
        let edges = inside.inline_start + inside.inline_end;
        Self {
            style,
            used_inline,
            content_start: LogicalOffset {
                inline: inside.inline_start,
                block: inside.block_start,
            },
            content_inline_size: (used_inline.border_box - edges).max(0.0),
            pulls_up,
        }
    }

    fn has_open_start(&self) -> bool {
        self.content_start.block == 0.0
    }
}

impl BlockFormattingContext {
    pub(super) fn is_at_open_start(&self) -> bool {
        self.adjoining_parent_start && self.collapse_parent_start
    }

    pub(crate) fn next_block_start(&self) -> f32 {
        self.block_start_after(CollapsedMargin::ZERO)
    }

    fn block_start_after(&self, margin: CollapsedMargin) -> f32 {
        if self.is_at_open_start() {
            self.block_cursor
        } else {
            self.block_cursor + self.active_margin.collapse_with(margin).resolve()
        }
    }

    pub(super) fn normal_in_flow_block_start(&self, margins: BlockMarginState) -> f32 {
        self.block_start_after(margins.block_start)
    }

    pub(crate) fn hypothetical_in_flow_block_start(
        &self,
        style: BlockStyle,
        margins: BlockMarginState,
    ) -> f32 {
        self.clearance(style.clear, margins)
            .unwrap_or_else(|| self.normal_in_flow_block_start(margins))
    }

    pub(super) fn clearance(&self, clear: ClearSide, margins: BlockMarginState) -> Option<f32> {
        let is_open = self.is_at_open_start();
        let adjoining = self.active_margin.collapse_with(margins.block_start);
        let shift = self
            .assumed_start
            .filter(|_| is_open)
            .map_or(0.0, |start| start.shift(adjoining));
        let start = self.normal_in_flow_block_start(margins) + shift;
        self.cleared_floats(clear)
            .any(|float| {
                (is_open && float.moves_with_start) || float.block_end() > start + TOLERANCE
            })
            .then(|| self.clearance_block_end(clear))
            .flatten()
    }

    pub(super) fn clearance_block_end(&self, clear: ClearSide) -> Option<f32> {
        self.cleared_floats(clear)
            .map(|float| float.block_end())
            .reduce(f32::max)
    }

    fn cleared_floats(&self, clear: ClearSide) -> impl Iterator<Item = &FloatExclusion> {
        self.float_exclusions
            .iter()
            .filter(move |float| match clear {
                ClearSide::None => false,
                ClearSide::Left => float.side == FloatSide::Left,
                ClearSide::Right => float.side == FloatSide::Right,
                ClearSide::Both => true,
            })
            .filter(|float| float.is_valid_exclusion())
    }

    fn joins_start(&self, style: BlockStyle, margins: BlockMarginState) -> bool {
        self.is_at_open_start() && self.clearance(style.clear, margins).is_none()
    }

    fn assumed_start_of(
        &self,
        style: BlockStyle,
        start: f32,
        cleared: Option<f32>,
    ) -> Option<AssumedStart> {
        let own = style.logical_margin(0.0).block_start.unwrap_or(0.0);
        let margins = self.active_margin.collapse(own);
        if !self.is_at_open_start() {
            return Some(AssumedStart {
                margins,
                lowest: cleared.map_or(f32::NEG_INFINITY, |end| end - self.block_cursor),
                offset: start - self.block_cursor,
            });
        }
        let outer = self.assumed_start?;
        if self
            .cleared_floats(style.clear)
            .any(|float| float.moves_with_start)
        {
            return None;
        }
        Some(AssumedStart {
            margins: outer.margins.collapse_with(margins),
            lowest: cleared.map_or(outer.lowest, |end| outer.lowest.max(end + outer.offset)),
            offset: outer.offset + start,
        })
    }

    pub(crate) fn floats_for(
        &self,
        child: &SharingChild,
        margins: BlockMarginState,
    ) -> Option<FloatContextState> {
        let style = child.style;
        let cleared = self.clearance(style.clear, margins);
        let start = cleared.unwrap_or_else(|| self.normal_in_flow_block_start(margins));
        let content_start = start + child.content_start.block;
        let assumed_start = child
            .has_open_start()
            .then(|| self.assumed_start_of(style, start, cleared))
            .flatten();
        let highest =
            assumed_start.map_or(0.0, |start| start.shift(CollapsedMargin::ZERO).min(0.0));
        let joins_start = self.joins_start(style, margins);
        let exclusions: Vec<_> = self
            .float_exclusions
            .iter()
            .filter(|float| {
                let reaches_down = float.block_end() > content_start + highest;
                float.is_valid_exclusion()
                    && (reaches_down || child.pulls_up || (joins_start && float.moves_with_start))
            })
            .copied()
            .collect();
        if exclusions.is_empty() {
            return None;
        }
        let mut state = FloatContextState {
            exclusions,
            assumed_start,
        };
        state.translate(
            -(child.used_inline.margin_start + child.content_start.inline),
            -content_start,
        );
        if self.containing_block.flow.inline_start() != style.flow.inline_start() {
            state.mirror_inline(child.content_inline_size);
        }
        state.keep_moving(joins_start);
        Some(state)
    }

    pub(crate) fn place_sharing(
        &mut self,
        child: &SharingChild,
        border_box_size: PhysicalSize,
        margins: BlockMarginState,
        floats: Option<FloatContextState>,
    ) -> BlockPlacement {
        let style = child.style;
        let joins_start = self.joins_start(style, margins);
        let placement =
            self.place_in_flow_with_used_inline(style, border_box_size, margins, child.used_inline);
        if let Some(mut floats) = floats {
            floats.keep_moving(joins_start);
            self.import_descendant_float_state(
                floats,
                placement.logical_rect.inline_start + child.content_start.inline,
                placement.logical_rect.block_start + child.content_start.block,
                style.flow,
                child.content_inline_size,
            );
        }
        placement
    }
}

impl FloatContextState {
    fn keep_moving(&mut self, moves: bool) {
        for float in &mut self.exclusions {
            float.moves_with_start &= moves;
        }
    }
}
