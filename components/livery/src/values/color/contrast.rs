use cssparser::{ParseError as CssParseError, Parser};

use super::Color;

type Failure = CssParseError<()>;

pub fn parse_contrast_color<'i>(input: &mut Parser<'i>) -> Result<Color, Failure> {
    let origin = super::parse::parse_from(input)?;
    contrast_color(origin).ok_or_else(|| cssparser::ParseError::custom(()))
}

fn contrast_color(origin: Color) -> Option<Color> {
    let (red, green, blue, alpha) = origin.to_srgb()?;
    let alpha = alpha.clamp(0.0, 1.0);
    let composite = |channel: f32| channel.clamp(0.0, 1.0) * alpha + 1.0 - alpha;
    let luminance = 0.2126 * linearize(composite(red))
        + 0.7152 * linearize(composite(green))
        + 0.0722 * linearize(composite(blue));
    let black_contrast = (luminance + 0.05) / 0.05;
    let white_contrast = 1.05 / (luminance + 0.05);
    if black_contrast > white_contrast {
        Some(Color::srgb8(0, 0, 0, 1.0))
    } else {
        Some(Color::srgb8(255, 255, 255, 1.0))
    }
}

fn linearize(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}
