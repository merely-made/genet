// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The enumerated canvas attributes: exact, case-sensitive keyword parsing
//! (invalid values are ignored by the setter) and their serialization.

macro_rules! keywords {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal),+ $(,)? } default $default:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }
    };
}

keywords! {
    /// `globalCompositeOperation`: Porter-Duff operators and blend modes.
    CompositeOp {
        SourceOver = "source-over", SourceIn = "source-in", SourceOut = "source-out",
        SourceAtop = "source-atop", DestinationOver = "destination-over",
        DestinationIn = "destination-in", DestinationOut = "destination-out",
        DestinationAtop = "destination-atop", Lighter = "lighter", Copy = "copy", Xor = "xor",
        Multiply = "multiply", Screen = "screen", Overlay = "overlay", Darken = "darken",
        Lighten = "lighten", ColorDodge = "color-dodge", ColorBurn = "color-burn",
        HardLight = "hard-light", SoftLight = "soft-light", Difference = "difference",
        Exclusion = "exclusion", Hue = "hue", Saturation = "saturation", Color = "color",
        Luminosity = "luminosity", Clear = "clear",
    } default SourceOver
}

keywords! { LineCap { Butt = "butt", Round = "round", Square = "square" } default Butt }
keywords! { LineJoin { Round = "round", Bevel = "bevel", Miter = "miter" } default Miter }
keywords! {
    TextAlign { Start = "start", End = "end", Left = "left", Right = "right", Center = "center" }
    default Start
}
keywords! {
    TextBaseline {
        Top = "top", Hanging = "hanging", Middle = "middle", Alphabetic = "alphabetic",
        Ideographic = "ideographic", Bottom = "bottom",
    } default Alphabetic
}
keywords! { Direction { Ltr = "ltr", Rtl = "rtl", Inherit = "inherit" } default Inherit }
keywords! { FontKerning { Auto = "auto", Normal = "normal", None = "none" } default Auto }
keywords! {
    FontStretch {
        UltraCondensed = "ultra-condensed", ExtraCondensed = "extra-condensed",
        Condensed = "condensed", SemiCondensed = "semi-condensed", Normal = "normal",
        SemiExpanded = "semi-expanded", Expanded = "expanded", ExtraExpanded = "extra-expanded",
        UltraExpanded = "ultra-expanded",
    } default Normal
}
keywords! {
    FontVariantCaps {
        Normal = "normal", SmallCaps = "small-caps", AllSmallCaps = "all-small-caps",
        PetiteCaps = "petite-caps", AllPetiteCaps = "all-petite-caps", Unicase = "unicase",
        TitlingCaps = "titling-caps",
    } default Normal
}
keywords! {
    TextRendering {
        Auto = "auto", OptimizeSpeed = "optimizeSpeed", OptimizeLegibility = "optimizeLegibility",
        GeometricPrecision = "geometricPrecision",
    } default Auto
}
keywords! { SmoothingQuality { Low = "low", Medium = "medium", High = "high" } default Low }
keywords! { FillRule { NonZero = "nonzero", EvenOdd = "evenodd" } default NonZero }

impl CompositeOp {
    pub fn blend_mode(self) -> peniko::BlendMode {
        use peniko::{BlendMode, Compose as C, Mix as M};
        let compose = |c| BlendMode::new(M::Normal, c);
        let mix = |m| BlendMode::new(m, C::SrcOver);
        match self {
            Self::SourceOver => compose(C::SrcOver),
            Self::SourceIn => compose(C::SrcIn),
            Self::SourceOut => compose(C::SrcOut),
            Self::SourceAtop => compose(C::SrcAtop),
            Self::DestinationOver => compose(C::DestOver),
            Self::DestinationIn => compose(C::DestIn),
            Self::DestinationOut => compose(C::DestOut),
            Self::DestinationAtop => compose(C::DestAtop),
            Self::Lighter => compose(C::Plus),
            Self::Copy => compose(C::Copy),
            Self::Xor => compose(C::Xor),
            Self::Multiply => mix(M::Multiply),
            Self::Screen => mix(M::Screen),
            Self::Overlay => mix(M::Overlay),
            Self::Darken => mix(M::Darken),
            Self::Lighten => mix(M::Lighten),
            Self::ColorDodge => mix(M::ColorDodge),
            Self::ColorBurn => mix(M::ColorBurn),
            Self::HardLight => mix(M::HardLight),
            Self::SoftLight => mix(M::SoftLight),
            Self::Difference => mix(M::Difference),
            Self::Exclusion => mix(M::Exclusion),
            Self::Hue => mix(M::Hue),
            Self::Saturation => mix(M::Saturation),
            Self::Color => mix(M::Color),
            Self::Luminosity => mix(M::Luminosity),
            Self::Clear => compose(C::Clear),
        }
    }

    /// Whether the operator changes pixels outside the source shape (inside
    /// the clip): the shape is drawn as a layer covering the clip.
    pub fn is_unbounded(self) -> bool {
        matches!(
            self,
            Self::SourceIn
                | Self::SourceOut
                | Self::DestinationIn
                | Self::DestinationAtop
                | Self::Copy
                | Self::Clear
        )
    }
}

impl FontStretch {
    /// The `font-stretch` percentage as a ratio.
    pub fn ratio(self) -> f32 {
        match self {
            Self::UltraCondensed => 0.5,
            Self::ExtraCondensed => 0.625,
            Self::Condensed => 0.75,
            Self::SemiCondensed => 0.875,
            Self::Normal => 1.0,
            Self::SemiExpanded => 1.125,
            Self::Expanded => 1.25,
            Self::ExtraExpanded => 1.5,
            Self::UltraExpanded => 2.0,
        }
    }
}

impl FillRule {
    pub fn peniko(self) -> peniko::Fill {
        match self {
            Self::NonZero => peniko::Fill::NonZero,
            Self::EvenOdd => peniko::Fill::EvenOdd,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_parse_exactly_and_round_trip() {
        assert_eq!(CompositeOp::parse("xor"), Some(CompositeOp::Xor));
        assert_eq!(CompositeOp::parse("XOR"), None);
        assert_eq!(CompositeOp::parse("clear"), Some(CompositeOp::Clear));
        assert_eq!(CompositeOp::parse("darker"), None);
        assert_eq!(LineJoin::default().name(), "miter");
        assert_eq!(
            TextRendering::parse("optimizeSpeed").map(TextRendering::name),
            Some("optimizeSpeed")
        );
        assert_eq!(TextRendering::parse("optimizespeed"), None);
        assert!(CompositeOp::Copy.is_unbounded() && !CompositeOp::Xor.is_unbounded());
    }
}
