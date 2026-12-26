use std::{fmt, str::FromStr};

use cssparser::Token;

use super::{
    Interpolate, LengthUnit, ParseError, RelativeLengthEnvironment, format_number, format_term,
    read::{attempt, whole},
    representable, weighted,
};

const MAX_CALC_RELATIVE_TERMS: usize = 8;
const RELATIVE_UNIT_BITS: usize = 6;
const RELATIVE_LEN_SHIFT: usize = MAX_CALC_RELATIVE_TERMS * RELATIVE_UNIT_BITS;
const RELATIVE_UNIT_MASK: u64 = (1 << RELATIVE_UNIT_BITS) - 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Length {
    pub value: f32,
    pub unit: LengthUnit,
}

impl Length {
    pub const ZERO: Self = Self {
        value: 0.0,
        unit: LengthUnit::Px,
    };

    pub const fn px(value: f32) -> Self {
        Self {
            value,
            unit: LengthUnit::Px,
        }
    }

    pub const fn em(value: f32) -> Self {
        Self {
            value,
            unit: LengthUnit::Em,
        }
    }

    pub const fn rem(value: f32) -> Self {
        Self {
            value,
            unit: LengthUnit::Rem,
        }
    }

    pub const fn ch(value: f32) -> Self {
        Self {
            value,
            unit: LengthUnit::Ch,
        }
    }

    pub fn resolve_viewport(self, viewport_width: f32, viewport_height: f32) -> Self {
        self.resolve_relative(RelativeLengthEnvironment::uniform_viewport(
            viewport_width,
            viewport_height,
        ))
    }

    pub fn resolve_relative(self, environment: RelativeLengthEnvironment) -> Self {
        self.unit
            .resolve(self.value, environment)
            .map_or(self, |px| Self::px(within_layout(px)))
    }

    pub(crate) fn not_negative(self) -> Self {
        if self.value < 0.0 { Self::ZERO } else { self }
    }
}

impl Interpolate for Length {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let unit = match (self, to) {
            (from, to) if from.unit == to.unit || to.value == 0.0 => from.unit,
            (from, to) if from.value == 0.0 => to.unit,
            _ => return None,
        };
        Some(Self {
            value: weighted(self.value, to.value, progress),
            unit,
        })
    }
}

impl FromStr for Length {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, |parser| {
            attempt(parser, |parser| match parser.next().ok()? {
                &Token::Number { value: 0.0, .. } => Some(Self::ZERO),
                Token::Dimension { value, unit, .. } => {
                    LengthUnit::from_name(unit).map(|unit| Self {
                        value: representable(*value),
                        unit,
                    })
                },
                _ => None,
            })
        })
        .ok_or(ParseError::expected("a CSS length"))
    }
}

impl fmt::Display for Length {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}{}",
            format_number(self.value),
            self.unit.suffix()
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CalcLengthPercentage {
    pub percentage: f32,
    pub px: f32,
    pub em: f32,
    pub rem: f32,
    pub(crate) relative_meta: [u32; 2],
    pub(crate) relative_values: [f32; MAX_CALC_RELATIVE_TERMS],
}

impl From<Length> for CalcLengthPercentage {
    fn from(Length { value, unit }: Length) -> Self {
        let mut calc = Self::default();
        match unit {
            LengthUnit::Em => calc.em = value,
            LengthUnit::Rem => calc.rem = value,
            unit if unit.is_relative() => {
                calc.add_relative(unit, value)
                    .expect("one atomic length has one relative term");
            },
            unit => calc.px = unit.to_px(value, 0.0, 0.0),
        }
        calc
    }
}

impl CalcLengthPercentage {
    pub(super) fn scale(self, factor: f32) -> Option<Self> {
        let mut value = Self {
            percentage: self.percentage * factor,
            px: self.px * factor,
            em: self.em * factor,
            rem: self.rem * factor,
            ..self
        };
        value.scale_relative(factor);
        value.is_finite().then_some(value)
    }

    pub(super) fn plus(self, other: Self) -> Option<Self> {
        let mut value = Self {
            percentage: self.percentage + other.percentage,
            px: self.px + other.px,
            em: self.em + other.em,
            rem: self.rem + other.rem,
            ..Self::default()
        };
        value.add_relative_terms(self).ok()?;
        value.add_relative_terms(other).ok()?;
        value.is_finite().then_some(value)
    }

    fn is_finite(self) -> bool {
        self.percentage.is_finite()
            && self.px.is_finite()
            && self.em.is_finite()
            && self.rem.is_finite()
            && self.relative_is_finite()
    }

    pub(crate) fn add_relative(&mut self, unit: LengthUnit, value: f32) -> Result<(), ()> {
        debug_assert!(unit.is_relative(), "only relative units enter the relative calc table");
        let len = self.relative_len();
        if let Some(position) = (0..len).position(|stored| self.relative_unit(stored) == unit)
        {
            self.relative_values[position] += value;
            if self.relative_values[position] == 0.0 {
                self.remove_relative(position);
            }
            return Ok(());
        }
        if value == 0.0 {
            return Ok(());
        }
        if len == MAX_CALC_RELATIVE_TERMS {
            return Err(());
        }
        let insert_at = (0..len)
            .find(|stored| self.relative_unit(*stored) as u8 >= unit as u8)
            .unwrap_or(len);
        for position in (insert_at..len).rev() {
            self.set_relative_unit(position + 1, self.relative_unit(position));
        }
        self.relative_values
            .copy_within(insert_at..len, insert_at + 1);
        self.set_relative_unit(insert_at, unit);
        self.relative_values[insert_at] = value;
        self.set_relative_len(len + 1);
        Ok(())
    }

