use super::Color;
use super::space::{ColorSpace, Components};

#[derive(Clone, Copy)]
pub struct Binding {
    pub name: &'static str,
    pub value: f32,
}

pub type Bindings = [Binding; 4];

fn channel_names(space: ColorSpace) -> [&'static str; 3] {
    match space {
        ColorSpace::Hsl => ["h", "s", "l"],
        ColorSpace::Hwb => ["h", "w", "b"],
        ColorSpace::Lab | ColorSpace::Oklab => ["l", "a", "b"],
        ColorSpace::Lch | ColorSpace::Oklch => ["l", "c", "h"],
        ColorSpace::XyzD50 | ColorSpace::XyzD65 => ["x", "y", "z"],
        _ => ["r", "g", "b"],
    }
}

fn keyword_scale(space: ColorSpace, predefined: bool) -> f32 {
    if space == ColorSpace::Srgb && !predefined {
        255.0
    } else {
        1.0
    }
}

pub fn bind(origin: Color, space: ColorSpace, predefined: bool) -> Option<Bindings> {
    let (components, alpha) = origin.components_in(space)?;
    let names = channel_names(space);
    let scale = keyword_scale(space, predefined);
    let Components(first, second, third) = components;
    let resolve = |value: f32| if value.is_nan() { 0.0 } else { value };
    Some([
        Binding {
            name: names[0],
            value: resolve(first) * scale,
        },
        Binding {
            name: names[1],
            value: resolve(second) * scale,
        },
        Binding {
            name: names[2],
            value: resolve(third) * scale,
        },
        Binding {
            name: "alpha",
            value: if alpha.is_nan() { 1.0 } else { alpha },
        },
    ])
}

pub fn lookup(bindings: &Bindings, name: &str) -> Option<f32> {
    bindings
        .iter()
        .find(|binding| name.eq_ignore_ascii_case(binding.name))
        .map(|binding| binding.value)
}

pub fn substitute(source: &str, bindings: &Bindings) -> String {
    let bytes = source.as_bytes();
    let is_ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    let mut out = String::with_capacity(source.len());
    let mut index = 0;
    while index < bytes.len() {
        if !is_ident(bytes[index]) {
            out.push(bytes[index] as char);
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && is_ident(bytes[index]) {
            index += 1;
        }
        let word = &source[start..index];
        let preceded_by_number =
            start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.');
        match lookup(bindings, word) {
            Some(value) if !preceded_by_number => {
                out.push_str(&crate::values::format_number(value));
            },
            _ => out.push_str(word),
        }
    }
    out
}
