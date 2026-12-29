use buckram::{Direction, FlowAxes, PhysicalSide};
use livery::values::{
    ContentAlignment, ContentPosition, FlexDirection as CssFlexDirection, FlexWrap as CssFlexWrap,
    OverflowPosition, SelfAlignment, SelfPosition, Size as CssSize,
};
use taffy::style::{
    AlignContent, AlignContentKeyword, AlignItems, AlignItemsKeyword, AlignmentSafety,
    Direction as TaffyDirection, FlexDirection, FlexWrap, JustifyContent, Style,
};

use super::ComputedValues;
use super::alignment::{subject_side_on_axis, suppresses_stretch};

#[derive(Clone, Copy)]
pub(crate) struct FlexAxes {
    flow: FlowAxes,
    direction: CssFlexDirection,
    wrap: CssFlexWrap,
}

#[derive(Clone, Copy)]
struct Axis {
    start: PhysicalSide,
    end: PhysicalSide,
    single_line: bool,
}

impl Axis {
    fn is_horizontal(self) -> bool {
        matches!(self.start, PhysicalSide::Left | PhysicalSide::Right)
    }

    fn is_turned(self) -> bool {
        self.start == PhysicalSide::Bottom
    }

    fn turns_flow(self) -> bool {
        self.single_line && self.is_turned()
    }

    fn backend_starts_at(self, side: PhysicalSide) -> bool {
        (side == self.start) != self.is_turned()
    }
}

fn safety(overflow: Option<OverflowPosition>, implied: bool, axis: Axis) -> AlignmentSafety {
    match overflow {
        Some(OverflowPosition::Unsafe) => AlignmentSafety::Unsafe,
        None if !implied => AlignmentSafety::Default,
        _ if axis.is_turned() => AlignmentSafety::SafeTowardsEnd,
        _ => AlignmentSafety::Safe,
    }
}

impl FlexAxes {
    pub fn new(flow: FlowAxes, direction: CssFlexDirection, wrap: CssFlexWrap) -> Self {
        Self {
            flow,
            direction,
            wrap,
        }
    }

    pub fn of(container: &ComputedValues, flow: FlowAxes) -> Self {
        Self::new(flow, container.flex_direction, container.flex_wrap)
    }

    fn is_column(self) -> bool {
        matches!(
            self.direction,
            CssFlexDirection::Column | CssFlexDirection::ColumnReverse
        )
    }

    fn main(self) -> Axis {
        self.axis(self.is_column(), false)
    }

    fn cross(self) -> Axis {
        self.axis(!self.is_column(), self.wrap == CssFlexWrap::NoWrap)
    }

    fn axis(self, block: bool, single_line: bool) -> Axis {
        let (start, end) = if block {
            (self.flow.block_start(), self.flow.block_end())
        } else {
            (self.flow.inline_start(), self.flow.inline_end())
        };
        Axis {
            start,
            end,
            single_line,
        }
    }

    pub fn direction(self) -> FlexDirection {
        let main = self.main();
        match (
            main.is_horizontal(),
            self.reverses_main() != main.is_turned(),
        ) {
            (true, false) => FlexDirection::Row,
            (true, true) => FlexDirection::RowReverse,
            (false, false) => FlexDirection::Column,
            (false, true) => FlexDirection::ColumnReverse,
        }
    }

    fn reverses_main(self) -> bool {
        matches!(
            self.direction,
            CssFlexDirection::RowReverse | CssFlexDirection::ColumnReverse
        )
    }

    pub(crate) fn scroll_starts(self) -> [PhysicalSide; 2] {
        let start = |axis: Axis, reverse| if reverse { axis.end } else { axis.start };
        [
            start(self.main(), self.reverses_main()),
            start(self.cross(), self.wrap == CssFlexWrap::WrapReverse),
        ]
    }

    pub fn horizontal_direction(self) -> TaffyDirection {
        if [self.main().start, self.cross().start].contains(&PhysicalSide::Right) {
            TaffyDirection::Rtl
        } else {
            TaffyDirection::Ltr
        }
    }

    pub fn wrap(self) -> FlexWrap {
        match (self.wrap, self.cross().is_turned()) {
            (CssFlexWrap::NoWrap, _) => FlexWrap::NoWrap,
            (CssFlexWrap::Wrap, false) | (CssFlexWrap::WrapReverse, true) => FlexWrap::Wrap,
            (CssFlexWrap::WrapReverse, false) | (CssFlexWrap::Wrap, true) => FlexWrap::WrapReverse,
        }
    }

    fn line_side(self, left: bool) -> PhysicalSide {
        if !self.is_column() {
            if left == (self.flow.direction == Direction::Ltr) {
                self.flow.inline_start()
            } else {
                self.flow.inline_end()
            }
        } else if self.flow.is_horizontal() {
            self.flow.block_start()
        } else if left {
            PhysicalSide::Left
        } else {
            PhysicalSide::Right
        }
    }

