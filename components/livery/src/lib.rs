#![forbid(unsafe_code)]

mod at_rule;
pub mod cascade;
mod conditions;
mod css_comments;
pub mod css_source;
pub mod custom;
pub mod media;
mod property_set;
pub mod selector;
mod shorthand_form;
pub mod stylesheet;
mod supports;
pub mod values;

use cascade::WideKeyword;
pub use property_set::PropertySet;
pub use shorthand_form::ShorthandForm;
pub use supports::{
    InvalidSupportsCondition, SupportsCondition, supports_condition, supports_declaration,
};

include!(concat!(env!("OUT_DIR"), "/properties.rs"));

pub fn canonicalize_specified_longhand(name: &str, value: &str) -> Option<String> {
    if custom::contains_var(value) {
        return None;
    }
    let property = PropertyId::from_css_name(&name.to_ascii_lowercase())?;
    if let Some(keyword) = WideKeyword::parse(value) {
        return Some(keyword.as_str().to_owned());
    }
    let value_type = property.metadata().value_type;
    if value_type == ValueType::AutoColor && value.trim().eq_ignore_ascii_case("auto") {
        return Some("auto".to_string());
    }
    if matches!(value_type, ValueType::Color | ValueType::AutoColor) {
        return value
            .parse::<values::SpecifiedColor>()
            .ok()
            .map(|specified| specified.to_string());
    }
    if value_type == ValueType::ImageList {
        return value
            .parse::<values::CommaList<values::Image<values::SpecifiedColor>>>()
            .ok()
            .map(|specified| specified.to_string());
    }
    if matches!(property, PropertyId::BoxShadow | PropertyId::TextShadow) {
        return values::specified_shadows(value, property == PropertyId::BoxShadow);
    }
    PropertyValue::parse(property, value)
        .ok()
        .map(|parsed| parsed.to_css_string())
}

pub fn canonicalize_specified_value(name: &str, value: &str) -> Option<String> {
    canonicalize_specified_longhand(name, value)
        .or_else(|| canonicalize_specified_shorthand(name, value))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InlineShorthandComponent {
    pub name: &'static str,
    pub value: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InlineShorthandExpansion {
    Expanded(Vec<InlineShorthandComponent>),
    Deferred,
    Invalid,
}

fn has_specified_text(shorthand: ShorthandId) -> bool {
    shorthand.metadata().form.is_some()
        || matches!(
            shorthand,
            ShorthandId::All
                | ShorthandId::Columns
                | ShorthandId::Flex
                | ShorthandId::FlexFlow
                | ShorthandId::GridRow
                | ShorthandId::GridColumn
                | ShorthandId::GridArea
                | ShorthandId::GridTemplate
                | ShorthandId::Grid
                | ShorthandId::Font
                | ShorthandId::FontVariant
                | ShorthandId::FontSynthesis
                | ShorthandId::Gap
                | ShorthandId::PlaceContent
                | ShorthandId::PlaceItems
                | ShorthandId::PlaceSelf
                | ShorthandId::Animation
                | ShorthandId::Transition
                | ShorthandId::Outline
                | ShorthandId::Background
                | ShorthandId::BackgroundPosition
                | ShorthandId::WhiteSpace
        )
}

pub fn specified_shorthand_longhands(name: &str) -> Option<Vec<&'static str>> {
    let shorthand = ShorthandId::from_css_name(&name.to_ascii_lowercase())?;
    has_specified_text(shorthand).then(|| longhand_names(shorthand))
}

fn longhand_names(shorthand: ShorthandId) -> Vec<&'static str> {
    shorthand
        .metadata()
        .longhands
        .iter()
        .map(|property| property.metadata().name)
        .collect()
}

pub fn specified_shorthands() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut shorthands: Vec<_> = ShorthandId::ALL
        .iter()
        .filter(|shorthand| has_specified_text(**shorthand))
        .map(|shorthand| (shorthand.metadata().name, longhand_names(*shorthand)))
        .collect();
    shorthands.sort_by_key(|(name, longhands)| (std::cmp::Reverse(longhands.len()), *name));
    shorthands
}

pub fn is_implemented_shorthand(name: &str) -> bool {
    specified_shorthand_longhands(name).is_some()
}

