use std::hash::Hash;

use buckram::{BoxId, BoxOrigin, CssBoxTree, InternalTableRole};
use livery::{
    ComputedValues, PropertyId,
    values::{Display as CssDisplay, Length, LengthPercentage, Size},
};

use crate::StylePlane;

const WRAPPER_PROPERTIES: &[PropertyId] = &[
    PropertyId::Position,
    PropertyId::Float,
    PropertyId::MarginTop,
    PropertyId::MarginRight,
    PropertyId::MarginBottom,
    PropertyId::MarginLeft,
    PropertyId::Top,
    PropertyId::Right,
    PropertyId::Bottom,
    PropertyId::Left,
    PropertyId::OverflowX,
    PropertyId::OverflowY,
    PropertyId::Contain,
    PropertyId::Opacity,
    PropertyId::Transform,
    PropertyId::TransformBox,
    PropertyId::Translate,
    PropertyId::Rotate,
    PropertyId::Scale,
    PropertyId::TransformOrigin,
    PropertyId::TransformStyle,
    PropertyId::Perspective,
    PropertyId::PerspectiveOrigin,
];

pub(crate) fn wrapped_table_grid<Id>(boxes: &CssBoxTree<Id>, wrapper: BoxId) -> Option<BoxId> {
    boxes[wrapper]
        .children()
        .iter()
        .copied()
        .find(|child| boxes[*child].display.internal_table == Some(InternalTableRole::Grid))
}

pub(crate) fn wrapped_table_style<Id>(
    boxes: &CssBoxTree<Id>,
    styles: &StylePlane<Id>,
    wrapper: BoxId,
    inherited: Option<&ComputedValues>,
) -> Option<ComputedValues>
where
    Id: Copy + Eq + Hash,
{
    let grid = wrapped_table_grid(boxes, wrapper)?;
    let initial = || styles.initial_style();
    Some(match boxes[grid].origin {
        BoxOrigin::Element(table) => styles.get(table).cloned().unwrap_or_else(initial),
        _ => anonymous_table_style(inherited, initial),
    })
}

pub(crate) fn anonymous_table_style(
    inherited: Option<&ComputedValues>,
    initial: impl FnOnce() -> ComputedValues,
) -> ComputedValues {
    let mut style = inherited.map_or_else(initial, ComputedValues::for_child);
    style.display = CssDisplay::TABLE;
    style
}

pub(crate) fn wrapper_style(table: &ComputedValues) -> ComputedValues {
    let mut style = ComputedValues::for_child(table);
    for property in WRAPPER_PROPERTIES {
        style.copy_property_from(*property, table);
    }
    style.display = match table.display {
        CssDisplay::INLINE_TABLE => CssDisplay::INLINE_BLOCK,
        _ => CssDisplay::BLOCK,
    };
    style
}

pub(crate) fn grid_style(
    table: &ComputedValues,
    containing: (Option<f32>, Option<f32>),
) -> ComputedValues {
    let unset = ComputedValues::default();
    let mut style = table.clone();
    for property in WRAPPER_PROPERTIES {
        style.copy_property_from(*property, &unset);
    }
    style.width = against_the_wrappers_containing_block(style.width, containing.0);
    style.height = against_the_wrappers_containing_block(style.height, containing.1);
    style
}

fn against_the_wrappers_containing_block(size: Size, basis: Option<f32>) -> Size {
    match (size, basis) {
        (Size::Value(share @ LengthPercentage::Percentage(_)), Some(basis)) => Size::Value(
            LengthPercentage::Length(Length::px(share.to_px(0.0, 0.0, basis))),
        ),
        (size, _) => size,
    }
}

#[cfg(test)]
mod tests {
    use livery::values::{Float as CssFloat, Inset, Margin, Padding, Position as CssPosition};

    use super::*;

    fn px(value: f32) -> LengthPercentage {
        LengthPercentage::Length(Length::px(value))
    }

    fn table() -> ComputedValues {
        ComputedValues {
            display: CssDisplay::TABLE,
            position: CssPosition::Absolute,
            float: CssFloat::Left,
            margin_top: Margin::Value(px(7.0)),
            left: Inset::Value(px(3.0)),
            ..ComputedValues::default()
        }
    }

