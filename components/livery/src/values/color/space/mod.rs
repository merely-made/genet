use std::fmt;

use crate::values::{ParseError, representable};

mod perceptual;
mod rgb;

use perceptual::{
    lab_from_xyz, lab_to_xyz, oklab_from_xyz, oklab_to_xyz, orthogonal_to_polar,
    polar_to_orthogonal,
};
use rgb::{
    A98_TO_XYZ, P3_TO_XYZ, PROPHOTO_TO_XYZ, REC2020_TO_XYZ, SRGB_TO_XYZ, XYZ_TO_A98, XYZ_TO_P3,
    XYZ_TO_PROPHOTO, XYZ_TO_REC2020, XYZ_TO_SRGB, a98_to_linear, hsl_to_rgb, hwb_to_rgb,
    linear_to_a98, linear_to_prophoto, linear_to_rec2020, linear_to_srgb, prophoto_to_linear,
    rec2020_to_linear, rgb_from_xyz, rgb_to_hsl, rgb_to_hwb, rgb_to_xyz, srgb_to_linear,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Components(pub f32, pub f32, pub f32);

impl Components {
    pub fn map(self, mut f: impl FnMut(f32) -> f32) -> Self {
        Self(f(self.0), f(self.1), f(self.2))
    }

    pub fn resolve_missing(self) -> Self {
        self.map(|v| if v.is_nan() { 0.0 } else { v })
    }

    fn mul(self, other: Self) -> Self {
        Self(self.0 * other.0, self.1 * other.1, self.2 * other.2)
    }

    fn div(self, other: Self) -> Self {
        Self(self.0 / other.0, self.1 / other.1, self.2 / other.2)
    }
}

pub(super) type Matrix = [[f32; 3]; 3];

pub(super) fn transform(from: Components, m: &Matrix) -> Components {
    let Components(x, y, z) = from;
    Components(
        m[0][0] * x + m[0][1] * y + m[0][2] * z,
        m[1][0] * x + m[1][1] * y + m[1][2] * z,
        m[2][0] * x + m[2][1] * y + m[2][2] * z,
    )
}

pub fn normalize_hue(hue: f32) -> f32 {
    hue - 360.0 * (hue / 360.0).floor()
}

fn epsilon_for_range(min: f32, max: f32) -> f32 {
    (max - min) / 1.0e5
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WhitePoint {
    D50,
    D65,
}

impl WhitePoint {
    pub(super) const fn values(self) -> Components {
        match self {
            Self::D50 => Components(0.9642956764295677, 1.0, 0.8251046025104602),
            Self::D65 => Components(0.9504559270516716, 1.0, 1.0890577507598784),
        }
    }
}

const D65_TO_D50: Matrix = [
    [
        1.0479298208405488,
        0.022946793341019088,
        -0.05019222954313557,
    ],
    [
        0.029627815688159344,
        0.990434484573249,
        -0.01707382502938514,
    ],
    [
        -0.009243058152591178,
        0.015055144896577895,
        0.7518742899580008,
    ],
];

const D50_TO_D65: Matrix = [
    [
        0.9554734527042182,
        -0.023098536874261423,
        0.0632593086610217,
    ],
    [
        -0.028369706963208136,
        1.0099954580058226,
        0.021041398966943008,
    ],
    [
        0.012314001688319899,
        -0.020507696433477912,
        1.3303659366080753,
    ],
];

fn adapt_white_point(from: WhitePoint, to: WhitePoint, xyz: Components) -> Components {
    match (from, to) {
        (WhitePoint::D50, WhitePoint::D65) => transform(xyz, &D50_TO_D65),
        (WhitePoint::D65, WhitePoint::D50) => transform(xyz, &D65_TO_D50),
        _ => xyz,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    Srgb,
    SrgbLinear,
    Hsl,
    Hwb,
    Lab,
    Lch,
    Oklab,
    Oklch,
    DisplayP3,
    A98Rgb,
    ProphotoRgb,
    Rec2020,
    XyzD50,
    XyzD65,
}

impl ColorSpace {
    pub fn from_predefined_name(name: &str) -> Option<Self> {
        Some(match_ignore_ascii_case(
            name,
            &[
                ("srgb", Self::Srgb),
                ("srgb-linear", Self::SrgbLinear),
                ("display-p3", Self::DisplayP3),
                ("a98-rgb", Self::A98Rgb),
                ("prophoto-rgb", Self::ProphotoRgb),
                ("rec2020", Self::Rec2020),
                ("xyz", Self::XyzD65),
                ("xyz-d50", Self::XyzD50),
                ("xyz-d65", Self::XyzD65),
            ],
        )?)
    }

    pub fn from_interpolation_name(name: &str) -> Option<Self> {
        match_ignore_ascii_case(
            name,
            &[
                ("srgb", Self::Srgb),
                ("srgb-linear", Self::SrgbLinear),
                ("hsl", Self::Hsl),
                ("hwb", Self::Hwb),
                ("lab", Self::Lab),
                ("lch", Self::Lch),
                ("oklab", Self::Oklab),
                ("oklch", Self::Oklch),
                ("display-p3", Self::DisplayP3),
                ("a98-rgb", Self::A98Rgb),
                ("prophoto-rgb", Self::ProphotoRgb),
                ("rec2020", Self::Rec2020),
                ("xyz", Self::XyzD65),
                ("xyz-d50", Self::XyzD50),
                ("xyz-d65", Self::XyzD65),
            ],
        )
    }

    pub fn predefined_name(self) -> Option<&'static str> {
        Some(match self {
            Self::Srgb => "srgb",
            Self::SrgbLinear => "srgb-linear",
            Self::DisplayP3 => "display-p3",
            Self::A98Rgb => "a98-rgb",
            Self::ProphotoRgb => "prophoto-rgb",
            Self::Rec2020 => "rec2020",
            Self::XyzD50 => "xyz-d50",
            Self::XyzD65 => "xyz-d65",
            _ => return None,
        })
    }

    pub fn hue_index(self) -> Option<usize> {
        match self {
            Self::Hsl | Self::Hwb => Some(0),
            Self::Lch | Self::Oklch => Some(2),
            _ => None,
        }
    }

    pub fn is_predefined(self) -> bool {
        self.predefined_name().is_some()
    }

    fn white_point(self) -> WhitePoint {
        match self {
            Self::Lab | Self::Lch | Self::ProphotoRgb | Self::XyzD50 => WhitePoint::D50,
            _ => WhitePoint::D65,
        }
    }

    fn to_srgb(self, from: Components) -> Option<Components> {
        match self {
            Self::Srgb => Some(from),
            Self::Hsl => Some(hsl_to_rgb(from)),
            Self::Hwb => Some(hwb_to_rgb(from)),
            _ => None,
        }
    }

    fn from_srgb(self, rgb: Components) -> Option<Components> {
        match self {
            Self::Srgb => Some(rgb),
            Self::Hsl => Some(rgb_to_hsl(rgb)),
            Self::Hwb => Some(rgb_to_hwb(rgb)),
            _ => None,
        }
    }

    fn to_xyz(self, from: Components) -> Components {
        match self {
            Self::XyzD50 | Self::XyzD65 => from,
            Self::Srgb => rgb_to_xyz(srgb_to_linear(from), &SRGB_TO_XYZ),
            Self::SrgbLinear => rgb_to_xyz(from, &SRGB_TO_XYZ),
            Self::Hsl => rgb_to_xyz(srgb_to_linear(hsl_to_rgb(from)), &SRGB_TO_XYZ),
            Self::Hwb => rgb_to_xyz(srgb_to_linear(hwb_to_rgb(from)), &SRGB_TO_XYZ),
            Self::DisplayP3 => rgb_to_xyz(srgb_to_linear(from), &P3_TO_XYZ),
            Self::A98Rgb => rgb_to_xyz(a98_to_linear(from), &A98_TO_XYZ),
            Self::ProphotoRgb => rgb_to_xyz(prophoto_to_linear(from), &PROPHOTO_TO_XYZ),
            Self::Rec2020 => rgb_to_xyz(rec2020_to_linear(from), &REC2020_TO_XYZ),
            Self::Lab => lab_to_xyz(from),
            Self::Lch => lab_to_xyz(polar_to_orthogonal(from)),
            Self::Oklab => oklab_to_xyz(from),
            Self::Oklch => oklab_to_xyz(polar_to_orthogonal(from)),
        }
    }

    fn from_xyz(self, xyz: Components) -> Components {
        match self {
            Self::XyzD50 | Self::XyzD65 => xyz,
            Self::Srgb => linear_to_srgb(rgb_from_xyz(xyz, &XYZ_TO_SRGB)),
            Self::SrgbLinear => rgb_from_xyz(xyz, &XYZ_TO_SRGB),
            Self::Hsl => rgb_to_hsl(linear_to_srgb(rgb_from_xyz(xyz, &XYZ_TO_SRGB))),
            Self::Hwb => rgb_to_hwb(linear_to_srgb(rgb_from_xyz(xyz, &XYZ_TO_SRGB))),
            Self::DisplayP3 => linear_to_srgb(rgb_from_xyz(xyz, &XYZ_TO_P3)),
            Self::A98Rgb => linear_to_a98(rgb_from_xyz(xyz, &XYZ_TO_A98)),
            Self::ProphotoRgb => linear_to_prophoto(rgb_from_xyz(xyz, &XYZ_TO_PROPHOTO)),
            Self::Rec2020 => linear_to_rec2020(rgb_from_xyz(xyz, &XYZ_TO_REC2020)),
            Self::Lab => lab_from_xyz(xyz),
            Self::Lch => orthogonal_to_polar(lab_from_xyz(xyz), epsilon_for_range(0.0, 100.0)),
            Self::Oklab => oklab_from_xyz(xyz),
            Self::Oklch => orthogonal_to_polar(oklab_from_xyz(xyz), epsilon_for_range(0.0, 1.0)),
        }
    }

    pub fn convert(self, to: Self, from: Components) -> Components {
        if self == to {
            return from;
        }
        let Components(first, second, third) = from.resolve_missing();
        let [first, second, third] = [first, second, third].map(representable);
        let from = Components(first, second, third);
        if let Some(converted) = self.to_srgb(from).and_then(|rgb| to.from_srgb(rgb)) {
            return converted;
        }
        let xyz = self.to_xyz(from);
        let xyz = adapt_white_point(self.white_point(), to.white_point(), xyz);
        to.from_xyz(xyz)
    }
}

fn match_ignore_ascii_case<T: Copy>(name: &str, table: &[(&str, T)]) -> Option<T> {
    table
        .iter()
        .find(|(key, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| *value)
}

impl fmt::Display for ColorSpace {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Srgb => "srgb",
            Self::SrgbLinear => "srgb-linear",
            Self::Hsl => "hsl",
            Self::Hwb => "hwb",
            Self::Lab => "lab",
            Self::Lch => "lch",
            Self::Oklab => "oklab",
            Self::Oklch => "oklch",
            Self::DisplayP3 => "display-p3",
            Self::A98Rgb => "a98-rgb",
            Self::ProphotoRgb => "prophoto-rgb",
            Self::Rec2020 => "rec2020",
            Self::XyzD50 => "xyz-d50",
            Self::XyzD65 => "xyz-d65",
        })
    }
}

impl std::str::FromStr for ColorSpace {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        Self::from_interpolation_name(input).ok_or_else(|| ParseError::expected("a color space"))
    }
}
