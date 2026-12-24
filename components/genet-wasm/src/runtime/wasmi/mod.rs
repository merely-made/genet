mod types;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use ::wasmi::errors::HostError;
use ::wasmi::{
    self as vm, Engine, Error, ExternRef, F32, F64, Func, Global, Instance, Memory, Mutability,
    Nullable, Ref, ResumableCall, ResumableCallHostTrap, Store, Table, TrapCode, Val,
};

use self::types::{
    extern_type, func_type, global_type, import_order, memory_type, own_func_type, own_ref_type,
    own_val_type, table_type, val_type, val_types,
};
use super::{Compiled, Export, Extern, FUEL_EXHAUSTED, Import, Link, Raw, Runtime, Script, Stop};
use crate::sections::Sections;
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

pub struct Exn {
    tag: Rc<Vec<ValType>>,
    payload: Vec<Raw<Wasmi>>,
}

#[derive(Clone)]
pub enum NoObject {}

pub struct Paused {
    at: Option<Box<ResumableCallHostTrap>>,
    asked: Vec<ValType>,
    results: Vec<Val>,
}

pub struct Wasmi {
    engine: Engine,
    store: RefCell<Store<()>>,
    hosts: RefCell<HashMap<usize, ExternRef>>,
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
            Raw::Null | Raw::I31(_) | Raw::Exn(_) => Val::ExternRef(Nullable::Null),
            Raw::Struct(object) | Raw::Array(object) => match object {},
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
    ) -> Result<Vec<Val>, Stop<Self>> {
        let params = call.params.iter().map(|value| self.lift(value)).collect();
        let values = script.call(call.slot, params, results)?;
        Ok(self.lower_all(values, results))
    }

    fn lower_all(&self, values: Vec<Raw<Self>>, types: &[ValType]) -> Vec<Val> {
        values
            .into_iter()
            .zip(types)
            .map(|(value, ty)| self.lower(value, *ty))
            .collect()
    }

    fn drive(
        &self,
        mut step: Result<ResumableCall, Error>,
        mut results: Vec<Val>,
        script: &mut dyn Script<Self>,
    ) -> Result<Vec<Raw<Self>>, Stop<Self>> {
        loop {
            let pending = match step {
                Ok(ResumableCall::Finished) => return Ok(self.lift_all(&results)),
                Ok(ResumableCall::OutOfFuel(_)) => {
                    return Err(Stop::Trap(FUEL_EXHAUSTED.to_string()));
                },
                Ok(ResumableCall::HostTrap(pending)) => Ok(pending),
                Err(error) => Err(error),
            };
            let error = pending
                .as_ref()
                .map_or_else(|error| error, |at| at.host_error());
            let Some(call) = error.downcast_ref::<ScriptCall>() else {
                return Err(Self::stop(error));
            };
            let asked: Vec<ValType> = match &pending {
                Ok(at) => val_types(at.host_func().ty(&*self.store.borrow()).results()),
                Err(_) => results.iter().map(|value| val_type(value.ty())).collect(),
            };
            let values = match (self.ask(script, call, &asked), pending) {
                (Ok(values), Ok(at)) => {
                    step = at.resume(&mut *self.store.borrow_mut(), &values, &mut results);
                    continue;
                },
                (Ok(values), Err(_)) => values,
                (Err(Stop::Pause), at) => {
                    return Err(Stop::Paused(Paused {
                        at: at.ok().map(Box::new),
                        asked,
                        results,
                    }));
                },
                (Err(stop), _) => return Err(stop),
            };
            return Ok(self.lift_all(&values));
        }
    }

    fn lift_all(&self, values: &[Val]) -> Vec<Raw<Self>> {
        values.iter().map(|value| self.lift(value)).collect()
    }

    fn stop(error: &Error) -> Stop<Self> {
        match error.as_trap_code() {
            Some(TrapCode::OutOfFuel) => Stop::Trap(FUEL_EXHAUSTED.to_string()),
            Some(TrapCode::StackOverflow) => Stop::Overflow(message(error)),
            _ => Stop::Trap(message(error)),
        }
    }
}

