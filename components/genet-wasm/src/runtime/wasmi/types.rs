use ::wasmi::{self as vm, Mutability};

use crate::sections::{FUNC_KIND, GLOBAL_KIND, MEMORY_KIND, TABLE_KIND};
use crate::types::{
    ExternType, FuncType, GlobalType, Limits, MemoryType, RefType, TableType, ValType,
};

fn kind_of(ty: &vm::ExternType) -> u8 {
    match ty {
        vm::ExternType::Func(_) => FUNC_KIND,
        vm::ExternType::Table(_) => TABLE_KIND,
        vm::ExternType::Memory(_) => MEMORY_KIND,
        vm::ExternType::Global(_) => GLOBAL_KIND,
    }
}

pub(super) fn import_order(module: &vm::Module, original: &[(String, String, u8)]) -> Vec<usize> {
    let grouped: Vec<_> = module
        .imports()
        .map(|i| (i.module(), i.name(), kind_of(i.ty())))
        .collect();
    let mut used = vec![false; grouped.len()];
    let mut order = Vec::with_capacity(original.len());
    for (from, name, kind) in original {
        let wanted = (from.as_str(), name.as_str(), *kind);
        match (0..grouped.len()).find(|&i| !used[i] && grouped[i] == wanted) {
            Some(i) => {
                used[i] = true;
                order.push(i);
            },
            None => return (0..grouped.len()).collect(),
        }
    }
    if order.len() == grouped.len() {
        order
    } else {
        (0..grouped.len()).collect()
    }
}

pub(super) fn val_type(ty: vm::ValType) -> ValType {
    match ty {
        vm::ValType::I32 => ValType::I32,
        vm::ValType::I64 => ValType::I64,
        vm::ValType::F32 => ValType::F32,
        vm::ValType::F64 => ValType::F64,
        vm::ValType::V128 => ValType::V128,
        vm::ValType::FuncRef => ValType::Ref(RefType::FUNC),
        vm::ValType::ExternRef => ValType::Ref(RefType::EXTERN),
    }
}

pub(super) fn val_types(types: &[vm::ValType]) -> Vec<ValType> {
    types.iter().copied().map(val_type).collect()
}

pub(super) fn own_ref_type(ty: RefType) -> Result<vm::RefType, String> {
    match ty {
        RefType::FUNC => Ok(vm::RefType::Func),
        RefType::EXTERN => Ok(vm::RefType::Extern),
        other => Err(format!("wasmi has no {other}")),
    }
}

pub(super) fn own_val_type(ty: ValType) -> Result<vm::ValType, String> {
    Ok(match ty {
        ValType::I32 => vm::ValType::I32,
        ValType::I64 => vm::ValType::I64,
        ValType::F32 => vm::ValType::F32,
        ValType::F64 => vm::ValType::F64,
        ValType::V128 => vm::ValType::V128,
        ValType::Ref(ty) => match own_ref_type(ty)? {
            vm::RefType::Func => vm::ValType::FuncRef,
            vm::RefType::Extern => vm::ValType::ExternRef,
        },
    })
}

pub(super) fn func_type(ty: &vm::FuncType) -> FuncType {
    FuncType {
        params: val_types(ty.params()),
        results: val_types(ty.results()),
    }
}

pub(super) fn own_func_type(ty: &FuncType) -> Result<vm::FuncType, String> {
    let own = |types: &[ValType]| -> Result<Vec<_>, String> {
        types.iter().copied().map(own_val_type).collect()
    };
    Ok(vm::FuncType::new(own(&ty.params)?, own(&ty.results)?))
}

pub(super) fn memory_type(ty: &vm::MemoryType) -> MemoryType {
    MemoryType {
        limits: Limits {
            minimum: ty.minimum(),
            maximum: ty.maximum(),
            is64: ty.is_64(),
        },
        shared: false,
    }
}

pub(super) fn table_type(ty: &vm::TableType) -> TableType {
    TableType {
        element: match ty.element() {
            vm::RefType::Func => RefType::FUNC,
            vm::RefType::Extern => RefType::EXTERN,
        },
        limits: Limits {
            minimum: ty.minimum(),
            maximum: ty.maximum(),
            is64: ty.is_64(),
        },
    }
}

pub(super) fn global_type(ty: &vm::GlobalType) -> GlobalType {
    GlobalType {
        content: val_type(ty.content()),
        mutable: ty.mutability() == Mutability::Var,
    }
}

pub(super) fn extern_type(ty: &vm::ExternType) -> ExternType {
    match ty {
        vm::ExternType::Func(ty) => ExternType::Func(func_type(ty)),
        vm::ExternType::Table(ty) => ExternType::Table(table_type(ty)),
        vm::ExternType::Memory(ty) => ExternType::Memory(memory_type(ty)),
        vm::ExternType::Global(ty) => ExternType::Global(global_type(ty)),
    }
}
