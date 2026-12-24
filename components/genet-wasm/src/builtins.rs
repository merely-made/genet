use std::collections::HashSet;

use crate::runtime::{Import, Runtime};
use crate::types::{ExternType, FuncType, HeapType, RefType, ValType};

#[derive(Clone, Copy)]
enum Slot {
    I32,
    Extern,
    String,
    Chars,
}

const STRING_SETS: [&str; 2] = ["js/string", "js-string"];

const STRINGS: [(&str, &[Slot], Slot); 13] = [
    ("cast", &[Slot::Extern], Slot::String),
    ("test", &[Slot::Extern], Slot::I32),
    (
        "fromCharCodeArray",
        &[Slot::Chars, Slot::I32, Slot::I32],
        Slot::String,
    ),
    (
        "intoCharCodeArray",
        &[Slot::Extern, Slot::Chars, Slot::I32],
        Slot::I32,
    ),
    ("fromCharCode", &[Slot::I32], Slot::String),
    ("fromCodePoint", &[Slot::I32], Slot::String),
    ("charCodeAt", &[Slot::Extern, Slot::I32], Slot::I32),
    ("codePointAt", &[Slot::Extern, Slot::I32], Slot::I32),
    ("length", &[Slot::Extern], Slot::I32),
    ("concat", &[Slot::Extern, Slot::Extern], Slot::String),
    (
        "substring",
        &[Slot::Extern, Slot::I32, Slot::I32],
        Slot::String,
    ),
    ("equals", &[Slot::Extern, Slot::Extern], Slot::I32),
    ("compare", &[Slot::Extern, Slot::Extern], Slot::I32),
];

const STRING: RefType = RefType {
    nullable: false,
    heap: HeapType::Extern,
};

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub constants: Option<String>,
    pub sets: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Page,
    Builtin,
    Constant,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Builtin => "builtin",
            Self::Constant => "constant",
        }
    }
}

fn val_type(slot: Slot, chars: Option<RefType>) -> Option<ValType> {
    Some(match slot {
        Slot::I32 => ValType::I32,
        Slot::Extern => ValType::Ref(RefType::EXTERN),
        Slot::String => ValType::Ref(STRING),
        Slot::Chars => ValType::Ref(chars?),
    })
}

fn func_type(params: &[Slot], result: Slot, chars: Option<RefType>) -> Option<FuncType> {
    let params: Option<_> = params.iter().map(|slot| val_type(*slot, chars)).collect();
    Some(FuncType {
        params: params?,
        results: vec![val_type(result, chars)?],
    })
}

fn takes_a_string(ty: &ExternType) -> bool {
    match ty {
        ExternType::Global(ty) => {
            let string = ty.content == ValType::Ref(STRING);
            !ty.mutable && (string || ty.content == ValType::Ref(RefType::EXTERN))
        },
        _ => false,
    }
}

impl Options {
    fn find(&self, import: &Import) -> Option<&'static (&'static str, &'static [Slot], Slot)> {
        let set = import.module.strip_prefix("wasm:")?;
        if !STRING_SETS.contains(&set) || !self.sets.iter().any(|name| name == set) {
            return None;
        }
        STRINGS.iter().find(|(name, ..)| *name == import.name)
    }

    pub fn roles<R: Runtime>(
        &self,
        runtime: &R,
        module: &R::Module,
        imports: &[Import],
    ) -> Result<Vec<Role>, String> {
        let distinct: HashSet<_> = self.sets.iter().collect();
        if distinct.len() < self.sets.len() {
            return Err("a set of builtins is named twice".to_string());
        }
        let role = |(at, import): (usize, &Import)| {
            let (role, fits) = if self.constants.as_ref() == Some(&import.module) {
                (Role::Constant, takes_a_string(&import.ty))
            } else if let Some((_, params, result)) = self.find(import) {
                let ty = func_type(params, *result, runtime.chars());
                let fits = ty.is_some_and(|ty| runtime.imports_func(module, at, &ty));
                (Role::Builtin, fits)
            } else {
                (Role::Page, true)
            };
            if fits {
                Ok(role)
            } else {
                Err(format!(
                    "import {}.{} does not have the type of the builtin it names",
                    import.module, import.name
                ))
            }
        };
        imports.iter().enumerate().map(role).collect()
    }
}
