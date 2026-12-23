use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;

use ::wasmi::errors::HostError;
use ::wasmi::{
    self as vm, Engine, Error, ExternRef, F32, F64, Func, Global, Instance, Memory, Mutability,
    Nullable, Ref, ResumableCall, Store, Table, TrapCode, Val,
};

use super::{Compiled, Export, Extern, FUEL_EXHAUSTED, Import, Link, Raw, Runtime, Script, Stop};
use crate::sections::{FUNC_KIND, GLOBAL_KIND, MEMORY_KIND, Sections, TABLE_KIND};
use crate::types::{
    ExternType, FuncType, GlobalType, HeapType, Limits, MemoryType, RefType, TableType, ValType,
};

const START: &str = "\0genet-start";
const UNBOUNDED: u64 = u64::MAX;

#[derive(Debug)]
struct ScriptCall {
    slot: usize,
    params: Vec<Val>,
}

impl fmt::Display for ScriptCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "script function {} called", self.slot)
    }
}

impl HostError for ScriptCall {}

pub struct Module {
    module: vm::Module,
    order: Vec<usize>,
    has_start: bool,
}

pub struct Wasmi {
    engine: Engine,
    store: RefCell<Store<()>>,
    hosts: RefCell<HashMap<usize, ExternRef>>,
}

fn kind_of(ty: &vm::ExternType) -> u8 {
    match ty {
        vm::ExternType::Func(_) => FUNC_KIND,
        vm::ExternType::Table(_) => TABLE_KIND,
        vm::ExternType::Memory(_) => MEMORY_KIND,
        vm::ExternType::Global(_) => GLOBAL_KIND,
    }
}

