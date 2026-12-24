use super::mix::TransformMix;
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Transform {
    None,
    Functions(Vec<TransformFunction>),
}

impl Transform {
    pub fn functions(&self) -> Option<&[TransformFunction]> {
        match self {
            Self::None => None,
            Self::Functions(functions) => Some(functions),
        }
    }

    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

impl Interpolate for Transform {
    fn between(&self, other: &Self, progress: f64) -> Option<Self> {
        if self.is_none() && other.is_none() {
            return None;
        }
        let from = self.functions().unwrap_or_default();
        let to = other.functions().unwrap_or_default();
        let mut functions = Vec::with_capacity(from.len().max(to.len()));
        for index in 0..from.len().max(to.len()) {
            let function = match (from.get(index).cloned(), to.get(index).cloned()) {
                (Some(from), Some(to)) => from.towards(to, progress),
                (Some(from), None) => {
                    let still = from.identity();
                    from.towards(still, progress)
                },
                (None, Some(to)) => to.identity().towards(to, progress),
                (None, None) => break,
            };
            if let Some(function) = function {
                functions.push(function);
                continue;
            }
            functions.push(TransformMix::between(
                from.get(index..).unwrap_or_default(),
                to.get(index..).unwrap_or_default(),
                progress,
            )?);
            break;
        }
        Some(Self::Functions(functions))
    }
}

impl Transform {
    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        if named(parser, &[("none", ())]).is_some() {
            return Some(Self::None);
        }
        let mut functions = vec![TransformFunction::read(parser)?];
        while !parser.is_exhausted() {
            functions.push(TransformFunction::read(parser)?);
        }
        Some(Self::Functions(functions))
    }
}

impl FromStr for Transform {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or_else(|| ParseError::expected("none or a transform list"))
    }
}

impl fmt::Display for Transform {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Functions(functions) = self else {
            return formatter.write_str("none");
        };
        for (index, function) in functions.iter().enumerate() {
            if index > 0 {
                formatter.write_str(" ")?;
            }
            function.fmt(formatter)?;
        }
        Ok(())
    }
}

impl ResolveViewport for Transform {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::None => Self::None,
            Self::Functions(functions) => Self::Functions(
                functions
                    .iter()
                    .map(|function| function.clone().computed(environment))
                    .collect(),
            ),
        }
    }
}
