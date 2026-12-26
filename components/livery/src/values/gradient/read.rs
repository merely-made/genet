use std::ops::{Range, RangeInclusive};

use cssparser::{Parser, Token};

use super::*;
use crate::values::calc::angle_degrees;
use crate::values::read::{attempt, component, named, take, value};
use crate::values::{NumericKind, read};

pub(super) const ANY: RangeInclusive<f32> = f32::NEG_INFINITY..=f32::INFINITY;

const REACHES: [(&str, RingReach); 4] = [
    ("closest-side", RingReach::ClosestSide),
    ("farthest-side", RingReach::FarthestSide),
    ("closest-corner", RingReach::ClosestCorner),
    ("farthest-corner", RingReach::FarthestCorner),
];

impl RingReach {
    pub(super) fn name(self) -> &'static str {
        REACHES[self as usize].0
    }
}

type ReadPosition = fn(&mut Parser<'_>) -> Option<StopPosition>;

impl<C: GradientColor> Gradient<C> {
    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let name = parser.expect_function().ok()?.to_ascii_lowercase();
        let plain = name.strip_prefix("repeating-");
        let repeating = plain.is_some();
        let (shape, position): (fn(&mut Parser<'_>) -> Option<GradientShape>, ReadPosition) =
            match plain.unwrap_or(&name) {
                "linear-gradient" => (read_line, read_length_stop),
                "radial-gradient" => (read_ring, read_length_stop),
                "conic-gradient" => (read_turn, read_angle_stop),
                _ => return None,
            };
        let assumed = match plain.unwrap_or(&name) {
            "linear-gradient" => GradientShape::Line(LineDirection::Toward { x: 0, y: 1 }),
            "radial-gradient" => GradientShape::Ring {
                ending: RingEnding::Reach {
                    circle: false,
                    reach: RingReach::FarthestCorner,
                },
                center: EdgePosition::CENTER,
            },
            _ => GradientShape::Turn {
                from: Numeric::degrees(0.0),
                center: EdgePosition::CENTER,
            },
        };
        parser
            .parse_nested_block(|block| {
                let mut read = || {
                    let (said, interpolation) = read_prelude(block, shape)?;
                    let stops = read_stops(block, position)?;
                    let interpolation = interpolation
                        .filter(|method| *method != ColorInterpolation::assumed(&stops));
                    Some(Self {
                        shape: said.unwrap_or(assumed),
                        repeating,
                        interpolation,
                        stops,
                    })
                };
                read().ok_or_else(|| cssparser::ParseError::<()>::custom(()))
            })
            .ok()
    }
}

fn read_prelude<S>(
    parser: &mut Parser<'_>,
    shape: fn(&mut Parser<'_>) -> Option<S>,
) -> Option<(Option<S>, Option<ColorInterpolation>)> {
    let (mut said, mut method) = (None, None);
    while take(&mut method, parser, ColorInterpolation::read) || take(&mut said, parser, shape) {}
    if said.is_some() || method.is_some() {
        parser.expect_comma().ok()?;
    }
    Some((said, method))
}

impl ColorInterpolation {
    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        parser.expect_ident_matching("in").ok()?;
        let space = ColorSpace::from_interpolation_name(parser.expect_ident().ok()?)?;
        let hue = space
            .hue_index()
            .and_then(|_| {
                attempt(parser, |parser| {
                    let hue = HueInterpolation::from_name(parser.expect_ident().ok()?)?;
                    parser.expect_ident_matching("hue").ok()?;
                    Some(hue)
                })
            })
            .unwrap_or(HueInterpolation::Shorter);
        Some(Self { space, hue })
    }
}

fn read_angle_or_zero(parser: &mut Parser<'_>) -> Option<Numeric> {
    attempt(parser, |parser| {
        Numeric::read(parser, NumericKind::Angle, &ANY)
    })
    .or_else(|| (parser.expect_number().ok()? == 0.0).then_some(Numeric::degrees(0.0)))
}

fn read_line(parser: &mut Parser<'_>) -> Option<GradientShape> {
    if let Some(angle) = attempt(parser, read_angle_or_zero) {
        return Some(GradientShape::Line(LineDirection::Angle(angle)));
    }
    parser.expect_ident_matching("to").ok()?;
    let (mut x, mut y) = (None, None);
    let across = |parser: &mut Parser<'_>| named(parser, &[("left", -1), ("right", 1)]);
    let along = |parser: &mut Parser<'_>| named(parser, &[("top", -1), ("bottom", 1)]);
    while take(&mut x, parser, across) || take(&mut y, parser, along) {}
    (x.is_some() || y.is_some()).then(|| {
        GradientShape::Line(LineDirection::Toward {
            x: x.unwrap_or(0),
            y: y.unwrap_or(0),
        })
    })
}

fn read_center(parser: &mut Parser<'_>) -> Option<EdgePosition> {
    parser.expect_ident_matching("at").ok()?;
    EdgePosition::read(parser)
}

enum RingSize {
    Reach(RingReach),
    One(LengthPercentage),
    Two(LengthPercentage, LengthPercentage),
}

fn read_ring_size(parser: &mut Parser<'_>) -> Option<RingSize> {
    if let Some(reach) = named(parser, &REACHES) {
        return Some(RingSize::Reach(reach));
    }
    let radius = |parser: &mut Parser<'_>| {
        value::<LengthPercentage>(parser).filter(|radius| !radius.is_negative())
    };
    let first = radius(parser)?;
    Some(match attempt(parser, radius) {
        Some(second) => RingSize::Two(first, second),
        None => RingSize::One(first),
    })
}

fn read_ring(parser: &mut Parser<'_>) -> Option<GradientShape> {
    let (mut circle, mut size) = (None, None);
    let kind = |parser: &mut Parser<'_>| named(parser, &[("circle", true), ("ellipse", false)]);
    while take(&mut circle, parser, kind) || take(&mut size, parser, read_ring_size) {}
    let center = attempt(parser, read_center);
    if circle.is_none() && size.is_none() && center.is_none() {
        return None;
    }
    let ending = match (size, circle) {
        (Some(RingSize::One(radius)), Some(true) | None) if !radius.has_percentage() => {
            RingEnding::Circle(radius)
        },
        (Some(RingSize::Two(x, y)), Some(false) | None) => RingEnding::Ellipse(x, y),
        (Some(RingSize::One(_) | RingSize::Two(..)), _) => return None,
        (Some(RingSize::Reach(reach)), circle) => RingEnding::Reach {
            circle: circle.unwrap_or(false),
            reach,
        },
        (None, circle) => RingEnding::Reach {
            circle: circle.unwrap_or(false),
            reach: RingReach::FarthestCorner,
        },
    };
    Some(GradientShape::Ring {
        ending,
        center: center.unwrap_or(EdgePosition::CENTER),
    })
}

fn read_turn(parser: &mut Parser<'_>) -> Option<GradientShape> {
    let from = attempt(parser, |parser| {
        parser.expect_ident_matching("from").ok()?;
        read_angle_or_zero(parser)
    });
    let center = attempt(parser, read_center);
    (from.is_some() || center.is_some()).then(|| GradientShape::Turn {
        from: from.unwrap_or(Numeric::degrees(0.0)),
        center: center.unwrap_or(EdgePosition::CENTER),
    })
}

fn read_stops<C: GradientColor>(
    parser: &mut Parser<'_>,
    position: ReadPosition,
) -> Option<Arc<[GradientStop<C>]>> {
    let mut stops = Vec::new();
    loop {
        let stop = read_stop(parser, position)?;
        let hint = matches!(stop, GradientStop::Hint(_));
        if hint && !matches!(stops.last(), Some(GradientStop::Color { .. })) {
            return None;
        }
        stops.push(stop);
        if parser.is_exhausted() {
            return (!hint).then(|| stops.into());
        }
        parser.expect_comma().ok()?;
    }
}

fn read_stop<C: GradientColor>(
    parser: &mut Parser<'_>,
    position: ReadPosition,
) -> Option<GradientStop<C>> {
    let Some(color) = value::<C>(parser) else {
        return position(parser).map(GradientStop::Hint);
    };
    let first = attempt(parser, position);
    let second = first.and_then(|_| attempt(parser, position));
    Some(GradientStop::Color {
        color,
        at: [first, second],
    })
}

fn read_length_stop(parser: &mut Parser<'_>) -> Option<StopPosition> {
    value(parser).map(StopPosition::Length)
}

fn read_angle_stop(parser: &mut Parser<'_>) -> Option<StopPosition> {
    attempt(parser, read_angle_or_zero)
        .or_else(|| {
            attempt(parser, |parser| {
                Numeric::read(parser, NumericKind::Percentage, &ANY)
            })
        })
        .map(StopPosition::Angle)
        .or_else(|| {
            let mixed = degrees_as_pixels(component(parser)?)?;
            mixed.parse().ok().map(StopPosition::DegreesAsPixels)
        })
}

fn degrees_as_pixels(math: &str) -> Option<String> {
    let mut angles = Vec::new();
    find_angles(&mut Parser::new(math), &mut angles)?;
    let (mut out, mut from) = (String::new(), 0);
    for (range, degrees) in angles {
        out += &math[from..range.start];
        out += &format!("{degrees}px");
        from = range.end;
    }
    Some(out + &math[from..])
}

fn find_angles(parser: &mut Parser<'_>, found: &mut Vec<(Range<usize>, f32)>) -> Option<()> {
    loop {
        parser.skip_whitespace();
        let start = parser.position().byte_index();
        let Ok(token) = parser.next().cloned() else {
            return Some(());
        };
        match token {
            Token::Dimension { value, unit, .. } => {
                let end = parser.position().byte_index();
                found.push((start..end, angle_degrees(value, &unit)?));
            },
            Token::Function(_) | Token::ParenthesisBlock => {
                parser
                    .parse_nested_block(|block| {
                        find_angles(block, found)
                            .ok_or_else(|| cssparser::ParseError::<()>::custom(()))
                    })
                    .ok()?;
            },
            _ => {},
        }
    }
}

impl<C: GradientColor> FromStr for Gradient<C> {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        read::whole(input, Self::read).ok_or_else(|| ParseError::expected("a gradient"))
    }
}
