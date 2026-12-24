use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Perspective {
    None,
    Depth(LengthPercentage),
}

impl Perspective {
    pub fn depth_px(self, em: f32) -> Option<f32> {
        match self {
            Self::None => None,
            Self::Depth(depth) => {
                let depth = depth.to_px(em, 16.0, 0.0);
                depth.is_finite().then(|| depth.max(1.0))
            },
        }
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        if named(parser, &[("none", ())]).is_some() {
            return Some(Self::None);
        }
        read_positive_length(parser).map(Self::Depth)
    }
}

impl FromStr for Perspective {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read)
            .ok_or_else(|| ParseError::expected("none or a non-negative perspective depth"))
    }
}

impl fmt::Display for Perspective {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Depth(depth) => depth.fmt(formatter),
        }
    }
}

impl ResolveViewport for Perspective {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::None => Self::None,
            Self::Depth(depth) => {
                let depth = depth.resolve_relative(environment);
                Self::Depth(match depth.absolute_px() {
                    Some(px) => LengthPercentage::Length(Length::px(px.max(0.0))),
                    None => depth,
                })
            },
        }
    }
}

impl Interpolate for Perspective {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (*self, *to) {
            (Self::Depth(from), Self::Depth(to)) => from
                .between(&to, progress)
                .map(|depth| Self::Depth(depth.not_negative())),
            _ => None,
        }
    }
}
