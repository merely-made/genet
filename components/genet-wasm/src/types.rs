use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Top {
    Func,
    Extern,
    Any,
    Exn,
}

impl Top {
    fn name(self) -> &'static str {
        match self {
            Self::Func => "func",
            Self::Extern => "extern",
            Self::Any => "any",
            Self::Exn => "exn",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [Self::Func, Self::Extern, Self::Any, Self::Exn]
            .into_iter()
            .find(|top| top.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeapType {
    Func,
    NoFunc,
    Extern,
    NoExtern,
    Any,
    Eq,
    I31,
    Struct,
    Array,
    None,
    Exn,
    NoExn,
    Defined(u32, Top),
}

const ABSTRACT: [(HeapType, &str, &str); 12] = [
    (HeapType::Func, "func", "funcref"),
    (HeapType::NoFunc, "nofunc", "nullfuncref"),
    (HeapType::Extern, "extern", "externref"),
    (HeapType::NoExtern, "noextern", "nullexternref"),
    (HeapType::Any, "any", "anyref"),
    (HeapType::Eq, "eq", "eqref"),
    (HeapType::I31, "i31", "i31ref"),
    (HeapType::Struct, "struct", "structref"),
    (HeapType::Array, "array", "arrayref"),
    (HeapType::None, "none", "nullref"),
    (HeapType::Exn, "exn", "exnref"),
    (HeapType::NoExn, "noexn", "nullexnref"),
];

impl HeapType {
    pub fn top(self) -> Top {
        match self {
            Self::Func | Self::NoFunc => Top::Func,
            Self::Extern | Self::NoExtern => Top::Extern,
            Self::Any | Self::Eq | Self::I31 | Self::Struct | Self::Array | Self::None => Top::Any,
            Self::Exn | Self::NoExn => Top::Exn,
            Self::Defined(_, top) => top,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RefType {
    pub nullable: bool,
    pub heap: HeapType,
}

impl RefType {
    pub const FUNC: Self = Self {
        nullable: true,
        heap: HeapType::Func,
    };
    pub const EXTERN: Self = Self {
        nullable: true,
        heap: HeapType::Extern,
    };
}

impl fmt::Display for RefType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let null = if self.nullable { "null " } else { "" };
        if let HeapType::Defined(id, top) = self.heap {
            return write!(f, "(ref {null}{id} {})", top.name());
        }
        let (_, heap, short) = ABSTRACT
            .iter()
            .find(|(heap, ..)| *heap == self.heap)
            .expect("every abstract heap type is named");
        if self.nullable {
            f.write_str(short)
        } else {
            write!(f, "(ref {heap})")
        }
    }
}

impl FromStr for RefType {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        if text == "anyfunc" {
            return Ok(Self::FUNC);
        }
        if let Some((heap, ..)) = ABSTRACT.iter().find(|(_, _, short)| *short == text) {
            return Ok(Self {
                nullable: true,
                heap: *heap,
            });
        }
        let inner = text
            .strip_prefix("(ref ")
            .and_then(|rest| rest.strip_suffix(')'))
            .ok_or(())?;
        let (nullable, inner) = match inner.strip_prefix("null ") {
            Some(rest) => (true, rest),
            None => (false, inner),
        };
        let heap = match inner.split_once(' ') {
            Some((id, top)) => {
                HeapType::Defined(id.parse().map_err(drop)?, Top::parse(top).ok_or(())?)
            },
            None => ABSTRACT
                .iter()
                .find(|(_, name, _)| *name == inner)
                .map(|(heap, ..)| *heap)
                .ok_or(())?,
        };
        Ok(Self { nullable, heap })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValType {
    I32,
    I64,
    F32,
    F64,
    V128,
    Ref(RefType),
}

impl fmt::Display for ValType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::V128 => "v128",
            Self::Ref(ty) => return ty.fmt(f),
        })
    }
}

impl FromStr for ValType {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        Ok(match text {
            "i32" => Self::I32,
            "i64" => Self::I64,
            "f32" => Self::F32,
            "f64" => Self::F64,
            "v128" => Self::V128,
            other => Self::Ref(other.parse()?),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FuncType {
    pub params: Vec<ValType>,
    pub results: Vec<ValType>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub minimum: u64,
    pub maximum: Option<u64>,
    pub is64: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryType {
    pub limits: Limits,
    pub shared: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableType {
    pub element: RefType,
    pub limits: Limits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalType {
    pub content: ValType,
    pub mutable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternType {
    Func(FuncType),
    Table(TableType),
    Memory(MemoryType),
    Global(GlobalType),
    #[cfg_attr(not(feature = "wasmtime"), allow(dead_code))]
    Tag(Vec<ValType>),
}

pub fn type_list(list: &str) -> Option<Vec<ValType>> {
    list.split(',')
        .filter(|name| !name.is_empty())
        .map(|name| name.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{HeapType, RefType, Top, ValType};

    #[test]
    fn every_type_name_reads_back_as_itself() {
        let refs = super::ABSTRACT
            .iter()
            .map(|(heap, ..)| *heap)
            .chain([HeapType::Defined(7, Top::Any)])
            .flat_map(|heap| {
                [true, false].map(|nullable| ValType::Ref(RefType { nullable, heap }))
            });
        let numbers = [
            ValType::I32,
            ValType::I64,
            ValType::F32,
            ValType::F64,
            ValType::V128,
        ];
        for ty in numbers.into_iter().chain(refs) {
            assert_eq!(ty.to_string().parse(), Ok(ty), "{ty}");
        }
        assert_eq!("anyfunc".parse(), Ok(ValType::Ref(RefType::FUNC)));
        assert_eq!("(ref 3)".parse::<ValType>(), Err(()));
    }
}
