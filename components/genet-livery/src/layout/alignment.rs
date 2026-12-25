use buckram::{
    ContentAlignment, ContentPosition, Direction, FlowAxes, OverflowAlignment, PhysicalSide,
    SelfAlignment, SelfPosition,
};
use livery::values::{self as css, OverflowPosition, Size as CssSize};
use taffy::style::{
    AlignContent, AlignContentKeyword, AlignItems, AlignItemsKeyword, AlignmentSafety,
};

fn overflow(value: Option<OverflowPosition>) -> OverflowAlignment {
    match value {
        None => OverflowAlignment::Default,
        Some(OverflowPosition::Safe) => OverflowAlignment::Safe,
        Some(OverflowPosition::Unsafe) => OverflowAlignment::Unsafe,
    }
}

pub(in crate::layout) fn content_alignment(
    value: css::ContentAlignment,
    flow: FlowAxes,
) -> ContentAlignment {
    let ltr = flow.direction == Direction::Ltr;
    let position = match value.position {
        css::ContentPosition::Normal => ContentPosition::Normal,
        css::ContentPosition::Stretch => ContentPosition::Stretch,
        css::ContentPosition::SpaceBetween => ContentPosition::SpaceBetween,
        css::ContentPosition::SpaceAround => ContentPosition::SpaceAround,
        css::ContentPosition::SpaceEvenly => ContentPosition::SpaceEvenly,
        css::ContentPosition::Center => ContentPosition::Center,
        css::ContentPosition::Start
        | css::ContentPosition::FlowStart
        | css::ContentPosition::FlexStart => ContentPosition::Start,
        css::ContentPosition::End
        | css::ContentPosition::FlowEnd
        | css::ContentPosition::FlexEnd => ContentPosition::End,
        css::ContentPosition::Left if ltr => ContentPosition::Start,
        css::ContentPosition::Left => ContentPosition::End,
        css::ContentPosition::Right if ltr => ContentPosition::End,
        css::ContentPosition::Right => ContentPosition::Start,
        css::ContentPosition::Baseline => {
            return ContentAlignment {
                position: ContentPosition::Start,
                overflow: OverflowAlignment::Safe,
            };
        },
        css::ContentPosition::LastBaseline => {
            return ContentAlignment {
                position: ContentPosition::End,
                overflow: OverflowAlignment::Safe,
            };
        },
    };
    ContentAlignment {
        position,
        overflow: overflow(value.overflow),
    }
}

pub(in crate::layout) fn self_alignment(
    value: css::SelfAlignment,
    start: PhysicalSide,
    container: FlowAxes,
    subject: FlowAxes,
) -> SelfAlignment {
    let ltr = container.direction == Direction::Ltr;
    let edge = |at_start| {
        if at_start {
            SelfPosition::Start
        } else {
            SelfPosition::End
        }
    };
    let position = match value.position {
        css::SelfPosition::Auto => SelfPosition::Auto,
        css::SelfPosition::Normal => SelfPosition::Normal,
        css::SelfPosition::Stretch => SelfPosition::Stretch,
        css::SelfPosition::Baseline => SelfPosition::Baseline,
        css::SelfPosition::LastBaseline => SelfPosition::LastBaseline,
        css::SelfPosition::Center | css::SelfPosition::AnchorCenter => SelfPosition::Center,
        css::SelfPosition::Start | css::SelfPosition::FlowStart | css::SelfPosition::FlexStart => {
            SelfPosition::Start
        },
        css::SelfPosition::End | css::SelfPosition::FlowEnd | css::SelfPosition::FlexEnd => {
            SelfPosition::End
        },
        css::SelfPosition::Left => edge(ltr),
        css::SelfPosition::Right => edge(!ltr),
        css::SelfPosition::SelfStart => edge(subject_side_on_axis(subject, start, true) == start),
        css::SelfPosition::SelfEnd => edge(subject_side_on_axis(subject, start, false) == start),
    };
    SelfAlignment {
        position,
        overflow: overflow(value.overflow),
    }
}

