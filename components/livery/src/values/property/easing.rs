use std::{ops::RangeInclusive, sync::Arc};

use cssparser::{ParseError as SyntaxError, Parser, Token, match_ignore_ascii_case};

use super::*;
use crate::values::integer::Integer;
use crate::values::numeric::{Numeric, NumericKind};
use crate::values::read::{Arguments, attempt, keyword, whole};
use crate::values::{RelativeLengthEnvironment, ResolveViewport};

const ANY: RangeInclusive<f32> = f32::MIN..=f32::MAX;
const SHARE: RangeInclusive<f32> = 0.0..=1.0;

keyword_value! {
    pub enum StepPosition {
        JumpStart => "jump-start",
        JumpEnd => "jump-end",
        JumpNone => "jump-none",
        JumpBoth => "jump-both",
        Start => "start",
        End => "end",
    }
}

impl StepPosition {
    const fn counts(self) -> RangeInclusive<i32> {
        if matches!(self, Self::JumpNone) {
            2..=i32::MAX
        } else {
            1..=i32::MAX
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlPoint {
    output: Numeric,
    inputs: [Option<Numeric>; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub enum TimingFunction {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    CubicBezier([Numeric; 4]),
    Steps(Integer, StepPosition),
    Points(Arc<[ControlPoint]>),
}

impl FromStr for TimingFunction {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or_else(|| ParseError::expected("an easing function"))
    }
}

impl TimingFunction {
    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        attempt(parser, |parser| match parser.next().ok()?.clone() {
            Token::Ident(name) => Some(match_ignore_ascii_case! { &name,
                "linear" => Self::Linear,
                "ease" => Self::Ease,
                "ease-in" => Self::EaseIn,
                "ease-out" => Self::EaseOut,
                "ease-in-out" => Self::EaseInOut,
                "step-start" => Self::Steps(Integer::Plain(1), StepPosition::Start),
                "step-end" => Self::Steps(Integer::Plain(1), StepPosition::End),
                _ => return None,
            }),
            Token::Function(name) => parser
                .parse_nested_block(|block| {
                    Self::with_arguments(&name, block)
                        .ok_or_else(SyntaxError::<()>::unexpected_token)
                })
                .ok(),
            _ => None,
        })
    }

    fn with_arguments(name: &str, block: &mut Parser<'_>) -> Option<Self> {
        let mut arguments = Arguments::new(block);
        let value = match_ignore_ascii_case! { name,
            "cubic-bezier" => {
                let mut next = |allowed: &RangeInclusive<f32>| {
                    arguments.next(|parser| Numeric::read(parser, NumericKind::Number, allowed))
                };
                Self::CubicBezier([next(&SHARE)?, next(&ANY)?, next(&SHARE)?, next(&ANY)?])
            },
            "steps" => {
                let count = arguments.next(|parser| Integer::read(parser, &(1..=i32::MAX)))?;
                let position = arguments.optional(keyword)?.unwrap_or(StepPosition::End);
                let enough = match count {
                    Integer::Plain(count) => position.counts().contains(&count),
                    Integer::Math(_) => true,
                };
                enough.then_some(Self::Steps(count, position))?
            },
            "linear" => {
                let mut points = vec![arguments.next(ControlPoint::read)?];
                while let Some(point) = arguments.optional(ControlPoint::read)? {
                    points.push(point);
                }
                (points.len() > 1).then(|| Self::Points(points.into()))?
            },
            _ => return None,
        };
        block.is_exhausted().then_some(value)
    }

    pub fn computed(&self) -> Self {
        match self {
            Self::CubicBezier([x1, y1, x2, y2]) => Self::CubicBezier([
                x1.computed(&SHARE),
                y1.computed(&ANY),
                x2.computed(&SHARE),
                y2.computed(&ANY),
            ]),
            Self::Steps(count, position) => {
                Self::Steps(count.computed(&position.counts()), *position)
            },
            Self::Points(points) => Self::Points(ControlPoint::in_order(points)),
            keyword => keyword.clone(),
        }
    }

    pub fn sample(&self, progress: f64) -> f64 {
        self.sample_in(progress, false)
    }

    pub fn sample_in(&self, progress: f64, before: bool) -> f64 {
        let progress = progress.clamp(0.0, 1.0);
        match self {
            Self::Linear => progress,
            Self::Ease => cubic_bezier(progress, [0.25, 0.1, 0.25, 1.0]),
            Self::EaseIn => cubic_bezier(progress, [0.42, 0.0, 1.0, 1.0]),
            Self::EaseOut => cubic_bezier(progress, [0.0, 0.0, 0.58, 1.0]),
            Self::EaseInOut => cubic_bezier(progress, [0.42, 0.0, 0.58, 1.0]),
            Self::CubicBezier(points) => {
                cubic_bezier(progress, points.map(|point| f64::from(point.value())))
            },
            Self::Steps(count, position) => step(progress, count.value(), *position, before),
            Self::Points(points) => ControlPoint::along(points, progress),
        }
    }
}

impl ResolveViewport for TimingFunction {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, _environment: RelativeLengthEnvironment) -> Self {
        self.computed()
    }
}

impl ControlPoint {
    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let number = |parser: &mut Parser<'_>, kind| {
            attempt(parser, |parser| Numeric::read(parser, kind, &ANY))
        };
        let inputs = |parser: &mut Parser<'_>| {
            let first = number(parser, NumericKind::Percentage);
            [
                first,
                first.and_then(|_| number(parser, NumericKind::Percentage)),
            ]
        };
        if let Some(output) = number(parser, NumericKind::Number) {
            return Some(Self {
                output,
                inputs: inputs(parser),
            });
        }
        let inputs = inputs(parser);
        inputs[0]?;
        Some(Self {
            output: number(parser, NumericKind::Number)?,
            inputs,
        })
    }

    fn in_order(points: &[Self]) -> Arc<[Self]> {
        let mut points = points
            .iter()
            .flat_map(|point| {
                let output = point.output.computed(&ANY);
                let [first, second] = point
                    .inputs
                    .map(|input| input.map(|input| f64::from(input.computed(&ANY).amount())));
                [
                    Some((output, first)),
                    second.map(|input| (output, Some(input))),
                ]
            })
            .flatten()
            .collect::<Vec<_>>();
        if let Some((_, first)) = points.first_mut() {
            first.get_or_insert(0.0);
        }
        if let Some((_, last)) = points.last_mut() {
            last.get_or_insert(100.0);
        }
        let mut reached = f64::MIN;
        for input in points.iter_mut().filter_map(|(_, input)| input.as_mut()) {
            reached = reached.max(*input);
            *input = reached;
        }
        let mut start = 0.0;
        let mut index = 0;
        while index < points.len() {
            if let Some(input) = points[index].1 {
                start = input;
                index += 1;
                continue;
            }
            let run = points[index..]
                .iter()
                .position(|(_, input)| input.is_some())
                .unwrap_or(points.len() - index);
            let end = points
                .get(index + run)
                .and_then(|(_, input)| *input)
                .unwrap_or(start);
            for (step, (_, input)) in points[index..index + run].iter_mut().enumerate() {
                *input = Some(start + (end - start) * (step + 1) as f64 / (run + 1) as f64);
            }
            index += run;
        }
        points
            .into_iter()
            .map(|(output, input)| Self {
                output,
                inputs: [input.map(|input| Numeric::percent(input as f32)), None],
            })
            .collect()
    }

    fn input(&self) -> f64 {
        self.inputs[0].map_or(0.0, |input| f64::from(input.amount()) / 100.0)
    }

    fn output(&self) -> f64 {
        f64::from(self.output.value())
    }

    fn along(points: &[Self], progress: f64) -> f64 {
        let after = points.partition_point(|point| point.input() <= progress);
        if let Some(point) = after.checked_sub(1).map(|index| &points[index])
            && point.input() == progress
        {
            return point.output();
        }
        let start = after.saturating_sub(1).min(points.len().saturating_sub(2));
        let [from, to] = &points[start..start + 2] else {
            return progress;
        };
        let span = to.input() - from.input();
        if span == 0.0 {
            return if after == 0 { from } else { to }.output();
        }
        from.output() + (to.output() - from.output()) * (progress - from.input()) / span
    }
}

