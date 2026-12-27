use super::*;

const TOLERANCE: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FloatAvoidingPlacement {
    pub(crate) block_start: f32,
    pub(crate) inline_start: f32,
    pub(crate) inline_size: UsedInlineSize,
}

struct FloatBand {
    start: f32,
    end: f32,
    float_at_end: bool,
}

impl BlockFormattingContext {
    pub(crate) fn place_beside_floats(
        &self,
        style: BlockStyle,
        from: f32,
        block_size: f32,
        border_box: impl Fn(f32) -> f32,
    ) -> FloatAvoidingPlacement {
        let containing = self.inline_size();
        let margins = style.logical_margin(containing);
        let start_margin = margins.inline_start.unwrap_or(0.0);
        let end_margin = margins.inline_end.unwrap_or(0.0);
        let mut block_start = from;
        while let Some(band) = self.float_band(block_start, block_size) {
            let start = band.start.max(start_margin);
            let end = band.end.min(containing - end_margin.max(0.0));
            let area = (end - start).max(0.0);
            let size = border_box(area.max(-(start_margin + end_margin)));
            let free = (area - size).max(0.0);
            let (before, after) = match (margins.inline_start, margins.inline_end) {
                (None, None) => (free / 2.0, free / 2.0),
                (None, Some(_)) => (free, 0.0),
                (Some(_), None) => (0.0, free),
                (Some(_), Some(_)) => style.shares(free),
            };
            let inline_start = start + before;
            let fits = size <= band.end - band.start + TOLERANCE
                && (!band.float_at_end || inline_start + size <= band.end + TOLERANCE);
            if fits {
                return FloatAvoidingPlacement {
                    block_start,
                    inline_start,
                    inline_size: UsedInlineSize {
                        margin_start: margins.inline_start.unwrap_or(before),
                        border_box: size,
                        margin_end: margins.inline_end.unwrap_or(after),
                    },
                };
            }
            let Some(next) = self.next_float_block_end(block_start, block_size) else {
                break;
            };
            block_start = next;
        }
        let size = border_box(containing - start_margin - end_margin);
        let inline_size = solve_inline_margins(style, containing, size);
        FloatAvoidingPlacement {
            block_start,
            inline_start: inline_size.margin_start,
            inline_size,
        }
    }

    fn float_band(&self, block_start: f32, block_size: f32) -> Option<FloatBand> {
        let mut band = None;
        for exclusion in self
            .float_exclusions
            .iter()
            .filter(|exclusion| exclusion.margin_box_overlaps_block(block_start, block_size))
        {
            let band = band.get_or_insert(FloatBand {
                start: 0.0,
                end: self.inline_size(),
                float_at_end: false,
            });
            let margin_box = exclusion.margin_box;
            if exclusion.at_inline_start {
                band.start = band
                    .start
                    .max(margin_box.inline_start + margin_box.inline_size);
            } else {
                band.end = band.end.min(margin_box.inline_start);
                band.float_at_end = true;
            }
        }
        band
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Direction, WritingMode};

    const RTL: FlowAxes = FlowAxes::new(WritingMode::HorizontalTb, Direction::Rtl);
    const LEFT: (FloatSide, f32, f32) = (FloatSide::Left, 46.0, 20.0);
    const RIGHT: (FloatSide, f32, f32) = (FloatSide::Right, 46.0, 20.0);

    fn context(flow: FlowAxes, floats: &[(FloatSide, f32, f32)]) -> BlockFormattingContext {
        let mut context = BlockFormattingContext::new(BlockContainingBlock {
            flow,
            content_box: PhysicalSize {
                width: 100.0,
                height: 0.0,
            },
        });
        for &(float, width, height) in floats {
            let style = BlockStyle {
                float,
                establishes_bfc: true,
                ..flow_root(flow, Some(0.0), Some(0.0))
            };
            context.place_float(style, PhysicalSize { width, height });
        }
        context
    }

