use cssparser::color::{parse_hash_color, parse_named_color};
use cssparser::{BasicParseErrorKind, ParseError as CssParseError, Parser, Token};

use super::Color;
use super::relative::{self, Bindings};
use super::space::{ColorSpace, Components, normalize_hue};
use crate::values::ParseError;

type Failure = CssParseError<()>;

fn fail() -> Failure {
    cssparser::ParseError::custom(())
}

#[derive(Clone, Copy, PartialEq)]
enum Channel {
    Rgb8,
    Unit,
    Hue,
    Percent100,
    LabLightness,
    OklabLightness,
    LabAxis,
    OklabAxis,
}

impl Channel {
    fn percentage_basis(self) -> f32 {
        match self {
            Self::Rgb8 => 255.0,
            Self::Unit => 1.0,
            Self::Hue => 1.0,
            Self::Percent100 | Self::LabLightness => 100.0,
            Self::OklabLightness => 1.0,
            Self::LabAxis => 125.0,
            Self::OklabAxis => 0.4,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Written {
    Number,
    Percentage,
    Other,
}

fn parse_channel<'i>(
    input: &mut Parser<'i>,
    channel: Channel,
    bindings: Option<&Bindings>,
) -> Result<(Option<f32>, Written), Failure> {
    let start = input.state();
    if let Ok(ident) = input.expect_ident_cloned() {
        if ident.eq_ignore_ascii_case("none") {
            return Ok((None, Written::Other));
        }
        if let Some(bindings) = bindings
            && let Some(value) = relative::lookup(bindings, &ident)
        {
            return Ok((Some(value), Written::Other));
        }
    }
    input.reset(&start);

    if channel == Channel::Hue {
        return parse_hue(input, bindings).map(|hue| (Some(hue), Written::Number));
    }

    let (value, written) = match input.next()?.clone() {
        Token::Number { value, .. } => (value, Written::Number),
        Token::Percentage { unit_value, .. } => {
            (unit_value * channel.percentage_basis(), Written::Percentage)
        },
        Token::Function(name) => {
            input.reset(&start);
            (
                parse_math_number(input, &name, channel, bindings)?,
                Written::Other,
            )
        },
        _ => return Err(cssparser::ParseError::custom(())),
    };
    if !value.is_finite() {
        return Err(fail());
    }
    Ok((Some(value), written))
}

fn parse_hue<'i>(
    input: &mut Parser<'i>,
    bindings: Option<&Bindings>,
) -> Result<f32, Failure> {
    let start = input.state();
    let degrees = match input.next()?.clone() {
        Token::Number { value, .. } => value,
        Token::Dimension { value, unit, .. } => match () {
            _ if unit.eq_ignore_ascii_case("deg") => value,
            _ if unit.eq_ignore_ascii_case("grad") => value * 360.0 / 400.0,
            _ if unit.eq_ignore_ascii_case("rad") => value.to_degrees(),
            _ if unit.eq_ignore_ascii_case("turn") => value * 360.0,
            _ => return Err(cssparser::ParseError::custom(())),
        },
        Token::Function(name) => {
            input.reset(&start);
            parse_math_number(input, &name, Channel::Hue, bindings)?
        },
        _ => return Err(cssparser::ParseError::custom(())),
    };
    if !degrees.is_finite() {
        return Err(fail());
    }
    Ok(degrees)
}

fn parse_math_number<'i>(
    input: &mut Parser<'i>,
    name: &str,
    channel: Channel,
    bindings: Option<&Bindings>,
) -> Result<f32, Failure> {
    if !is_math_function(name) {
        return Err(fail());
    }
    let start_position = input.position();
    input.next()?;
    input.parse_nested_block(|inner| {
        while inner.next().is_ok() {}
        Ok::<(), Failure>(())
    })?;
    let source = input.slice_from(start_position);
    let substituted;
    let source = match bindings {
        Some(bindings) => {
            substituted = relative::substitute(source, bindings);
            substituted.as_str()
        },
        None => source,
    };
    if channel == Channel::Hue {
        return crate::values::calc::parse_angle(source)
            .map(f32::to_degrees)
            .or_else(|_| crate::values::calc::parse_number(source))
            .map_err(|_| fail());
    }
    crate::values::calc::parse_number(source)
        .or_else(|_| crate::values::calc::parse_percentage(source, channel.percentage_basis()))
        .map_err(|_| fail())
}

