use ::wasmtime::{self as vm, Engine, HeapTopType, Mutability};

use crate::types::{
    ExternType, FuncType, GlobalType, HeapType, Limits, MemoryType, RefType, TableType, Top,
    ValType,
};

#[derive(Default)]
pub(super) struct Defined(Vec<vm::HeapType>);

fn top(ty: &vm::HeapType) -> Top {
    match ty.top() {
        HeapTopType::Func => Top::Func,
        HeapTopType::Extern => Top::Extern,
        HeapTopType::Any => Top::Any,
        HeapTopType::Exn => Top::Exn,
        HeapTopType::Cont => unreachable!("stack switching is off"),
    }
}

impl Defined {
    fn id(&mut self, ty: &vm::HeapType) -> u32 {
        let known = self.0.iter().position(|seen| vm::HeapType::eq(seen, ty));
        let at = known.unwrap_or_else(|| {
            self.0.push(ty.clone());
            self.0.len() - 1
        });
        at as u32
    }

    fn heap_type(&mut self, ty: &vm::HeapType) -> HeapType {
        match ty {
            vm::HeapType::Func => HeapType::Func,
            vm::HeapType::NoFunc => HeapType::NoFunc,
            vm::HeapType::Extern => HeapType::Extern,
            vm::HeapType::NoExtern => HeapType::NoExtern,
            vm::HeapType::Any => HeapType::Any,
            vm::HeapType::Eq => HeapType::Eq,
            vm::HeapType::I31 => HeapType::I31,
            vm::HeapType::Struct => HeapType::Struct,
            vm::HeapType::Array => HeapType::Array,
            vm::HeapType::None => HeapType::None,
            vm::HeapType::Exn => HeapType::Exn,
            vm::HeapType::NoExn => HeapType::NoExn,
            defined => HeapType::Defined(self.id(defined), top(defined)),
        }
    }

    pub(super) fn ref_type(&mut self, ty: &vm::RefType) -> RefType {
        RefType {
            nullable: ty.is_nullable(),
            heap: self.heap_type(ty.heap_type()),
        }
    }

    pub(super) fn val_type(&mut self, ty: &vm::ValType) -> ValType {
        match ty {
            vm::ValType::I32 => ValType::I32,
            vm::ValType::I64 => ValType::I64,
            vm::ValType::F32 => ValType::F32,
            vm::ValType::F64 => ValType::F64,
            vm::ValType::V128 => ValType::V128,
            vm::ValType::Ref(ty) => ValType::Ref(self.ref_type(ty)),
        }
    }

    pub(super) fn val_types(&mut self, types: impl Iterator<Item = vm::ValType>) -> Vec<ValType> {
        types.map(|ty| self.val_type(&ty)).collect()
    }

    pub(super) fn func_type(&mut self, ty: &vm::FuncType) -> FuncType {
        FuncType {
            params: self.val_types(ty.params()),
            results: self.val_types(ty.results()),
        }
    }

    pub(super) fn table_type(&mut self, ty: &vm::TableType) -> TableType {
        TableType {
            element: self.ref_type(ty.element()),
            limits: Limits {
                minimum: ty.minimum(),
                maximum: ty.maximum(),
                is64: ty.is_64(),
            },
        }
    }

    pub(super) fn global_type(&mut self, ty: &vm::GlobalType) -> GlobalType {
        GlobalType {
            content: self.val_type(ty.content()),
            mutable: ty.mutability() == Mutability::Var,
        }
    }

    pub(super) fn extern_type(&mut self, ty: &vm::ExternType) -> ExternType {
        match ty {
            vm::ExternType::Func(ty) => ExternType::Func(self.func_type(ty)),
            vm::ExternType::Table(ty) => ExternType::Table(self.table_type(ty)),
            vm::ExternType::Memory(ty) => ExternType::Memory(memory_type(ty)),
            vm::ExternType::Global(ty) => ExternType::Global(self.global_type(ty)),
            vm::ExternType::Tag(ty) => ExternType::Tag(self.val_types(ty.ty().params())),
        }
    }

    pub(super) fn own_ref_type(&self, ty: RefType) -> Result<vm::RefType, String> {
        let heap = match ty.heap {
            HeapType::Func => vm::HeapType::Func,
            HeapType::NoFunc => vm::HeapType::NoFunc,
            HeapType::Extern => vm::HeapType::Extern,
            HeapType::NoExtern => vm::HeapType::NoExtern,
            HeapType::Any => vm::HeapType::Any,
            HeapType::Eq => vm::HeapType::Eq,
            HeapType::I31 => vm::HeapType::I31,
            HeapType::Struct => vm::HeapType::Struct,
            HeapType::Array => vm::HeapType::Array,
            HeapType::None => vm::HeapType::None,
            HeapType::Exn => vm::HeapType::Exn,
            HeapType::NoExn => vm::HeapType::NoExn,
            HeapType::Defined(id, _) => match self.0.get(id as usize) {
                Some(defined) => defined.clone(),
                None => return Err(format!("no type is known as {ty}")),
            },
        };
        Ok(vm::RefType::new(ty.nullable, heap))
    }

    pub(super) fn own_val_type(&self, ty: ValType) -> Result<vm::ValType, String> {
        Ok(match ty {
            ValType::I32 => vm::ValType::I32,
            ValType::I64 => vm::ValType::I64,
            ValType::F32 => vm::ValType::F32,
            ValType::F64 => vm::ValType::F64,
            ValType::V128 => vm::ValType::V128,
            ValType::Ref(ty) => vm::ValType::Ref(self.own_ref_type(ty)?),
        })
    }

    pub(super) fn own_func_type(
        &self,
        engine: &Engine,
        params: &[ValType],
        results: &[ValType],
    ) -> Result<vm::FuncType, String> {
        let own = |types: &[ValType]| -> Result<Vec<_>, String> {
            types.iter().map(|ty| self.own_val_type(*ty)).collect()
        };
        Ok(vm::FuncType::new(engine, own(params)?, own(results)?))
    }
}

pub(super) fn memory_type(ty: &vm::MemoryType) -> MemoryType {
    MemoryType {
        limits: Limits {
            minimum: ty.minimum(),
            maximum: ty.maximum(),
            is64: ty.is_64(),
        },
        shared: ty.is_shared(),
    }
}

pub(super) fn own_table_type(
    element: vm::RefType,
    limits: &Limits,
) -> Result<vm::TableType, String> {
    let small = |n: u64| u32::try_from(n).map_err(|error| error.to_string());
    if limits.is64 {
        vm::TableType::new64(element, limits.minimum, limits.maximum)
    } else {
        let maximum = limits.maximum.map(small).transpose()?;
        vm::TableType::new(element, small(limits.minimum)?, maximum)
    }
    .map_err(|error| error.to_string())
}

pub(super) fn own_memory_type(ty: &MemoryType) -> Result<vm::MemoryType, String> {
    let mut builder = vm::MemoryType::builder();
    builder
        .memory64(ty.limits.is64)
        .shared(ty.shared)
        .min(ty.limits.minimum)
        .max(ty.limits.maximum);
    builder.build().map_err(|error| error.to_string())
}
