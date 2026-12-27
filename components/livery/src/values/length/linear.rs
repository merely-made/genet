use super::{
    EvaluatedMath, LengthPercentage, MathLengthPercentage, MathOperand, MathOperation,
    RoundingStrategy, applied,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearLength {
    pub px: f32,
    pub percentage: f32,
    pub at_least: f32,
    pub at_most: f32,
}

impl LinearLength {
    const fn new(px: f32, percentage: f32) -> Self {
        Self {
            px,
            percentage,
            at_least: f32::NEG_INFINITY,
            at_most: f32::INFINITY,
        }
    }

    fn constant(self) -> Option<f32> {
        (self.percentage == 0.0).then(|| self.px.min(self.at_most).max(self.at_least))
    }

    fn settled(self) -> Self {
        if self.px.is_nan() {
            return Self::new(0.0, 0.0);
        }
        self.constant().map_or(self, |px| Self::new(px, 0.0))
    }

    fn is_bounded(self) -> bool {
        self.at_least != f32::NEG_INFINITY || self.at_most != f32::INFINITY
    }

    fn plus(self, other: Self) -> Option<Self> {
        if self.is_bounded() && other.is_bounded() {
            return None;
        }
        let (bounded, other) = if other.is_bounded() {
            (other, self)
        } else {
            (self, other)
        };
        let shifts = !bounded.is_bounded() || other.percentage == 0.0;
        shifts.then_some(Self {
            px: bounded.px + other.px,
            percentage: bounded.percentage + other.percentage,
            at_least: bounded.at_least + other.px,
            at_most: bounded.at_most + other.px,
        })
    }

    fn times(self, factor: f32) -> Option<Self> {
        if factor == 0.0 {
            return Some(Self::new(0.0, 0.0));
        }
        let (at_least, at_most) = if factor < 0.0 {
            (self.at_most, self.at_least)
        } else {
            (self.at_least, self.at_most)
        };
        factor.is_finite().then_some(Self {
            px: self.px * factor,
            percentage: self.percentage * factor,
            at_least: at_least * factor,
            at_most: at_most * factor,
        })
    }

    fn at_most(self, limit: f32) -> Self {
        Self {
            at_least: self.at_least.min(limit),
            at_most: self.at_most.min(limit),
            ..self
        }
    }

    fn at_least(self, limit: f32) -> Self {
        Self {
            at_least: self.at_least.max(limit),
            at_most: self.at_most.max(limit),
            ..self
        }
    }
}

#[derive(Clone, Copy)]
enum Term {
    Linear(LinearLength),
    Strategy(RoundingStrategy),
    None,
}

impl Term {
    fn of(value: f32) -> Self {
        Self::Linear(LinearLength::new(value, 0.0))
    }

    fn linear(self) -> Option<LinearLength> {
        match self {
            Self::Linear(length) => Some(length),
            Self::Strategy(_) | Self::None => None,
        }
    }

    fn constant(self) -> Option<f32> {
        self.linear()?.constant().filter(|value| !value.is_nan())
    }

    fn is_nan(self) -> bool {
        self.linear().is_some_and(|length| length.px.is_nan())
    }

    fn evaluated(self) -> Option<EvaluatedMath> {
        match self {
            Self::Linear(length) => length.constant().map(EvaluatedMath::Value),
            Self::Strategy(strategy) => Some(EvaluatedMath::Strategy(strategy)),
            Self::None => Some(EvaluatedMath::None),
        }
    }
}

fn applied_to_terms(operation: MathOperation, terms: &[Term]) -> Option<Term> {
    if terms.iter().any(|term| term.is_nan()) {
        return Some(Term::of(f32::NAN));
    }
    let mut constants = [EvaluatedMath::None; 3];
    let are_constant = terms.iter().zip(&mut constants).all(|(term, slot)| {
        let value = term.evaluated();
        *slot = value.unwrap_or(EvaluatedMath::None);
        value.is_some()
    });
    if are_constant {
        return match applied(operation, &constants[..terms.len()])? {
            EvaluatedMath::Value(value) => Some(Term::of(value)),
            EvaluatedMath::Strategy(_) | EvaluatedMath::None => None,
        };
    }
    let linear = |index: usize| terms[index].linear();
    let with_constant =
        |apply: fn(LinearLength, f32) -> Option<LinearLength>| match terms[1].constant() {
            Some(constant) => apply(linear(0)?, constant),
            None => apply(linear(1)?, terms[0].constant()?),
        };
    let bound = |index: usize| match terms[index] {
        Term::None => Some(None),
        term => term.constant().map(Some),
    };
    let result = match operation {
        MathOperation::Add => linear(0)?.plus(linear(1)?),
        MathOperation::Subtract => linear(0)?.plus(linear(1)?.times(-1.0)?),
        MathOperation::Multiply => with_constant(LinearLength::times),
        MathOperation::Divide => linear(0)?.times(1.0 / terms[1].constant()?),
        MathOperation::Min => with_constant(|length, limit| Some(length.at_most(limit))),
        MathOperation::Max => with_constant(|length, limit| Some(length.at_least(limit))),
        MathOperation::Clamp => {
            let (minimum, maximum) = (bound(0)?, bound(2)?);
            let length = linear(1)?;
            let length = maximum.map_or(length, |limit| length.at_most(limit));
            Some(minimum.map_or(length, |limit| length.at_least(limit)))
        },
        _ => None,
    };
    result.map(Term::Linear)
}

impl MathLengthPercentage {
    fn linear(self, em: f32, rem: f32) -> Option<LinearLength> {
        let term = |operand: MathOperand| match operand {
            MathOperand::Percentage(share) => Some(Term::Linear(LinearLength::new(0.0, share))),
            MathOperand::Length(length) => Some(Term::of(length.unit.to_px(length.value, em, rem))),
            MathOperand::Number(value) | MathOperand::Angle(value) | MathOperand::Time(value) => {
                Some(Term::of(value))
            },
            MathOperand::RoundingStrategy(strategy) => Some(Term::Strategy(strategy)),
            MathOperand::None => Some(Term::None),
            MathOperand::SiblingIndex | MathOperand::SiblingCount => None,
        };
        self.run(Term::None, term, applied_to_terms)?
            .linear()
            .map(LinearLength::settled)
    }
}

impl LengthPercentage {
    pub fn linear(self, em: f32, rem: f32) -> Option<LinearLength> {
        match self {
            Self::Percentage(share) => Some(LinearLength::new(0.0, share)),
            Self::Calc(calc) => Some(LinearLength::new(self.to_px(em, rem, 0.0), calc.percentage)),
            Self::Math(math) => math.linear(em, rem),
            Self::Zero | Self::Length(_) => Some(LinearLength::new(self.to_px(em, rem, 0.0), 0.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(text: &str) -> Option<[f32; 4]> {
        let value: LengthPercentage = text.parse().expect("a length");
        let length = value.linear(10.0, 16.0)?;
        Some([
            length.px,
            length.percentage,
            length.at_least,
            length.at_most,
        ])
    }

    #[test]
    fn bounds_around_one_percentage_stay_exact() {
        const LOW: f32 = f32::NEG_INFINITY;
        const HIGH: f32 = f32::INFINITY;
        for (text, expected) in [
            ("12px", [12.0, 0.0, LOW, HIGH]),
            ("25%", [0.0, 0.25, LOW, HIGH]),
            ("calc(25% + 1em)", [10.0, 0.25, LOW, HIGH]),
            ("min(40px, 50%)", [0.0, 0.5, LOW, 40.0]),
            ("max(50%, 40px)", [0.0, 0.5, 40.0, HIGH]),
            ("clamp(10px, 50%, 40px)", [0.0, 0.5, 10.0, 40.0]),
            ("clamp(40px, 50%, 10px)", [0.0, 0.5, 40.0, 40.0]),
            ("clamp(none, 50%, 10px)", [0.0, 0.5, LOW, 10.0]),
            ("min(100% - 32px, 600px)", [-32.0, 1.0, LOW, 600.0]),
            ("calc(min(40px, 50%) * -2 + 4px)", [4.0, -1.0, -76.0, HIGH]),
            ("calc(10px - max(50%, 40px))", [10.0, -0.5, LOW, -30.0]),
            ("max(0px, (100% - 40px) / 2)", [-20.0, 0.5, 0.0, HIGH]),
            ("min(40px, 30px)", [30.0, 0.0, LOW, HIGH]),
            ("calc(50% * 0 + 3px)", [3.0, 0.0, LOW, HIGH]),
            ("min(50%, NaN * 1px)", [0.0, 0.0, LOW, HIGH]),
            ("max(NaN * 1px, 50%)", [0.0, 0.0, LOW, HIGH]),
            ("clamp(NaN * 1px, 50%, 100px)", [0.0, 0.0, LOW, HIGH]),
            ("calc(min(50%, NaN * 1px) + 10px)", [0.0, 0.0, LOW, HIGH]),
        ] {
            assert_eq!(linear(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn other_functions_of_a_percentage_have_no_bounds() {
        for text in [
            "min(50%, 100% - 20px)",
            "round(50%, 10px)",
            "abs(50% - 10px)",
            "calc(min(50%, 10px) + 5%)",
        ] {
            assert_eq!(linear(text), None, "{text}");
        }
    }
}
