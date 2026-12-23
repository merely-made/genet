use super::*;
use crate::css_source::split_top_level;
use crate::values::calc::parse_number;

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
    fn minimum_steps(self) -> u32 {
        if self == Self::JumpNone { 2 } else { 1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimingFunction {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    CubicBezier(f32, f32, f32, f32),
    Steps(u32, StepPosition),
}

impl FromStr for TimingFunction {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        let lowered = input.to_ascii_lowercase();
        match lowered.as_str() {
            "linear" => return Ok(Self::Linear),
            "ease" => return Ok(Self::Ease),
            "ease-in" => return Ok(Self::EaseIn),
            "ease-out" => return Ok(Self::EaseOut),
            "ease-in-out" => return Ok(Self::EaseInOut),
            "step-start" => return Ok(Self::Steps(1, StepPosition::Start)),
            "step-end" => return Ok(Self::Steps(1, StepPosition::End)),
            _ => {},
        }
        let (name, arguments) = lowered
            .strip_suffix(')')
            .and_then(|value| value.split_once('('))
            .ok_or_else(|| ParseError::expected("an easing keyword or function"))?;
        let arguments = split_top_level(arguments, ',');
        match name {
            "cubic-bezier" => parse_cubic_bezier(&arguments),
            "steps" => parse_steps(&arguments),
            _ => Err(ParseError::expected("cubic-bezier() or steps()")),
        }
    }
}

fn parse_cubic_bezier(arguments: &[&str]) -> Result<TimingFunction, ParseError> {
    let [x1, y1, x2, y2] = arguments else {
        return Err(ParseError::expected("four cubic-bezier numbers"));
    };
    let coordinate = |source: &str| -> Result<(f32, bool), ParseError> {
        let source = source.trim();
        if let Ok(value) = source.parse::<f32>() {
            return Ok((value, false));
        }
        parse_number(source).map(|value| (value, true))
    };
    let horizontal = |source: &str| -> Result<f32, ParseError> {
        let (value, computed) = coordinate(source)?;
        let clamped = value.clamp(0.0, 1.0);
        if value == clamped || computed {
            Ok(clamped)
        } else {
            Err(ParseError::expected("a cubic-bezier x from zero to one"))
        }
    };
    let vertical = |source: &str| -> Result<f32, ParseError> {
        let (value, _) = coordinate(source)?;
        value
            .is_finite()
            .then_some(value)
            .ok_or_else(|| ParseError::expected("a finite cubic-bezier y"))
    };
    Ok(TimingFunction::CubicBezier(
        horizontal(x1)?,
        vertical(y1)?,
        horizontal(x2)?,
        vertical(y2)?,
    ))
}

fn parse_steps(arguments: &[&str]) -> Result<TimingFunction, ParseError> {
    let (count, position) = match arguments {
        [count] => (*count, StepPosition::End),
        [count, position] => (*count, position.parse::<StepPosition>()?),
        _ => return Err(ParseError::expected("a step count and an optional position")),
    };
    let count = count.trim();
    let minimum = position.minimum_steps();
    let steps = if let Ok(steps) = count.parse::<i64>() {
        u32::try_from(steps.min(i64::from(i32::MAX)))
            .ok()
            .filter(|steps| *steps >= minimum)
            .ok_or_else(|| ParseError::expected("a positive step count"))?
    } else {
        if !count.contains('(') {
            return Err(ParseError::expected("an integer step count"));
        }
        let steps = (parse_number(count)? + 0.5).floor();
        if steps.is_nan() {
            return Err(ParseError::expected("a step count"));
        }
        (steps.clamp(minimum as f32, i32::MAX as f32) as u32).max(minimum)
    };
    Ok(TimingFunction::Steps(steps, position))
}

impl fmt::Display for TimingFunction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Linear => formatter.write_str("linear"),
            Self::Ease => formatter.write_str("ease"),
            Self::EaseIn => formatter.write_str("ease-in"),
            Self::EaseOut => formatter.write_str("ease-out"),
            Self::EaseInOut => formatter.write_str("ease-in-out"),
            Self::CubicBezier(x1, y1, x2, y2) => write!(
                formatter,
                "cubic-bezier({}, {}, {}, {})",
                format_number(x1),
                format_number(y1),
                format_number(x2),
                format_number(y2)
            ),
            Self::Steps(count, StepPosition::End | StepPosition::JumpEnd) => {
                write!(formatter, "steps({count})")
            },
            Self::Steps(count, position) => write!(formatter, "steps({count}, {position})"),
        }
    }
}

impl TimingFunction {
    pub fn sample(self, progress: f32) -> f32 {
        let progress = progress.clamp(0.0, 1.0);
        match self {
            Self::Linear => progress,
            Self::Ease => cubic_bezier(progress, 0.25, 0.1, 0.25, 1.0),
            Self::EaseIn => cubic_bezier(progress, 0.42, 0.0, 1.0, 1.0),
            Self::EaseOut => cubic_bezier(progress, 0.0, 0.0, 0.58, 1.0),
            Self::EaseInOut => cubic_bezier(progress, 0.42, 0.0, 0.58, 1.0),
            Self::CubicBezier(x1, y1, x2, y2) => cubic_bezier(progress, x1, y1, x2, y2),
            Self::Steps(count, position) => step(progress, count, position),
        }
    }
}

fn step(progress: f32, count: u32, position: StepPosition) -> f32 {
    let count = f64::from(count);
    let (offset, jumps) = match position {
        StepPosition::JumpStart | StepPosition::Start => (1.0, count),
        StepPosition::JumpEnd | StepPosition::End => (0.0, count),
        StepPosition::JumpNone => (0.0, count - 1.0),
        StepPosition::JumpBoth => (1.0, count + 1.0),
    };
    let current = (f64::from(progress) * count).floor() + offset;
    (current.min(jumps) / jumps) as f32
}

fn cubic_bezier(progress: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..16 {
        let middle = (low + high) * 0.5;
        if bezier_axis(middle, x1, x2) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    bezier_axis((low + high) * 0.5, y1, y2)
}

fn bezier_axis(t: f32, first: f32, second: f32) -> f32 {
    let inverse = 1.0 - t;
    3.0 * inverse * inverse * t * first + 3.0 * inverse * t * t * second + t * t * t
}