pub fn classify_specified_shorthand(name: &str, value: &str) -> InlineShorthandExpansion {
    let name = name.to_ascii_lowercase();
    let Some(longhand_names) = specified_shorthand_longhands(&name) else {
        return InlineShorthandExpansion::Invalid;
    };
    if value.trim().is_empty() || cascade::contains_top_level_declaration_delimiter(value) {
        return InlineShorthandExpansion::Invalid;
    }

    if let Some(keyword) = WideKeyword::parse(value) {
        return InlineShorthandExpansion::Expanded(
            longhand_names
                .iter()
                .map(|&longhand_name| InlineShorthandComponent {
                    name: longhand_name,
                    value: keyword.as_str().to_owned(),
                })
                .collect(),
        );
    }

    let block = cascade::parse_declaration_block(&format!("{name}: {value}"));
    if !block.errors.is_empty()
        || !block.custom.is_empty()
        || block.declarations.len() != longhand_names.len()
        || block
            .declarations
            .iter()
            .any(|declaration| declaration.important)
    {
        return InlineShorthandExpansion::Invalid;
    }

    let mut components = Vec::with_capacity(longhand_names.len());
    for (longhand_name, declaration) in longhand_names.iter().zip(&block.declarations) {
        if declaration.property.metadata().name != *longhand_name {
            return InlineShorthandExpansion::Invalid;
        }
        let cascade::DeclaredValue::Value(value) = &declaration.value else {
            return InlineShorthandExpansion::Deferred;
        };
        let value = value.to_css_string();
        components.push(InlineShorthandComponent {
            name: longhand_name,
            value,
        });
    }
    let written = ShorthandId::from_css_name(&name)
        .and_then(|shorthand| shorthand_form::written_parts(shorthand, value));
    for (component, part) in components.iter_mut().zip(written.unwrap_or_default()) {
        if let Some(text) = canonicalize_specified_longhand(component.name, &part) {
            component.value = text;
        }
    }
    InlineShorthandExpansion::Expanded(components)
}

pub fn expand_specified_shorthand(name: &str, value: &str) -> Option<Vec<(String, String)>> {
    let InlineShorthandExpansion::Expanded(components) = classify_specified_shorthand(name, value)
    else {
        return None;
    };
    Some(
        components
            .into_iter()
            .map(|component| (component.name.to_string(), component.value))
            .collect(),
    )
}

pub fn reconstruct_specified_shorthand(
    name: &str,
    components: &[(String, String)],
) -> Option<String> {
    let shorthand = ShorthandId::from_css_name(&name.to_ascii_lowercase())?;
    let name = shorthand.metadata().name;
    let longhand_names = specified_shorthand_longhands(name)?;
    if components.len() != longhand_names.len() {
        return None;
    }
    if shorthand == ShorthandId::All {
        let keyword = WideKeyword::parse(&components.first()?.1)?;
        let mut components = components.iter().zip(longhand_names);
        let alike = components.all(|((name, value), longhand)| {
            name == longhand && WideKeyword::parse(value) == Some(keyword)
        });
        return alike.then(|| keyword.as_str().to_owned());
    }

    let mut values = Vec::with_capacity(longhand_names.len());
    for longhand_name in longhand_names {
        let mut matching = components
            .iter()
            .filter(|(component_name, _)| component_name.eq_ignore_ascii_case(longhand_name));
        let (_, value) = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        values.push(canonicalize_specified_longhand(longhand_name, value)?);
    }

    if values.iter().any(|value| WideKeyword::parse(value).is_some()) {
        let keyword = values.first()?;
        return values
            .iter()
            .all(|value| value == keyword)
            .then(|| keyword.clone());
    }

    if let Some(form) = shorthand.metadata().form {
        return form.specified_text(&values);
    }
    match name {
        "columns" => match (values[0].as_str(), values[1].as_str()) {
            ("auto", "auto") => Some("auto".to_owned()),
            ("auto", count) => Some(count.to_owned()),
            (width, "auto") => Some(width.to_owned()),
            (width, count) => Some(format!("{width} {count}")),
        },
        "flex" => Some(values.join(" ")),
        "gap" | "place-content" | "place-items" | "place-self" => {
            Some(if values[0] == values[1] {
                values[0].clone()
            } else {
                values.join(" ")
            })
        },
        "grid-row" | "grid-column" | "grid-area" => values
            .iter()
            .map(|value| value.parse::<values::GridLine>().ok())
            .collect::<Option<Vec<_>>>()
            .map(|lines| values::serialize_placement(&lines)),
        "grid-template" | "grid" => reconstruct_grid(name, &values),
        "font" | "font-variant" | "font-synthesis" => reconstruct_font(name, &values),
        "animation" => values::AnimationParts {
            durations: values[0].parse().ok()?,
            timings: values[1].parse().ok()?,
            delays: values[2].parse().ok()?,
            counts: values[3].parse().ok()?,
            directions: values[4].parse().ok()?,
            fills: values[5].parse().ok()?,
            plays: values[6].parse().ok()?,
            names: values[7].parse().ok()?,
        }
        .serialize(),
        "transition" => values::TransitionParts {
            property: values[0].parse().ok()?,
            duration: values[1].parse().ok()?,
            timing: values[2].parse().ok()?,
            delay: values[3].parse().ok()?,
            behavior: values[4].parse().ok()?,
        }
        .serialize(),
        "white-space" => Some(
            values::WhiteSpaceParts {
                collapse: values[0].parse().ok()?,
                wrap: values[1].parse().ok()?,
            }
            .to_string(),
        ),
        "background" => {
            values::BackgroundParts::<values::SpecifiedColor>::read_longhands(&values)?.serialize()
        },
        "background-position" => values::BackgroundPositions {
            x: values[0].parse().ok()?,
            y: values[1].parse().ok()?,
        }
        .serialize(),
        "outline" => {
            let said: Vec<_> = values
                .iter()
                .zip(["auto", "none", "medium"])
                .filter(|(value, initial)| value != initial)
                .map(|(value, _)| value.as_str())
                .collect();
            Some(if said.is_empty() {
                "none".to_owned()
            } else {
                said.join(" ")
            })
        },
        "flex-flow" => {
            let direction = &values[0];
            let wrap = &values[1];
            match (direction.as_str(), wrap.as_str()) {
                ("row", "nowrap") => Some(direction.clone()),
                ("row", _) => Some(wrap.clone()),
                (_, "nowrap") => Some(direction.clone()),
                _ => Some(format!("{direction} {wrap}")),
            }
        },
        _ => None,
    }
}