    fn flow_root(flow: FlowAxes, left: Option<f32>, right: Option<f32>) -> BlockStyle {
        let margin = |margin: Option<f32>| {
            margin.map_or(FlowLengthAuto::Auto, |margin| {
                FlowLengthAuto::Value(FlowLength::px(margin))
            })
        };
        let mut style = BlockStyle {
            flow,
            containing_flow: flow,
            establishes_bfc: true,
            ..BlockStyle::default()
        };
        style.margin.left = margin(left);
        style.margin.right = margin(right);
        style
    }

    fn placed(
        context: &BlockFormattingContext,
        style: BlockStyle,
        width: Option<f32>,
    ) -> (f32, f32, f32) {
        let place =
            context.place_beside_floats(style, 0.0, 12.0, |space| width.unwrap_or(space).max(2.0));
        let left = if style.flow == RTL {
            100.0 - place.inline_start - place.inline_size.border_box
        } else {
            place.inline_start
        };
        (left, place.block_start, place.inline_size.border_box)
    }

    #[test]
    fn margins_of_a_flow_root_overlap_the_float_beside_it() {
        for (float, flow, left, right, expected) in [
            (LEFT, FlowAxes::HORIZONTAL_LTR, 0.0, 0.0, (46.0, 0.0, 54.0)),
            (
                LEFT,
                FlowAxes::HORIZONTAL_LTR,
                10.0,
                10.0,
                (46.0, 0.0, 44.0),
            ),
            (LEFT, FlowAxes::HORIZONTAL_LTR, 60.0, 60.0, (60.0, 0.0, 2.0)),
            (
                LEFT,
                FlowAxes::HORIZONTAL_LTR,
                -20.0,
                0.0,
                (46.0, 0.0, 54.0),
            ),
            (
                LEFT,
                FlowAxes::HORIZONTAL_LTR,
                -80.0,
                0.0,
                (-80.0, 20.0, 180.0),
            ),
            (RIGHT, FlowAxes::HORIZONTAL_LTR, 0.0, 0.0, (0.0, 0.0, 54.0)),
            (
                RIGHT,
                FlowAxes::HORIZONTAL_LTR,
                0.0,
                -20.0,
                (0.0, 0.0, 54.0),
            ),
            (LEFT, RTL, 0.0, 0.0, (46.0, 0.0, 54.0)),
            (LEFT, RTL, -20.0, 0.0, (46.0, 0.0, 54.0)),
            (RIGHT, RTL, 10.0, 10.0, (10.0, 0.0, 44.0)),
        ] {
            let style = flow_root(flow, Some(left), Some(right));
            assert_eq!(
                placed(&context(flow, &[float]), style, None),
                expected,
                "{float:?} {flow:?} {left} {right}"
            );
        }
    }

    #[test]
    fn a_margin_wider_than_the_band_moves_a_flow_root_below_the_float() {
        let beside = context(FlowAxes::HORIZONTAL_LTR, &[(FloatSide::Right, 50.0, 40.0)]);
        let style = flow_root(FlowAxes::HORIZONTAL_LTR, Some(51.0), Some(0.0));
        assert_eq!(placed(&beside, style, None), (51.0, 40.0, 49.0));
    }

    #[test]
    fn negative_margins_do_not_pull_a_flow_root_over_a_float() {
        let floats = [
            (FloatSide::Left, 50.0, 100.0),
            (FloatSide::Right, 20.0, 100.0),
        ];
        for (flow, left, right) in [
            (RTL, -20.0, 0.0),
            (FlowAxes::HORIZONTAL_LTR, 0.0, -20.0),
            (FlowAxes::HORIZONTAL_LTR, -20.0, 0.0),
        ] {
            let style = flow_root(flow, Some(left), Some(right));
            assert_eq!(
                placed(&context(flow, &floats), style, None),
                (50.0, 0.0, 30.0)
            );
        }
    }

    #[test]
    fn a_flow_root_keeps_the_place_found_beside_a_float() {
        let mut beside = context(FlowAxes::HORIZONTAL_LTR, &[LEFT]);
        let style = flow_root(FlowAxes::HORIZONTAL_LTR, Some(10.0), Some(0.0));
        let place = beside.place_beside_floats(style, 0.0, 12.0, |space| space);
        let size = PhysicalSize {
            width: place.inline_size.border_box,
            height: 12.0,
        };
        let placed =
            beside.place_float_avoiding_in_flow(style, size, BlockMarginState::default(), place);
        assert_eq!((placed.rect.x, placed.rect.y), (46.0, 0.0));
        assert_eq!(beside.used_block_size(), 12.0);
    }

