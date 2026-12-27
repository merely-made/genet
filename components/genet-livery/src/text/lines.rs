use buckram::{FloatAvailableSpace, FloatLineConstraints};

use super::breaker::LINE_FIT_TOLERANCE;
use super::line_box::{InlineBoxes, LineBox};
use super::line_content::LineContent;
use super::tape::{Position, Tape};
use super::*;

const MOST_FLOAT_BANDS: usize = 32;

#[derive(Clone, Copy)]
pub(crate) struct LineRequest<'a> {
    pub(crate) width: f32,
    pub(crate) intrinsic: Option<IntrinsicSizeKind>,
    pub(crate) constraints: Option<&'a FloatLineConstraints>,
}

pub(super) struct FittedLine<Id> {
    pub(super) content: LineContent,
    pub(super) line_box: LineBox<Id>,
    pub(super) band: FloatAvailableSpace,
    pub(super) top: f32,
}

impl LineRequest<'_> {
    pub(crate) fn within(width: f32) -> Self {
        Self {
            width,
            intrinsic: None,
            constraints: None,
        }
    }

    pub(super) fn is_min_content(&self) -> bool {
        self.intrinsic == Some(IntrinsicSizeKind::MinContent)
    }

    fn width(&self) -> f32 {
        if self.width.is_finite() {
            self.width.max(0.0)
        } else {
            f32::INFINITY
        }
    }

    fn floats(&self) -> Option<&FloatLineConstraints> {
        self.constraints.filter(|_| self.width.is_finite())
    }

    fn band(&self, top: f32, height: f32) -> FloatAvailableSpace {
        self.floats().map_or(
            FloatAvailableSpace {
                inline_start: 0.0,
                inline_size: self.width(),
            },
            |floats| floats.line_left_space(top, height),
        )
    }

    pub(super) fn fit<Id: Copy + Eq + Hash>(
        &self,
        tape: &Tape<'_, Id>,
        boxes: &InlineBoxes<Id>,
        start: Position,
        mut top: f32,
        indent: f32,
    ) -> FittedLine<Id> {
        let rtl = tape.paragraph.style.direction == Direction::Rtl;
        let sinks = tape.paragraph.style.text_wrap_mode == TextWrapMode::Wrap;
        let mut band = self.band(top, 0.0);
        let mut tries = 0;
        loop {
            tries += 1;
            let before = if rtl {
                self.width() - band.inline_start - band.inline_size
            } else {
                band.inline_start
            };
            let origin = indent + if before.is_finite() { before } else { 0.0 };
            let line = tape.line_from(start, band.inline_size - indent, origin);
            let content = LineContent::of(tape, line, origin);
            let line_box = boxes.line_box(tape, &content);
            let settled = tries == MOST_FLOAT_BANDS;
            if let Some(floats) = self.floats().filter(|_| !settled) {
                let height = line_box.height;
                let beside = floats.line_left_space(top, height);
                let moved = (beside.inline_start - band.inline_start).abs();
                let resized = (beside.inline_size - band.inline_size).abs();
                if moved.max(resized) > 0.01 {
                    band = beside;
                    continue;
                }
                let needed = content.width + indent;
                if sinks
                    && needed > band.inline_size + LINE_FIT_TOLERANCE
                    && let Some(lower) = floats.next_wider_block_start(top, height, needed)
                {
                    top = lower;
                    band = floats.line_left_space(top, height);
                    continue;
                }
            }
            return FittedLine {
                content,
                line_box,
                band,
                top,
            };
        }
    }
}
