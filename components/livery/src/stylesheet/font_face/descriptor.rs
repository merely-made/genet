use std::ops::RangeInclusive;

use cssparser::{ParseError, Parser, ToCss, UnicodeRange, serialize_string};

use super::FaceStyle;
use crate::values::{FontStyle, FontWeight, FontWidth, Numeric, NumericKind};

pub(super) type Accepted<T> = Option<(T, String)>;

const WEIGHTS: RangeInclusive<f32> = 1.0..=1000.0;
const NON_NEGATIVE: RangeInclusive<f32> = 0.0..=f32::MAX;
const ANGLES: RangeInclusive<f32> = -90.0..=90.0;

pub(super) fn whole<T>(
    value: &str,
    read: impl FnOnce(&mut Parser<'_>) -> Accepted<T>,
) -> Accepted<T> {
    let mut parser = Parser::new(value);
    let accepted = read(&mut parser)?;
    parser.is_exhausted().then_some(accepted)
}

pub(super) fn weight(parser: &mut Parser<'_>) -> Accepted<Option<[f32; 2]>> {
    if keyword(parser, "auto") {
        return Some((None, "auto".to_owned()));
    }
    let (ends, text) = span(parser, |parser| match FontWeight::read(parser)? {
        FontWeight::Bolder | FontWeight::Lighter => None,
        FontWeight::Number(weight) => Some((weight.value(), weight.to_string())),
        keyword => Some((keyword.value(0.0), keyword.to_string())),
    })?;
    let usable = ends.iter().all(|weight| WEIGHTS.contains(weight));
    Some((usable.then(|| ordered(ends)), text))
}

pub(super) fn width(parser: &mut Parser<'_>) -> Accepted<Option<[f32; 2]>> {
    if keyword(parser, "auto") {
        return Some((None, "auto".to_owned()));
    }
    let (ends, text) = span(parser, |parser| match FontWidth::read(parser)? {
        FontWidth::Percentage(width) => Some((width.value(), width.to_string())),
        keyword => Some((keyword.fraction(), keyword.to_string())),
    })?;
    Some((clamped(ends, &NON_NEGATIVE), text))
}

pub(super) fn style(parser: &mut Parser<'_>) -> Accepted<Option<FaceStyle>> {
    let name = parser.expect_ident().ok()?.to_ascii_lowercase();
    let value = match name.as_str() {
        "auto" => None,
        "normal" => Some(FaceStyle::UPRIGHT),
        "italic" => Some(FaceStyle::Italic),
        "oblique" if parser.is_exhausted() => {
            Some(FaceStyle::Oblique([FontStyle::DEFAULT_ANGLE; 2]))
        },
        "oblique" => {
            let (angles, text) = span(parser, |parser| {
                let angle = Numeric::read(parser, NumericKind::Angle, &ANGLES)?;
                Some((angle.value(), angle.to_string()))
            })?;
            let text = if angles == [0.0; 2] && !text.contains('(') {
                "normal".to_owned()
            } else {
                format!("oblique {text}")
            };
            return Some((clamped(angles, &ANGLES).map(FaceStyle::Oblique), text));
        },
        _ => return None,
    };
    Some((value, name))
}

pub(super) fn coverage(parser: &mut Parser<'_>) -> Accepted<Option<Box<[[u32; 2]]>>> {
    let ranges = parser
        .parse_comma_separated(|parser| Ok::<_, ParseError<()>>(UnicodeRange::parse(parser)?))
        .ok()?;
    let text = ranges
        .iter()
        .map(ToCss::to_css_string)
        .collect::<Vec<_>>()
        .join(", ");
    let ranges = ranges
        .iter()
        .map(|range| [range.start, range.end])
        .collect();
    Some((Some(ranges), text))
}

pub(super) fn metric(parser: &mut Parser<'_>) -> Accepted<Option<f32>> {
    if keyword(parser, "normal") {
        return Some((None, "normal".to_owned()));
    }
    let metric = Numeric::read(parser, NumericKind::Percentage, &NON_NEGATIVE)?;
    Some((finite(metric), metric.to_string()))
}

pub(super) fn size_adjust(parser: &mut Parser<'_>) -> Accepted<f32> {
    let size = Numeric::read(parser, NumericKind::Percentage, &NON_NEGATIVE)?;
    Some((finite(size).unwrap_or(1.0), size.to_string()))
}

pub(super) fn named_instance(parser: &mut Parser<'_>) -> Accepted<Option<Box<str>>> {
    if keyword(parser, "auto") {
        return Some((None, "auto".to_owned()));
    }
    let name = parser.expect_string().ok()?;
    let mut text = String::new();
    serialize_string(name, &mut text).ok()?;
    Some((Some((&**name).into()), text))
}

fn keyword(parser: &mut Parser<'_>, name: &str) -> bool {
    parser
        .try_parse(|parser| parser.expect_ident_matching(name))
        .is_ok()
}

fn finite(percentage: Numeric) -> Option<f32> {
    let value = percentage.value();
    value.is_finite().then(|| value.max(0.0))
}

fn span(
    parser: &mut Parser<'_>,
    mut read: impl FnMut(&mut Parser<'_>) -> Option<(f32, String)>,
) -> Option<([f32; 2], String)> {
    let (first, first_text) = read(parser)?;
    if parser.is_exhausted() {
        return Some(([first; 2], first_text));
    }
    let (second, second_text) = read(parser)?;
    let text = if first_text == second_text {
        first_text
    } else {
        format!("{first_text} {second_text}")
    };
    Some(([first, second], text))
}

fn clamped(ends: [f32; 2], allowed: &RangeInclusive<f32>) -> Option<[f32; 2]> {
    ends.iter()
        .all(|end| end.is_finite())
        .then(|| ordered(ends.map(|end| end.clamp(*allowed.start(), *allowed.end()))))
}

fn ordered([first, second]: [f32; 2]) -> [f32; 2] {
    [first.min(second), first.max(second)]
}