pub(in crate::layout) fn subject_side_on_axis(
    subject_flow: FlowAxes,
    axis_side: PhysicalSide,
    start: bool,
) -> PhysicalSide {
    let inline_start = subject_flow.inline_start();
    if same_physical_axis(inline_start, axis_side) {
        return if start {
            inline_start
        } else {
            subject_flow.inline_end()
        };
    }
    debug_assert!(same_physical_axis(subject_flow.block_start(), axis_side));
    if start {
        subject_flow.block_start()
    } else {
        subject_flow.block_end()
    }
}

fn same_physical_axis(first: PhysicalSide, second: PhysicalSide) -> bool {
    matches!(first, PhysicalSide::Left | PhysicalSide::Right)
        == matches!(second, PhysicalSide::Left | PhysicalSide::Right)
}

pub(in crate::layout) fn suppresses_stretch(size: CssSize) -> bool {
    matches!(
        size,
        CssSize::MinContent | CssSize::MaxContent | CssSize::FitContent(_)
    )
}

fn safety(value: Option<OverflowPosition>) -> AlignmentSafety {
    match value {
        None => AlignmentSafety::Default,
        Some(OverflowPosition::Safe) => AlignmentSafety::Safe,
        Some(OverflowPosition::Unsafe) => AlignmentSafety::Unsafe,
    }
}

pub(in crate::layout) fn block_items(value: css::SelfAlignment) -> AlignItems {
    let keyword = match value.position {
        css::SelfPosition::Auto | css::SelfPosition::Normal => AlignItemsKeyword::Normal,
        css::SelfPosition::Stretch => AlignItemsKeyword::Stretch,
        css::SelfPosition::Baseline => AlignItemsKeyword::Baseline,
        css::SelfPosition::Center | css::SelfPosition::AnchorCenter => AlignItemsKeyword::Center,
        css::SelfPosition::Start
        | css::SelfPosition::SelfStart
        | css::SelfPosition::FlowStart
        | css::SelfPosition::FlexStart
        | css::SelfPosition::Left => AlignItemsKeyword::Start,
        css::SelfPosition::End
        | css::SelfPosition::SelfEnd
        | css::SelfPosition::FlowEnd
        | css::SelfPosition::FlexEnd
        | css::SelfPosition::LastBaseline
        | css::SelfPosition::Right => AlignItemsKeyword::End,
    };
    AlignItems {
        keyword,
        safety: safety(value.overflow),
    }
}

pub(in crate::layout) fn block_self(value: css::SelfAlignment, size: CssSize) -> Option<AlignItems> {
    match value {
        css::SelfAlignment::AUTO => {
            suppresses_stretch(size).then_some(AlignItems::START)
        },
        value => Some(block_items(value)),
    }
}

pub(in crate::layout) fn block_content(value: css::ContentAlignment) -> AlignContent {
    let keyword = match value.position {
        css::ContentPosition::Normal => AlignContentKeyword::Normal,
        css::ContentPosition::Stretch => AlignContentKeyword::Stretch,
        css::ContentPosition::SpaceBetween => AlignContentKeyword::SpaceBetween,
        css::ContentPosition::SpaceAround => AlignContentKeyword::SpaceAround,
        css::ContentPosition::SpaceEvenly => AlignContentKeyword::SpaceEvenly,
        css::ContentPosition::Center => AlignContentKeyword::Center,
        css::ContentPosition::Start
        | css::ContentPosition::FlowStart
        | css::ContentPosition::FlexStart
        | css::ContentPosition::Baseline
        | css::ContentPosition::Left => AlignContentKeyword::Start,
        css::ContentPosition::End
        | css::ContentPosition::FlowEnd
        | css::ContentPosition::FlexEnd
        | css::ContentPosition::LastBaseline
        | css::ContentPosition::Right => AlignContentKeyword::End,
    };
    AlignContent {
        keyword,
        safety: safety(value.overflow),
    }
}