pub(super) fn is_math_function(name: &str) -> bool {
    const MATH: &[&str] = &[
        "calc", "min", "max", "clamp", "round", "mod", "rem", "sin", "cos", "tan", "asin", "acos",
        "atan", "atan2", "pow", "sqrt", "hypot", "log", "exp", "abs", "sign",
    ];
    MATH.iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

pub(super) fn parse_alpha<'i>(
    input: &mut Parser<'i>,
    bindings: Option<&Bindings>,
) -> Result<Option<f32>, Failure> {
    let start = input.state();
    if let Ok(ident) = input.expect_ident_cloned() {
        if ident.eq_ignore_ascii_case("none") {
            return Ok(None);
        }
        if let Some(bindings) = bindings
            && let Some(value) = relative::lookup(bindings, &ident)
        {
            return Ok(Some(value.clamp(0.0, 1.0)));
        }
    }
    input.reset(&start);
    let value = match input.next()?.clone() {
        Token::Number { value, .. } => value,
        Token::Percentage { unit_value, .. } => unit_value,
        Token::Function(name) => {
            input.reset(&start);
            parse_math_number(input, &name, Channel::Unit, bindings)?
        },
        _ => return Err(cssparser::ParseError::custom(())),
    };
    if !value.is_finite() {
        return Err(fail());
    }
    Ok(Some(value.clamp(0.0, 1.0)))
}

struct Parsed {
    components: Components,
    alpha: Option<f32>,
    legacy: bool,
}

fn parse_components<'i>(
    input: &mut Parser<'i>,
    channels: [Channel; 3],
    bindings: Option<&Bindings>,
) -> Result<Parsed, Failure> {
    let (first, first_written) = parse_channel(input, channels[0], bindings)?;
    let legacy = bindings.is_none() && input.try_parse(|i| i.expect_comma()).is_ok();

    let (second, second_written) = parse_channel(input, channels[1], bindings)?;
    if legacy {
        input.expect_comma()?;
    }
    let (third, third_written) = parse_channel(input, channels[2], bindings)?;

    if legacy {
        let uniform = match channels[0] {
            Channel::Hue => {
                first_written == Written::Number
                    && second_written == Written::Percentage
                    && third_written == Written::Percentage
            },
            _ => {
                matches!(first_written, Written::Number | Written::Percentage)
                    && first_written == second_written
                    && second_written == third_written
            },
        };
        if !uniform {
            return Err(fail());
        }
    }

    let alpha = if legacy {
        if input.try_parse(|i| i.expect_comma()).is_ok() {
            parse_alpha(input, bindings)?
        } else {
            Some(1.0)
        }
    } else if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_alpha(input, bindings)?
    } else if let Some(bindings) = bindings {
        Some(relative::lookup(bindings, "alpha").unwrap_or(1.0))
    } else {
        Some(1.0)
    };

    if legacy && (first.is_none() || second.is_none() || third.is_none() || alpha.is_none()) {
        return Err(fail());
    }

    Ok(Parsed {
        components: Components(
            first.unwrap_or(f32::NAN),
            second.unwrap_or(f32::NAN),
            third.unwrap_or(f32::NAN),
        ),
        alpha,
        legacy,
    })
}

