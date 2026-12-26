mod alpha;
mod computed;
mod contrast;
mod layers;
mod mix;
mod parse;
mod relative;
mod space;
mod specified;

use std::{fmt, str::FromStr};

pub use computed::{ComputedColor, UsedColorContext};
pub use mix::HueInterpolation;
pub use space::ColorSpace;
pub use specified::SpecifiedColor;

use space::Components;

use super::{Interpolate, ParseError, format_number, format_term};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemColor {
    CanvasText,
    Canvas,
    LinkText,
    VisitedText,
    ActiveText,
    ButtonFace,
    ButtonText,
    ButtonBorder,
    Field,
    FieldText,
    Highlight,
    HighlightText,
    Mark,
    MarkText,
    GrayText,
    AccentColor,
    AccentColorText,
    SelectedItem,
    SelectedItemText,
}

impl SystemColor {
    pub const ALL: [Self; 19] = [
        Self::CanvasText,
        Self::Canvas,
        Self::LinkText,
        Self::VisitedText,
        Self::ActiveText,
        Self::ButtonFace,
        Self::ButtonText,
        Self::ButtonBorder,
        Self::Field,
        Self::FieldText,
        Self::Highlight,
        Self::HighlightText,
        Self::Mark,
        Self::MarkText,
        Self::GrayText,
        Self::AccentColor,
        Self::AccentColorText,
        Self::SelectedItem,
        Self::SelectedItemText,
    ];

    pub const COUNT: usize = Self::ALL.len();

    const TABLE: &'static [(&'static str, Self)] = &[
        ("canvastext", Self::CanvasText),
        ("canvas", Self::Canvas),
        ("linktext", Self::LinkText),
        ("visitedtext", Self::VisitedText),
        ("activetext", Self::ActiveText),
        ("buttonface", Self::ButtonFace),
        ("buttontext", Self::ButtonText),
        ("buttonborder", Self::ButtonBorder),
        ("field", Self::Field),
        ("fieldtext", Self::FieldText),
        ("highlight", Self::Highlight),
        ("highlighttext", Self::HighlightText),
        ("mark", Self::Mark),
        ("marktext", Self::MarkText),
        ("graytext", Self::GrayText),
        ("accentcolor", Self::AccentColor),
        ("accentcolortext", Self::AccentColorText),
        ("selecteditem", Self::SelectedItem),
        ("selecteditemtext", Self::SelectedItemText),
    ];

    const RETIRED: &'static [(&'static str, Self)] = &[
        ("activeborder", Self::ButtonBorder),
        ("activecaption", Self::Canvas),
        ("appworkspace", Self::Canvas),
        ("background", Self::Canvas),
        ("buttonhighlight", Self::ButtonFace),
        ("buttonshadow", Self::ButtonFace),
        ("captiontext", Self::CanvasText),
        ("inactiveborder", Self::ButtonBorder),
        ("inactivecaption", Self::Canvas),
        ("inactivecaptiontext", Self::GrayText),
        ("infobackground", Self::Canvas),
        ("infotext", Self::CanvasText),
        ("menu", Self::Canvas),
        ("menutext", Self::CanvasText),
        ("scrollbar", Self::Canvas),
        ("threeddarkshadow", Self::ButtonBorder),
        ("threedface", Self::ButtonFace),
        ("threedhighlight", Self::ButtonBorder),
        ("threedlightshadow", Self::ButtonBorder),
        ("threedshadow", Self::ButtonBorder),
        ("window", Self::Canvas),
        ("windowframe", Self::ButtonBorder),
        ("windowtext", Self::CanvasText),
    ];

    pub(crate) fn from_css_name(name: &str) -> Option<Self> {
        Self::TABLE
            .iter()
            .chain(Self::RETIRED)
            .find(|(key, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| *value)
    }

    pub fn css_name(self) -> &'static str {
        match self {
            Self::CanvasText => "canvastext",
            Self::Canvas => "canvas",
            Self::LinkText => "linktext",
            Self::VisitedText => "visitedtext",
            Self::ActiveText => "activetext",
            Self::ButtonFace => "buttonface",
            Self::ButtonText => "buttontext",
            Self::ButtonBorder => "buttonborder",
            Self::Field => "field",
            Self::FieldText => "fieldtext",
            Self::Highlight => "highlight",
            Self::HighlightText => "highlighttext",
            Self::Mark => "mark",
            Self::MarkText => "marktext",
            Self::GrayText => "graytext",
            Self::AccentColor => "accentcolor",
            Self::AccentColorText => "accentcolortext",
            Self::SelectedItem => "selecteditem",
            Self::SelectedItemText => "selecteditemtext",
        }
    }

    pub(crate) fn all() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    CurrentColor,
    System(SystemColor),
    Absolute {
        space: ColorSpace,
        components: Components,
        alpha: f32,
        legacy: bool,
    },
}

impl Color {
    pub const TRANSPARENT: Self = Self::Absolute {
        space: ColorSpace::Srgb,
        components: Components(0.0, 0.0, 0.0),
        alpha: 0.0,
        legacy: true,
    };

    pub const CANVAS_TEXT: Self = Self::System(SystemColor::CanvasText);

    pub fn srgb8(red: u8, green: u8, blue: u8, alpha: f32) -> Self {
        Self::Absolute {
            space: ColorSpace::Srgb,
            components: Components(
                f32::from(red) / 255.0,
                f32::from(green) / 255.0,
                f32::from(blue) / 255.0,
            ),
            alpha,
            legacy: true,
        }
    }

