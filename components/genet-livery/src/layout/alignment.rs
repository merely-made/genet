use std::hash::Hash;

use buckram::{
    BoxId, BoxOrigin, ContentAlignment, ContentPosition, Direction, DisplayInside, DisplayOutside,
    FlowAxes, InternalTableRole, OverflowAlignment, PhysicalSide, SelfAlignment, SelfPosition,
    TableCellAlignment,
};
use layout_dom_api::LayoutDom;
use livery::{
    ComputedValues,
    values::{self as css, Display, Float, OverflowPosition, Size as CssSize},
};

use super::controls::is_button;
use crate::{StylePlane, box_tree::GeneratedBoxTree, table_wrapper::wrapped_table_grid};

fn overflow(value: Option<OverflowPosition>) -> OverflowAlignment {
    match value {
        None => OverflowAlignment::Default,
        Some(OverflowPosition::Safe) => OverflowAlignment::Safe,
        Some(OverflowPosition::Unsafe) => OverflowAlignment::Unsafe,
    }
}

pub(in crate::layout) fn cell_alignment(alignment: TableCellAlignment) -> ContentAlignment {
    ContentAlignment {
        position: match alignment {
            TableCellAlignment::Baseline | TableCellAlignment::Top => ContentPosition::Start,
            TableCellAlignment::Middle => ContentPosition::Center,
            TableCellAlignment::Bottom => ContentPosition::End,
        },
        overflow: OverflowAlignment::Safe,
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
        CssSize::MinContent
            | CssSize::MaxContent
            | CssSize::FitContent
            | CssSize::FitContentWithin(_)
    )
}

pub(in crate::layout) fn justify_in_block<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    boxes: &GeneratedBoxTree<D::NodeId>,
    box_id: BoxId,
    computed: &mut ComputedValues,
) -> SelfAlignment
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let is_grid = boxes[box_id].display.internal_table == Some(InternalTableRole::Grid);
    let wrapper = boxes[box_id].parent().filter(|_| is_grid);
    let css_box = &boxes[wrapper.unwrap_or(box_id)];
    let node = if css_box.display.internal_table == Some(InternalTableRole::Wrapper) {
        wrapped_table_grid(boxes, wrapper.unwrap_or(box_id)).map(|grid| boxes[grid].origin)
    } else {
        Some(css_box.origin)
    };
    let Some(BoxOrigin::Element(node)) = node else {
        return SelfAlignment::default();
    };
    let in_blocks = css_box.parent().is_some_and(|parent| {
        matches!(
            boxes[parent].display.inside,
            Some(DisplayInside::Flow | DisplayInside::FlowRoot)
        )
    });
    if !in_blocks
        || css_box.display.outside != Some(DisplayOutside::Block)
        || !css_box.positioning.is_in_flow()
        || computed.float != Float::None
    {
        return SelfAlignment::default();
    }
    let parent = std::iter::successors(layout_dom_api::flat_parent(dom, node), |parent| {
        layout_dom_api::flat_parent(dom, *parent)
    })
    .find_map(|parent| {
        styles
            .get(parent)
            .filter(|style| style.display != Display::Contents)
    })
    .filter(|style| style.display != Display::Inline);
    let value = computed.used_justify_self(parent);
    let flow = boxes.containing_flow(wrapper.unwrap_or(box_id));
    if value.position == css::SelfPosition::Stretch {
        let (size, margins) = if flow.is_horizontal() {
            let margins = [computed.margin_left, computed.margin_right];
            (&mut computed.width, margins)
        } else {
            let margins = [computed.margin_top, computed.margin_bottom];
            (&mut computed.height, margins)
        };
        if *size == CssSize::Auto && !margins.contains(&css::Margin::Auto) {
            *size = CssSize::Stretch;
        }
    }
    if is_grid {
        return SelfAlignment::default();
    }
    if is_button(dom, node) {
        let size = if css_box.flow.is_horizontal() {
            &mut computed.width
        } else {
            &mut computed.height
        };
        if *size == CssSize::Auto {
            *size = CssSize::FitContent;
        }
    }
    self_alignment(value, flow.inline_start(), flow, css_box.flow)
}
