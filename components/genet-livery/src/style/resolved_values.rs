use livery::{
    ShorthandId,
    values::{
        AutoColor, BorderWidth, ColumnWidth, Display, FlexBasis, Inset, Length, LengthPercentage,
        LengthUnit, LineHeight, Margin, OutlineOffset, OutlineStyle, Spacing, Transform,
    },
};

use super::*;
use crate::UsedValueContext;

impl<Id> StylePlane<Id>
where
    Id: Copy + Eq + Hash,
{
    pub fn computed_style(&self, id: Id, property: &str) -> Option<String> {
        self.computed_style_with_used_values(id, property, None)
    }

    pub fn used_value_needs_layout(&self, id: Id, property: &str) -> bool {
        let property = PropertyId::from_css_name(&property.to_ascii_lowercase());
        let (Some(property), Some(style)) = (property, self.as_computed(id)) else {
            return false;
        };
        if matches!(style.display, Display::None | Display::Contents) {
            return false;
        }
        let margin = |margin: Margin| match margin {
            Margin::Auto => true,
            Margin::Value(value) => value.has_percentage(),
        };
        let inset = |inset: Inset| match inset {
            _ if style.position == Position::Static => false,
            Inset::Auto => true,
            Inset::Value(value) => value.has_percentage(),
        };
        match property.to_physical(style.writing_mode, style.direction) {
            PropertyId::Width
            | PropertyId::Height
            | PropertyId::TransformOrigin
            | PropertyId::PerspectiveOrigin => true,
            PropertyId::GridTemplateColumns | PropertyId::GridTemplateRows => {
                matches!(style.display, Display::Grid | Display::InlineGrid)
            },
            PropertyId::Transform => style.transform != Transform::None,
            PropertyId::MarginTop => margin(style.margin_top),
            PropertyId::MarginRight => margin(style.margin_right),
            PropertyId::MarginBottom => margin(style.margin_bottom),
            PropertyId::MarginLeft => margin(style.margin_left),
            PropertyId::PaddingTop => style.padding_top.0.has_percentage(),
            PropertyId::PaddingRight => style.padding_right.0.has_percentage(),
            PropertyId::PaddingBottom => style.padding_bottom.0.has_percentage(),
            PropertyId::PaddingLeft => style.padding_left.0.has_percentage(),
            PropertyId::Top => inset(style.top),
            PropertyId::Right => inset(style.right),
            PropertyId::Bottom => inset(style.bottom),
            PropertyId::Left => inset(style.left),
            _ => false,
        }
    }

    pub fn computed_style_with_used_values(
        &self,
        id: Id,
        property: &str,
        used: Option<UsedValueContext>,
    ) -> Option<String> {
        if property.starts_with("--") {
            return self.custom_properties(id)?.get(property).cloned();
        }
        let property_name = property.to_ascii_lowercase();
        let values = &*self.as_computed(id)?;
        if let Some(shorthand) = ShorthandId::from_css_name(&property_name) {
            return self.computed_box_shorthand(values, shorthand);
        }
        let property = PropertyId::from_css_name(&property_name)?;
        let property = property.to_physical(values.writing_mode, values.direction);
        if let Some(value) = used
            .as_ref()
            .and_then(|used| used_text(used, values, property))
        {
            return Some(value);
        }
        let em = crate::paint::used_font_size(values);
        let reference_box = used
            .as_ref()
            .and_then(|used| used.reference_box(values.transform_box));
        match property {
            PropertyId::Transform => {
                return Some(values.transform.to_computed_css(em, reference_box));
            },
            PropertyId::TransformOrigin => {
                if let Some((width, height)) = reference_box {
                    let (x, y, z) = values.transform_origin.used(em, width, height);
                    let plane = format!("{} {}", used_px(x), used_px(y));
                    return Some(if z == 0.0 {
                        plane
                    } else {
                        format!("{plane} {}", used_px(z))
                    });
                }
            },
            PropertyId::PerspectiveOrigin => {
                if let Some((width, height)) = reference_box {
                    let (x, y) = values.perspective_origin.used(em, width, height);
                    return Some(format!("{} {}", used_px(x), used_px(y)));
                }
            },
            PropertyId::LineHeight => {
                if let LineHeight::Number(_) = values.line_height
                    && let Some(height) = values.line_height.used_px(em)
                {
                    return Some(used_px(height));
                }
            },
            PropertyId::FlexBasis => {
                return Some(computed_flex_basis_css(values.get(property)));
            },
            PropertyId::ColumnWidth => {
                if let ColumnWidth::Length(LengthPercentage::Length(length)) = values.column_width
                    && length.value == 0.0
                {
                    return Some("0px".to_owned());
                }
            },
            PropertyId::WordSpacing if values.word_spacing == Spacing::Normal => {
                return Some("0px".to_owned());
            },
            PropertyId::LetterSpacing if values.letter_spacing.is_zero() => {
                return Some("normal".to_owned());
            },
            _ => {},
        }
        let value = match values.get(property) {
            PropertyValue::AutoColor(AutoColor::Auto)
                if property == PropertyId::OutlineColor
                    && values.outline_style != OutlineStyle::Auto =>
            {
                PropertyValue::Color(ComputedColor::CURRENT_COLOR)
            },
            value => value,
        };
        Some(computed_value_css(resolve_property_used_colors(
            value,
            self.used_color_context_for(values),
        )))
    }

    fn computed_box_shorthand(
        &self,
        values: &ComputedValues,
        shorthand: ShorthandId,
    ) -> Option<String> {
        if shorthand == ShorthandId::Flex {
            return Some(format!(
                "{} {} {}",
                values.get(PropertyId::FlexGrow).to_css_string(),
                values.get(PropertyId::FlexShrink).to_css_string(),
                computed_flex_basis_css(values.get(PropertyId::FlexBasis)),
            ));
        }
        if shorthand == ShorthandId::FlexFlow {
            let direction = values.get(PropertyId::FlexDirection).to_css_string();
            let wrap = values.get(PropertyId::FlexWrap).to_css_string();
            return Some(match (direction.as_str(), wrap.as_str()) {
                ("row", "nowrap") => direction,
                ("row", _) => wrap,
                (_, "nowrap") => direction,
                _ => format!("{direction} {wrap}"),
            });
        }
        if let Some(grid) = livery::values::computed_grid_shorthand(values, shorthand) {
            return Some(grid);
        }
        if let Some(value) = livery::computed_shorthand(shorthand.metadata().name, values) {
            return Some(value);
        }
        if !matches!(
            shorthand,
            ShorthandId::BorderColor | ShorthandId::BorderStyle | ShorthandId::BorderWidth
        ) {
            return None;
        }
        let sides = shorthand
            .metadata()
            .longhands
            .iter()
            .map(|&property| {
                computed_value_css(resolve_property_used_colors(
                    values.get(property),
                    self.used_color_context_for(values),
                ))
            })
            .collect::<Vec<_>>();
        (sides.len() == 4).then(|| serialize_four_sides(&sides))
    }
}

