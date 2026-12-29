use super::*;

pub(super) fn contained_axes(computed: &ComputedValues) -> BlockDimensions<bool> {
    axes_for_containment(computed, false)
}

fn axes_for_containment(computed: &ComputedValues, replaced: bool) -> BlockDimensions<bool> {
    let contain = crate::box_tree::used_containment(computed, replaced);
    let both = contain.has_size() || computed.container_type == ContainerType::Size;
    let inline =
        both || contain.has_inline_size() || computed.container_type == ContainerType::InlineSize;
    if computed.writing_mode.is_vertical() {
        BlockDimensions::new(both, inline)
    } else {
        BlockDimensions::new(inline, both)
    }
}

pub(super) fn size_containment<Id>(
    computed: &ComputedValues,
    css_box: &buckram::CssBox<Id>,
) -> BlockDimensions<bool> {
    if takes_size_containment(css_box) {
        axes_for_containment(computed, css_box.replaced)
    } else {
        BlockDimensions::new(false, false)
    }
}

pub(super) fn hides_baselines<Id>(
    computed: &ComputedValues,
    css_box: &buckram::CssBox<Id>,
) -> bool {
    crate::box_tree::used_containment(computed, css_box.replaced).has_layout()
        && is_block_or_atomic(css_box)
        && matches!(
            css_box.display.internal_table,
            None | Some(
                InternalTableRole::Wrapper
                    | InternalTableRole::Grid
                    | InternalTableRole::Cell
                    | InternalTableRole::Caption
            )
        )
}

pub(super) fn takes_size_containment<Id>(css_box: &buckram::CssBox<Id>) -> bool {
    is_block_or_atomic(css_box)
        && css_box.display.inside != Some(DisplayInside::Table)
        && matches!(
            css_box.display.internal_table,
            None | Some(InternalTableRole::Caption)
        )
}

fn is_block_or_atomic<Id>(css_box: &buckram::CssBox<Id>) -> bool {
    let display = &css_box.display;
    let flows_inline = (display.outside, display.inside)
        == (Some(DisplayOutside::Inline), Some(DisplayInside::Flow));
    display.generation == BoxGeneration::Normal
        && (!flows_inline || css_box.replaced || display.internal_table.is_some())
}

pub(super) fn natural_size_of(style: &BlockStyle, (width, height): (f32, f32)) -> (f32, f32) {
    let contained = style.size_containment;
    (
        if contained.width {
            style.contained_intrinsic_size.width
        } else {
            width
        },
        if contained.height {
            style.contained_intrinsic_size.height
        } else {
            height
        },
    )
}

pub(super) fn intrinsic_size(computed: &ComputedValues, em: f32) -> BlockDimensions<f32> {
    let px = |length: livery::values::ContainIntrinsicLength| {
        length.length().map_or(0.0, |length| {
            absolute_length(length, em, LIVE_ROOT_FONT_SIZE)
        })
    };
    BlockDimensions::new(
        px(computed.contain_intrinsic_width),
        px(computed.contain_intrinsic_height),
    )
}
