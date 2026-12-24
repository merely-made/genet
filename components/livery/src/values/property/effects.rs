use super::*;
use crate::values::read::whole;
use crate::values::{Interpolate, Numeric, ResolveViewport};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opacity(Numeric);

impl Opacity {
    pub const ONE: Self = Self(Numeric::number(1.0));

    pub const fn from_value(value: f32) -> Self {
        Self(Numeric::number(value.clamp(0.0, 1.0)))
    }

    pub fn value(self) -> f32 {
        let value = self.0.value();
        if value.is_nan() { 0.0 } else { value.clamp(0.0, 1.0) }
    }
}

impl FromStr for Opacity {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Numeric::read_factor)
            .map(Self)
            .ok_or_else(|| ParseError::expected("an opacity number or percentage"))
    }
}

impl fmt::Display for Opacity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl ResolveViewport for Opacity {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, _environment: RelativeLengthEnvironment) -> Self {
        Self::from_value(self.value())
    }
}

impl Interpolate for Opacity {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self::from_value(self.value() + (other.value() - self.value()) * progress)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    None,
    Functions(Vec<FilterFunction>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilterFunction {
    Invert(f32),
    Blur(f32),
}

impl Filter {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

impl FromStr for Filter {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let mut input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        let mut functions = Vec::new();
        while !input.is_empty() {
            let open = input
                .find('(')
                .ok_or_else(|| ParseError::expected("a filter function"))?;
            let name = &input[..open];
            let tail = &input[open + 1..];
            let close = tail
                .find(')')
                .ok_or_else(|| ParseError::expected("a closed filter function"))?;
            let argument = tail[..close].trim();
            let mut parser = cssparser::Parser::new(argument);
            let token = if argument.is_empty() {
                None
            } else {
                Some(
                    parser
                        .next()
                        .map_err(|_| ParseError::expected("a filter argument"))?
                        .clone(),
                )
            };
            parser
                .expect_exhausted()
                .map_err(|_| ParseError::expected("one filter argument"))?;
            let function = if name.eq_ignore_ascii_case("invert") {
                let value = match token {
                    None => 1.0,
                    Some(cssparser::Token::Number { value, .. }) => value,
                    Some(cssparser::Token::Percentage { unit_value, .. }) => unit_value,
                    _ => return Err(ParseError::expected("an invert number or percentage")),
                };
                if !value.is_finite() || value < 0.0 {
                    return Err(ParseError::expected("a nonnegative invert amount"));
                }
                FilterFunction::Invert(value.min(1.0))
            } else if name.eq_ignore_ascii_case("blur") {
                let value = match token {
                    None => 0.0,
                    Some(cssparser::Token::Number { value, .. }) if value == 0.0 => value,
                    Some(cssparser::Token::Dimension {
                        value, ref unit, ..
                    }) if unit.eq_ignore_ascii_case("px") => value,
                    _ => return Err(ParseError::expected("a pixel blur length")),
                };
                if !value.is_finite() || value < 0.0 {
                    return Err(ParseError::expected("a nonnegative blur length"));
                }
                FilterFunction::Blur(value)
            } else {
                return Err(ParseError::expected("a supported filter function"));
            };
            functions.push(function);
            input = tail[close + 1..].trim_start();
        }
        if functions.is_empty() {
            Err(ParseError::expected("none or filter functions"))
        } else {
            Ok(Self::Functions(functions))
        }
    }
}

impl fmt::Display for Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::Functions(functions) => {
                for (index, function) in functions.iter().enumerate() {
                    if index != 0 {
                        f.write_str(" ")?;
                    }
                    match function {
                        FilterFunction::Invert(value) => {
                            write!(f, "invert({})", format_number(*value))?
                        },
                        FilterFunction::Blur(value) => {
                            write!(f, "blur({}px)", format_number(*value))?
                        },
                    }
                }
                Ok(())
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BackdropFilter {
    None,
    Blur(f32),
}

impl BackdropFilter {
    pub fn is_none(self) -> bool {
        matches!(self, Self::None)
    }
}

impl FromStr for BackdropFilter {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        match input.parse::<Filter>()? {
            Filter::None => Ok(Self::None),
            Filter::Functions(functions) => match functions.as_slice() {
                [FilterFunction::Blur(value)] => Ok(Self::Blur(*value)),
                _ => Err(ParseError::expected("none or one pixel blur")),
            },
        }
    }
}

impl fmt::Display for BackdropFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::Blur(value) => write!(f, "blur({}px)", format_number(*value)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClipPath {
    None,
    Polygon(Vec<(LengthPercentage, LengthPercentage)>),
}

impl ClipPath {
    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub fn polygon_points(&self, width: f32, height: f32) -> Option<Vec<(f32, f32)>> {
        let Self::Polygon(points) = self else {
            return None;
        };
        Some(
            points
                .iter()
                .map(|(x, y)| (x.to_px(16.0, 16.0, width), y.to_px(16.0, 16.0, height)))
                .collect(),
        )
    }
}

impl FromStr for ClipPath {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        let open = input
            .find('(')
            .ok_or_else(|| ParseError::expected("none or polygon()"))?;
        if !input[..open].trim().eq_ignore_ascii_case("polygon") || !input.ends_with(')') {
            return Err(ParseError::expected("none or polygon()"));
        }
        let arguments = &input[open + 1..input.len() - 1];
        let mut points = Vec::new();
        for point in polygon_arguments(arguments)? {
            let coordinates = shadow_components(point);
            let [x, y] = coordinates.as_slice() else {
                return Err(ParseError::expected("two polygon coordinates"));
            };
            points.push((x.parse()?, y.parse()?));
        }
        if points.len() < 3 {
            return Err(ParseError::expected("at least three polygon points"));
        }
        Ok(Self::Polygon(points))
    }
}

fn polygon_arguments(input: &str) -> Result<Vec<&str>, ParseError> {
    let mut arguments = Vec::new();
    let mut start = 0;
    let mut depth = 0_u32;
    for (index, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ')' => return Err(ParseError::expected("closed polygon coordinates")),
            ',' if depth == 0 => {
                let argument = input[start..index].trim();
                if argument.is_empty() {
                    return Err(ParseError::expected("a polygon coordinate pair"));
                }
                arguments.push(argument);
                start = index + 1;
            },
            _ => {},
        }
    }
    if depth != 0 {
        return Err(ParseError::expected("closed polygon coordinates"));
    }
    let argument = input[start..].trim();
    if argument.is_empty() {
        return Err(ParseError::expected("a polygon coordinate pair"));
    }
    arguments.push(argument);
    Ok(arguments)
}

impl fmt::Display for ClipPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Polygon(points) => {
                formatter.write_str("polygon(")?;
                for (index, (x, y)) in points.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    write!(formatter, "{x} {y}")?;
                }
                formatter.write_str(")")
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BoxShadow {
    None,
    Value(BoxShadowValue),
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoxShadowValue {
    pub inset: bool,
    pub offset_x: Length,
    pub offset_y: Length,
    pub blur_radius: Length,
    pub spread_radius: Length,
    pub color: ComputedColor,
}

impl BoxShadow {
    pub fn interpolate(&self, other: &Self, progress: f32) -> Self {
        let progress = progress.clamp(0.0, 1.0);
        let value = match (self, other) {
            (Self::Value(from), Self::Value(to)) if from.inset == to.inset => {
                interpolate_box_shadow_value(from, to, progress).map(Self::Value)
            },
            _ => None,
        };
        value.unwrap_or_else(|| {
            if progress < 0.5 {
                self.clone()
            } else {
                other.clone()
            }
        })
    }

    pub fn interpolate_used(
        &self,
        other: &Self,
        from_context: UsedColorContext,
        to_context: UsedColorContext,
        progress: f32,
    ) -> Self {
        let progress = progress.clamp(0.0, 1.0);
        let value = match (self, other) {
            (Self::Value(from), Self::Value(to)) if from.inset == to.inset => {
                interpolate_box_shadow_value(from, to, progress).map(|mut value| {
                    value.color =
                        from.color
                            .interpolate_used(&to.color, from_context, to_context, progress);
                    Self::Value(value)
                })
            },
            _ => None,
        };
        value.unwrap_or_else(|| {
            if progress < 0.5 {
                self.clone()
            } else {
                other.clone()
            }
        })
    }
}

fn interpolate_length(from: Length, to: Length, progress: f32) -> Option<Length> {
    (from.unit == to.unit).then_some(Length {
        value: from.value + (to.value - from.value) * progress,
        unit: from.unit,
    })
}

fn interpolate_box_shadow_value(
    from: &BoxShadowValue,
    to: &BoxShadowValue,
    progress: f32,
) -> Option<BoxShadowValue> {
    Some(BoxShadowValue {
        inset: from.inset,
        offset_x: interpolate_length(from.offset_x, to.offset_x, progress)?,
        offset_y: interpolate_length(from.offset_y, to.offset_y, progress)?,
        blur_radius: interpolate_length(from.blur_radius, to.blur_radius, progress)?,
        spread_radius: interpolate_length(from.spread_radius, to.spread_radius, progress)?,
        color: from.color.interpolate(&to.color, progress),
    })
}

impl FromStr for BoxShadow {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        let mut inset = false;
        let mut color = None;
        let mut lengths = Vec::new();
        for component in shadow_components(input) {
            if component.eq_ignore_ascii_case("inset") {
                if inset {
                    return Err(ParseError::expected("one inset box-shadow keyword"));
                }
                inset = true;
            } else if let Ok(value) = component.parse::<ComputedColor>() {
                if color.replace(value).is_some() {
                    return Err(ParseError::expected("one box-shadow color"));
                }
            } else if let Ok(value) = component.parse::<Length>() {
                lengths.push(value);
            } else {
                return Err(ParseError::expected("a bounded box-shadow component"));
            }
        }
        if !(2..=4).contains(&lengths.len()) {
            return Err(ParseError::expected("two through four box-shadow lengths"));
        }
        Ok(Self::Value(BoxShadowValue {
            inset,
            offset_x: lengths[0],
            offset_y: lengths[1],
            blur_radius: lengths.get(2).copied().unwrap_or(Length::ZERO),
            spread_radius: lengths.get(3).copied().unwrap_or(Length::ZERO),
            color: color.unwrap_or(ComputedColor::CURRENT_COLOR),
        }))
    }
}

impl fmt::Display for BoxShadow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Value(value) => {
                write!(
                    formatter,
                    "{} {} {} {} {}",
                    value.offset_x,
                    value.offset_y,
                    value.blur_radius,
                    value.spread_radius,
                    value.color
                )?;
                if value.inset {
                    formatter.write_str(" inset")?;
                }
                Ok(())
            },
        }
    }
}

