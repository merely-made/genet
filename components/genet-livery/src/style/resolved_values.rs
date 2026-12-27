use livery::{
    ShorthandId,
    values::{
        AnimationDuration, AutoColor, BorderWidth, ColumnWidth, Display, FlexBasis, Inset, Length,
        LengthPercentage, LengthUnit, LineHeight, Margin, OutlineOffset, OutlineStyle, Size,
        Spacing, Transform,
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
        let Some(style) = self.as_computed(id) else {
            return false;
        };
        if matches!(style.display, Display::None | Display::Contents) {
            return false;
        }
        let name = property.to_ascii_lowercase();
        if let Some(property) = PropertyId::from_css_name(&name) {
            return longhand_needs_layout(&style, property);
        }
        ShorthandId::from_css_name(&name)
            .map(ShorthandId::metadata)
            .filter(|shorthand| shorthand.form.is_some())
            .is_some_and(|shorthand| {
                let mut longhands = shorthand.longhands.iter();
                longhands.any(|longhand| longhand_needs_layout(&style, *longhand))
            })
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
            return self.computed_shorthand(values, shorthand, used.as_ref());
        }
        let property = PropertyId::from_css_name(&property_name)?;
        self.computed_longhand(values, property, used.as_ref())
    }

    fn computed_longhand(
        &self,
        values: &ComputedValues,
        property: PropertyId,
        used: Option<&UsedValueContext>,
    ) -> Option<String> {
        let property = property.to_physical(values.writing_mode, values.direction);
        if let Some(value) = used.and_then(|used| used_text(used, values, property)) {
            return Some(value);
        }
        let em = crate::paint::used_font_size(values);
        let reference_box = used.and_then(|used| used.reference_box(values.transform_box));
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
            PropertyId::AnimationDuration => {
                let durations = values.animation_duration.items().iter();
                let texts = durations.map(|duration| match duration {
                    AnimationDuration::Auto => "0s".to_owned(),
                    time => time.to_string(),
                });
                return Some(texts.collect::<Vec<_>>().join(", "));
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
        let value = match values.get_layered(property) {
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

    fn computed_shorthand(
        &self,
        values: &ComputedValues,
        shorthand: ShorthandId,
        used: Option<&UsedValueContext>,
    ) -> Option<String> {
        let metadata = shorthand.metadata();
        if let Some(form) = metadata.form {
            let longhands = metadata.longhands.iter();
            let texts = longhands
                .map(|longhand| match longhand {
                    PropertyId::TextDecorationColor
                        if values.text_decoration_color == ComputedColor::CURRENT_COLOR =>
                    {
                        Some("currentcolor".to_owned())
                    },
                    longhand => self.computed_longhand(values, *longhand, used),
                })
                .collect::<Option<Vec<_>>>()?;
            return form.computed_text(&texts);
        }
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
        livery::computed_shorthand(metadata.name, values)
    }
}

fn longhand_needs_layout(style: &ComputedValues, property: PropertyId) -> bool {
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
        PropertyValue::FlexBasis(FlexBasis::Width(Size::Value(LengthPercentage::Zero))) => {
            "0px".to_owned()
        },
        PropertyValue::FlexBasis(FlexBasis::Width(Size::Value(LengthPercentage::Length(
            Length {
                value,
                unit: LengthUnit::Px,
            },
        )))) => used_px(value),
        value => computed_value_css(value),
    }
}
