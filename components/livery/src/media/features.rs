use super::{
    ColorGamut, ContrastPreference, Device, DisplayMode, ForcedColors, InvertedColors,
    PointerAccuracy, ReducedMotion, ReducedTransparency, Scripting, UpdateFrequency,
};
use crate::conditions::{Kind, Known, Subject, Word};
use crate::values::{ColorScheme, NumericKind};

const COLOR_BITS: i32 = 8;

macro_rules! features {
    ($($name:literal => $kind:expr,)*) => {
        &[$(Known { name: $name, kind: $kind }),*]
    };
}

impl Subject for Device {
    const FEATURES: &'static [Known<Self>] = features! {
        "width" => Kind::Length(|device| device.viewport_width),
        "height" => Kind::Length(|device| device.viewport_height),
        "device-width" => Kind::Length(|device| device.screen_size().width),
        "device-height" => Kind::Length(|device| device.screen_size().height),
        "aspect-ratio" => Kind::Ratio(|device| (device.viewport_width, device.viewport_height)),
        "device-aspect-ratio" => {
            Kind::Ratio(|device| (device.screen_size().width, device.screen_size().height))
        },
        "resolution" => Kind::Number(NumericKind::Resolution, |device| device.resolution),
        "-webkit-device-pixel-ratio" => {
            Kind::Number(NumericKind::Number, |device| device.resolution)
        },
        "-webkit-transform-3d" => Kind::Switch(|_| true),
        "color" => Kind::Integer(|_| COLOR_BITS),
        "color-index" => Kind::Integer(|_| 0),
        "monochrome" => Kind::Integer(|_| 0),
        "grid" => Kind::Switch(|_| false),
        "horizontal-viewport-segments" => Kind::Integer(|_| 1),
        "vertical-viewport-segments" => Kind::Integer(|_| 1),
        "orientation" => Kind::Words(&[
            Word::new("portrait", Device::is_portrait),
            Word::new("landscape", |device| !device.is_portrait()),
        ]),
        "scan" => Kind::Words(&[
            Word::new("interlace", |_| false),
            Word::new("progressive", |_| false),
        ]),
        "update" => Kind::Words(&[
            Word::off("none", |device| device.update == UpdateFrequency::None),
            Word::new("slow", |device| device.update == UpdateFrequency::Slow),
            Word::new("fast", |device| device.update == UpdateFrequency::Fast),
        ]),
        "overflow-block" => Kind::Words(&[
            Word::off("none", |_| false),
            Word::new("scroll", |device| !device.is_paged()),
            Word::new("paged", Device::is_paged),
        ]),
        "overflow-inline" => Kind::Words(&[
            Word::off("none", Device::is_paged),
            Word::new("scroll", |device| !device.is_paged()),
        ]),
        "color-gamut" => GAMUT,
        "video-color-gamut" => GAMUT,
        "dynamic-range" => DYNAMIC_RANGE,
        "video-dynamic-range" => DYNAMIC_RANGE,
        "environment-blending" => Kind::Words(&[
            Word::new("opaque", |_| true),
            Word::new("additive", |_| false),
            Word::new("subtractive", |_| false),
        ]),
        "inverted-colors" => Kind::Words(&[
            Word::off("none", |device| device.inverted_colors == InvertedColors::None),
            Word::new("inverted", |device| device.inverted_colors == InvertedColors::Inverted),
        ]),
        "forced-colors" => Kind::Words(&[
            Word::off("none", |device| device.forced_colors == ForcedColors::None),
            Word::new("active", |device| device.forced_colors == ForcedColors::Active),
        ]),
        "pointer" => Kind::Words(&[
            Word::off("none", |device| device.primary_pointer.accuracy == PointerAccuracy::None),
            Word::new("coarse", |device| {
                device.primary_pointer.accuracy == PointerAccuracy::Coarse
            }),
            Word::new("fine", |device| device.primary_pointer.accuracy == PointerAccuracy::Fine),
        ]),
        "hover" => Kind::Words(&[
            Word::off("none", |device| !device.primary_pointer.hover),
            Word::new("hover", |device| device.primary_pointer.hover),
        ]),
        "any-pointer" => Kind::Words(&[
            Word::off("none", |device| !device.any_pointer.coarse && !device.any_pointer.fine),
            Word::new("coarse", |device| device.any_pointer.coarse),
            Word::new("fine", |device| device.any_pointer.fine),
        ]),
        "any-hover" => Kind::Words(&[
            Word::off("none", |device| !device.any_pointer.hover),
            Word::new("hover", |device| device.any_pointer.hover),
        ]),
        "scripting" => Kind::Words(&[
            Word::off("none", |device| device.scripting == Scripting::None),
            Word::new("initial-only", |device| device.scripting == Scripting::InitialOnly),
            Word::new("enabled", |device| device.scripting == Scripting::Enabled),
        ]),
        "display-mode" => Kind::Words(&[
            Word::new("fullscreen", |device| device.display_mode == DisplayMode::Fullscreen),
            Word::new("standalone", |device| device.display_mode == DisplayMode::Standalone),
            Word::new("minimal-ui", |device| device.display_mode == DisplayMode::MinimalUi),
            Word::new("browser", |device| device.display_mode == DisplayMode::Browser),
            Word::new("picture-in-picture", |_| false),
        ]),
        "prefers-color-scheme" => Kind::Words(&[
            Word::new("light", |device| device.color_scheme == ColorScheme::Light),
            Word::new("dark", |device| device.color_scheme == ColorScheme::Dark),
        ]),
        "prefers-contrast" => Kind::Words(&[
            Word::off("no-preference", |device| {
                device.contrast == ContrastPreference::NoPreference
            }),
            Word::new("more", |device| device.contrast == ContrastPreference::More),
            Word::new("less", |device| device.contrast == ContrastPreference::Less),
            Word::new("custom", |device| device.contrast == ContrastPreference::Custom),
        ]),
        "prefers-reduced-motion" => Kind::Words(&[
            Word::off("no-preference", |device| {
                device.reduced_motion == ReducedMotion::NoPreference
            }),
            Word::new("reduce", |device| device.reduced_motion == ReducedMotion::Reduce),
        ]),
        "prefers-reduced-transparency" => Kind::Words(&[
            Word::off("no-preference", |device| {
                device.reduced_transparency == ReducedTransparency::NoPreference
            }),
            Word::new("reduce", |device| {
                device.reduced_transparency == ReducedTransparency::Reduce
            }),
        ]),
        "prefers-reduced-data" => Kind::Words(&[
            Word::off("no-preference", |_| true),
            Word::new("reduce", |_| false),
        ]),
    };
}

const GAMUT: Kind<Device> = Kind::Words(&[
    Word::new("srgb", |device| device.color_gamut >= ColorGamut::Srgb),
    Word::new("p3", |device| device.color_gamut >= ColorGamut::P3),
    Word::new("rec2020", |device| {
        device.color_gamut >= ColorGamut::Rec2020
    }),
]);

const DYNAMIC_RANGE: Kind<Device> = Kind::Words(&[
    Word::new("standard", |_| true),
    Word::new("high", |_| false),
]);