    pub(crate) fn add_relative_terms(&mut self, other: Self) -> Result<(), ()> {
        for (unit, value) in other.relative_terms() {
            self.add_relative(unit, value)?;
        }
        Ok(())
    }

    pub(crate) fn scale_relative(&mut self, factor: f32) {
        let len = self.relative_len();
        for value in &mut self.relative_values[..len] {
            *value *= factor;
        }
    }

    pub(crate) fn relative_is_finite(self) -> bool {
        self.relative_values[..self.relative_len()]
            .iter()
            .all(|value| value.is_finite())
    }

    fn relative_terms(self) -> impl Iterator<Item = (LengthUnit, f32)> {
        let len = self.relative_len();
        (0..len).map(move |position| (self.relative_unit(position), self.relative_values[position]))
    }

    fn relative_len(self) -> usize {
        (self.relative_meta() >> RELATIVE_LEN_SHIFT) as usize
    }

    fn set_relative_len(&mut self, len: usize) {
        let indices = self.relative_meta() & ((1_u64 << RELATIVE_LEN_SHIFT) - 1);
        self.set_relative_meta(indices | ((len as u64) << RELATIVE_LEN_SHIFT));
    }

    fn relative_unit(self, position: usize) -> LengthUnit {
        let code = (self.relative_meta() >> (position * RELATIVE_UNIT_BITS)) & RELATIVE_UNIT_MASK;
        LengthUnit::from_code(code as u8)
    }

    fn set_relative_unit(&mut self, position: usize, unit: LengthUnit) {
        let shift = position * RELATIVE_UNIT_BITS;
        let mut meta = self.relative_meta();
        meta &= !(RELATIVE_UNIT_MASK << shift);
        meta |= u64::from(unit as u8) << shift;
        self.set_relative_meta(meta);
    }

    fn relative_meta(self) -> u64 {
        u64::from(self.relative_meta[0]) | (u64::from(self.relative_meta[1]) << 32)
    }

    fn set_relative_meta(&mut self, meta: u64) {
        self.relative_meta = [meta as u32, (meta >> 32) as u32];
    }

    fn remove_relative(&mut self, position: usize) {
        let len = self.relative_len();
        for stored in position + 1..len {
            self.set_relative_unit(stored - 1, self.relative_unit(stored));
        }
        self.relative_values
            .copy_within(position + 1..len, position);
        self.set_relative_unit(len - 1, LengthUnit::Px);
        self.relative_values[len - 1] = 0.0;
        self.set_relative_len(len - 1);
    }

    fn resolve_relative(mut self, environment: RelativeLengthEnvironment) -> Self {
        for (unit, value) in [
            (LengthUnit::Em, &mut self.em),
            (LengthUnit::Rem, &mut self.rem),
        ] {
            if *value != 0.0
                && let Some(px) = unit.resolve(*value, environment)
            {
                self.px += px;
                *value = 0.0;
            }
        }
        let mut position = 0;
        while position < self.relative_len() {
            let value = self.relative_values[position];
            if let Some(px) = self.relative_unit(position).resolve(value, environment) {
                self.px += px;
                self.remove_relative(position);
            } else {
                position += 1;
            }
        }
        self.px = within_layout(self.px);
        self
    }

    fn is_length(self) -> bool {
        self.percentage == 0.0
            && self.em == 0.0
            && self.rem == 0.0
            && !self.has_unresolved_relative()
    }

    pub(super) fn has_unresolved_relative(self) -> bool {
        self.relative_len() != 0
    }
}

impl fmt::Display for CalcLengthPercentage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut lengths = [
            (LengthUnit::Em, self.em),
            (LengthUnit::Px, self.px),
            (LengthUnit::Rem, self.rem),
        ]
        .into_iter()
        .chain(self.relative_terms())
        .map(|(unit, value)| (unit.suffix(), value))
        .collect::<Vec<_>>();
        lengths.sort_by_key(|(unit, _)| *unit);
        let terms = std::iter::once(("%", super::percentage_number(self.percentage)))
            .chain(lengths)
            .filter(|(_, value)| *value != 0.0);
        formatter.write_str("calc(")?;
        let mut wrote = false;
        for (unit, value) in terms {
            formatter.write_str(match (wrote, value.is_sign_negative()) {
                (true, true) => " - ",
                (true, false) => " + ",
                (false, true) => "-",
                (false, false) => "",
            })?;
            write!(formatter, "{}{unit}", format_number(value.abs()))?;
            wrote = true;
        }
        if !wrote {
            formatter.write_str("0px")?;
        }
        formatter.write_str(")")
    }
}

pub(crate) const MAX_MATH_LEAVES: usize = 8;
pub(crate) const MAX_MATH_TOKENS: usize = 24;
const MATH_LEAF_BITS: usize = 6;
const MATH_TIME: u8 = 55;
const MATH_SIBLING_INDEX: u8 = 56;
const MATH_SIBLING_COUNT: u8 = 57;
const MATH_ANGLE: u8 = 58;
const MATH_ROUNDING_STRATEGY: u8 = 59;
const MATH_NUMBER: u8 = 60;
const MATH_PERCENTAGE: u8 = 61;
const MATH_NONE: u8 = 62;
const MATH_TOKEN_CODES: u32 = 40;
const MATH_TOKENS_PER_WORD: usize = 6;
const MATH_LEAF_LEN_SHIFT: usize = 16;
const MATH_TOKEN_LEN_SHIFT: usize = 24;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum RoundingStrategy {
    Nearest,
    Up,
    Down,
    ToZero,
}

