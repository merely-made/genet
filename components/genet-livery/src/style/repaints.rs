//! What a change of style only paints again. A page's own frames and a host's borrowed layout
//! go by this one list.

use livery::ComputedValues;
use livery::values::{BorderCollapse, Visibility};

/// `previous` with all of `current` that is only painted. When the two are equal then, boxes
/// laid out with `previous` are right for `current` too.
pub(super) fn repainted(
    previous: &ComputedValues,
    current: &ComputedValues,
    has_first_letters: bool,
) -> ComputedValues {
    let mut style = previous.clone();
    style.background_color = current.background_color.clone();
    style.opacity = current.opacity;
    style.accent_color = current.accent_color.clone();
    style.box_shadow = current.box_shadow.clone();
    style.text_shadow = current.text_shadow.clone();
    style.text_overflow = current.text_overflow.clone();
    style.outline_color = current.outline_color.clone();
    style.outline_style = current.outline_style;
    style.outline_width = current.outline_width;
    style.outline_offset = current.outline_offset;
    style.text_decoration_line = current.text_decoration_line;
    style.text_decoration_thickness = current.text_decoration_thickness;
    style.text_decoration_style = current.text_decoration_style;
    style.text_decoration_color = current.text_decoration_color.clone();
    style.text_underline_offset = current.text_underline_offset;
    style.text_underline_position = current.text_underline_position;
    style.text_decoration_skip_ink = current.text_decoration_skip_ink;
    style.text_decoration_inset = current.text_decoration_inset;
    // A first letter has its look from the layout.
    if !has_first_letters {
        style.color = current.color.clone();
    }
    // The borders that cells share have their colours in the layout.
    if current.border_collapse == BorderCollapse::Separate {
        style.border_top_color = current.border_top_color.clone();
        style.border_right_color = current.border_right_color.clone();
        style.border_bottom_color = current.border_bottom_color.clone();
        style.border_left_color = current.border_left_color.clone();
    }
    let keeps_boxes = |style: &ComputedValues| style.visibility != Visibility::Collapse;
    if !has_first_letters && keeps_boxes(current) && keeps_boxes(previous) {
        style.visibility = current.visibility;
    }
    style
}

/// Whether generated text is the same as before, but for what is only painted.
pub(super) fn keeps_generated(
    (previous, said): &(ComputedValues, String),
    (current, says): &(ComputedValues, String),
    has_first_letters: bool,
) -> bool {
    said == says
        && (previous == current || repainted(previous, current, has_first_letters) == *current)
}
