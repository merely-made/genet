use super::{PositionedBoxInput, StaticEdge};
use crate::{BlockStyle, LinePair, PerAxis, PhysicalSides};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub(super) containing: f32,
    pub(super) padding_border: f32,
    static_margin_box: LinePair<f32>,
    static_edge: StaticEdge,
    insets: LinePair<Option<f32>>,
    margins: LinePair<Option<f32>>,
    follows_lines: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Placed {
    pub(super) start: f32,
    pub(super) margins: LinePair<f32>,
}

impl Area {
    pub(super) fn around(style: &BlockStyle, input: &PositionedBoxInput) -> PerAxis<Self> {
        let size = input.containing_size;
        let flow = style.containing_flow;
        let containing = flow.physical_size(size);
        let insets = flow.logical_sides(PhysicalSides {
            top: style.inset.top.resolve(containing.height),
            right: style.inset.right.resolve(containing.width),
            bottom: style.inset.bottom.resolve(containing.height),
            left: style.inset.left.resolve(containing.width),
        });
        let margins = style.logical_margin(size.inline);
        let padding_border = style.logical_padding_border(size.inline);
        let place = input.static_rect;
        PerAxis::new(
            Self {
                containing: size.inline,
                padding_border: padding_border.inline_start + padding_border.inline_end,
                static_margin_box: LinePair::new(
                    place.inline_start,
                    place.inline_start + place.inline_size,
                ),
                static_edge: input.static_edges.inline,
                insets: LinePair::new(insets.inline_start, insets.inline_end),
                margins: LinePair::new(margins.inline_start, margins.inline_end),
                follows_lines: true,
            },
            Self {
                containing: size.block,
                padding_border: padding_border.block_start + padding_border.block_end,
                static_margin_box: LinePair::new(
                    place.block_start,
                    place.block_start + place.block_size,
                ),
                static_edge: input.static_edges.block,
                insets: LinePair::new(insets.block_start, insets.block_end),
                margins: LinePair::new(margins.block_start, margins.block_end),
                follows_lines: false,
            },
        )
    }

    pub(super) fn has_both_insets(&self) -> bool {
        self.insets.start.is_some() && self.insets.end.is_some()
    }

    fn holds_to_the_end(&self) -> bool {
        match (self.insets.start, self.insets.end) {
            (None, Some(_)) => true,
            (None, None) => self.static_edge == StaticEdge::End,
            _ => false,
        }
    }

    fn between_insets(&self) -> LinePair<f32> {
        let LinePair { start, end } = match (self.insets.start, self.insets.end) {
            (None, None) => match self.static_edge {
                StaticEdge::Start => LinePair::new(self.static_margin_box.start, self.containing),
                StaticEdge::End => LinePair::new(0.0, self.static_margin_box.end),
            },
            (start, end) => {
                LinePair::new(start.unwrap_or(0.0), self.containing - end.unwrap_or(0.0))
            },
        };
        if self.holds_to_the_end() {
            LinePair::new(start.min(end), end)
        } else {
            LinePair::new(start, end.max(start))
        }
    }

    pub(super) fn filled(&self) -> f32 {
        let edges = self.between_insets();
        let margins = self.margins.map(|margin| margin.unwrap_or(0.0));
        (edges.end - edges.start - margins.start - margins.end).max(self.padding_border)
    }

    pub(super) fn place(&self, size: f32) -> Placed {
        let edges = self.between_insets();
        let mut margins = self.margins.map(|margin| margin.unwrap_or(0.0));
        if self.has_both_insets() {
            let rest = edges.end - edges.start - margins.start - size - margins.end;
            match (self.margins.start, self.margins.end) {
                (None, None) if self.follows_lines && rest < 0.0 => margins.end = rest,
                (None, None) => margins = LinePair::new(rest / 2.0, rest / 2.0),
                (None, Some(_)) => margins.start = rest,
                (Some(_), None) => margins.end = rest,
                (Some(_), Some(_)) => {},
            }
        }
        let start = if self.holds_to_the_end() {
            edges.end - margins.end - size
        } else {
            edges.start + margins.start
        };
        Placed { start, margins }
    }
}