fn parse_color_function<'i>(input: &mut Parser<'i>, name: &str) -> Result<Color, Failure> {
    if name.eq_ignore_ascii_case("color-mix") {
        return super::mix::parse_color_mix(input);
    }
    if name.eq_ignore_ascii_case("alpha") {
        return super::alpha::parse_alpha(input);
    }
    if name.eq_ignore_ascii_case("contrast-color") {
        return super::contrast::parse_contrast_color(input);
    }
    if name.eq_ignore_ascii_case("color-layers") {
        return super::layers::parse_color_layers(input);
    }
    if name.eq_ignore_ascii_case("color") {
        return parse_predefined(input);
    }

    let (space, channels) = match () {
        _ if name.eq_ignore_ascii_case("rgb") || name.eq_ignore_ascii_case("rgba") => {
            (ColorSpace::Srgb, [Channel::Rgb8; 3])
        },
        _ if name.eq_ignore_ascii_case("hsl") || name.eq_ignore_ascii_case("hsla") => (
            ColorSpace::Hsl,
            [Channel::Hue, Channel::Percent100, Channel::Percent100],
        ),
        _ if name.eq_ignore_ascii_case("hwb") => (
            ColorSpace::Hwb,
            [Channel::Hue, Channel::Percent100, Channel::Percent100],
        ),
        _ if name.eq_ignore_ascii_case("lab") => (
            ColorSpace::Lab,
            [Channel::LabLightness, Channel::LabAxis, Channel::LabAxis],
        ),
        _ if name.eq_ignore_ascii_case("lch") => (
            ColorSpace::Lch,
            [Channel::LabLightness, Channel::LabAxis, Channel::Hue],
        ),
        _ if name.eq_ignore_ascii_case("oklab") => (
            ColorSpace::Oklab,
            [
                Channel::OklabLightness,
                Channel::OklabAxis,
                Channel::OklabAxis,
            ],
        ),
        _ if name.eq_ignore_ascii_case("oklch") => (
            ColorSpace::Oklch,
            [Channel::OklabLightness, Channel::OklabAxis, Channel::Hue],
        ),
        _ => return Err(fail()),
    };

    let bindings = parse_origin(input, space, false)?;
    let relative = bindings.is_some();
    let parsed = parse_components(input, channels, bindings.as_ref())?;
    Ok(finish(space, parsed, relative))
}

fn parse_origin<'i>(
    input: &mut Parser<'i>,
    space: ColorSpace,
    predefined: bool,
) -> Result<Option<Bindings>, Failure> {
    let found = input.try_parse(|i| i.expect_ident_matching("from")).is_ok();
    if !found {
        return Ok(None);
    }
    let origin = parse_from(input)?;
    relative::bind(origin, space, predefined)
        .map(Some)
        .ok_or_else(|| fail())
}

fn parse_predefined<'i>(input: &mut Parser<'i>) -> Result<Color, Failure> {
    let relative_origin = if input.try_parse(|i| i.expect_ident_matching("from")).is_ok() {
        Some(parse_from(input)?)
    } else {
        None
    };

    let ident = input.expect_ident_cloned()?;
    let space =
        ColorSpace::from_predefined_name(&ident).ok_or_else(|| cssparser::ParseError::custom(()))?;

    let bindings = match relative_origin {
        Some(origin) => Some(relative::bind(origin, space, true).ok_or_else(|| fail())?),
        None => None,
    };
    let parsed = parse_components(input, [Channel::Unit; 3], bindings.as_ref())?;
    if parsed.legacy {
        return Err(fail());
    }
    Ok(Color::Absolute {
        space,
        components: parsed.components,
        alpha: parsed.alpha.unwrap_or(f32::NAN),
        legacy: false,
    })
}