fn used_text(
    used: &UsedValueContext,
    values: &ComputedValues,
    property: PropertyId,
) -> Option<String> {
    let size = used.sized_box(values.box_sizing);
    let value = match property {
        PropertyId::GridTemplateColumns => {
            return used
                .grid
                .as_ref()
                .map(|grid| resolved_track_list(&grid.columns));
        },
        PropertyId::GridTemplateRows => {
            return used
                .grid
                .as_ref()
                .map(|grid| resolved_track_list(&grid.rows));
        },
        PropertyId::Width => size?.0,
        PropertyId::Height => size?.1,
        PropertyId::PaddingTop => used.paddings[0],
        PropertyId::PaddingRight => used.paddings[1],
        PropertyId::PaddingBottom => used.paddings[2],
        PropertyId::PaddingLeft => used.paddings[3],
        PropertyId::MarginTop => used.margins[0],
        PropertyId::MarginRight => used.margins[1],
        PropertyId::MarginBottom => used.margins[2],
        PropertyId::MarginLeft => used.margins[3],
        PropertyId::Top => used.insets[0]?,
        PropertyId::Right => used.insets[1]?,
        PropertyId::Bottom => used.insets[2]?,
        PropertyId::Left => used.insets[3]?,
        _ => return None,
    };
    Some(used_px(value))
}

pub(super) fn used_px(value: f32) -> String {
    let value = (value * 10_000.0).round() / 10_000.0;
    if value == 0.0 {
        "0px".to_string()
    } else {
        Length::px(value).to_string()
    }
}

fn computed_value_css(value: PropertyValue) -> String {
    match value {
        PropertyValue::BorderWidth(BorderWidth::Length(Length {
            value,
            unit: LengthUnit::Px,
        }))
        | PropertyValue::OutlineOffset(OutlineOffset::Length(Length {
            value,
            unit: LengthUnit::Px,
        })) => used_px(value),
        value => value.to_css_string(),
    }
}

fn computed_flex_basis_css(value: PropertyValue) -> String {
    match value {
        PropertyValue::FlexBasis(FlexBasis::Value(LengthPercentage::Zero)) => "0px".to_owned(),
        PropertyValue::FlexBasis(FlexBasis::Value(LengthPercentage::Length(Length {
            value,
            unit: LengthUnit::Px,
        }))) => used_px(value),
        value => computed_value_css(value),
    }
}

fn serialize_four_sides(sides: &[String]) -> String {
    debug_assert_eq!(sides.len(), 4);
    let count = if sides[1] == sides[3] {
        if sides[0] == sides[2] {
            if sides[0] == sides[1] { 1 } else { 2 }
        } else {
            3
        }
    } else {
        4
    };
    sides[..count].join(" ")
}
