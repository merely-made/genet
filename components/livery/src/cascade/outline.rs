use super::*;
use crate::values::{AutoColor, OutlineStyle};

/// What an `outline` value says for each of its longhands, as written, in their order. `auto` is a
/// style and a color, so a single one leaves the color at its initial `auto`.
pub(crate) fn outline_parts(value: &str) -> Option<[&str; 3]> {
    let [mut color, mut style, mut width] = [None; 3];
    let mut autos = Vec::new();
    for component in split_components(value) {
        if component.eq_ignore_ascii_case("auto") {
            autos.push(component);
        } else if width.is_none() && component.parse::<BorderWidth>().is_ok() {
            width = Some(component);
        } else if style.is_none() && component.parse::<OutlineStyle>().is_ok() {
            style = Some(component);
        } else if color.is_none() && component.parse::<AutoColor>().is_ok() {
            color = Some(component);
        } else {
            return None;
        }
    }
    for auto in autos {
        let free = if style.is_none() {
            &mut style
        } else {
            &mut color
        };
        if free.replace(auto).is_some() {
            return None;
        }
    }
    Some([
        color.unwrap_or("auto"),
        style.unwrap_or("none"),
        width.unwrap_or("medium"),
    ])
}

pub(super) fn expand_outline(block: &mut DeclarationBlock, value: &str, important: bool) {
    let longhands = ShorthandId::Outline.metadata().longhands;
    let Some(parts) = outline_parts(value) else {
        block.errors.push(DeclarationError {
            name: ShorthandId::Outline.metadata().name.to_owned(),
            value: value.to_owned(),
            kind: DeclarationErrorKind::InvalidValue,
        });
        return;
    };
    for (longhand, part) in longhands.iter().zip(parts) {
        push_longhand(block, longhand.metadata().name, part, important);
    }
}
