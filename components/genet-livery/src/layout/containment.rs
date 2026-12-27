use super::*;

pub(super) fn contained_axes(computed: &ComputedValues) -> BlockDimensions<bool> {
    let both = computed.contain.has_size() || computed.container_type == ContainerType::Size;
    let inline = both
        || computed.contain.has_inline_size()
        || computed.container_type == ContainerType::InlineSize;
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
        contained_axes(computed)
    } else {
        BlockDimensions::new(false, false)
    }
}

pub(super) fn hides_baselines<Id>(
    computed: &ComputedValues,
    css_box: &buckram::CssBox<Id>,
) -> bool {
    computed.contain.has_layout()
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
        if contained.width { 0.0 } else { width },
        if contained.height { 0.0 } else { height },
    )
}