impl fmt::Display for ControlPoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.output.fmt(formatter)?;
        for input in self.inputs.iter().flatten() {
            write!(formatter, " {input}")?;
        }
        Ok(())
    }
}

impl fmt::Display for TimingFunction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Linear => formatter.write_str("linear"),
            Self::Ease => formatter.write_str("ease"),
            Self::EaseIn => formatter.write_str("ease-in"),
            Self::EaseOut => formatter.write_str("ease-out"),
            Self::EaseInOut => formatter.write_str("ease-in-out"),
            Self::CubicBezier([x1, y1, x2, y2]) => {
                write!(formatter, "cubic-bezier({x1}, {y1}, {x2}, {y2})")
            },
            Self::Steps(count, StepPosition::End | StepPosition::JumpEnd) => {
                write!(formatter, "steps({count})")
            },
            Self::Steps(count, position) => write!(formatter, "steps({count}, {position})"),
            Self::Points(points) => {
                formatter.write_str("linear(")?;
                for (index, point) in points.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    point.fmt(formatter)?;
                }
                formatter.write_str(")")
            },
        }
    }
}

fn step(progress: f64, count: i32, position: StepPosition, before: bool) -> f64 {
    let count = f64::from(count);
    let (offset, jumps) = match position {
        StepPosition::JumpStart | StepPosition::Start => (1.0, count),
        StepPosition::JumpEnd | StepPosition::End => (0.0, count),
        StepPosition::JumpNone => (0.0, count - 1.0),
        StepPosition::JumpBoth => (1.0, count + 1.0),
    };
    let reached = progress * count;
    let held = f64::from(before && reached.fract() == 0.0);
    (reached.floor() + offset - held).clamp(0.0, jumps) / jumps
}

fn cubic_bezier(progress: f64, [x1, y1, x2, y2]: [f64; 4]) -> f64 {
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let middle = (low + high) * 0.5;
        if bezier_axis(middle, x1, x2) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    bezier_axis((low + high) * 0.5, y1, y2)
}

fn bezier_axis(t: f64, first: f64, second: f64) -> f64 {
    let inverse = 1.0 - t;
    3.0 * inverse * inverse * t * first + 3.0 * inverse * t * t * second + t * t * t
}
