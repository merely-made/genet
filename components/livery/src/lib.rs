#![forbid(unsafe_code)]

mod at_rule;
pub mod cascade;
mod css_comments;
pub mod css_source;
pub mod custom;
pub mod media;
mod property_set;
pub mod selector;
pub mod stylesheet;
mod supports;
pub mod values;

pub use property_set::PropertySet;
pub use supports::{
    InvalidSupportsCondition, SupportsCondition, supports_condition, supports_declaration,
};

include!(concat!(env!("OUT_DIR"), "/properties.rs"));

pub fn canonicalize_specified_longhand(name: &str, value: &str) -> Option<String> {
    if custom::contains_var(value) {
        return None;
    }
    let property = PropertyId::from_css_name(&name.to_ascii_lowercase())?;
    match value.trim().to_ascii_lowercase().as_str() {
        "initial" => Some("initial".to_string()),
        "inherit" => Some("inherit".to_string()),
        "unset" => Some("unset".to_string()),
        _ => {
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
            PropertyValue::parse(property, value)
                .ok()
                .map(|parsed| parsed.to_css_string())
        },
    }
}

pub fn canonicalize_specified_value(name: &str, value: &str) -> Option<String> {
    canonicalize_specified_longhand(name, value).or_else(|| {
        if name.eq_ignore_ascii_case("border") {
            canonicalize_border(value)
        } else {
            canonicalize_specified_shorthand(name, value)
        }
    })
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

pub fn specified_shorthand_longhands(name: &str) -> Option<Vec<&'static str>> {
    let shorthand = ShorthandId::from_css_name(&name.to_ascii_lowercase())?;
    matches!(
        shorthand,
        ShorthandId::Columns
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
            | ShorthandId::Transition
            | ShorthandId::Outline
    )
    .then(|| {
        shorthand
            .metadata()
            .longhands
            .iter()
            .map(|property| property.metadata().name)
            .collect()
    })
}

pub fn specified_shorthands() -> Vec<&'static str> {
    let mut found: Vec<_> = ShorthandId::ALL
        .iter()
        .filter_map(|shorthand| {
            let name = shorthand.metadata().name;
            let longhands = specified_shorthand_longhands(name)?.len();
            Some((std::cmp::Reverse(longhands), name))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, name)| name).collect()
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

    let css_wide = value.trim().to_ascii_lowercase();
    if matches!(css_wide.as_str(), "initial" | "inherit" | "unset") {
        return InlineShorthandExpansion::Expanded(
            longhand_names
                .iter()
                .map(|&longhand_name| InlineShorthandComponent {
                    name: longhand_name,
                    value: css_wide.clone(),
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
        let value = match &declaration.value {
            cascade::DeclaredValue::Value(value) => value.to_css_string(),
            cascade::DeclaredValue::Initial => "initial".to_string(),
            cascade::DeclaredValue::Inherit => "inherit".to_string(),
            cascade::DeclaredValue::Unset => "unset".to_string(),
            cascade::DeclaredValue::Pending(_) => return InlineShorthandExpansion::Deferred,
        };
        components.push(InlineShorthandComponent {
            name: longhand_name,
            value,
        });
    }
    // A script reads the color back as it was written.
    if name == "outline"
        && let Some([color, ..]) = cascade::outline_parts(value)
        && let Some(color) = canonicalize_specified_longhand(components[0].name, color)
    {
        components[0].value = color;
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
    let name = ShorthandId::from_css_name(&name.to_ascii_lowercase())?
        .metadata()
        .name;
    let longhand_names = specified_shorthand_longhands(name)?;
    if components.len() != longhand_names.len() {
        return None;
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

    let css_wide = values
        .first()
        .filter(|value| matches!(value.as_str(), "initial" | "inherit" | "unset"));
    if let Some(keyword) = css_wide {
        return values
            .iter()
            .all(|value| value == keyword)
            .then(|| keyword.clone());
    }
    if values
        .iter()
        .any(|value| matches!(value.as_str(), "initial" | "inherit" | "unset"))
    {
        return None;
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
        "transition" => values::TransitionParts {
            property: values[0].parse().ok()?,
            duration: values[1].parse().ok()?,
            timing: values[2].parse().ok()?,
            delay: values[3].parse().ok()?,
            behavior: values[4].parse().ok()?,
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
    let components = specified_shorthand_longhands(name)?
        .into_iter()
        .map(|longhand| {
            let value = match computed.get(PropertyId::from_css_name(longhand)?) {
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

fn canonicalize_border(value: &str) -> Option<String> {
    use values::{BorderStyle, BorderWidth, Color, LengthPercentage};

    if custom::contains_var(value) {
        return None;
    }
    let components = top_level_components(value)?;
    let mut width = false;
    let mut style = false;
    let mut color = false;
    let mut canonical = Vec::with_capacity(components.len());
    for component in components {
        if !width {
            if let Ok(parsed) = component.parse::<BorderWidth>() {
                width = true;
                canonical.push(parsed.to_string());
                continue;
            }
            if let Ok(parsed) = component.parse::<LengthPercentage>()
                && !parsed.has_percentage()
            {
                width = true;
                canonical.push(parsed.to_string());
                continue;
            }
        }
        if !style && component.parse::<BorderStyle>().is_ok() {
            style = true;
            canonical.push(component.to_string());
            continue;
        }
        if !color && component.parse::<Color>().is_ok() {
            color = true;
            canonical.push(component.to_string());
            continue;
        }
        return None;
    }
    (!canonical.is_empty()).then(|| canonical.join(" "))
}

fn top_level_components(value: &str) -> Option<Vec<&str>> {
    let mut components = Vec::new();
    let mut start = None;
    let mut depth = 0_u32;
    for (index, character) in value.char_indices() {
        match character {
            '(' => {
                depth = depth.checked_add(1)?;
                start.get_or_insert(index);
            },
            ')' => {
                depth = depth.checked_sub(1)?;
            },
            _ if character.is_ascii_whitespace() && depth == 0 => {
                if let Some(component_start) = start.take() {
                    components.push(&value[component_start..index]);
                }
            },
            _ => {
                start.get_or_insert(index);
            },
        }
    }
    if depth != 0 {
        return None;
    }
    if let Some(component_start) = start {
        components.push(&value[component_start..]);
    }
    Some(components)
}