impl fmt::Display for RoundingStrategy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Nearest => "nearest",
            Self::Up => "up",
            Self::Down => "down",
            Self::ToZero => "to-zero",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MathOperand {
    Number(f32),
    Length(Length),
    Percentage(f32),
    Angle(f32),
    Time(f32),
    RoundingStrategy(RoundingStrategy),
    SiblingIndex,
    SiblingCount,
    None,
}

impl MathOperand {
    fn has_percentage(self) -> bool {
        matches!(self, Self::Percentage(_))
    }

    fn resolve_font_relative(self, em: f32, rem: f32) -> Self {
        match self {
            Self::Length(length) if !length.unit.is_relative() => {
                Self::Length(Length::px(length.unit.to_px(length.value, em, rem)))
            },
            _ => self,
        }
    }

    fn resolve_relative(self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Length(length) => length
                .unit
                .resolve(length.value, environment)
                .map_or(self, |px| Self::Length(Length::px(px))),
            Self::SiblingIndex => environment.tree_counts.index().map_or(self, Self::Number),
            Self::SiblingCount => environment.tree_counts.count().map_or(self, Self::Number),
            _ => self,
        }
    }
}

impl fmt::Display for MathOperand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(value) => formatter.write_str(&format_term(*value, "")),
            Self::Length(length) => length.fmt(formatter),
            Self::Percentage(value) => write!(
                formatter,
                "{}%",
                format_number(super::percentage_number(*value))
            ),
            Self::Angle(value) => write!(formatter, "{}rad", format_number(*value)),
            Self::Time(value) => write!(formatter, "{}ms", format_number(*value)),
            Self::RoundingStrategy(strategy) => strategy.fmt(formatter),
            Self::SiblingIndex => formatter.write_str("sibling-index()"),
            Self::SiblingCount => formatter.write_str("sibling-count()"),
            Self::None => formatter.write_str("none"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MathOperation {
    Add,
    Subtract,
    Multiply,
    Divide,
    Min,
    Max,
    Clamp,
    Round,
    Mod,
    Rem,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Pow,
    Sqrt,
    Hypot,
    Ln,
    Log,
    Exp,
    Abs,
    Sign,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MathToken {
    Operand(u8),
    Operation(MathOperation),
}

impl MathToken {
    const fn code(self) -> u8 {
        match self {
            Self::Operand(index) => index,
            Self::Operation(MathOperation::Add) => 8,
            Self::Operation(MathOperation::Subtract) => 9,
            Self::Operation(MathOperation::Multiply) => 10,
            Self::Operation(MathOperation::Divide) => 11,
            Self::Operation(MathOperation::Min) => 12,
            Self::Operation(MathOperation::Max) => 13,
            Self::Operation(MathOperation::Clamp) => 14,
            Self::Operation(MathOperation::Round) => 15,
            Self::Operation(MathOperation::Mod) => 16,
            Self::Operation(MathOperation::Rem) => 17,
            Self::Operation(MathOperation::Sin) => 18,
            Self::Operation(MathOperation::Cos) => 19,
            Self::Operation(MathOperation::Tan) => 20,
            Self::Operation(MathOperation::Asin) => 21,
            Self::Operation(MathOperation::Acos) => 22,
            Self::Operation(MathOperation::Atan) => 23,
            Self::Operation(MathOperation::Atan2) => 24,
            Self::Operation(MathOperation::Pow) => 25,
            Self::Operation(MathOperation::Sqrt) => 26,
            Self::Operation(MathOperation::Hypot) => 27,
            Self::Operation(MathOperation::Ln) => 28,
            Self::Operation(MathOperation::Log) => 29,
            Self::Operation(MathOperation::Exp) => 30,
            Self::Operation(MathOperation::Abs) => 31,
            Self::Operation(MathOperation::Sign) => 32,
        }
    }

    const fn from_code(code: u8) -> Self {
        match code {
            0..=7 => Self::Operand(code),
            8 => Self::Operation(MathOperation::Add),
            9 => Self::Operation(MathOperation::Subtract),
            10 => Self::Operation(MathOperation::Multiply),
            11 => Self::Operation(MathOperation::Divide),
            12 => Self::Operation(MathOperation::Min),
            13 => Self::Operation(MathOperation::Max),
            14 => Self::Operation(MathOperation::Clamp),
            15 => Self::Operation(MathOperation::Round),
            16 => Self::Operation(MathOperation::Mod),
            17 => Self::Operation(MathOperation::Rem),
            18 => Self::Operation(MathOperation::Sin),
            19 => Self::Operation(MathOperation::Cos),
            20 => Self::Operation(MathOperation::Tan),
            21 => Self::Operation(MathOperation::Asin),
            22 => Self::Operation(MathOperation::Acos),
            23 => Self::Operation(MathOperation::Atan),
            24 => Self::Operation(MathOperation::Atan2),
            25 => Self::Operation(MathOperation::Pow),
            26 => Self::Operation(MathOperation::Sqrt),
            27 => Self::Operation(MathOperation::Hypot),
            28 => Self::Operation(MathOperation::Ln),
            29 => Self::Operation(MathOperation::Log),
            30 => Self::Operation(MathOperation::Exp),
            31 => Self::Operation(MathOperation::Abs),
            32 => Self::Operation(MathOperation::Sign),
            _ => panic!("invalid math token"),
        }
    }

    const fn arity(self) -> usize {
        match self {
            Self::Operand(_) => 0,
            Self::Operation(MathOperation::Clamp | MathOperation::Round) => 3,
            Self::Operation(
                MathOperation::Sin
                | MathOperation::Cos
                | MathOperation::Tan
                | MathOperation::Asin
                | MathOperation::Acos
                | MathOperation::Atan
                | MathOperation::Sqrt
                | MathOperation::Ln
                | MathOperation::Exp
                | MathOperation::Abs
                | MathOperation::Sign,
            ) => 1,
            Self::Operation(_) => 2,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum EvaluatedMath {
    Value(f32),
    Strategy(RoundingStrategy),
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct MathLengthPercentage {
    leaf_meta: [u32; 2],
    leaf_values: [f32; MAX_MATH_LEAVES],
    program: [u32; 4],
}

impl PartialEq for MathLengthPercentage {
    fn eq(&self, other: &Self) -> bool {
        let bits = |math: &Self| math.leaf_values.map(f32::to_bits);
        self.leaf_meta == other.leaf_meta
            && self.program == other.program
            && bits(self) == bits(other)
    }
}

impl MathLengthPercentage {
    pub(crate) fn new(leaves: &[MathOperand], tokens: &[MathToken]) -> Result<Self, ParseError> {
        if leaves.is_empty()
            || leaves.len() > MAX_MATH_LEAVES
            || tokens.is_empty()
            || tokens.len() > MAX_MATH_TOKENS
        {
            return Err(ParseError::expected(
                "a math expression with at most eight leaves and twenty-four tokens",
            ));
        }
        let mut stored = Self {
            leaf_meta: [0; 2],
            leaf_values: [0.0; MAX_MATH_LEAVES],
            program: [0; 4],
        };
        for (index, operand) in leaves.iter().copied().enumerate() {
            stored.set_operand(index, operand);
        }
        for (index, token) in tokens.iter().copied().enumerate() {
            stored.set_token(index, token);
        }
        stored.leaf_meta[1] |= (leaves.len() as u32) << MATH_LEAF_LEN_SHIFT;
        stored.leaf_meta[1] |= (tokens.len() as u32) << MATH_TOKEN_LEN_SHIFT;
        Ok(stored)
    }

    fn operand(self, index: usize) -> MathOperand {
        let code = packed_value(&self.leaf_meta, index * MATH_LEAF_BITS, MATH_LEAF_BITS);
        match code {
            MATH_NUMBER => MathOperand::Number(self.leaf_values[index]),
            MATH_PERCENTAGE => MathOperand::Percentage(self.leaf_values[index]),
            MATH_ANGLE => MathOperand::Angle(self.leaf_values[index]),
            MATH_ROUNDING_STRATEGY => {
                MathOperand::RoundingStrategy(match self.leaf_values[index] as u8 {
                    0 => RoundingStrategy::Nearest,
                    1 => RoundingStrategy::Up,
                    2 => RoundingStrategy::Down,
                    3 => RoundingStrategy::ToZero,
                    _ => panic!("invalid rounding strategy"),
                })
            },
            MATH_TIME => MathOperand::Time(self.leaf_values[index]),
            MATH_SIBLING_INDEX => MathOperand::SiblingIndex,
            MATH_SIBLING_COUNT => MathOperand::SiblingCount,
            MATH_NONE => MathOperand::None,
            unit => MathOperand::Length(Length {
                value: self.leaf_values[index],
                unit: LengthUnit::from_code(unit),
            }),
        }
    }

    fn set_operand(&mut self, index: usize, operand: MathOperand) {
        let (code, value) = match operand {
            MathOperand::Number(value) => (MATH_NUMBER, value),
            MathOperand::Length(length) => (length.unit as u8, length.value),
            MathOperand::Percentage(value) => (MATH_PERCENTAGE, value),
            MathOperand::Angle(value) => (MATH_ANGLE, value),
            MathOperand::Time(value) => (MATH_TIME, value),
            MathOperand::RoundingStrategy(strategy) => {
                (MATH_ROUNDING_STRATEGY, strategy as u8 as f32)
            },
            MathOperand::SiblingIndex => (MATH_SIBLING_INDEX, 0.0),
            MathOperand::SiblingCount => (MATH_SIBLING_COUNT, 0.0),
            MathOperand::None => (MATH_NONE, 0.0),
        };
        set_packed_value(
            &mut self.leaf_meta,
            index * MATH_LEAF_BITS,
            MATH_LEAF_BITS,
            code,
        );
        self.leaf_values[index] = value;
    }

    fn tokens(self) -> impl Iterator<Item = MathToken> {
        (0..self.token_len()).map(move |index| self.token(index))
    }

    fn token(self, index: usize) -> MathToken {
        let word = self.program[index / MATH_TOKENS_PER_WORD];
        MathToken::from_code((word / math_token_place(index) % MATH_TOKEN_CODES) as u8)
    }

    fn set_token(&mut self, index: usize, token: MathToken) {
        let previous = u32::from(self.token(index).code());
        let word = &mut self.program[index / MATH_TOKENS_PER_WORD];
        *word -= previous * math_token_place(index);
        *word += u32::from(token.code()) * math_token_place(index);
    }

    fn has_percentage(self) -> bool {
        (0..self.leaf_len()).any(|index| self.operand(index).has_percentage())
    }

    pub(super) fn resolve_font_relative(mut self, em: f32, rem: f32) -> Self {
        for index in 0..self.leaf_len() {
            self.set_operand(index, self.operand(index).resolve_font_relative(em, rem));
        }
        self
    }

    pub(super) fn resolve_relative(mut self, environment: RelativeLengthEnvironment) -> Self {
        for index in 0..self.leaf_len() {
            self.set_operand(index, self.operand(index).resolve_relative(environment));
        }
        self
    }

    fn leaf_len(self) -> usize {
        ((self.leaf_meta[1] >> MATH_LEAF_LEN_SHIFT) & u32::from(u8::MAX)) as usize
    }

    fn token_len(self) -> usize {
        ((self.leaf_meta[1] >> MATH_TOKEN_LEN_SHIFT) & u32::from(u8::MAX)) as usize
    }

    pub(super) fn absolute(self) -> Option<f32> {
        self.evaluate(|operand| match operand {
            MathOperand::Number(value) => Some(EvaluatedMath::Value(value)),
            MathOperand::Length(Length {
                value,
                unit: LengthUnit::Px,
            }) => Some(EvaluatedMath::Value(value)),
            MathOperand::Angle(value) | MathOperand::Time(value) => {
                Some(EvaluatedMath::Value(value))
            },
            MathOperand::RoundingStrategy(strategy) => Some(EvaluatedMath::Strategy(strategy)),
            MathOperand::None => Some(EvaluatedMath::None),
            MathOperand::Length(_)
            | MathOperand::Percentage(_)
            | MathOperand::SiblingIndex
            | MathOperand::SiblingCount => None,
        })
    }

    pub(super) fn percentage_of(self, percentage_basis: f32) -> Option<f32> {
        self.evaluate(|operand| match operand {
            MathOperand::Number(value) => Some(EvaluatedMath::Value(value)),
            MathOperand::Percentage(value) => Some(EvaluatedMath::Value(value * percentage_basis)),
            MathOperand::RoundingStrategy(strategy) => Some(EvaluatedMath::Strategy(strategy)),
            MathOperand::None => Some(EvaluatedMath::None),
            MathOperand::Length(_)
            | MathOperand::Angle(_)
            | MathOperand::Time(_)
            | MathOperand::SiblingIndex
            | MathOperand::SiblingCount => None,
        })
    }

    fn specified_absolute_px(self) -> Option<f32> {
        self.evaluate(|operand| match operand {
            MathOperand::Number(value) => Some(EvaluatedMath::Value(value)),
            MathOperand::Length(length)
                if !length.unit.is_relative()
                    && !matches!(length.unit, LengthUnit::Em | LengthUnit::Rem) =>
            {
                Some(EvaluatedMath::Value(length.unit.to_px(
                    length.value,
                    0.0,
                    0.0,
                )))
            },
            MathOperand::Angle(value) | MathOperand::Time(value) => {
                Some(EvaluatedMath::Value(value))
            },
            MathOperand::RoundingStrategy(strategy) => Some(EvaluatedMath::Strategy(strategy)),
            MathOperand::None => Some(EvaluatedMath::None),
            MathOperand::Length(_)
            | MathOperand::Percentage(_)
            | MathOperand::SiblingIndex
            | MathOperand::SiblingCount => None,
        })
    }

    fn to_px(self, em: f32, rem: f32, percentage_basis: f32) -> f32 {
        let value = self.evaluate(|operand| match operand {
            MathOperand::Number(value) => Some(EvaluatedMath::Value(value)),
            MathOperand::Length(length) => Some(EvaluatedMath::Value(length.unit.to_px(
                length.value,
                em,
                rem,
            ))),
            MathOperand::Percentage(value) => Some(EvaluatedMath::Value(value * percentage_basis)),
            MathOperand::Angle(value) | MathOperand::Time(value) => {
                Some(EvaluatedMath::Value(value))
            },
            MathOperand::RoundingStrategy(strategy) => Some(EvaluatedMath::Strategy(strategy)),
            MathOperand::None => Some(EvaluatedMath::None),
            MathOperand::SiblingIndex | MathOperand::SiblingCount => None,
        });
        debug_assert!(value.is_some(), "math used before its operands are known: {self}");
        value.unwrap_or(0.0)
    }

    fn evaluate(
        self,
        mut resolve: impl FnMut(MathOperand) -> Option<EvaluatedMath>,
    ) -> Option<f32> {
        let mut stack = [EvaluatedMath::None; MAX_MATH_TOKENS];
        let mut len = 0;
        for token in self.tokens() {
            match token {
                MathToken::Operand(index) => {
                    if len == stack.len() {
                        return None;
                    }
                    stack[len] = resolve(self.operand(usize::from(index)))?;
                    len += 1;
                },
                MathToken::Operation(operation) => {
                    let arity = MathToken::Operation(operation).arity();
                    if len < arity {
                        return None;
                    }
                    let start = len - arity;
                    let result = match operation {
                        MathOperation::Clamp => {
                            let minimum = evaluated_bound(stack[start], f32::NEG_INFINITY)?;
                            let value = evaluated_value(stack[start + 1])?;
                            let maximum = evaluated_bound(stack[start + 2], f32::INFINITY)?;
                            EvaluatedMath::Value(greater(lesser(value, maximum), minimum))
                        },
                        MathOperation::Round => {
                            let strategy = evaluated_strategy(stack[start])?;
                            let value = evaluated_value(stack[start + 1])?;
                            let step = evaluated_value(stack[start + 2])?;
                            EvaluatedMath::Value(rounded(strategy, value, step))
                        },
                        MathOperation::Sin
                        | MathOperation::Cos
                        | MathOperation::Tan
                        | MathOperation::Asin
                        | MathOperation::Acos
                        | MathOperation::Atan
                        | MathOperation::Sqrt
                        | MathOperation::Ln
                        | MathOperation::Exp
                        | MathOperation::Abs
                        | MathOperation::Sign => {
                            let value = evaluated_value(stack[start])?;
                            EvaluatedMath::Value(match operation {
                                MathOperation::Sin => value.sin(),
                                MathOperation::Cos => value.cos(),
                                MathOperation::Tan => value.tan(),
                                MathOperation::Asin => value.asin(),
                                MathOperation::Acos => value.acos(),
                                MathOperation::Atan => value.atan(),
                                MathOperation::Sqrt => value.sqrt(),
                                MathOperation::Ln => value.ln(),
                                MathOperation::Exp => value.exp(),
                                MathOperation::Abs => value.abs(),
                                MathOperation::Sign if value == 0.0 => value,
                                MathOperation::Sign => value.signum(),
                                _ => unreachable!(),
                            })
                        },
                        operation => {
                            let left = evaluated_value(stack[start])?;
                            let right = evaluated_value(stack[start + 1])?;
                            let value = match operation {
                                MathOperation::Add => left + right,
                                MathOperation::Subtract => left - right,
                                MathOperation::Multiply => left * right,
                                MathOperation::Divide => left / right,
                                MathOperation::Min => lesser(left, right),
                                MathOperation::Max => greater(left, right),
                                MathOperation::Mod => modulus(left, right),
                                MathOperation::Rem => left % right,
                                MathOperation::Atan2 => left.atan2(right),
                                MathOperation::Pow => left.powf(right),
                                MathOperation::Hypot => left.hypot(right),
                                MathOperation::Log => left.log(right),
                                MathOperation::Clamp
                                | MathOperation::Round
                                | MathOperation::Sin
                                | MathOperation::Cos
                                | MathOperation::Tan
                                | MathOperation::Asin
                                | MathOperation::Acos
                                | MathOperation::Atan
                                | MathOperation::Sqrt
                                | MathOperation::Ln
                                | MathOperation::Exp
                                | MathOperation::Abs
                                | MathOperation::Sign => unreachable!(),
                            };
                            EvaluatedMath::Value(value)
                        },
                    };
                    stack[start] = result;
                    len = start + 1;
                },
            }
        }
        if len != 1 {
            return None;
        }
        evaluated_value(stack[0])
    }

    fn expression_string(self) -> Option<String> {
        let mut stack = Vec::with_capacity(MAX_MATH_LEAVES);
        for token in self.tokens() {
            match token {
                MathToken::Operand(index) => {
                    stack.push(self.operand(usize::from(index)).to_string())
                },
                MathToken::Operation(operation) => {
                    let arity = MathToken::Operation(operation).arity();
                    if stack.len() < arity {
                        return None;
                    }
                    let start = stack.len() - arity;
                    let result = match operation {
                        MathOperation::Clamp => format!(
                            "clamp({}, {}, {})",
                            stack[start],
                            stack[start + 1],
                            stack[start + 2]
                        ),
                        MathOperation::Round => format!(
                            "round({}, {}, {})",
                            stack[start],
                            stack[start + 1],
                            stack[start + 2]
                        ),
                        MathOperation::Add
                        | MathOperation::Subtract
                        | MathOperation::Multiply
                        | MathOperation::Divide => {
                            let separator = match operation {
                                MathOperation::Add => " + ",
                                MathOperation::Subtract => " - ",
                                MathOperation::Multiply => " * ",
                                MathOperation::Divide => " / ",
                                _ => unreachable!(),
                            };
                            format!("calc({}{separator}{})", stack[start], stack[start + 1])
                        },
                        operation => {
                            let function = match operation {
                                MathOperation::Min => "min",
                                MathOperation::Max => "max",
                                MathOperation::Mod => "mod",
                                MathOperation::Rem => "rem",
                                MathOperation::Sin => "sin",
                                MathOperation::Cos => "cos",
                                MathOperation::Tan => "tan",
                                MathOperation::Asin => "asin",
                                MathOperation::Acos => "acos",
                                MathOperation::Atan => "atan",
                                MathOperation::Atan2 => "atan2",
                                MathOperation::Pow => "pow",
                                MathOperation::Sqrt => "sqrt",
                                MathOperation::Hypot => "hypot",
                                MathOperation::Ln | MathOperation::Log => "log",
                                MathOperation::Exp => "exp",
                                MathOperation::Abs => "abs",
                                MathOperation::Sign => "sign",
                                _ => unreachable!(),
                            };
                            let arguments = stack[start..]
                                .iter()
                                .take(arity)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!("{function}({arguments})")
                        },
                    };
                    stack.truncate(start);
                    stack.push(result);
                },
            }
        }
        (stack.len() == 1).then(|| stack.remove(0))
    }
}

const LARGEST_LAYOUT_LENGTH: f32 = (1 << 25) as f32;

pub(in crate::values) fn within_layout(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(-LARGEST_LAYOUT_LENGTH, LARGEST_LAYOUT_LENGTH)
    }
}

fn lesser(left: f32, right: f32) -> f32 {
    if left.is_nan() || right.is_nan() {
        f32::NAN
    } else {
        left.min(right)
    }
}

fn greater(left: f32, right: f32) -> f32 {
    -lesser(-left, -right)
}

fn rounded(strategy: RoundingStrategy, value: f32, step: f32) -> f32 {
    let step = step.abs();
    if step.is_infinite() && value.is_finite() {
        return match strategy {
            RoundingStrategy::Up if value > 0.0 => f32::INFINITY,
            RoundingStrategy::Down if value < 0.0 => f32::NEG_INFINITY,
            _ => 0.0_f32.copysign(value),
        };
    }
    if value.is_infinite() && step.is_finite() && step != 0.0 {
        return value;
    }
    let quotient = value / step;
    step * match strategy {
        RoundingStrategy::Nearest => (quotient + 0.5).floor(),
        RoundingStrategy::Up => quotient.ceil(),
        RoundingStrategy::Down => quotient.floor(),
        RoundingStrategy::ToZero => quotient.trunc(),
    }
}

fn modulus(value: f32, step: f32) -> f32 {
    if step.is_infinite() && value.is_finite() {
        return if value == 0.0 || (value < 0.0) == (step < 0.0) {
            value
        } else {
            f32::NAN
        };
    }
    value - step * (value / step).floor()
}

fn evaluated_value(value: EvaluatedMath) -> Option<f32> {
    match value {
        EvaluatedMath::Value(value) => Some(value),
        EvaluatedMath::Strategy(_) | EvaluatedMath::None => None,
    }
}

fn evaluated_strategy(value: EvaluatedMath) -> Option<RoundingStrategy> {
    match value {
        EvaluatedMath::Strategy(strategy) => Some(strategy),
        EvaluatedMath::Value(_) | EvaluatedMath::None => None,
    }
}

fn evaluated_bound(value: EvaluatedMath, none: f32) -> Option<f32> {
    match value {
        EvaluatedMath::Value(value) => Some(value),
        EvaluatedMath::None => Some(none),
        EvaluatedMath::Strategy(_) => None,
    }
}

const fn math_token_place(index: usize) -> u32 {
    MATH_TOKEN_CODES.pow((index % MATH_TOKENS_PER_WORD) as u32)
}

fn packed_value(words: &[u32], bit: usize, width: usize) -> u8 {
    let word = bit / u32::BITS as usize;
    let shift = bit % u32::BITS as usize;
    let low = u64::from(words[word]);
    let high = words.get(word + 1).copied().map(u64::from).unwrap_or(0);
    (((low | (high << u32::BITS)) >> shift) & ((1_u64 << width) - 1)) as u8
}

fn set_packed_value(words: &mut [u32], bit: usize, width: usize, value: u8) {
    let word = bit / u32::BITS as usize;
    let shift = bit % u32::BITS as usize;
    let high = words.get(word + 1).copied().map(u64::from).unwrap_or(0);
    let pair = u64::from(words[word]) | (high << u32::BITS);
    let mask = ((1_u64 << width) - 1) << shift;
    let updated = (pair & !mask) | (u64::from(value) << shift);
    words[word] = updated as u32;
    if shift + width > u32::BITS as usize {
        words[word + 1] = (updated >> u32::BITS) as u32;
    }
}

impl fmt::Display for MathLengthPercentage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(value) = self.specified_absolute_px() {
            return write!(formatter, "calc({})", format_term(value, "px"));
        }
        if let Some(share) = self.percentage_of(1.0)
            && !share.is_finite()
        {
            return write!(formatter, "calc({})", format_term(share, "%"));
        }
        formatter.write_str(
            &self
                .expression_string()
                .unwrap_or_else(|| "calc(0px)".to_owned()),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LengthPercentage {
    Zero,
    Length(Length),
    Percentage(f32),
    Calc(CalcLengthPercentage),
    Math(MathLengthPercentage),
}

impl LengthPercentage {
    pub const ZERO: Self = Self::Zero;

    pub fn is_zero_length(self) -> bool {
        match self {
            Self::Zero => true,
            Self::Length(length) => length.value == 0.0,
            Self::Percentage(_) | Self::Calc(_) | Self::Math(_) => false,
        }
    }

    pub(crate) fn absolute_px(self) -> Option<f32> {
        match self {
            Self::Zero => Some(0.0),
            Self::Length(length) if length.unit.is_absolute() => {
                Some(length.unit.to_px(length.value, 0.0, 0.0))
            },
            Self::Calc(calc) if calc.is_length() => Some(calc.px),
            Self::Length(_) | Self::Percentage(_) | Self::Calc(_) | Self::Math(_) => None,
        }
    }

    pub(crate) fn from_far_edge(self) -> Self {
        match self {
            Self::Zero => Self::Percentage(1.0),
            Self::Percentage(value) => Self::Percentage(1.0 - value),
            offset => format!("calc(100% - {offset})").parse().unwrap_or(self),
        }
    }

    pub fn has_percentage(self) -> bool {
        match self {
            Self::Percentage(_) => true,
            Self::Calc(calc) => calc.percentage != 0.0,
            Self::Math(math) => math.has_percentage(),
            Self::Zero | Self::Length(_) => false,
        }
    }

    pub fn resolve_font_relative(self, em: f32, rem: f32) -> Self {
        match self {
            Self::Zero | Self::Percentage(_) => self,
            Self::Length(length) if !length.unit.is_relative() => {
                Self::Length(Length::px(length.unit.to_px(length.value, em, rem)))
            },
            Self::Length(_) => self,
            Self::Calc(calc) => {
                let resolved = CalcLengthPercentage {
                    percentage: calc.percentage,
                    px: calc.px + calc.em * em + calc.rem * rem,
                    em: 0.0,
                    rem: 0.0,
                    ..calc
                };
                if resolved.is_length() {
                    Self::Length(Length::px(within_layout(resolved.px)))
                } else {
                    Self::Calc(resolved)
                }
            },
            Self::Math(math) => Self::settled(math.resolve_font_relative(em, rem)),
        }
    }

    pub fn resolve_viewport(self, viewport_width: f32, viewport_height: f32) -> Self {
        self.resolve_relative(RelativeLengthEnvironment::uniform_viewport(
            viewport_width,
            viewport_height,
        ))
    }

    pub fn resolve_relative(self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Length(length) => Self::Length(length.resolve_relative(environment)),
            Self::Calc(calc) => {
                let resolved = calc.resolve_relative(environment);
                if resolved.is_length() {
                    Self::Length(Length::px(resolved.px))
                } else {
                    Self::Calc(resolved)
                }
            },
            Self::Math(math) => Self::settled(math.resolve_relative(environment)),
            Self::Zero | Self::Percentage(_) => self,
        }
    }

    fn settled(math: MathLengthPercentage) -> Self {
        math.absolute().map_or(Self::Math(math), |px| {
            Self::Length(Length::px(within_layout(px)))
        })
    }

    pub fn to_px(self, em: f32, rem: f32, percentage_basis: f32) -> f32 {
        within_layout(match self {
            Self::Zero => 0.0,
            Self::Length(length) => length.unit.to_px(length.value, em, rem),
            Self::Percentage(value) => value * percentage_basis,
            Self::Calc(calc) => {
                let relative = calc
                    .relative_terms()
                    .map(|(unit, value)| unit.to_px(value, em, rem))
                    .sum::<f32>();
                calc.percentage * percentage_basis
                    + calc.px
                    + calc.em * em
                    + calc.rem * rem
                    + relative
            },
            Self::Math(math) => math.to_px(em, rem, percentage_basis),
        })
    }

    fn sum(self) -> Option<CalcLengthPercentage> {
        match self {
            Self::Zero => Some(CalcLengthPercentage::default()),
            Self::Length(length) => Some(length.into()),
            Self::Percentage(percentage) => Some(CalcLengthPercentage {
                percentage,
                ..CalcLengthPercentage::default()
            }),
            Self::Calc(calc) => Some(calc),
            Self::Math(_) => None,
        }
    }

    pub(crate) fn is_negative(self) -> bool {
        match self {
            Self::Length(length) => length.value < 0.0,
            Self::Percentage(percentage) => percentage < 0.0,
            Self::Zero | Self::Calc(_) | Self::Math(_) => false,
        }
    }

    pub(crate) fn not_negative(self) -> Self {
        match self {
            Self::Length(length) => Self::Length(length.not_negative()),
            Self::Percentage(percentage) if percentage < 0.0 => Self::Percentage(0.0),
            Self::Calc(calc) if calc.is_length() => {
                Self::Length(Length::px(calc.px).not_negative())
            },
            value => value,
        }
    }
}

impl Interpolate for LengthPercentage {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (*self, *to) {
            (from, to) if from == to || progress == 0.0 => return Some(from),
            (_, to) if progress == 1.0 => return Some(to),
            (Self::Percentage(from), Self::Percentage(to)) => {
                return Some(Self::Percentage(weighted(from, to, progress)));
            },
            (Self::Length(from), Self::Length(to)) => {
                if let Some(length) = from.between(&to, progress) {
                    return Some(Self::Length(length));
                }
            },
            _ => {},
        }
        let (from, to) = (self.sum()?, to.sum()?);
        let mixed = from
            .scale((1.0 - progress) as f32)?
            .plus(to.scale(progress as f32)?)?;
        Some(Self::from(CalcLengthPercentage {
            percentage: weighted(from.percentage, to.percentage, progress),
            px: weighted(from.px, to.px, progress),
            ..mixed
        }))
    }
}

impl From<CalcLengthPercentage> for LengthPercentage {
    fn from(calc: CalcLengthPercentage) -> Self {
        let percentage = CalcLengthPercentage {
            percentage: calc.percentage,
            ..CalcLengthPercentage::default()
        };
        if calc.is_length() {
            Self::Length(Length::px(calc.px))
        } else if calc == percentage {
            Self::Percentage(calc.percentage)
        } else {
            Self::Calc(calc)
        }
    }
}

fn parse_atomic(input: &str) -> Result<LengthPercentage, ParseError> {
    if input == "0" || input == "+0" || input == "-0" {
        return Ok(LengthPercentage::Zero);
    }
    let percentage = whole(input, |parser| {
        parser.skip_whitespace();
        let start = parser.position();
        let Token::Percentage { .. } = parser.next().ok()? else {
            return None;
        };
        let number = parser.slice_from(start).strip_suffix('%')?;
        number.parse::<f32>().ok()
    });
    if let Some(number) = percentage {
        return Ok(LengthPercentage::Percentage(representable(number) / 100.0));
    }
    input.parse::<Length>().map(|length| {
        if length == Length::ZERO {
            LengthPercentage::Zero
        } else {
            LengthPercentage::Length(length)
        }
    })
}

impl FromStr for LengthPercentage {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("calc("))
        {
            return super::calc::parse_length_percentage(input)
                .map(Self::Calc)
                .or_else(|_| super::calc::parse_math(input).map(Self::Math));
        }
        if [
            "min(", "max(", "clamp(", "round(", "mod(", "rem(", "sin(", "cos(", "tan(", "asin(",
            "acos(", "atan(", "atan2(", "pow(", "sqrt(", "hypot(", "log(", "exp(", "abs(", "sign(",
        ]
        .iter()
        .any(|function| {
            input
                .get(..function.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(function))
        }) {
            return super::calc::parse_math(input).map(Self::Math);
        }
        parse_atomic(input)
    }
}

impl fmt::Display for LengthPercentage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zero => formatter.write_str("0px"),
            Self::Length(length) => length.fmt(formatter),
            Self::Percentage(value) => write!(
                formatter,
                "{}%",
                format_number(super::percentage_number(*value))
            ),
            Self::Calc(calc) => calc.fmt(formatter),
            Self::Math(math) => math.fmt(formatter),
        }
    }
}