    pub fn justify_content(self, value: ContentAlignment) -> JustifyContent {
        let value = match value.position {
            ContentPosition::Normal | ContentPosition::Stretch => {
                ContentAlignment::of(ContentPosition::FlowStart)
            },
            _ => value,
        };
        self.content(self.main(), value)
    }

    pub fn align_content(self, value: ContentAlignment) -> AlignContent {
        self.content(self.cross(), value)
    }

    fn content(self, axis: Axis, value: ContentAlignment) -> AlignContent {
        let edge = |side| {
            if axis.backend_starts_at(side) {
                AlignContentKeyword::Start
            } else {
                AlignContentKeyword::End
            }
        };
        let flow_edge = |start: bool| {
            if start == axis.turns_flow() {
                AlignContentKeyword::FlexEnd
            } else {
                AlignContentKeyword::FlexStart
            }
        };
        let (keyword, safe) = match value.position {
            ContentPosition::Normal => (AlignContentKeyword::Normal, false),
            ContentPosition::Stretch => (AlignContentKeyword::Stretch, false),
            ContentPosition::SpaceBetween => (AlignContentKeyword::SpaceBetween, true),
            ContentPosition::SpaceAround => (AlignContentKeyword::SpaceAround, true),
            ContentPosition::SpaceEvenly => (AlignContentKeyword::SpaceEvenly, true),
            ContentPosition::Baseline => (edge(axis.start), true),
            ContentPosition::LastBaseline => (edge(axis.end), true),
            ContentPosition::Center => (AlignContentKeyword::Center, false),
            ContentPosition::Start => (edge(axis.start), false),
            ContentPosition::End => (edge(axis.end), false),
            ContentPosition::FlowStart | ContentPosition::FlexStart => (flow_edge(true), false),
            ContentPosition::FlowEnd | ContentPosition::FlexEnd => (flow_edge(false), false),
            ContentPosition::Left => (edge(self.line_side(true)), false),
            ContentPosition::Right => (edge(self.line_side(false)), false),
        };
        AlignContent {
            keyword,
            safety: safety(value.overflow, safe, axis),
        }
    }

    pub fn align_items(self, value: SelfAlignment) -> AlignItems {
        self.align(value, self.flow)
    }

    pub fn align_self(
        self,
        container: &ComputedValues,
        item: &ComputedValues,
        item_flow: FlowAxes,
    ) -> Option<AlignItems> {
        let value = item.used_align_self(Some(container));
        if matches!(value.position, SelfPosition::Normal | SelfPosition::Stretch) {
            let size = self.cross_size(item);
            if suppresses_stretch(size) {
                return Some(self.align(SelfAlignment::of(SelfPosition::FlowStart), item_flow));
            }
            if item.align_self.0 == SelfAlignment::AUTO {
                return None;
            }
        }
        Some(self.align(value, item_flow))
    }

    fn cross_size(self, item: &ComputedValues) -> CssSize {
        if self.main().is_horizontal() {
            item.height
        } else {
            item.width
        }
    }

    fn align(self, value: SelfAlignment, subject: FlowAxes) -> AlignItems {
        let axis = self.cross();
        let edge = |side| {
            if axis.backend_starts_at(side) {
                AlignItemsKeyword::Start
            } else {
                AlignItemsKeyword::End
            }
        };
        let flow_edge = |start: bool| {
            if start == axis.turns_flow() {
                AlignItemsKeyword::FlexEnd
            } else {
                AlignItemsKeyword::FlexStart
            }
        };
        let own_edge = |start| edge(subject_side_on_axis(subject, axis.start, start));
        let (keyword, safe) = match value.position {
            SelfPosition::Auto | SelfPosition::Normal | SelfPosition::Stretch => {
                (AlignItemsKeyword::Stretch, axis.turns_flow())
            },
            SelfPosition::Baseline => (AlignItemsKeyword::Baseline, false),
            SelfPosition::LastBaseline => (own_edge(false), true),
            SelfPosition::Center | SelfPosition::AnchorCenter => (AlignItemsKeyword::Center, false),
            SelfPosition::Start | SelfPosition::Left => (edge(axis.start), false),
            SelfPosition::End | SelfPosition::Right => (edge(axis.end), false),
            SelfPosition::SelfStart => (own_edge(true), false),
            SelfPosition::SelfEnd => (own_edge(false), false),
            SelfPosition::FlowStart | SelfPosition::FlexStart => (flow_edge(true), false),
            SelfPosition::FlowEnd | SelfPosition::FlexEnd => (flow_edge(false), false),
        };
        AlignItems {
            keyword,
            safety: safety(value.overflow, safe, axis),
        }
    }
}

pub(in crate::layout) fn map_flex_child_self_alignment(
    style: &mut Style,
    (parent, parent_flow): (&ComputedValues, FlowAxes),
    (subject, subject_flow): (&ComputedValues, FlowAxes),
) {
    debug_assert!(parent.display.is_flex());
    style.align_self = FlexAxes::of(parent, parent_flow).align_self(parent, subject, subject_flow);
}
