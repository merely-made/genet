use super::*;

pub(in crate::layout) fn to_taffy_style(computed: &ComputedValues, font_size: f32) -> Style {
    let display = match computed.display {
        CssDisplay::None => Display::None,
        CssDisplay::Flex => Display::Flex,
        CssDisplay::Grid | CssDisplay::InlineGrid => Display::Grid,
        CssDisplay::Table | CssDisplay::InlineTable | CssDisplay::TableRow => Display::Block,
        _ => Display::Block,
    };
    let flex_flow = flex_flow_axes(computed);
    let flex_direction = physical_flex_direction(computed.flex_direction, flex_flow);
    let direction = if computed.display == CssDisplay::Flex {
        physical_flex_cross_axis_direction(computed.flex_direction, flex_direction, flex_flow)
    } else {
        TaffyDirection::Ltr
    };
    let float = match computed.float {
        CssFloat::None => TaffyFloat::None,
        CssFloat::Left => TaffyFloat::Left,
        CssFloat::Right => TaffyFloat::Right,
    };
    Style {
        display,
        float,
        box_sizing: match computed.box_sizing {
            CssBoxSizing::ContentBox => BoxSizing::ContentBox,
            CssBoxSizing::BorderBox => BoxSizing::BorderBox,
        },
        overflow: Point {
            x: overflow(computed.overflow_x),
            y: overflow(computed.overflow_y),
        },
        position: Position::Relative,
        inset: Rect::auto(),
        size: Size {
            width: dimension(computed.width, font_size),
            height: dimension(computed.height, font_size),
        },
        min_size: Size {
            width: size_limit(computed.min_width, font_size),
            height: size_limit(computed.min_height, font_size),
        },
        max_size: Size {
            width: size_limit(computed.max_width, font_size),
            height: size_limit(computed.max_height, font_size),
        },
        aspect_ratio: computed.aspect_ratio.preferred_ratio(),
        size_containment: match computed.container_type {
            ContainerType::Normal => Size {
                width: false,
                height: false,
            },
            ContainerType::InlineSize if computed.writing_mode.is_vertical() => Size {
                width: false,
                height: true,
            },
            ContainerType::InlineSize => Size {
                width: true,
                height: false,
            },
            ContainerType::Size => Size {
                width: true,
                height: true,
            },
        },
        flex_direction,
        direction,
        flex_wrap: physical_flex_wrap(computed, flex_direction, flex_flow),
        flex_basis: flex_basis(computed.flex_basis, font_size),
        flex_grow: computed.flex_grow.value(),
        flex_shrink: computed.flex_shrink.value(),
        order: computed.order.value(),
        margin: Rect {
            left: margin(computed.margin_left, font_size),
            right: margin(computed.margin_right, font_size),
            top: margin(computed.margin_top, font_size),
            bottom: margin(computed.margin_bottom, font_size),
        },
        padding: Rect {
            left: length_percentage(computed.padding_left.0, font_size),
            right: length_percentage(computed.padding_right.0, font_size),
            top: length_percentage(computed.padding_top.0, font_size),
            bottom: length_percentage(computed.padding_bottom.0, font_size),
        },
        border: Rect {
            left: border(
                computed.border_left_style,
                computed.border_left_width,
                font_size,
            ),
            right: border(
                computed.border_right_style,
                computed.border_right_width,
                font_size,
            ),
            top: border(
                computed.border_top_style,
                computed.border_top_width,
                font_size,
            ),
            bottom: border(
                computed.border_bottom_style,
                computed.border_bottom_width,
                font_size,
            ),
        },
        gap: physical_flex_gap(computed, font_size, flex_flow),
        align_items: container_alignment(computed.align_items)
            .map(|value| {
                align_items(physical_flex_cross_alignment(
                    computed,
                    value,
                    computed.flex_direction,
                    flex_direction,
                    flex_flow,
                ))
            })
            .unwrap_or(AlignItems::NORMAL),
        align_self: self_alignment(computed.align_self, computed.height),
        justify_items: container_alignment(computed.justify_items)
            .map(align_items)
            .unwrap_or(AlignItems::NORMAL),
        justify_self: self_alignment(computed.justify_self, computed.width),
        align_content: align_content(physical_flex_cross_alignment(
            computed,
            computed.align_content,
            computed.flex_direction,
            flex_direction,
            flex_flow,
        )),
        justify_content: physical_flex_justify_content(computed, flex_flow),
        grid_template_columns: grid_template(&computed.grid_template_columns, font_size),
        grid_template_rows: grid_template(&computed.grid_template_rows, font_size),
        grid_auto_flow: grid_auto_flow(computed.grid_auto_flow),
        grid_column: Line {
            start: grid_placement(computed.grid_column_start),
            end: grid_placement(computed.grid_column_end),
        },
        grid_row: Line {
            start: grid_placement(computed.grid_row_start),
            end: grid_placement(computed.grid_row_end),
        },
        ..Style::default()
    }
}