    #[test]
    fn a_flow_root_too_wide_for_the_band_goes_below_the_float() {
        let style = flow_root(FlowAxes::HORIZONTAL_LTR, Some(0.0), Some(0.0));
        let beside = context(FlowAxes::HORIZONTAL_LTR, &[LEFT]);
        assert_eq!(placed(&beside, style, Some(54.0)), (46.0, 0.0, 54.0));
        assert_eq!(placed(&beside, style, Some(55.0)), (0.0, 20.0, 55.0));
    }

    #[test]
    fn a_flow_root_may_leave_its_container_on_a_side_without_a_float() {
        let style = flow_root(FlowAxes::HORIZONTAL_LTR, Some(70.0), Some(0.0));
        let beside = context(FlowAxes::HORIZONTAL_LTR, &[LEFT]);
        assert_eq!(placed(&beside, style, Some(50.0)), (70.0, 0.0, 50.0));
        let beside = context(FlowAxes::HORIZONTAL_LTR, &[RIGHT]);
        assert_eq!(placed(&beside, style, Some(20.0)), (70.0, 20.0, 20.0));
    }

    #[test]
    fn auto_margins_share_the_band_between_the_floats() {
        for (left, right, expected) in [
            (None, None, 62.0),
            (None, Some(0.0), 78.0),
            (Some(0.0), None, 46.0),
            (None, Some(10.0), 68.0),
        ] {
            let style = flow_root(FlowAxes::HORIZONTAL_LTR, left, right);
            let beside = context(FlowAxes::HORIZONTAL_LTR, &[LEFT]);
            assert_eq!(placed(&beside, style, Some(22.0)), (expected, 0.0, 22.0));
        }
    }

    #[test]
    fn legacy_alignment_applies_in_the_band() {
        let mut style = flow_root(FlowAxes::HORIZONTAL_LTR, Some(0.0), Some(0.0));
        style.overconstrained_inline_alignment = Some(OverconstrainedInlineAlignment::Center);
        let beside = context(FlowAxes::HORIZONTAL_LTR, &[LEFT]);
        assert_eq!(placed(&beside, style, Some(20.0)), (63.0, 0.0, 20.0));
        style.overconstrained_inline_alignment = Some(OverconstrainedInlineAlignment::LineRight);
        assert_eq!(placed(&beside, style, Some(20.0)), (80.0, 0.0, 20.0));
    }

    #[test]
    fn a_flow_root_between_two_floats_waits_for_the_one_it_does_not_fit_beside() {
        let floats = [
            (FloatSide::Left, 30.0, 20.0),
            (FloatSide::Right, 40.0, 30.0),
        ];
        for flow in [FlowAxes::HORIZONTAL_LTR, RTL] {
            let style = flow_root(flow, Some(0.0), Some(0.0));
            let between = context(flow, &floats);
            assert_eq!(placed(&between, style, None), (30.0, 0.0, 30.0));
            assert_eq!(
                placed(&between, style, Some(42.0)),
                (if flow == RTL { 18.0 } else { 0.0 }, 20.0, 42.0)
            );
            assert_eq!(
                placed(&between, style, Some(62.0)),
                (if flow == RTL { 38.0 } else { 0.0 }, 30.0, 62.0)
            );
        }
    }

    #[test]
    fn a_box_without_height_stands_beside_a_float_that_starts_with_it() {
        let style = flow_root(FlowAxes::HORIZONTAL_LTR, Some(0.0), Some(0.0));
        let beside = context(FlowAxes::HORIZONTAL_LTR, &[LEFT]);
        let at = |from| {
            let place = beside.place_beside_floats(style, from, 0.0, |space| space);
            (place.inline_start, place.block_start)
        };
        assert_eq!(at(0.0), (46.0, 0.0));
        assert_eq!(at(10.0), (46.0, 10.0));
        assert_eq!(at(20.0), (0.0, 20.0));
    }
}