pub fn computed_shorthand(name: &str, computed: &ComputedValues) -> Option<String> {
    if ShorthandId::from_css_name(name) == Some(ShorthandId::All) {
        return None;
    }
    let components = specified_shorthand_longhands(name)?
        .into_iter()
        .map(|longhand| {
            let value = match computed.get_layered(PropertyId::from_css_name(longhand)?) {
                PropertyValue::FontWeight(weight) if weight.value(400.0) == 400.0 => {
                    "normal".to_owned()
                },
                PropertyValue::LineHeight(values::LineHeight::Number(number)) => {
                    let size = computed.font_size.used_px(16.0, 16.0);
                    values::Length::px(number * size).to_string()
                },
                value => value.to_css_string(),
            };
            Some((longhand.to_owned(), value))
        })
        .collect::<Option<Vec<_>>>()?;
    reconstruct_specified_shorthand(name, &components)
}

fn reconstruct_font(name: &str, values: &[String]) -> Option<String> {
    match (name, values) {
        ("font", [style, caps, weight, width, size, line_height, family, reset @ ..]) => {
            let resets = ShorthandId::Font.metadata().longhands[values.len() - reset.len()..]
                .iter()
                .zip(reset)
                .all(|(property, value)| property.metadata().initial == value);
            values::FontParts {
                style: style.parse().ok()?,
                caps: caps.parse().ok()?,
                weight: weight.parse().ok()?,
                width: width.parse().ok()?,
                size: size.parse().ok()?,
                line_height: line_height.parse().ok()?,
                family: family.parse().ok()?,
            }
            .serialize()
            .filter(|_| resets)
        },
        ("font-variant", [ligatures, caps, alternates, numeric, east_asian, position]) => {
            values::FontVariantParts {
                ligatures: ligatures.parse().ok()?,
                caps: caps.parse().ok()?,
                alternates: alternates.parse().ok()?,
                numeric: numeric.parse().ok()?,
                east_asian: east_asian.parse().ok()?,
                position: position.parse().ok()?,
            }
            .serialize()
        },
        ("font-synthesis", [weight, style, small_caps, position]) => Some(
            values::FontSynthesisParts {
                weight: weight.parse().ok()?,
                style: style.parse().ok()?,
                small_caps: small_caps.parse().ok()?,
                position: position.parse().ok()?,
            }
            .serialize(),
        ),
        _ => None,
    }
}

fn reconstruct_grid(name: &str, values: &[String]) -> Option<String> {
    let needed = if name == "grid-template" { 3 } else { 6 };
    if values.len() < needed {
        return None;
    }
    let template = values::GridTemplateParts {
        rows: values[0].parse().ok()?,
        columns: values[1].parse().ok()?,
        areas: values[2].parse().ok()?,
    };
    if name == "grid-template" {
        return template.serialize();
    }
    values::GridParts {
        template,
        auto_rows: values[3].parse().ok()?,
        auto_columns: values[4].parse().ok()?,
        auto_flow: values[5].parse().ok()?,
    }
    .serialize()
}

pub fn canonicalize_specified_shorthand(name: &str, value: &str) -> Option<String> {
    let components = expand_specified_shorthand(name, value)?;
    reconstruct_specified_shorthand(name, &components)
}