pub(in crate::layout) fn flex_flow_axes(computed: &ComputedValues) -> FlowAxes {
    let writing_mode = match computed.writing_mode {
        CssWritingMode::HorizontalTb => buckram::WritingMode::HorizontalTb,
        CssWritingMode::VerticalRl => buckram::WritingMode::VerticalRl,
        CssWritingMode::VerticalLr => buckram::WritingMode::VerticalLr,
        CssWritingMode::SidewaysRl => buckram::WritingMode::SidewaysRl,
        CssWritingMode::SidewaysLr => buckram::WritingMode::SidewaysLr,
    };
    let direction = match computed.direction {
        CssDirection::Ltr => buckram::Direction::Ltr,
        CssDirection::Rtl => buckram::Direction::Rtl,
    };
    FlowAxes::new(writing_mode, direction)
}

pub(in crate::layout) fn physical_flex_direction(
    direction: CssFlexDirection,
    flow: FlowAxes,
) -> FlexDirection {
    let start = physical_flex_main_axis_start(direction, flow);
    let reverse = matches!(
        direction,
        CssFlexDirection::RowReverse | CssFlexDirection::ColumnReverse
    );
    match (start, reverse) {
        (PhysicalSide::Left, false) | (PhysicalSide::Right, true) => FlexDirection::Row,
        (PhysicalSide::Right, false) | (PhysicalSide::Left, true) => FlexDirection::RowReverse,
        (PhysicalSide::Top, false) | (PhysicalSide::Bottom, true) => FlexDirection::Column,
        (PhysicalSide::Bottom, false) | (PhysicalSide::Top, true) => FlexDirection::ColumnReverse,
    }
}

pub(in crate::layout) fn physical_flex_main_axis_start(
    direction: CssFlexDirection,
    flow: FlowAxes,
) -> PhysicalSide {
    match direction {
        CssFlexDirection::Row | CssFlexDirection::RowReverse => flow.inline_start(),
        CssFlexDirection::Column | CssFlexDirection::ColumnReverse => flow.block_start(),
    }
}

pub(in crate::layout) fn physical_flex_cross_axis_direction(
    direction: CssFlexDirection,
    physical_direction: FlexDirection,
    flow: FlowAxes,
) -> TaffyDirection {
    let cross_start = match direction {
        CssFlexDirection::Row | CssFlexDirection::RowReverse => flow.block_start(),
        CssFlexDirection::Column | CssFlexDirection::ColumnReverse => flow.inline_start(),
    };
    if matches!(
        physical_direction,
        FlexDirection::Column | FlexDirection::ColumnReverse
    ) && cross_start == PhysicalSide::Right
    {
        TaffyDirection::Rtl
    } else {
        TaffyDirection::Ltr
    }
}

pub(in crate::layout) fn physical_flex_wrap(
    computed: &ComputedValues,
    physical_direction: FlexDirection,
    flow: FlowAxes,
) -> FlexWrap {
    let reverse = computed.display == CssDisplay::Flex
        && matches!(
            physical_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        )
        && matches!(
            computed.flex_direction,
            CssFlexDirection::Column | CssFlexDirection::ColumnReverse
        )
        && flow.inline_start() == PhysicalSide::Bottom;
    match (computed.flex_wrap, reverse) {
        (CssFlexWrap::NoWrap, _) => FlexWrap::NoWrap,
        (CssFlexWrap::Wrap, false) | (CssFlexWrap::WrapReverse, true) => FlexWrap::Wrap,
        (CssFlexWrap::WrapReverse, false) | (CssFlexWrap::Wrap, true) => FlexWrap::WrapReverse,
    }
}