    #[test]
    fn the_wrapper_takes_the_properties_css_2_1_section_17_4_names() {
        let wrapper = wrapper_style(&table());
        assert_eq!(wrapper.position, CssPosition::Absolute);
        assert_eq!(wrapper.float, CssFloat::Left);
        assert_eq!(wrapper.margin_top, Margin::Value(px(7.0)));
        assert_eq!(wrapper.left, Inset::Value(px(3.0)));
        assert_eq!(wrapper.display, CssDisplay::BLOCK);
    }

    #[test]
    fn the_grid_sees_those_properties_unset_rather_than_zeroed() {
        let unset = ComputedValues::default();
        let grid = grid_style(&table(), (None, None));
        assert_eq!(grid.position, unset.position);
        assert_eq!(grid.float, unset.float);
        assert_eq!(grid.margin_top, unset.margin_top);
        assert_eq!(grid.left, unset.left);
        assert_eq!(grid.display, CssDisplay::TABLE);
    }

    #[test]
    fn everything_off_the_list_stays_on_the_grid() {
        let mut source = table();
        source.width = Size::Value(px(120.0));
        source.padding_top = Padding(px(5.0));
        let grid = grid_style(&source, (None, None));
        let wrapper = wrapper_style(&source);
        assert_eq!(grid.width, source.width);
        assert_eq!(grid.padding_top, source.padding_top);
        assert_eq!(wrapper.width, ComputedValues::default().width);
        assert_eq!(wrapper.padding_top, ComputedValues::default().padding_top);
    }

    #[test]
    fn supported_transform_context_properties_belong_to_the_wrapper() {
        let mut source = table();
        source.translate = "10px 20px".parse().expect("translate");
        source.rotate = "45deg".parse().expect("rotate");
        source.scale = "2".parse().expect("scale");
        source.transform_origin = "25% 10%".parse().expect("transform origin");
        source.transform_style = "preserve-3d".parse().expect("transform style");
        source.perspective = "400px".parse().expect("perspective");
        source.perspective_origin = "10% 20%".parse().expect("perspective origin");

        let wrapper = wrapper_style(&source);
        let grid = grid_style(&source, (None, None));
        let unset = ComputedValues::default();
        assert_eq!(wrapper.translate, source.translate);
        assert_eq!(wrapper.rotate, source.rotate);
        assert_eq!(wrapper.scale, source.scale);
        assert_eq!(wrapper.transform_origin, source.transform_origin);
        assert_eq!(wrapper.transform_style, source.transform_style);
        assert_eq!(wrapper.perspective, source.perspective);
        assert_eq!(wrapper.perspective_origin, source.perspective_origin);
        assert_eq!(grid.translate, unset.translate);
        assert_eq!(grid.rotate, unset.rotate);
        assert_eq!(grid.scale, unset.scale);
        assert_eq!(grid.transform_origin, unset.transform_origin);
        assert_eq!(grid.transform_style, unset.transform_style);
        assert_eq!(grid.perspective, unset.perspective);
        assert_eq!(grid.perspective_origin, unset.perspective_origin);
    }

    #[test]
    fn a_percentage_table_width_resolves_against_the_wrappers_containing_block() {
        let mut source = table();
        source.width = Size::Value(LengthPercentage::Percentage(0.5));
        source.height = Size::Value(LengthPercentage::Percentage(0.25));
        let grid = grid_style(&source, (Some(200.0), Some(80.0)));
        assert_eq!(grid.width, Size::Value(px(100.0)));
        assert_eq!(grid.height, Size::Value(px(20.0)));
    }

    #[test]
    fn a_percentage_survives_an_indefinite_containing_block() {
        let mut source = table();
        source.width = Size::Value(LengthPercentage::Percentage(0.5));
        let grid = grid_style(&source, (None, None));
        assert_eq!(grid.width, source.width);
    }

    #[test]
    fn an_inline_table_wrapper_is_an_inline_block() {
        let source = ComputedValues {
            display: CssDisplay::INLINE_TABLE,
            ..ComputedValues::default()
        };
        assert_eq!(wrapper_style(&source).display, CssDisplay::INLINE_BLOCK);
        assert_eq!(
            grid_style(&source, (None, None)).display,
            CssDisplay::INLINE_TABLE
        );
    }
}