pub(crate) fn shadow_components(input: &str) -> Vec<&str> {
    let mut components = Vec::new();
    let mut start = None;
    let mut depth = 0_u32;
    for (index, ch) in input.char_indices() {
        match ch {
            '(' => {
                start.get_or_insert(index);
                depth += 1;
            },
            ')' => depth = depth.saturating_sub(1),
            _ if ch.is_ascii_whitespace() && depth == 0 => {
                if let Some(offset) = start.take() {
                    components.push(&input[offset..index]);
                }
            },
            _ => {
                start.get_or_insert(index);
            },
        }
    }
    if let Some(offset) = start {
        components.push(&input[offset..]);
    }
    components
}

#[cfg(test)]
mod element_filter_tests {
    use super::*;

    #[test]
    fn parses_a_single_pixel_backdrop_blur() {
        assert_eq!("none".parse(), Ok(BackdropFilter::None));
        assert_eq!("BLUR(2.5PX)".parse(), Ok(BackdropFilter::Blur(2.5)));
        assert_eq!("blur()".parse(), Ok(BackdropFilter::Blur(0.0)));
        assert_eq!(BackdropFilter::Blur(2.5).to_string(), "blur(2.5px)");
        for invalid in [
            "invert(1)",
            "blur(2px) blur(1px)",
            "blur(-1px)",
            "blur(2em)",
        ] {
            assert!(invalid.parse::<BackdropFilter>().is_err(), "{invalid}");
        }
    }

    #[test]
    fn parses_bounded_filter_list_and_rejects_invalid_values() {
        let filter: Filter = "invert(75%) blur(2px)".parse().unwrap();
        assert_eq!(
            filter,
            Filter::Functions(vec![
                FilterFunction::Invert(0.75),
                FilterFunction::Blur(2.0)
            ])
        );
        assert_eq!(filter.to_string(), "invert(0.75) blur(2px)");
        assert_eq!(
            "invert() blur()".parse::<Filter>().unwrap(),
            Filter::Functions(vec![FilterFunction::Invert(1.0), FilterFunction::Blur(0.0)])
        );
        for invalid in [
            "invert(-1)",
            "blur(-2px)",
            "blur(2em)",
            "brightness(1)",
            "invert (1)",
            "invert(1 %)",
            "blur(1.px)",
            "invert(1) garbage",
        ] {
            assert!(invalid.parse::<Filter>().is_err(), "{invalid}");
        }
    }
}