pub(in crate::layout) fn physical_flex_cross_alignment(
    computed: &ComputedValues,
    value: CssAlignment,
    direction: CssFlexDirection,
    physical_direction: FlexDirection,
    flow: FlowAxes,
) -> CssAlignment {
    if computed.display == CssDisplay::Flex
        && matches!(
            physical_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        )
        && matches!(
            direction,
            CssFlexDirection::Column | CssFlexDirection::ColumnReverse
        )
        && flow.inline_start() == PhysicalSide::Bottom
    {
        match (value, computed.flex_wrap) {
            (CssAlignment::Start, _) => CssAlignment::End,
            (CssAlignment::End, _) => CssAlignment::Start,
            (CssAlignment::FlexStart, CssFlexWrap::NoWrap) => CssAlignment::FlexEnd,
            (CssAlignment::FlexEnd, CssFlexWrap::NoWrap) => CssAlignment::FlexStart,
            (value, _) => value,
        }
    } else {
        value
    }
}

pub(in crate::layout) fn physical_flex_justify_content(
    computed: &ComputedValues,
    flow: FlowAxes,
) -> JustifyContent {
    let value = if computed.display == CssDisplay::Flex {
        match (
            computed.justify_content,
            physical_flex_main_axis_start(computed.flex_direction, flow),
        ) {
            (CssAlignment::Normal, _) => CssAlignment::FlexStart,
            (CssAlignment::Start, PhysicalSide::Right | PhysicalSide::Bottom) => CssAlignment::End,
            (CssAlignment::End, PhysicalSide::Right | PhysicalSide::Bottom) => CssAlignment::Start,
            (value, _) => value,
        }
    } else {
        computed.justify_content
    };
    justify_content(value)
}

pub(in crate::layout) fn physical_flex_gap(
    computed: &ComputedValues,
    font_size: f32,
    flow: FlowAxes,
) -> Size<LengthPercentage> {
    let row_gap = gap(computed.row_gap, font_size);
    let column_gap = gap(computed.column_gap, font_size);
    if computed.display == CssDisplay::Flex && !flow.is_horizontal() {
        Size {
            width: row_gap,
            height: column_gap,
        }
    } else {
        Size {
            width: column_gap,
            height: row_gap,
        }
    }
}

pub(in crate::layout) fn enable_flex_grid_static_position_provider<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    styles: &StylePlane<Id>,
    boxes: &GeneratedBoxTree<Id>,
    container: BoxId,
    container_node: AlgorithmNodeId,
) where
    Id: Copy + Eq + Hash,
    Source: DirectBoxSource,
{
    let inside = boxes[container].display.inside;
    if !matches!(inside, Some(DisplayInside::Flex | DisplayInside::Grid)) {
        return;
    }
    let flex_parent = (inside == Some(DisplayInside::Flex))
        .then(|| element_origin_node(boxes[container].origin).and_then(|node| styles.get(node)))
        .flatten();
    let grid_flow = (inside == Some(DisplayInside::Grid)).then_some(boxes[container].flow);
    let children = tree.children(container_node).to_vec();
    for child in children {
        let direct_child = tree.source(child).direct_box();
        if let (Some(parent), Some(child_box)) = (flex_parent, direct_child) {
            let css_box = &boxes[child_box];
            if let Some(child_computed) =
                element_origin_node(css_box.origin).and_then(|node| styles.get(node))
            {
                map_flex_child_self_alignment(
                    tree.style_mut(child),
                    parent,
                    css_box.flow,
                    child_computed,
                );
            }
        }
        if matches!(
            tree.block_style(child).position,
            BuckramBlockPosition::Absolute | BuckramBlockPosition::Fixed
        ) {
            if let Some(container_flow) = grid_flow {
                let subject_alignment = tree.source(child).direct_box().and_then(|box_id| {
                    let css_box = &boxes[box_id];
                    css_box.origin.node().and_then(|node| {
                        styles.get(node).map(|computed| {
                            (css_box.flow, computed.align_self, computed.justify_self)
                        })
                    })
                });
                let style = tree.style_mut(child);
                if !container_flow.is_horizontal() {
                    map_vertical_grid_static_alignment(style, container_flow);
                }
                if let Some((subject_flow, align_self, justify_self)) = subject_alignment {
                    map_grid_static_self_alignment(
                        style,
                        container_flow,
                        subject_flow,
                        align_self,
                        justify_self,
                    );
                }
            }
            tree.enable_flex_grid_static_position_provider(child);
            if grid_flow.is_some()
                && tree.source(child).direct_box().is_some_and(|box_id| {
                    boxes[box_id].containing_block == ContainingBlock::Box(container)
                })
            {
                tree.use_grid_area_for_static_position(child);
            }
        }
    }
}

