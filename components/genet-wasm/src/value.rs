use crate::types::ValType;

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    BigInt(i64),
    Text(String),
    Chars(Vec<u16>),
    Bytes(Vec<u8>),
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ret {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    BigInt(i64),
    Text(String),
    Chars(Vec<u16>),
    Bytes(Vec<u8>),
}

impl Ret {
    pub fn handle(handle: usize) -> Self {
        Self::Number(handle as f64)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    Type(String),
    Range(String),
}

pub fn type_fault<T>(message: &str) -> Result<T, Fault> {
    Err(Fault::Type(message.to_string()))
}

impl Arg {
    pub fn count(&self) -> Option<u64> {
        match self {
            Self::Number(n) if *n >= 0.0 && n.fract() == 0.0 && *n < u64::MAX as f64 => {
                Some(*n as u64)
            },
            Self::Text(text) => text.parse().ok(),
            _ => None,
        }
    }

    pub fn handle(&self) -> Option<usize> {
        match self {
            Self::Number(_) => usize::try_from(self.count()?).ok(),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn chars(&self) -> Option<Vec<u16>> {
        match self {
            Self::Text(text) => Some(text.encode_utf16().collect()),
            Self::Chars(chars) => Some(chars.clone()),
            _ => None,
        }
    }

    pub fn is_true(&self) -> bool {
        *self == Self::Bool(true)
    }
}

const FUNC: i64 = 0;
const HOST: i64 = 1;
const I31: i64 = 2;
const STRUCT: i64 = 3;
const ARRAY: i64 = 4;
const EXN: i64 = 5;
const KINDS: i64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Func(usize),
    Host(usize),
    I31(i32),
    Struct(usize),
    Array(usize),
    Exn(usize),
}

impl Token {
    pub fn encode(self) -> f64 {
        let (kind, n) = match self {
            Self::Func(handle) => (FUNC, handle as i64),
            Self::Host(slot) => (HOST, slot as i64),
            Self::I31(n) => (I31, i64::from(n)),
            Self::Struct(handle) => (STRUCT, handle as i64),
            Self::Array(handle) => (ARRAY, handle as i64),
            Self::Exn(handle) => (EXN, handle as i64),
        };
        (n * KINDS + kind) as f64
    }

    pub fn decode(token: f64) -> Option<Self> {
        if token.fract() != 0.0 || token.abs() > 2f64.powi(53) {
            return None;
        }
        let token = token as i64;
        let (kind, n) = (token.rem_euclid(KINDS), token.div_euclid(KINDS));
        if kind == I31 {
            return Some(Self::I31(i32::try_from(n).ok()?));
        }
        let n = usize::try_from(n).ok()?;
        Some(match kind {
            FUNC => Self::Func(n),
            HOST => Self::Host(n),
            STRUCT => Self::Struct(n),
            ARRAY => Self::Array(n),
            EXN => Self::Exn(n),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Val {
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    Ref(Option<Token>),
    V128,
}

fn to_int32(n: f64) -> i32 {
    if n.is_finite() {
        (n.trunc() % 4_294_967_296.0) as i64 as i32
    } else {
        0
    }
}

impl Val {
    pub fn reference(arg: &Arg) -> Option<Self> {
        match arg {
            Arg::Null => Some(Self::Ref(None)),
            Arg::Number(token) => Some(Self::Ref(Some(Token::decode(*token)?))),
            _ => None,
        }
    }

    pub fn from_arg(arg: &Arg, ty: ValType) -> Option<Self> {
        Some(match (ty, arg) {
            (ValType::I32, Arg::Number(n)) => Self::I32(to_int32(*n)),
            (ValType::I64, Arg::BigInt(n)) => Self::I64(*n),
            (ValType::F32, Arg::Number(n)) => Self::F32(*n as f32),
            (ValType::F64, Arg::Number(n)) => Self::F64(*n),
            (ValType::Ref(_), arg) => return Self::reference(arg),
            _ => return None,
        })
    }

    pub fn list(args: &[Arg], types: &[ValType]) -> Option<Vec<Self>> {
        types
            .iter()
            .enumerate()
            .map(|(i, ty)| Self::from_arg(args.get(i)?, *ty))
            .collect()
    }
}

impl From<Val> for Ret {
    fn from(value: Val) -> Self {
        match value {
            Val::I32(n) => Self::Number(f64::from(n)),
            Val::I64(n) => Self::BigInt(n),
            Val::F32(n) => Self::Number(f64::from(n)),
            Val::F64(n) => Self::Number(n),
            Val::Ref(None) => Self::Null,
            Val::Ref(Some(token)) => Self::Number(token.encode()),
            Val::V128 => Self::Undefined,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Token, to_int32};

    #[test]
    fn a_token_survives_the_trip_through_a_number() {
        for token in [
            Token::Func(0),
            Token::Host(9),
            Token::I31(-(1 << 30)),
            Token::I31(-1),
            Token::I31((1 << 30) - 1),
            Token::Struct(3),
            Token::Array(1 << 40),
            Token::Exn(12),
        ] {
            assert_eq!(Token::decode(token.encode()), Some(token));
        }
        assert_eq!(Token::decode(7.0), None);
        assert_eq!(Token::decode(-8.0), None, "a handle is never negative");
        assert_eq!(Token::decode(0.5), None);
    }

    #[test]
    fn a_number_becomes_an_i32_as_script_does_it() {
        let cases = [
            (3.9, 3),
            (-3.9, -3),
            (2_147_483_648.0, i32::MIN),
            (-2_147_483_649.0, i32::MAX),
            (4_294_967_295.0, -1),
            (1e300, 0),
            (f64::NAN, 0),
            (f64::NEG_INFINITY, 0),
        ];
        for (n, expected) in cases {
            assert_eq!(to_int32(n), expected, "{n}");
        }
    }
}
