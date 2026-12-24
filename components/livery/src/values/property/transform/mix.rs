use super::*;

const DEEPEST: u8 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct TransformMix {
    from: Box<[TransformFunction]>,
    to: Box<[TransformFunction]>,
    progress: f64,
    depth: u8,
}

impl TransformMix {
    pub(super) fn between(
        from: &[TransformFunction],
        to: &[TransformFunction],
        progress: f64,
    ) -> Option<TransformFunction> {
        if !from.iter().chain(to).any(TransformFunction::has_percentage) {
            let whole = |functions| Matrix3D::from_functions(functions, 16.0, (0.0, 0.0));
            return whole(from)?
                .interpolate(&whole(to)?, progress)
                .map(TransformFunction::from);
        }
        let depth = from.iter().chain(to).map(depth_of).max().unwrap_or(0) + 1;
        (depth <= DEEPEST).then(|| {
            TransformFunction::Mix(Arc::new(Self {
                from: from.into(),
                to: to.into(),
                progress,
                depth,
            }))
        })
    }

    pub(super) fn functions(&self) -> impl Iterator<Item = &TransformFunction> {
        self.from.iter().chain(&self.to)
    }

    pub(super) fn matrix(&self, em: f32, reference_box: (f32, f32)) -> Option<Matrix3D> {
        let whole = |functions| Matrix3D::from_functions(functions, em, reference_box);
        let (from, to) = (whole(&self.from)?, whole(&self.to)?);
        Some(
            from.interpolate(&to, self.progress)
                .unwrap_or(if self.progress < 0.5 { from } else { to }),
        )
    }
}

fn depth_of(function: &TransformFunction) -> u8 {
    match function {
        TransformFunction::Mix(mix) => mix.depth,
        _ => 0,
    }
}

impl fmt::Display for TransformMix {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "transform-mix({}%",
            format_number((self.progress * 100.0) as f32)
        )?;
        for side in [&self.from, &self.to] {
            formatter.write_str(",")?;
            if side.is_empty() {
                write!(formatter, " {}", Matrix2D::IDENTITY)?;
            }
            for function in side {
                write!(formatter, " {function}")?;
            }
        }
        formatter.write_str(")")
    }
}