pub(in crate::layout) fn element_origin_node<Id: Copy>(origin: BoxOrigin<Id>) -> Option<Id> {
    match origin {
        BoxOrigin::Element(node) => Some(node),
        BoxOrigin::Text(_) | BoxOrigin::Pseudo { .. } | BoxOrigin::Anonymous { .. } => None,
    }
}

pub(in crate::layout) fn map_flex_child_self_alignment(
    style: &mut Style,
    parent: &ComputedValues,
    subject_flow: FlowAxes,
    subject: &ComputedValues,
) {
    debug_assert_eq!(parent.display, CssDisplay::Flex);
    let parent_flow = flex_flow_axes(parent);
    let physical_direction = physical_flex_direction(parent.flex_direction, parent_flow);
    let backend_direction =
        physical_flex_cross_axis_direction(parent.flex_direction, physical_direction, parent_flow);
    let cross_size = match physical_direction {
        FlexDirection::Row | FlexDirection::RowReverse => subject.height,
        FlexDirection::Column | FlexDirection::ColumnReverse => subject.width,
    };
    let Some(value) = effective_flex_child_alignment(parent, subject, cross_size) else {
        style.align_self = None;
        return;
    };
    let lowered = match value {
        CssAlignment::SelfStart | CssAlignment::SelfEnd => {
            let backend_cross_start =
                backend_flex_cross_start(physical_direction, backend_direction);
            let desired = subject_side_on_axis(
                subject_flow,
                backend_cross_start,
                value == CssAlignment::SelfStart,
            );
            if desired == backend_cross_start {
                CssAlignment::Start
            } else {
                CssAlignment::End
            }
        },
        value => physical_flex_cross_alignment(
            parent,
            value,
            parent.flex_direction,
            physical_direction,
            parent_flow,
        ),
    };
    style.align_self = Some(align_items(lowered));
}

pub(in crate::layout) fn effective_flex_child_alignment(
    parent: &ComputedValues,
    subject: &ComputedValues,
    cross_size: CssSize,
) -> Option<CssAlignment> {
    let (value, inherited) = match subject.align_self {
        CssAlignment::Auto => (parent.align_items, true),
        value => (value, false),
    };
    let value = match value {
        CssAlignment::Auto | CssAlignment::Normal => CssAlignment::Stretch,
        value => value,
    };
    if value == CssAlignment::Stretch && suppresses_stretch(cross_size) {
        Some(CssAlignment::FlexStart)
    } else if inherited && value == CssAlignment::Stretch {
        None
    } else {
        Some(value)
    }
}

pub(in crate::layout) fn backend_flex_cross_start(
    physical_direction: FlexDirection,
    direction: TaffyDirection,
) -> PhysicalSide {
    match physical_direction {
        FlexDirection::Row | FlexDirection::RowReverse => PhysicalSide::Top,
        FlexDirection::Column | FlexDirection::ColumnReverse => match direction {
            TaffyDirection::Ltr => PhysicalSide::Left,
            TaffyDirection::Rtl => PhysicalSide::Right,
        },
    }
}

pub(in crate::layout) trait DirectBoxSource {
    fn direct_box(&self) -> Option<BoxId>;
}

impl DirectBoxSource for Option<BoxId> {
    fn direct_box(&self) -> Option<BoxId> {
        *self
    }
}

impl DirectBoxSource for Vec<BoxId> {
    fn direct_box(&self) -> Option<BoxId> {
        match self.as_slice() {
            [box_id] => Some(*box_id),
            _ => None,
        }
    }
}

pub(in crate::layout) fn map_vertical_grid_static_alignment(style: &mut Style, flow: FlowAxes) {
    let align_self = style.align_self.take();
    let justify_self = style.justify_self.take();
    style.align_self = if flow.inline_start() == PhysicalSide::Bottom {
        reverse_self_alignment(justify_self)
    } else {
        justify_self
    };
    style.justify_self = if flow.block_start() == PhysicalSide::Right {
        reverse_self_alignment(align_self)
    } else {
        align_self
    };
}

pub(in crate::layout) fn map_grid_static_self_alignment(
    style: &mut Style,
    container_flow: FlowAxes,
    subject_flow: FlowAxes,
    align_self: CssAlignment,
    justify_self: CssAlignment,
) {
    if let Some(alignment) =
        self_alignment_for_axis(align_self, subject_flow, container_flow.block_start())
    {
        set_physical_self_alignment(style, container_flow.block_start(), alignment);
    }
    if let Some(alignment) =
        self_alignment_for_axis(justify_self, subject_flow, container_flow.inline_start())
    {
        set_physical_self_alignment(style, container_flow.inline_start(), alignment);
    }
}