    pub fn srgb(red: f32, green: f32, blue: f32, alpha: f32) -> Self {
        Self::Absolute {
            space: ColorSpace::Srgb,
            components: Components(red, green, blue),
            alpha,
            legacy: true,
        }
    }

    pub fn is_unresolved(self) -> bool {
        matches!(self, Self::CurrentColor | Self::System(_))
    }

    pub(crate) fn components_in(self, space: ColorSpace) -> Option<(Components, f32)> {
        self.to_space(space)
    }

    fn to_space(self, space: ColorSpace) -> Option<(Components, f32)> {
        match self {
            Self::CurrentColor => None,
            Self::System(_) => None,
            Self::Absolute {
                space: from,
                components,
                alpha,
                ..
            } => Some((from.convert(space, components), alpha)),
        }
    }

    pub(super) fn with_alpha(self, alpha: f32) -> Option<Self> {
        match self {
            Self::CurrentColor => None,
            Self::System(_) => {
                let (components, _) = self.to_space(ColorSpace::Srgb)?;
                Some(Self::Absolute {
                    space: ColorSpace::Srgb,
                    components,
                    alpha,
                    legacy: true,
                })
            },
            Self::Absolute {
                space,
                components,
                legacy,
                ..
            } => Some(Self::Absolute {
                space,
                components,
                alpha,
                legacy,
            }),
        }
    }

    pub fn to_srgb(self) -> Option<(f32, f32, f32, f32)> {
        let (components, alpha) = self.to_space(ColorSpace::Srgb)?;
        let Components(red, green, blue) = components.resolve_missing();
        Some((red, green, blue, if alpha.is_nan() { 0.0 } else { alpha }))
    }

    pub fn to_srgb8(self) -> Option<(u8, u8, u8, u8)> {
        let (red, green, blue, alpha) = self.to_srgb()?;
        let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        Some((channel(red), channel(green), channel(blue), channel(alpha)))
    }

    pub(crate) fn is_legacy(self) -> bool {
        matches!(self, Self::Absolute { legacy: true, .. })
    }

    fn as_legacy(self) -> Self {
        match self {
            Self::Absolute {
                space,
                components,
                alpha,
                ..
            } => Self::Absolute {
                space,
                components,
                alpha,
                legacy: true,
            },
            other => other,
        }
    }

    pub fn mix(
        space: ColorSpace,
        hue: HueInterpolation,
        left: Self,
        left_percentage: Option<f32>,
        right: Self,
        right_percentage: Option<f32>,
    ) -> Option<Self> {
        mix::mix(space, hue, &left, left_percentage, &right, right_percentage)
    }
}

impl Interpolate for Color {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        if self.is_unresolved() || to.is_unresolved() {
            return None;
        }
        if self == to {
            return Some(*self);
        }
        if !self.is_legacy() || !to.is_legacy() {
            return mix::between(ColorSpace::Oklab, *self, *to, progress);
        }
        match progress {
            0.0 => Some(*self),
            1.0 => Some(*to),
            _ => mix::between(ColorSpace::Srgb, *self, *to, progress).map(Self::as_legacy),
        }
    }
}

impl FromStr for Color {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        parse::parse(input.trim())
    }
}

fn channel(value: f32) -> String {
    if value.is_nan() {
        "none".to_owned()
    } else if value.is_infinite() {
        format!("calc({})", format_term(value, ""))
    } else {
        format_number(value)
    }
}

fn alpha_suffix(alpha: f32) -> String {
    if alpha.is_nan() {
        return " / none".to_owned();
    }
    if alpha >= 1.0 {
        return String::new();
    }
    format!(" / {}", format_number(alpha))
}

fn legacy_alpha(alpha: f32) -> String {
    let text = format!("{:.3}", alpha);
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

impl fmt::Display for Color {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::CurrentColor => formatter.write_str("currentcolor"),
            Self::System(system) => formatter.write_str(system.css_name()),
            Self::Absolute {
                space,
                components,
                alpha,
                legacy,
            } => serialize_absolute(formatter, space, components, alpha, legacy),
        }
    }
}

fn serialize_absolute(
    formatter: &mut fmt::Formatter<'_>,
    space: ColorSpace,
    components: Components,
    alpha: f32,
    legacy: bool,
) -> fmt::Result {
    if legacy {
        let Components(red, green, blue) = space
            .convert(ColorSpace::Srgb, components)
            .resolve_missing();
        let to8 = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let alpha = if alpha.is_nan() { 0.0 } else { alpha };
        return if alpha >= 1.0 {
            write!(
                formatter,
                "rgb({}, {}, {})",
                to8(red),
                to8(green),
                to8(blue)
            )
        } else {
            write!(
                formatter,
                "rgba({}, {}, {}, {})",
                to8(red),
                to8(green),
                to8(blue),
                legacy_alpha(alpha)
            )
        };
    }

    let Components(first, second, third) = components;
    if let Some(name) = space.predefined_name() {
        return write!(
            formatter,
            "color({name} {} {} {}{})",
            channel(first),
            channel(second),
            channel(third),
            alpha_suffix(alpha)
        );
    }
    write!(
        formatter,
        "{space}({} {} {}{})",
        channel(first),
        channel(second),
        channel(third),
        alpha_suffix(alpha)
    )
}