fn import_order(module: &vm::Module, original: &[(String, String, u8)]) -> Vec<usize> {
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

fn val_type(ty: vm::ValType) -> ValType {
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

fn val_types(types: &[vm::ValType]) -> Vec<ValType> {
    types.iter().copied().map(val_type).collect()
}

fn own_ref_type(ty: RefType) -> Result<vm::RefType, String> {
    match ty {
        RefType::FUNC => Ok(vm::RefType::Func),
        RefType::EXTERN => Ok(vm::RefType::Extern),
        other => Err(format!("wasmi has no {other}")),
    }
}

fn own_val_type(ty: ValType) -> Result<vm::ValType, String> {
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

fn func_type(ty: &vm::FuncType) -> FuncType {
    FuncType {
        params: val_types(ty.params()),
        results: val_types(ty.results()),
    }
}

fn own_func_type(ty: &FuncType) -> Result<vm::FuncType, String> {
    let own = |types: &[ValType]| -> Result<Vec<_>, String> {
        types.iter().copied().map(own_val_type).collect()
    };
    Ok(vm::FuncType::new(own(&ty.params)?, own(&ty.results)?))
}

fn memory_type(ty: &vm::MemoryType) -> MemoryType {
    MemoryType {
        limits: Limits {
            minimum: ty.minimum(),
            maximum: ty.maximum(),
            is64: ty.is_64(),
        },
        shared: false,
    }
}

fn table_type(ty: &vm::TableType) -> TableType {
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

fn global_type(ty: &vm::GlobalType) -> GlobalType {
    GlobalType {
        content: val_type(ty.content()),
        mutable: ty.mutability() == Mutability::Var,
    }
}

fn extern_type(ty: &vm::ExternType) -> ExternType {
    match ty {
        vm::ExternType::Func(ty) => ExternType::Func(func_type(ty)),
        vm::ExternType::Table(ty) => ExternType::Table(table_type(ty)),
        vm::ExternType::Memory(ty) => ExternType::Memory(memory_type(ty)),
        vm::ExternType::Global(ty) => ExternType::Global(global_type(ty)),
    }
}

fn message(error: impl fmt::Display) -> String {
    error.to_string()
}

impl Wasmi {
    fn lift(&self, value: &Val) -> Raw<Self> {
        match value {
            Val::I32(n) => Raw::I32(*n),
            Val::I64(n) => Raw::I64(*n),
            Val::F32(n) => Raw::F32(n.to_float()),
            Val::F64(n) => Raw::F64(n.to_float()),
            Val::V128(_) => Raw::V128,
            Val::FuncRef(Nullable::Val(func)) => Raw::Func(*func),
            Val::ExternRef(Nullable::Val(host)) => {
                let store = self.store.borrow();
                let slot = host.data(&*store).downcast_ref::<usize>();
                Raw::Host(*slot.expect("every externref holds a slot"))
            },
            Val::FuncRef(Nullable::Null) | Val::ExternRef(Nullable::Null) => Raw::Null,
        }
    }

    fn host(&self, slot: usize) -> ExternRef {
        *self
            .hosts
            .borrow_mut()
            .entry(slot)
            .or_insert_with(|| ExternRef::new(&mut *self.store.borrow_mut(), slot))
    }

    fn lower(&self, value: Raw<Self>, ty: ValType) -> Val {
        match value {
            Raw::I32(n) => Val::I32(n),
            Raw::I64(n) => Val::I64(n),
            Raw::F32(n) => Val::F32(F32::from_float(n)),
            Raw::F64(n) => Val::F64(F64::from_float(n)),
            Raw::V128 => Val::V128(0u128.into()),
            Raw::Func(func) => Val::FuncRef(Nullable::Val(func)),
            Raw::Host(slot) => Val::ExternRef(Nullable::Val(self.host(slot))),
            Raw::Null if ty == ValType::Ref(RefType::FUNC) => Val::FuncRef(Nullable::Null),
            Raw::Null => Val::ExternRef(Nullable::Null),
        }
    }

    fn lower_ref(&self, value: Raw<Self>, ty: RefType) -> Result<Ref, String> {
        match self.lower(value, ValType::Ref(ty)) {
            Val::FuncRef(func) if ty.heap == HeapType::Func => Ok(Ref::Func(func)),
            Val::ExternRef(host) if ty.heap == HeapType::Extern => Ok(Ref::Extern(host)),
            _ => Err("a reference of the wrong type".to_string()),
        }
    }

    fn script_func(&self, ty: vm::FuncType, slot: usize) -> Func {
        Func::new(&mut *self.store.borrow_mut(), ty, move |_, params, _| {
            Err(Error::host(ScriptCall {
                slot,
                params: params.to_vec(),
            }))
        })
    }

    fn ask(
        &self,
        script: &mut dyn Script<Self>,
        call: &ScriptCall,
        results: &[ValType],
    ) -> Result<Vec<Val>, Stop> {
        let params = call.params.iter().map(|value| self.lift(value)).collect();
        let values = script.call(call.slot, params, results)?;
        Ok(values
            .into_iter()
            .zip(results)
            .map(|(value, ty)| self.lower(value, *ty))
            .collect())
    }

    fn lift_all(&self, values: &[Val]) -> Vec<Raw<Self>> {
        values.iter().map(|value| self.lift(value)).collect()
    }

    fn stop(error: &Error) -> Stop {
        match error.as_trap_code() {
            Some(TrapCode::OutOfFuel) => Stop::Trap(FUEL_EXHAUSTED.to_string()),
            Some(TrapCode::StackOverflow) => Stop::Overflow(message(error)),
            _ => Stop::Trap(message(error)),
        }
    }
}

impl Runtime for Wasmi {
    type Module = Module;
    type Instance = Instance;
    type Func = Func;
    type Table = Table;
    type Memory = Memory;
    type Global = Global;
    type Key = String;

    fn new(fuel: Option<u64>) -> Self {
        let mut config = vm::Config::default();
        config
            .consume_fuel(true)
            .wasm_simd(true)
            .wasm_relaxed_simd(true)
            .wasm_memory64(true)
            .ignore_custom_sections(true);
        let engine = Engine::new(&config);
        let mut store = Store::new(&engine, ());
        store
            .set_fuel(fuel.unwrap_or(UNBOUNDED))
            .expect("fuel is enabled");
        Self {
            engine,
            store: RefCell::new(store),
            hosts: RefCell::default(),
        }
    }

    fn fuel(&self) -> Option<u64> {
        self.store.borrow().get_fuel().ok()
    }

    fn set_fuel(&self, fuel: Option<u64>) -> Result<(), String> {
        let mut store = self.store.borrow_mut();
        store.set_fuel(fuel.unwrap_or(UNBOUNDED)).map_err(message)
    }

    fn compile(&self, bytes: &[u8]) -> Result<Compiled<Self>, String> {
        let sections = Sections::read(bytes).unwrap_or_default();
        let has_start = sections.start.is_some();
        let module = if let Some(start) = sections.start {
            vm::Module::validate(&self.engine, bytes).map_err(message)?;
            let runnable = sections.rewrite(bytes, [(START.to_string(), start)], false);
            vm::Module::new(&self.engine, runnable)
        } else {
            vm::Module::new(&self.engine, bytes)
        }
        .map_err(message)?;
        let order = import_order(&module, &sections.imports);
        let grouped: Vec<_> = module.imports().collect();
        let imports = order
            .iter()
            .map(|&i| Import {
                module: grouped[i].module().to_string(),
                name: grouped[i].name().to_string(),
                ty: extern_type(grouped[i].ty()),
            })
            .collect();
        let exports = sections
            .exports
            .iter()
            .filter_map(|(name, _, index)| {
                Some(Export {
                    name: name.clone(),
                    index: *index,
                    ty: extern_type(&module.get_export(name)?),
                })
            })
            .collect();
        Ok(Compiled {
            module: Module {
                module,
                order,
                has_start,
            },
            imports,
            exports,
        })
    }

    fn instantiate(
        &self,
        module: &Module,
        links: Vec<Link<Self>>,
        script: &mut dyn Script<Self>,
    ) -> Result<Instance, Stop> {
        let types: Vec<_> = module.module.imports().map(|i| i.ty().clone()).collect();
        let mut externs: Vec<Option<vm::Extern>> = vec![None; types.len()];
        for (link, &i) in links.into_iter().zip(&module.order) {
            externs[i] = Some(match (link, &types[i]) {
                (Link::Script(slot), vm::ExternType::Func(ty)) => {
                    self.script_func(ty.clone(), slot).into()
                },
                (Link::Script(_), _) => {
                    return Err(Stop::Link("expected a WebAssembly object".to_string()));
                },
                (Link::Extern(Extern::Func(func)), _) => func.into(),
                (Link::Extern(Extern::Table(table)), _) => table.into(),
                (Link::Extern(Extern::Memory(memory)), _) => memory.into(),
                (Link::Extern(Extern::Global(global)), _) => global.into(),
            });
        }
        let externs: Vec<vm::Extern> = externs.into_iter().flatten().collect();
        let instance = Instance::new(&mut *self.store.borrow_mut(), &module.module, &externs)
            .map_err(|error| match error.as_trap_code() {
                Some(_) => Self::stop(&error),
                None => Stop::Link(message(error)),
            })?;
        if module.has_start {
            let start = instance.get_func(&*self.store.borrow(), START);
            let start = start.expect("the start function was exported");
            self.call(&start, Vec::new(), script)?;
        }
        Ok(instance)
    }

    fn export(&self, instance: &Instance, name: &str) -> Option<Extern<Self>> {
        Some(match instance.get_export(&*self.store.borrow(), name)? {
            vm::Extern::Func(func) => Extern::Func(func),
            vm::Extern::Table(table) => Extern::Table(table),
            vm::Extern::Memory(memory) => Extern::Memory(memory),
            vm::Extern::Global(global) => Extern::Global(global),
        })
    }

    fn func_new(&self, ty: &FuncType, slot: usize) -> Result<Func, String> {
        Ok(self.script_func(own_func_type(ty)?, slot))
    }

    fn func_type(&self, func: &Func) -> FuncType {
        func_type(&func.ty(&*self.store.borrow()))
    }

    fn func_key(&self, func: &Func) -> String {
        format!("{func:?}")
    }

    fn call(
        &self,
        func: &Func,
        args: Vec<Raw<Self>>,
        script: &mut dyn Script<Self>,
    ) -> Result<Vec<Raw<Self>>, Stop> {
        let ty = func.ty(&*self.store.borrow());
        let inputs: Vec<Val> = args
            .into_iter()
            .zip(ty.params())
            .map(|(value, ty)| self.lower(value, val_type(*ty)))
            .collect();
        let mut results: Vec<Val> = ty
            .results()
            .iter()
            .map(|ty| Val::default_for_ty(*ty))
            .collect();
        let mut step = func.call_resumable(&mut *self.store.borrow_mut(), &inputs, &mut results);
        loop {
            match step {
                Ok(ResumableCall::Finished) => return Ok(self.lift_all(&results)),
                Ok(ResumableCall::OutOfFuel(_)) => {
                    return Err(Stop::Trap(FUEL_EXHAUSTED.to_string()));
                },
                Ok(ResumableCall::HostTrap(pending)) => {
                    let Some(call) = pending.host_error().downcast_ref::<ScriptCall>() else {
                        return Err(Stop::Trap(message(pending.host_error())));
                    };
                    let asked = pending.host_func().ty(&*self.store.borrow());
                    let values = self.ask(script, call, &val_types(asked.results()))?;
                    step = pending.resume(&mut *self.store.borrow_mut(), &values, &mut results);
                },
                Err(error) => {
                    let Some(call) = error.downcast_ref::<ScriptCall>() else {
                        return Err(Self::stop(&error));
                    };
                    let values = self.ask(script, call, &val_types(ty.results()))?;
                    return Ok(self.lift_all(&values));
                },
            }
        }
    }

    fn memory_new(&self, ty: &MemoryType) -> Result<Memory, String> {
        if ty.shared {
            return Err("wasmi has no shared memory".to_string());
        }
        let mut builder = vm::MemoryType::builder();
        builder
            .memory64(ty.limits.is64)
            .min(ty.limits.minimum)
            .max(ty.limits.maximum);
        let own = builder.build().map_err(message)?;
        Memory::new(&mut *self.store.borrow_mut(), own).map_err(message)
    }

    fn memory_type(&self, memory: &Memory) -> MemoryType {
        memory_type(&memory.ty(&*self.store.borrow()))
    }

    fn memory_grow(&self, memory: &Memory, delta: u64) -> Result<u64, String> {
        let mut store = self.store.borrow_mut();
        memory.grow(&mut *store, delta).map_err(message)
    }

    fn memory_bytes(&self, memory: &Memory) -> (*mut u8, usize) {
        let store = self.store.borrow();
        (memory.data_ptr(&*store), memory.data_size(&*store))
    }

    fn table_new(&self, ty: &TableType, init: Raw<Self>) -> Result<Table, String> {
        let element = own_ref_type(ty.element)?;
        let init = self.lower_ref(init, ty.element)?;
        let Limits {
            minimum,
            maximum,
            is64,
        } = ty.limits;
        let own = if is64 {
            vm::TableType::new64(element, minimum, maximum)
        } else {
            let small = |n: u64| u32::try_from(n).map_err(message);
            vm::TableType::new(element, small(minimum)?, maximum.map(small).transpose()?)
        };
        Table::new(&mut *self.store.borrow_mut(), own, init).map_err(message)
    }

    fn table_type(&self, table: &Table) -> TableType {
        table_type(&table.ty(&*self.store.borrow()))
    }

    fn table_size(&self, table: &Table) -> u64 {
        table.size(&*self.store.borrow())
    }

    fn table_get(&self, table: &Table, index: u64) -> Option<Raw<Self>> {
        let element = table.get(&*self.store.borrow(), index)?;
        Some(self.lift(&element.into()))
    }

    fn table_set(&self, table: &Table, index: u64, value: Raw<Self>) -> Result<(), String> {
        let value = self.lower_ref(value, self.table_type(table).element)?;
        let mut store = self.store.borrow_mut();
        table.set(&mut *store, index, value).map_err(message)
    }

    fn table_grow(&self, table: &Table, delta: u64, init: Raw<Self>) -> Result<u64, String> {
        let init = self.lower_ref(init, self.table_type(table).element)?;
        let mut store = self.store.borrow_mut();
        table.grow(&mut *store, delta, init).map_err(message)
    }

    fn global_new(&self, ty: &GlobalType, value: Raw<Self>) -> Result<Global, String> {
        own_val_type(ty.content)?;
        let value = self.lower(value, ty.content);
        let mutability = if ty.mutable {
            Mutability::Var
        } else {
            Mutability::Const
        };
        Ok(Global::new(
            &mut *self.store.borrow_mut(),
            value,
            mutability,
        ))
    }

    fn global_type(&self, global: &Global) -> GlobalType {
        global_type(&global.ty(&*self.store.borrow()))
    }

    fn global_get(&self, global: &Global) -> Raw<Self> {
        let value = global.get(&*self.store.borrow());
        self.lift(&value)
    }

    fn global_set(&self, global: &Global, value: Raw<Self>) -> Result<(), String> {
        let value = self.lower(value, self.global_type(global).content);
        let mut store = self.store.borrow_mut();
        global.set(&mut *store, value).map_err(message)
    }

    fn forget_host(&self, slot: usize) {
        self.hosts.borrow_mut().remove(&slot);
    }
}
