use super::alignment::{block_content, block_items, block_self};
use super::flex_axes::{FlexAxes, map_flex_child_self_alignment};
use super::*;
use crate::box_tree::flow_axes;

pub(in crate::layout) fn to_taffy_style(computed: &ComputedValues, font_size: f32) -> Style {
    let display = match computed.display {
        CssDisplay::None => Display::None,
        CssDisplay::Flex => Display::Flex,
        CssDisplay::Grid | CssDisplay::InlineGrid => Display::FlowRoot,
        CssDisplay::Table | CssDisplay::InlineTable | CssDisplay::TableRow => Display::Block,
        _ => Display::Block,
    };
    let flex = FlexAxes::of(computed);
    let is_flex = computed.display == CssDisplay::Flex;
    let direction = if is_flex {
        flex.horizontal_direction()
    } else {
        TaffyDirection::Ltr
    };
    let (align_items, align_content, justify_content) = if is_flex {
        (
            flex.align_items(computed.align_items.0),
            flex.align_content(computed.align_content.0),
            flex.justify_content(computed.justify_content.0),
        )
    } else {
        (
            block_items(computed.align_items.0),
            block_content(computed.align_content.0),
            block_content(computed.justify_content.0),
        )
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
        flex_direction: flex.direction(),
        direction,
        flex_wrap: flex.wrap(),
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
        gap: physical_flex_gap(computed, font_size, flow_axes(computed)),
        align_items,
        align_self: block_self(computed.align_self.0, computed.height),
        justify_items: block_items(computed.justify_items.alignment()),
        justify_self: block_self(computed.justify_self.0, computed.width),
        align_content,
        justify_content,
        ..Style::default()
    }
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
    if grid_flow.is_some() {
        super::grid_input::lower_grid(tree, styles, boxes, container, container_node);
    }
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

pub(in crate::layout) fn font_size_px(size: &FontSize, parent: f32) -> f32 {
    size.used_px(parent, 16.0)
}

pub(crate) fn line_height_px(height: &LineHeight, font_size: f32) -> f32 {
    height.used_px(font_size).unwrap_or(font_size * 1.2)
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

pub(in crate::layout) enum Lowered {
    Length(f32),
    Share(f32),
    Calc(*const ()),
}

pub(in crate::layout) fn lowered(value: CssLengthPercentage, em: f32) -> Lowered {
    match value {
        CssLengthPercentage::Percentage(share) if (-1.0..=1.0).contains(&share) => {
            Lowered::Share(share)
        },
        value if value.has_percentage() => Lowered::Calc(calc_slot(value, em)),
        value => Lowered::Length(value.to_px(em, 16.0, 0.0)),
    }
}

pub(in crate::layout) fn size_limit(size: CssSize, em: f32) -> LengthPercentageAuto {
    match size {
        CssSize::Value(value) => length_percentage_auto(value, em),
        _ => LengthPercentageAuto::auto(),
    }
}

pub(in crate::layout) fn dimension(size: CssSize, em: f32) -> Dimension {
    match size {
        CssSize::Value(value) => match lowered(value, em) {
            Lowered::Length(px) => Dimension::length(px),
            Lowered::Share(share) => Dimension::percent(share),
            Lowered::Calc(slot) => Dimension::calc(slot),
        },
        _ => Dimension::auto(),
    }
}

pub(in crate::layout) fn flex_basis(basis: CssFlexBasis, em: f32) -> TaffyFlexBasis {
    match basis {
        CssFlexBasis::Value(value) => dimension(CssSize::Value(value), em).into(),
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
    match lowered(value, em) {
        Lowered::Length(px) => LengthPercentageAuto::length(px),
        Lowered::Share(share) => LengthPercentageAuto::percent(share),
        Lowered::Calc(slot) => LengthPercentageAuto::calc(slot),
    }
}

pub(in crate::layout) fn length_percentage(
    value: CssLengthPercentage,
    em: f32,
) -> LengthPercentage {
    match lowered(value, em) {
        Lowered::Length(px) => LengthPercentage::length(px),
        Lowered::Share(share) => LengthPercentage::percent(share),
        Lowered::Calc(slot) => LengthPercentage::calc(slot),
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
    value.to_px(em, rem, percentage_basis)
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
        BorderWidth::Calc(value) => value.to_px(em, 16.0, 0.0),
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