pub(in crate::layout) fn self_alignment_for_axis(
    alignment: CssAlignment,
    subject_flow: FlowAxes,
    axis_side: PhysicalSide,
) -> Option<AlignItems> {
    let subject_side = match alignment {
        CssAlignment::SelfStart => subject_side_on_axis(subject_flow, axis_side, true),
        CssAlignment::SelfEnd => subject_side_on_axis(subject_flow, axis_side, false),
        _ => return None,
    };
    Some(align_items(match subject_side {
        PhysicalSide::Top | PhysicalSide::Left => CssAlignment::Start,
        PhysicalSide::Right | PhysicalSide::Bottom => CssAlignment::End,
    }))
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

pub(in crate::layout) fn same_physical_axis(first: PhysicalSide, second: PhysicalSide) -> bool {
    matches!(first, PhysicalSide::Left | PhysicalSide::Right)
        == matches!(second, PhysicalSide::Left | PhysicalSide::Right)
}

pub(in crate::layout) fn set_physical_self_alignment(
    style: &mut Style,
    axis_side: PhysicalSide,
    alignment: AlignItems,
) {
    match axis_side {
        PhysicalSide::Left | PhysicalSide::Right => style.justify_self = Some(alignment),
        PhysicalSide::Top | PhysicalSide::Bottom => style.align_self = Some(alignment),
    }
}

pub(in crate::layout) fn reverse_self_alignment(
    alignment: Option<AlignItems>,
) -> Option<AlignItems> {
    alignment.map(|mut alignment| {
        alignment.keyword = match alignment.keyword {
            AlignItemsKeyword::Start => AlignItemsKeyword::End,
            AlignItemsKeyword::End => AlignItemsKeyword::Start,
            AlignItemsKeyword::FlexStart => AlignItemsKeyword::FlexEnd,
            AlignItemsKeyword::FlexEnd => AlignItemsKeyword::FlexStart,
            AlignItemsKeyword::SelfStart => AlignItemsKeyword::SelfEnd,
            AlignItemsKeyword::SelfEnd => AlignItemsKeyword::SelfStart,
            AlignItemsKeyword::Normal
            | AlignItemsKeyword::Center
            | AlignItemsKeyword::Baseline
            | AlignItemsKeyword::Stretch => alignment.keyword,
        };
        alignment
    })
}

pub(in crate::layout) fn grid_auto_flow(value: CssGridAutoFlow) -> GridAutoFlow {
    match value {
        CssGridAutoFlow::Row => GridAutoFlow::Row,
        CssGridAutoFlow::Column => GridAutoFlow::Column,
        CssGridAutoFlow::RowDense => GridAutoFlow::RowDense,
        CssGridAutoFlow::ColumnDense => GridAutoFlow::ColumnDense,
    }
}

pub(in crate::layout) fn grid_placement(value: CssGridPlacement) -> GridPlacement {
    match value {
        CssGridPlacement::Auto => GridPlacement::Auto,
        CssGridPlacement::Line(value) => line(value),
        CssGridPlacement::Span(value) => span(value),
    }
}

pub(in crate::layout) fn grid_template(
    value: &CssGridTemplate,
    em: f32,
) -> Vec<GridTemplateComponent<String>> {
    use livery::values::{GridTrackComponent, GridTrackSize};
    use taffy::style::TrackSizingFunction;
    let breadth = |track: CssGridTrack| -> TrackSizingFunction {
        match track {
            CssGridTrack::Auto => auto(),
            CssGridTrack::MinContent => min_content(),
            CssGridTrack::MaxContent => max_content(),
            CssGridTrack::Length(value) => length(value.unit.to_px(value.value, em, 16.0)),
            CssGridTrack::Percent(value) => percent(value),
            CssGridTrack::Fr(value) => fr(value),
        }
    };
    let size = |track: &GridTrackSize| match *track {
        GridTrackSize::Breadth(value) => breadth(value),
        GridTrackSize::MinMax(min, max) => {
            taffy::style_helpers::minmax(breadth(min).min, breadth(max).max)
        },
    };
    match value {
        CssGridTemplate::None => Vec::new(),
        CssGridTemplate::Tracks(tracks) => tracks
            .iter()
            .map(|track| GridTemplateComponent::Single(breadth(*track)))
            .collect(),
        CssGridTemplate::TrackList(tracks) => tracks
            .iter()
            .map(|track| match track {
                GridTrackComponent::Single(track) => GridTemplateComponent::Single(size(track)),
                GridTrackComponent::Repeat(count, tracks) => {
                    taffy::style_helpers::repeat(*count, tracks.iter().map(size).collect())
                },
            })
            .collect(),
    }
}

pub(in crate::layout) fn self_alignment(value: CssAlignment, size: CssSize) -> Option<AlignItems> {
    match value {
        CssAlignment::Auto if suppresses_stretch(size) => Some(align_items(CssAlignment::Start)),
        CssAlignment::Auto => None,
        value => Some(align_items(value)),
    }
}

pub(in crate::layout) fn suppresses_stretch(size: CssSize) -> bool {
    matches!(
        size,
        CssSize::MinContent | CssSize::MaxContent | CssSize::FitContent(_)
    )
}

pub(in crate::layout) fn align_items(value: CssAlignment) -> AlignItems {
    AlignItems {
        keyword: match value {
            CssAlignment::Normal => AlignItemsKeyword::Normal,
            CssAlignment::Start => AlignItemsKeyword::Start,
            CssAlignment::End => AlignItemsKeyword::End,
            CssAlignment::SelfStart => AlignItemsKeyword::Start,
            CssAlignment::SelfEnd => AlignItemsKeyword::End,
            CssAlignment::FlexStart => AlignItemsKeyword::FlexStart,
            CssAlignment::FlexEnd => AlignItemsKeyword::FlexEnd,
            CssAlignment::Center => AlignItemsKeyword::Center,
            CssAlignment::Baseline => AlignItemsKeyword::Baseline,
            _ => AlignItemsKeyword::Stretch,
        },
        safety: taffy::style::AlignmentSafety::Default,
    }
}

fn container_alignment(value: CssAlignment) -> Option<CssAlignment> {
    (value != CssAlignment::Normal).then_some(value)
}

pub(in crate::layout) fn align_content(value: CssAlignment) -> AlignContent {
    AlignContent {
        keyword: match value {
            CssAlignment::Normal => AlignContentKeyword::Normal,
            CssAlignment::Start => AlignContentKeyword::Start,
            CssAlignment::End => AlignContentKeyword::End,
            CssAlignment::FlexStart => AlignContentKeyword::FlexStart,
            CssAlignment::FlexEnd => AlignContentKeyword::FlexEnd,
            CssAlignment::Center => AlignContentKeyword::Center,
            CssAlignment::SpaceBetween => AlignContentKeyword::SpaceBetween,
            CssAlignment::SpaceAround => AlignContentKeyword::SpaceAround,
            CssAlignment::SpaceEvenly => AlignContentKeyword::SpaceEvenly,
            _ => AlignContentKeyword::Stretch,
        },
        safety: taffy::style::AlignmentSafety::Default,
    }
}

pub(in crate::layout) fn justify_content(value: CssAlignment) -> JustifyContent {
    align_content(value)
}

pub(in crate::layout) fn font_size_px(size: &FontSize, parent: f32) -> f32 {
    size.absolute_px()
        .unwrap_or_else(|| match size {
            FontSize::Value(value) => absolute_length_percentage(*value, parent, 16.0, parent),
            _ => unreachable!("absolute font sizes returned a px value"),
        })
        .max(0.0)
}

pub(crate) fn line_height_px(height: &LineHeight, font_size: f32) -> f32 {
    match height {
        LineHeight::Normal => font_size * 1.2,
        LineHeight::Number(value) => font_size * value,
        LineHeight::Value(value) => absolute_length_percentage(*value, font_size, 16.0, font_size),
    }
}

thread_local! {
    static CALC_SCRATCH: std::cell::RefCell<Vec<(CssLengthPercentage, f32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(in crate::layout) fn calc_tag(index: usize) -> *const () {
    ((index + 1) << 3) as *const ()
}

pub(in crate::layout) fn resolve_taffy_calc(ptr: *const (), basis: f32) -> f32 {
    let index = ((ptr as usize) >> 3).wrapping_sub(1);
    CALC_SCRATCH.with(|scratch| {
        scratch.borrow().get(index).map_or(0.0, |&(value, em)| {
            absolute_length_percentage(value, em, 16.0, basis)
        })
    })
}

pub(in crate::layout) fn calc_slot(value: CssLengthPercentage, em: f32) -> *const () {
    let index = CALC_SCRATCH.with(|scratch| {
        let mut scratch = scratch.borrow_mut();
        scratch.push((value, em));
        scratch.len() - 1
    });
    calc_tag(index)
}

pub(in crate::layout) fn size_limit(size: CssSize, em: f32) -> taffy::LengthPercentageAuto {
    use taffy::LengthPercentageAuto as Limit;
    match size {
        CssSize::Value(CssLengthPercentage::Percentage(value)) => Limit::percent(value),
        CssSize::Value(value)
            if matches!(
                value,
                CssLengthPercentage::Calc(_) | CssLengthPercentage::Math(_)
            ) && value.has_percentage() =>
        {
            Limit::calc(calc_slot(value, em))
        },
        CssSize::Value(value) => Limit::length(absolute_length_percentage(value, em, 16.0, 0.0)),
        _ => Limit::auto(),
    }
}

pub(in crate::layout) fn dimension(size: CssSize, em: f32) -> Dimension {
    match size {
        CssSize::Value(value) => match value {
            CssLengthPercentage::Percentage(value) => Dimension::percent(value),
            CssLengthPercentage::Calc(_) | CssLengthPercentage::Math(_)
                if value.has_percentage() =>
            {
                Dimension::calc(calc_slot(value, em))
            },
            _ => Dimension::length(absolute_length_percentage(value, em, 16.0, 0.0)),
        },
        _ => Dimension::auto(),
    }
}

pub(in crate::layout) fn flex_basis(basis: CssFlexBasis, em: f32) -> TaffyFlexBasis {
    match basis {
        CssFlexBasis::Value(value) => match value {
            CssLengthPercentage::Percentage(value) => {
                TaffyFlexBasis::from(Dimension::percent(value))
            },
            CssLengthPercentage::Calc(_) | CssLengthPercentage::Math(_)
                if value.has_percentage() =>
            {
                TaffyFlexBasis::from(Dimension::calc(calc_slot(value, em)))
            },
            _ => TaffyFlexBasis::from(Dimension::length(absolute_length_percentage(
                value, em, 16.0, 0.0,
            ))),
        },
        CssFlexBasis::Auto => TaffyFlexBasis::auto(),
        CssFlexBasis::Content => TaffyFlexBasis::content(),
        CssFlexBasis::MinContent | CssFlexBasis::MaxContent | CssFlexBasis::FitContent => {
            TaffyFlexBasis::auto()
        },
    }
}

pub(in crate::layout) fn size_limit_with_basis(
    size: CssSize,
    em: f32,
    basis: Option<f32>,
) -> taffy::LengthPercentageAuto {
    match (size, basis) {
        (CssSize::Value(value), Some(basis))
            if value.has_percentage() && !matches!(value, CssLengthPercentage::Percentage(_)) =>
        {
            taffy::LengthPercentageAuto::length(absolute_length_percentage(value, em, 16.0, basis))
        },
        (CssSize::Value(value), None)
            if matches!(value, CssLengthPercentage::Math(_)) && value.has_percentage() =>
        {
            taffy::LengthPercentageAuto::auto()
        },
        (size, _) => size_limit(size, em),
    }
}

pub(in crate::layout) fn dimension_with_basis(
    size: CssSize,
    em: f32,
    basis: Option<f32>,
) -> Dimension {
    match (size, basis) {
        (CssSize::Value(value), Some(basis))
            if value.has_percentage() && !matches!(value, CssLengthPercentage::Percentage(_)) =>
        {
            Dimension::length(absolute_length_percentage(value, em, 16.0, basis))
        },
        (CssSize::Value(value), None)
            if matches!(value, CssLengthPercentage::Math(_)) && value.has_percentage() =>
        {
            Dimension::auto()
        },
        (size, _) => dimension(size, em),
    }
}

pub(in crate::layout) fn resolved_child_containing_size(
    computed: &ComputedValues,
    em: f32,
    containing_size: (Option<f32>, Option<f32>),
) -> (Option<f32>, Option<f32>) {
    let fills_available_width = !matches!(
        computed.display,
        CssDisplay::None | CssDisplay::Inline | CssDisplay::InlineBlock | CssDisplay::InlineGrid
    );
    (
        resolved_explicit_size(computed.width, em, containing_size.0).or(
            if fills_available_width {
                containing_size.0
            } else {
                None
            },
        ),
        resolved_explicit_size(computed.height, em, containing_size.1),
    )
}

pub(in crate::layout) fn resolved_explicit_size(
    size: CssSize,
    em: f32,
    basis: Option<f32>,
) -> Option<f32> {
    let CssSize::Value(value) = size else {
        return None;
    };
    if value.has_percentage() {
        basis.map(|basis| absolute_length_percentage(value, em, 16.0, basis))
    } else {
        Some(absolute_length_percentage(value, em, 16.0, 0.0))
    }
}

pub(in crate::layout) fn margin(value: Margin, em: f32) -> LengthPercentageAuto {
    match value {
        Margin::Auto => LengthPercentageAuto::auto(),
        Margin::Value(value) => length_percentage_auto(value, em),
    }
}

pub(in crate::layout) fn length_percentage_auto(
    value: CssLengthPercentage,
    em: f32,
) -> LengthPercentageAuto {
    match value {
        CssLengthPercentage::Percentage(value) => LengthPercentageAuto::percent(value),
        CssLengthPercentage::Calc(_) | CssLengthPercentage::Math(_) if value.has_percentage() => {
            LengthPercentageAuto::calc(calc_slot(value, em))
        },
        _ => LengthPercentageAuto::length(absolute_length_percentage(value, em, 16.0, 0.0)),
    }
}

pub(in crate::layout) fn length_percentage(
    value: CssLengthPercentage,
    em: f32,
) -> LengthPercentage {
    match value {
        CssLengthPercentage::Percentage(value) => LengthPercentage::percent(value),
        CssLengthPercentage::Calc(_) | CssLengthPercentage::Math(_) if value.has_percentage() => {
            LengthPercentage::calc(calc_slot(value, em))
        },
        _ => LengthPercentage::length(absolute_length_percentage(value, em, 16.0, 0.0)),
    }
}

pub(in crate::layout) fn gap(value: CssGap, em: f32) -> LengthPercentage {
    match value {
        CssGap::Normal => LengthPercentage::length(0.0),
        CssGap::Length(value) => length_percentage(value, em),
    }
}

pub(in crate::layout) fn absolute_length_percentage(
    value: CssLengthPercentage,
    em: f32,
    rem: f32,
    percentage_basis: f32,
) -> f32 {
    match value {
        CssLengthPercentage::Zero => 0.0,
        CssLengthPercentage::Length(length) => absolute_length(length, em, rem),
        CssLengthPercentage::Percentage(value) => percentage_basis * value,
        CssLengthPercentage::Calc(calc) => {
            percentage_basis * calc.percentage + calc.px + calc.em * em + calc.rem * rem
        },
        CssLengthPercentage::Math(math) => {
            CssLengthPercentage::Math(math).to_px(em, rem, percentage_basis)
        },
    }
}

pub(crate) fn length_percentage_px(
    value: CssLengthPercentage,
    em: f32,
    percentage_basis: f32,
) -> f32 {
    absolute_length_percentage(value, em, 16.0, percentage_basis).max(0.0)
}

pub(crate) fn signed_length_percentage_px(
    value: CssLengthPercentage,
    em: f32,
    percentage_basis: f32,
) -> f32 {
    absolute_length_percentage(value, em, 16.0, percentage_basis)
}

pub(in crate::layout) fn absolute_length(length: Length, em: f32, rem: f32) -> f32 {
    length.unit.to_px(length.value, em, rem)
}

pub(crate) fn border_width_px(style: BorderStyle, width: BorderWidth, em: f32) -> f32 {
    if matches!(style, BorderStyle::None | BorderStyle::Hidden) {
        return 0.0;
    }
    match width {
        BorderWidth::Thin => 1.0,
        BorderWidth::Medium => 3.0,
        BorderWidth::Thick => 5.0,
        BorderWidth::Length(length) => absolute_length(length, em, 16.0),
    }
    .max(0.0)
}

pub(in crate::layout) fn border(
    style: BorderStyle,
    width: BorderWidth,
    em: f32,
) -> LengthPercentage {
    LengthPercentage::length(border_width_px(style, width, em))
}

pub(in crate::layout) fn overflow(value: CssOverflow) -> Overflow {
    match value {
        CssOverflow::Visible => Overflow::Visible,
        CssOverflow::Hidden => Overflow::Hidden,
        CssOverflow::Clip => Overflow::Clip,
        CssOverflow::Scroll | CssOverflow::Auto => Overflow::Scroll,
    }
}

pub(in crate::layout) fn reset_calc_scratch() {
    CALC_SCRATCH.with(|scratch| scratch.borrow_mut().clear());
}
