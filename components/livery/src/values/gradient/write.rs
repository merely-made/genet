use super::*;
use crate::values::edge_position::{HORIZONTAL, VERTICAL};
use crate::values::{format_number, percentage_number};

impl fmt::Display for StopPosition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length(length) => length.fmt(formatter),
            Self::Angle(angle) => angle.fmt(formatter),
            Self::DegreesAsPixels(length) => {
                if let LengthPercentage::Calc(sum) = length {
                    let joint = if sum.px < 0.0 { '-' } else { '+' };
                    return write!(
                        formatter,
                        "calc({}% {joint} {}deg)",
                        format_number(percentage_number(sum.percentage)),
                        format_number(sum.px.abs()),
                    );
                }
                formatter.write_str(&length.to_string().replace("px", "deg"))
            },
        }
    }
}

impl<C: fmt::Display> fmt::Display for GradientStop<C> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Color { color, at } => {
                color.fmt(formatter)?;
                at.iter()
                    .flatten()
                    .try_for_each(|position| write!(formatter, " {position}"))
            },
            Self::Hint(position) => position.fmt(formatter),
        }
    }
}

impl fmt::Display for ColorInterpolation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "in {}", self.space)?;
        match self.hue {
            HueInterpolation::Shorter => Ok(()),
            hue => write!(formatter, " {} hue", hue.name()),
        }
    }
}

impl GradientShape {
    fn function(self) -> &'static str {
        match self {
            Self::Line(_) => "linear-gradient",
            Self::Ring { .. } => "radial-gradient",
            Self::Turn { .. } => "conic-gradient",
        }
    }

    fn said(self) -> Vec<String> {
        let at = |center: EdgePosition| (!center.is_center()).then(|| format!("at {center}"));
        match self {
            Self::Line(LineDirection::Angle(angle)) => vec![angle.to_string()],
            Self::Line(LineDirection::Toward { x: 0, y: 1 }) => Vec::new(),
            Self::Line(LineDirection::Toward { x, y }) => {
                let side = |place: i8, [before, after]: [&'static str; 2]| match place {
                    0 => None,
                    ..0 => Some(before),
                    _ => Some(after),
                };
                let sides = [side(x, HORIZONTAL), side(y, VERTICAL)];
                std::iter::once("to")
                    .chain(sides.into_iter().flatten())
                    .map(str::to_owned)
                    .collect()
            },
            Self::Ring { ending, center } => {
                let (kind, size) = match ending {
                    RingEnding::Reach { circle, reach } => (
                        circle.then(|| "circle".to_owned()),
                        (reach != RingReach::FarthestCorner).then(|| reach.name().to_owned()),
                    ),
                    RingEnding::Circle(radius) => (None, Some(radius.to_string())),
                    RingEnding::Ellipse(x, y) => (None, Some(format!("{x} {y}"))),
                };
                [kind, size, at(center)].into_iter().flatten().collect()
            },
            Self::Turn { from, center } => {
                let turned =
                    (from.value() != 0.0 || from.is_math()).then(|| format!("from {from}"));
                [turned, at(center)].into_iter().flatten().collect()
            },
        }
    }
}

impl<C: fmt::Display> fmt::Display for Gradient<C> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let repeating = if self.repeating { "repeating-" } else { "" };
        write!(formatter, "{repeating}{}(", self.shape.function())?;
        let mut prelude = self.shape.said();
        prelude.extend(self.interpolation.map(|method| method.to_string()));
        if !prelude.is_empty() {
            write!(formatter, "{}, ", prelude.join(" "))?;
        }
        for (index, stop) in self.stops.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            stop.fmt(formatter)?;
        }
        formatter.write_str(")")
    }
}