fn finish(mut space: ColorSpace, parsed: Parsed, relative: bool) -> Color {
    let Parsed {
        mut components,
        alpha,
        legacy: _,
    } = parsed;

    match space {
        ColorSpace::Srgb => {
            components = components.map(|v| {
                if v.is_nan() {
                    v
                } else {
                    (v / 255.0).clamp(0.0, 1.0)
                }
            });
        },
        ColorSpace::Hsl | ColorSpace::Hwb => {
            components = Components(
                if components.0.is_nan() {
                    f32::NAN
                } else {
                    normalize_hue(components.0)
                },
                clamp_non_negative(components.1),
                clamp_non_negative(components.2),
            );
        },
        ColorSpace::Lab | ColorSpace::Lch => {
            components.0 = clamp_range(components.0, 0.0, 100.0);
            if space == ColorSpace::Lch {
                components.1 = clamp_non_negative_unbounded(components.1);
                components.2 = if components.2.is_nan() {
                    f32::NAN
                } else {
                    normalize_hue(components.2)
                };
            }
        },
        ColorSpace::Oklab | ColorSpace::Oklch => {
            components.0 = clamp_range(components.0, 0.0, 1.0);
            if space == ColorSpace::Oklch {
                components.1 = clamp_non_negative_unbounded(components.1);
                components.2 = if components.2.is_nan() {
                    f32::NAN
                } else {
                    normalize_hue(components.2)
                };
            }
        },
        _ => {},
    }

    if relative
        && matches!(space, ColorSpace::Hsl | ColorSpace::Hwb)
        && !components.0.is_nan()
        && !components.1.is_nan()
        && !components.2.is_nan()
        && alpha.is_some()
    {
        components = space.convert(ColorSpace::Srgb, components);
        space = ColorSpace::Srgb;
    }
    let legacy = !relative && matches!(space, ColorSpace::Srgb | ColorSpace::Hsl | ColorSpace::Hwb);
    let alpha = alpha.unwrap_or(f32::NAN);
    Color::Absolute {
        space,
        components,
        alpha,
        legacy,
    }
}

fn clamp_range(value: f32, min: f32, max: f32) -> f32 {
    if value.is_nan() {
        value
    } else {
        value.clamp(min, max)
    }
}

fn clamp_non_negative(value: f32) -> f32 {
    if value.is_nan() {
        value
    } else {
        value.clamp(0.0, 100.0)
    }
}

fn clamp_non_negative_unbounded(value: f32) -> f32 {
    if value.is_nan() {
        value
    } else {
        value.max(0.0)
    }
}

pub fn parse(source: &str) -> Result<Color, ParseError> {
    let mut input = Parser::new(source);
    let color = parse_from(&mut input).map_err(|_| ParseError::expected("a color"))?;
    input
        .expect_exhausted()
        .map_err(|_| ParseError::expected("a color"))?;
    Ok(color)
}

pub fn parse_from<'i>(input: &mut Parser<'i>) -> Result<Color, Failure> {
    match input.next()?.clone() {
        Token::Hash(value) | Token::IDHash(value) => {
            parse_hash(&value).ok_or_else(|| cssparser::ParseError::custom(()))
        },
        Token::Ident(name) => parse_keyword(&name).ok_or_else(|| cssparser::ParseError::custom(())),
        Token::Function(name) => input.parse_nested_block(|inner| {
            let color = parse_color_function(inner, &name)?;
            inner.expect_exhausted().map_err(|error| match error.kind {
                BasicParseErrorKind::UnexpectedToken => fail(),
                _ => fail(),
            })?;
            Ok(color)
        }),
        _ => Err(cssparser::ParseError::custom(())),
    }
}

fn parse_hash(value: &str) -> Option<Color> {
    let (red, green, blue, alpha) = parse_hash_color(value.as_bytes()).ok()?;
    Some(Color::srgb8(red, green, blue, alpha))
}

fn parse_keyword(name: &str) -> Option<Color> {
    if name.eq_ignore_ascii_case("transparent") {
        return Some(Color::TRANSPARENT);
    }
    if name.eq_ignore_ascii_case("currentcolor") {
        return Some(Color::CurrentColor);
    }
    if let Some(system) = super::SystemColor::from_css_name(name) {
        return Some(Color::System(system));
    }
    let (red, green, blue) = parse_named_color(name).ok()?;
    Some(Color::srgb8(red, green, blue, 1.0))
}
