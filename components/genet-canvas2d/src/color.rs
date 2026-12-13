// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Canvas colours: CSS parsing through Livery, straight alpha, and the
//! canvas serialization (`#rrggbb` when opaque, `rgba(...)` otherwise).

use livery::media::{ColorScheme, SystemPalette};
use livery::values::Color;

/// Straight-alpha sRGB, every channel in 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0, 1.0);
    pub const TRANSPARENT: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Parse a CSS colour; `currentcolor` takes `current`. `None` for
    /// anything that is not a colour, which canvas setters ignore.
    pub fn parse(source: &str, current: Self) -> Option<Self> {
        let color: Color = source.parse().ok()?;
        let color = match color {
            Color::CurrentColor => return Some(current),
            // Detached and worker canvases have no document palette.
            Color::System(name) => SystemPalette::default().get(ColorScheme::Light, name),
            other => other,
        };
        let (r, g, b, a) = color.to_srgb()?;
        let clamp = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        Some(Self::new(clamp(r), clamp(g), clamp(b), clamp(a)))
    }

    pub fn is_opaque(self) -> bool {
        self.a >= 1.0
    }

    pub fn is_transparent(self) -> bool {
        self.a <= 0.0
    }

    pub fn to8(self) -> [u8; 4] {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [q(self.r), q(self.g), q(self.b), q(self.a)]
    }

    pub fn to_peniko(self) -> peniko::Color {
        peniko::Color::new([self.r, self.g, self.b, self.a])
    }

    /// This colour with its alpha multiplied by `alpha`.
    pub fn with_alpha_scaled(self, alpha: f32) -> Self {
        Self {
            a: self.a * alpha,
            ..self
        }
    }

    /// The canvas serialization of a colour.
    pub fn serialize(self) -> String {
        let [r, g, b, a] = self.to8();
        if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("rgba({r}, {g}, {b}, {})", serialize_alpha(a))
        }
    }
}

/// CSSOM's alpha rule: two decimals if they round-trip the 8-bit value,
/// otherwise three, without trailing zeros.
fn serialize_alpha(a: u8) -> String {
    let two = (f64::from(a) / 255.0 * 100.0).round() / 100.0;
    let value = if (two * 255.0).round() as u8 == a {
        two
    } else {
        (f64::from(a) / 255.0 * 1000.0).round() / 1000.0
    };
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(source: &str) -> Option<String> {
        Rgba::parse(source, Rgba::BLACK).map(Rgba::serialize)
    }

    #[test]
    fn colours_serialize_as_canvas_requires() {
        assert_eq!(round_trip("red").as_deref(), Some("#ff0000"));
        assert_eq!(round_trip("#0F0").as_deref(), Some("#00ff00"));
        assert_eq!(
            round_trip("rgba(255, 0, 0, 0.5)").as_deref(),
            Some("rgba(255, 0, 0, 0.5)")
        );
        assert_eq!(
            round_trip("transparent").as_deref(),
            Some("rgba(0, 0, 0, 0)")
        );
        assert_eq!(
            round_trip("hsla(120, 100%, 50%, 0.25)").as_deref(),
            Some("rgba(0, 255, 0, 0.25)")
        );
        assert_eq!(
            round_trip("rgba(0,0,0,0.123)").as_deref(),
            Some("rgba(0, 0, 0, 0.12)")
        );
        assert_eq!(round_trip("not a colour"), None);
        assert_eq!(
            Rgba::parse("currentcolor", Rgba::new(0.0, 0.0, 1.0, 1.0))
                .map(Rgba::serialize)
                .as_deref(),
            Some("#0000ff")
        );
    }
}
