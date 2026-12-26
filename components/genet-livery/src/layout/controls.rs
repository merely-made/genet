use layout_dom_api::FormControl;
use livery::values::{Appearance, ContentPosition};
use taffy::{AlignContent, AlignContentKeyword, AlignmentSafety, Display};

use super::*;

/// The arrow of a drop-down with the gap before it.
const ARROW_ROOM: f32 = 14.0;

/// The content of a button is in the middle when the button is higher than it.
pub(super) fn center_button_content<D: LayoutDom>(
    style: &mut Style,
    dom: &D,
    id: D::NodeId,
    computed: &ComputedValues,
) {
    let is_button = dom
        .element_name(id)
        .is_some_and(|name| name.local.as_str() == "button")
        || FormControl::of(dom, id) == Some(FormControl::Button);
    if is_button
        && style.display == Display::Block
        && computed.align_content.0.position == ContentPosition::Normal
    {
        style.align_content = AlignContent {
            keyword: AlignContentKeyword::Center,
            safety: AlignmentSafety::Safe,
        };
    }
}

/// A drop-down is as wide as its widest option, and a list as high as the rows it asks for.
pub(super) fn size_select<D: LayoutDom>(
    computed: &mut ComputedValues,
    dom: &D,
    id: D::NodeId,
    label: Option<&ComputedValues>,
    font_size: f32,
    containing_width: Option<f32>,
) {
    let line_height = line_height_px(&computed.line_height, font_size);
    let (rows, width) = match FormControl::of(dom, id) {
        Some(FormControl::DropDown) => {
            let contained = computed.contain.has_size() || computed.contain.has_inline_size();
            let widest = match label.map(|label| label.min_width) {
                Some(CssSize::Value(CssLengthPercentage::Length(length))) if !contained => {
                    length.value
                },
                _ => 0.0,
            };
            let arrow = match computed.appearance {
                Appearance::None => 0.0,
                _ => ARROW_ROOM,
            };
            (1.0, widest.max(font_size * 0.5) + arrow)
        },
        Some(FormControl::ListBox { rows }) => (rows as f32, font_size),
        _ => return,
    };
    let (edge_x, edge_y) = if matches!(computed.box_sizing, CssBoxSizing::BorderBox) {
        box_edges(computed, font_size, containing_width.unwrap_or(0.0))
    } else {
        (0.0, 0.0)
    };
    let px = |value| {
        CssSize::Value(CssLengthPercentage::Length(Length {
            value,
            unit: livery::values::LengthUnit::Px,
        }))
    };
    if matches!(
        (&computed.width, &computed.min_width),
        (CssSize::Auto, CssSize::Auto)
    ) {
        computed.min_width = px(width + edge_x);
    }
    if matches!(computed.height, CssSize::Auto) {
        computed.height = px(rows * line_height + edge_y);
    }
}
