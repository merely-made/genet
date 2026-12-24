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

    pub fn resolve_lengths(&mut self, em: f32, rem: f32) {
        if let Self::Functions(functions) = self {
            for function in functions {
                *function = function.map_lengths(|length| length.resolve_font_relative(em, rem));
            }
        }
    }

    pub fn interpolate(&self, other: &Self, progress: f32) -> Self {
        if matches!((self, other), (Self::None, Self::None)) {
            return Self::None;
        }
        let from = self.functions().unwrap_or(&[]);
        let to = other.functions().unwrap_or(&[]);
        let mut functions = Vec::with_capacity(from.len().max(to.len()));
        for index in 0..from.len().max(to.len()) {
            let pair = match (from.get(index), to.get(index)) {
                (Some(from), Some(to)) => (*from, *to),
                (Some(from), None) => (*from, from.identity()),
                (None, Some(to)) => (to.identity(), *to),
                (None, None) => break,
            };
            if let Some(function) = pair.0.towards(pair.1, progress) {
                functions.push(function);
                continue;
            }
            let rest = |functions: &[TransformFunction]| {
                Matrix2D::from_absolute_functions(functions.get(index..).unwrap_or_default(), 16.0)
            };
            return match rest(from)
                .zip(rest(to))
                .and_then(|(from, to)| from.interpolate(to, progress))
            {
                Some(matrix) => {
                    functions.push(TransformFunction::Matrix(matrix));
                    Self::Functions(functions)
                },
                None if progress < 0.5 => self.clone(),
                None => other.clone(),
            };
        }
        Self::Functions(functions)
    }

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
                    .map(|function| function.computed(environment))
                    .collect(),
            ),
        }
    }
}

impl Interpolate for Transform {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        self.interpolate(other, progress)
    }
}