impl Runtime for Wasmi {
    const HAS_GC: bool = false;
    const HAS_EXCEPTIONS: bool = false;
    const HAS_PAUSES: bool = true;

    type Module = Module;
    type Instance = Instance;
    type Func = Func;
    type Table = Table;
    type Memory = Memory;
    type Global = Global;
    type Tag = Rc<Vec<ValType>>;
    type Exn = Rc<Exn>;
    type Object = NoObject;
    type Paused = Paused;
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
    ) -> Result<Instance, Stop<Self>> {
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
                (Link::Extern(Extern::Tag(_)), _) => {
                    return Err(Stop::Link("wasmi has no exceptions".to_string()));
                },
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

    fn imports_func(&self, module: &Module, import: usize, ty: &FuncType) -> bool {
        let grouped = module.order.get(import).copied();
        let import = grouped.and_then(|at| module.module.imports().nth(at));
        import.is_some_and(|import| extern_type(import.ty()) == ExternType::Func(ty.clone()))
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
    ) -> Result<Vec<Raw<Self>>, Stop<Self>> {
        let ty = func.ty(&*self.store.borrow());
        let inputs = self.lower_all(args, &val_types(ty.params()));
        let mut results: Vec<Val> = ty
            .results()
            .iter()
            .map(|ty| Val::default_for_ty(*ty))
            .collect();
        let step = func.call_resumable(&mut *self.store.borrow_mut(), &inputs, &mut results);
        self.drive(step, results, script)
    }

    fn awaited(paused: &Paused) -> &[ValType] {
        &paused.asked
    }

    fn resume(
        &self,
        paused: Paused,
        answer: Result<Vec<Raw<Self>>, Stop<Self>>,
        script: &mut dyn Script<Self>,
    ) -> Result<Vec<Raw<Self>>, Stop<Self>> {
        let Paused {
            at,
            asked,
            mut results,
        } = paused;
        let values = self.lower_all(answer?, &asked);
        let Some(at) = at else {
            return Ok(self.lift_all(&values));
        };
        let step = at.resume(&mut *self.store.borrow_mut(), &values, &mut results);
        self.drive(step, results, script)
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

    fn tag_new(&self, params: &[ValType]) -> Result<Self::Tag, String> {
        Ok(Rc::new(params.to_vec()))
    }

    fn tag_type(&self, tag: &Self::Tag) -> Vec<ValType> {
        tag.to_vec()
    }

    fn tag_key(&self, tag: &Self::Tag) -> String {
        format!("{:p}", Rc::as_ptr(tag))
    }

    fn exn_new(&self, tag: &Self::Tag, payload: Vec<Raw<Self>>) -> Result<Self::Exn, String> {
        Ok(Rc::new(Exn {
            tag: tag.clone(),
            payload,
        }))
    }

    fn exn_tag(&self, exn: &Self::Exn) -> Self::Tag {
        exn.tag.clone()
    }

    fn exn_payload(&self, exn: &Self::Exn) -> Vec<Raw<Self>> {
        exn.payload.clone()
    }

    fn exn_key(&self, exn: &Self::Exn) -> String {
        format!("{:p}", Rc::as_ptr(exn))
    }

    fn object_key(&self, object: &NoObject) -> String {
        match *object {}
    }

    fn matches(&self, _: Raw<Self>, ty: RefType) -> bool {
        ty == RefType::FUNC || ty == RefType::EXTERN
    }

    fn chars(&self) -> Option<RefType> {
        None
    }

    fn read_chars(&self, object: &NoObject, _: u32, _: u32) -> Option<Vec<u16>> {
        match *object {}
    }

    fn write_chars(&self, object: &NoObject, _: u32, _: &[u16]) -> bool {
        match *object {}
    }

    fn moved(&self) -> bool {
        false
    }

    fn host_new(&self, _: usize) {}

    fn host_drop(&self, slot: usize) {
        self.hosts.borrow_mut().remove(&slot);
    }

    fn idle_hosts(&self, _: bool) -> Vec<usize> {
        Vec::new()
    }
}
