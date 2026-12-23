mod calls;
mod engine;
mod hosts;
mod store;
mod types;
mod values;

use std::convert::Infallible;
use std::sync::atomic::Ordering;

use ::wasmtime::{
    self as vm, AnyRef, AsContext, AsContextMut, Engine, ExnRef, ExnRefPre, ExnType, ExternRef,
    FieldType, Func, Global, Instance, Mutability, OwnedRooted, RootScope, SharedMemory,
    StorageType, Table, Tag, TagType, ThrownException, Trap, Val,
};

use self::calls::{canonical, run, script_func, stop};
pub use self::engine::engine;
use self::store::{Scope, StoreCell};
use self::types::{Defined, memory_type, own_memory_type, own_table_type};
use self::values::{Canary, address, lift, lift_all, lower, lower_all};
use super::{Compiled, Export, Extern, FUEL_EXHAUSTED, Import, Link, Raw, Runtime, Script, Stop};
use crate::sections::{FUNC_KIND, Sections};
use crate::types::{FuncType, GlobalType, MemoryType, RefType, TableType, ValType};

const START: &str = "\0genet-start";
const IMPORTED: &str = "\0genet-import-";
const UNBOUNDED: u64 = u64::MAX;

pub struct Wasmtime {
    engine: Engine,
    store: StoreCell,
}

pub struct Module {
    module: vm::Module,
    imported_funcs: usize,
    has_start: bool,
}

#[derive(Clone)]
pub enum Memory {
    Own(vm::Memory),
    Shared(SharedMemory),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Func(usize),
    Tag(String),
    Object(u64),
}

fn message(error: impl std::fmt::Display) -> String {
    format!("{error:#}")
}

impl Wasmtime {
    fn scoped<T>(&self, work: impl FnOnce(&mut Scope<'_>) -> T) -> T {
        self.store.with(|cx| work(&mut RootScope::new(cx)))
    }

    fn defined<T>(&self, work: impl FnOnce(&mut Defined) -> T) -> T {
        self.store.with(|mut cx| work(&mut cx.data_mut().defined))
    }

    fn own_tag_type(&self, tag: &Tag) -> TagType {
        self.store.with(|cx| tag.ty(&cx))
    }

    fn chars_type(&self) -> vm::RefType {
        let field = FieldType::new(Mutability::Var, StorageType::I16);
        let array = vm::ArrayType::new(&self.engine, field);
        vm::RefType::new(true, vm::HeapType::ConcreteArray(array))
    }
}

impl Runtime for Wasmtime {
    const HAS_GC: bool = true;
    const HAS_EXCEPTIONS: bool = true;
    const HAS_PAUSES: bool = false;

    type Module = Module;
    type Instance = Instance;
    type Func = Func;
    type Table = Table;
    type Memory = Memory;
    type Global = Global;
    type Tag = Tag;
    type Exn = OwnedRooted<ExnRef>;
    type Object = OwnedRooted<AnyRef>;
    type Paused = Infallible;
    type Key = Key;

    fn new(fuel: Option<u64>) -> Self {
        let engine = engine(fuel.is_some()).expect("this host runs Wasmtime");
        let store = StoreCell::new(&engine);
        let made = Self { engine, store };
        if let Some(fuel) = fuel {
            made.set_fuel(Some(fuel)).expect("fuel is enabled");
        }
        made
    }

    fn fuel(&self) -> Option<u64> {
        self.store.with(|cx| cx.get_fuel().ok())
    }

    fn set_fuel(&self, fuel: Option<u64>) -> Result<(), String> {
        self.store.with(|mut cx| {
            if fuel.is_none() && cx.get_fuel().is_err() {
                return Ok(());
            }
            cx.set_fuel(fuel.unwrap_or(UNBOUNDED)).map_err(message)
        })
    }

    fn compile(&self, bytes: &[u8]) -> Result<Compiled<Self>, String> {
        let sections = Sections::read(bytes).unwrap_or_default();
        let imports = sections.imports.iter();
        let imported_funcs = imports.filter(|(.., kind)| *kind == FUNC_KIND).count();
        let has_start = sections.start.is_some();
        let module = if has_start || imported_funcs > 0 {
            vm::Module::validate(&self.engine, bytes).map_err(message)?;
            let extra = (0..imported_funcs as u32)
                .map(|i| (format!("{IMPORTED}{i}"), i))
                .chain(sections.start.map(|start| (START.to_string(), start)));
            vm::Module::from_binary(&self.engine, &sections.rewrite(bytes, extra, false))
        } else {
            vm::Module::from_binary(&self.engine, bytes)
        }
        .map_err(message)?;
        let (imports, exports) = self.defined(|defined| {
            let imports = module
                .imports()
                .map(|import| Import {
                    module: import.module().to_string(),
                    name: import.name().to_string(),
                    ty: defined.extern_type(&import.ty()),
                })
                .collect();
            let exports = sections
                .exports
                .iter()
                .filter_map(|(name, _, index)| {
                    Some(Export {
                        name: name.clone(),
                        index: *index,
                        ty: defined.extern_type(&module.get_export(name)?),
                    })
                })
                .collect();
            (imports, exports)
        });
        Ok(Compiled {
            module: Module {
                module,
                imported_funcs,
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
        self.scoped(|cx| {
            let mut externs = Vec::with_capacity(links.len());
            let mut originals = Vec::with_capacity(module.imported_funcs);
            for (link, import) in links.into_iter().zip(module.module.imports()) {
                let func = match (link, import.ty()) {
                    (Link::Script(slot), vm::ExternType::Func(ty)) => {
                        script_func(cx.as_context_mut(), ty, slot)
                    },
                    (Link::Script(_), _) => {
                        return Err(Stop::Link("expected a WebAssembly object".to_string()));
                    },
                    (Link::Extern(Extern::Func(func)), _) => func,
                    (Link::Extern(other), _) => {
                        externs.push(match other {
                            Extern::Table(table) => table.into(),
                            Extern::Memory(Memory::Own(memory)) => memory.into(),
                            Extern::Memory(Memory::Shared(memory)) => memory.into(),
                            Extern::Global(global) => global.into(),
                            Extern::Tag(tag) => tag.into(),
                            Extern::Func(func) => func.into(),
                        });
                        continue;
                    },
                };
                originals.push(canonical(cx, &func));
                externs.push(func.into());
            }
            let instance = Instance::new(&mut *cx, &module.module, &externs).map_err(|error| {
                match error.is::<Trap>() || error.is::<ThrownException>() {
                    true => stop(cx, &error),
                    false => Stop::Link(message(error)),
                }
            })?;
            for (i, original) in originals.into_iter().enumerate() {
                let own = instance.get_func(&mut *cx, &format!("{IMPORTED}{i}"));
                let own = own.expect("every imported function is exported");
                let raw = own.to_raw(&mut *cx) as usize;
                if raw != original {
                    let mut cx = cx.as_context_mut();
                    cx.data_mut().aliases.insert(raw, original);
                }
            }
            if module.has_start {
                let start = instance.get_func(&mut *cx, START);
                let start = start.expect("the start function was exported");
                run(cx, &start, Vec::new(), script)?;
            }
            Ok(instance)
        })
    }

    fn export(&self, instance: &Instance, name: &str) -> Option<Extern<Self>> {
        let found = self.store.with(|cx| instance.get_export(cx, name))?;
        Some(match found {
            vm::Extern::Func(func) => Extern::Func(func),
            vm::Extern::Table(table) => Extern::Table(table),
            vm::Extern::Memory(memory) => Extern::Memory(Memory::Own(memory)),
            vm::Extern::SharedMemory(memory) => Extern::Memory(Memory::Shared(memory)),
            vm::Extern::Global(global) => Extern::Global(global),
            vm::Extern::Tag(tag) => Extern::Tag(tag),
        })
    }

    fn imports_func(&self, module: &Module, import: usize, ty: &FuncType) -> bool {
        let import = module.module.imports().nth(import);
        let own =
            self.defined(|defined| defined.own_func_type(&self.engine, &ty.params, &ty.results));
        match (import.map(|import| import.ty()), own) {
            (Some(vm::ExternType::Func(ty)), Ok(own)) => vm::FuncType::eq(&ty, &own),
            _ => false,
        }
    }

    fn func_new(&self, ty: &FuncType, slot: usize) -> Result<Func, String> {
        let own =
            self.defined(|defined| defined.own_func_type(&self.engine, &ty.params, &ty.results))?;
        Ok(self.store.with(|cx| script_func(cx, own, slot)))
    }

    fn func_type(&self, func: &Func) -> FuncType {
        let own = self.store.with(|cx| func.ty(&cx));
        self.defined(|defined| defined.func_type(&own))
    }

    fn func_key(&self, func: &Func) -> Key {
        Key::Func(self.scoped(|cx| canonical(cx, func)))
    }

    fn call(
        &self,
        func: &Func,
        args: Vec<Raw<Self>>,
        script: &mut dyn Script<Self>,
    ) -> Result<Vec<Raw<Self>>, Stop<Self>> {
        self.scoped(|cx| run(cx, func, args, script))
    }

    fn awaited(paused: &Infallible) -> &[ValType] {
        match *paused {}
    }

    fn resume(
        &self,
        paused: Infallible,
        _: Result<Vec<Raw<Self>>, Stop<Self>>,
        _: &mut dyn Script<Self>,
    ) -> Result<Vec<Raw<Self>>, Stop<Self>> {
        match paused {}
    }

    fn memory_new(&self, ty: &MemoryType) -> Result<Memory, String> {
        let own = own_memory_type(ty)?;
        if ty.shared {
            let shared = SharedMemory::new(&self.engine, own).map_err(message)?;
            return Ok(Memory::Shared(shared));
        }
        let made = self.store.with(|cx| vm::Memory::new(cx, own));
        Ok(Memory::Own(made.map_err(message)?))
    }

    fn memory_type(&self, memory: &Memory) -> MemoryType {
        memory_type(&match memory {
            Memory::Own(memory) => self.store.with(|cx| memory.ty(&cx)),
            Memory::Shared(memory) => memory.ty(),
        })
    }

    fn memory_grow(&self, memory: &Memory, delta: u64) -> Result<u64, String> {
        match memory {
            Memory::Own(memory) => self.store.with(|cx| memory.grow(cx, delta)),
            Memory::Shared(memory) => memory.grow(delta),
        }
        .map_err(message)
    }

    fn memory_bytes(&self, memory: &Memory) -> (*mut u8, usize) {
        match memory {
            Memory::Own(memory) => self
                .store
                .with(|cx| (memory.data_ptr(&cx), memory.data_size(&cx))),
            Memory::Shared(memory) => {
                let data = memory.data();
                (data.as_ptr().cast_mut().cast(), data.len())
            },
        }
    }

    fn table_new(&self, ty: &TableType, init: Raw<Self>) -> Result<Table, String> {
        let element = self.defined(|defined| defined.own_ref_type(ty.element))?;
        let own = own_table_type(element.clone(), &ty.limits)?;
        self.scoped(|cx| {
            let init = lower(cx.as_context_mut(), init, &vm::ValType::Ref(element))
                .map_err(message)?
                .ref_()
                .ok_or("a table holds references")?;
            Table::new(&mut *cx, own, init).map_err(message)
        })
    }

    fn table_type(&self, table: &Table) -> TableType {
        let own = self.store.with(|cx| table.ty(&cx));
        self.defined(|defined| defined.table_type(&own))
    }

    fn table_size(&self, table: &Table) -> u64 {
        self.store.with(|cx| table.size(&cx))
    }

    fn table_get(&self, table: &Table, index: u64) -> Option<Raw<Self>> {
        self.scoped(|cx| {
            let element = table.get(&mut *cx, index)?;
            lift(cx.as_context_mut(), &element.into()).ok()
        })
    }

    fn table_set(&self, table: &Table, index: u64, value: Raw<Self>) -> Result<(), String> {
        self.scoped(|cx| {
            let element = vm::ValType::Ref(table.ty(&*cx).element().clone());
            let value = lower(cx.as_context_mut(), value, &element)
                .map_err(message)?
                .ref_()
                .ok_or("a table holds references")?;
            table.set(&mut *cx, index, value).map_err(message)
        })
    }

    fn table_grow(&self, table: &Table, delta: u64, init: Raw<Self>) -> Result<u64, String> {
        self.scoped(|cx| {
            let element = vm::ValType::Ref(table.ty(&*cx).element().clone());
            let init = lower(cx.as_context_mut(), init, &element)
                .map_err(message)?
                .ref_()
                .ok_or("a table holds references")?;
            table.grow(&mut *cx, delta, init).map_err(message)
        })
    }

    fn global_new(&self, ty: &GlobalType, value: Raw<Self>) -> Result<Global, String> {
        let content = self.defined(|defined| defined.own_val_type(ty.content))?;
        let mutability = if ty.mutable {
            Mutability::Var
        } else {
            Mutability::Const
        };
        self.scoped(|cx| {
            let value = lower(cx.as_context_mut(), value, &content).map_err(message)?;
            let ty = vm::GlobalType::new(content, mutability);
            Global::new(&mut *cx, ty, value).map_err(message)
        })
    }

    fn global_type(&self, global: &Global) -> GlobalType {
        let own = self.store.with(|cx| global.ty(&cx));
        self.defined(|defined| defined.global_type(&own))
    }

    fn global_get(&self, global: &Global) -> Raw<Self> {
        self.scoped(|cx| {
            let value = global.get(&mut *cx);
            lift(cx.as_context_mut(), &value).unwrap_or(Raw::Null)
        })
    }

    fn global_set(&self, global: &Global, value: Raw<Self>) -> Result<(), String> {
        self.scoped(|cx| {
            let content = global.ty(&*cx).content().clone();
            let value = lower(cx.as_context_mut(), value, &content).map_err(message)?;
            global.set(&mut *cx, value).map_err(message)
        })
    }

    fn tag_new(&self, params: &[ValType]) -> Result<Tag, String> {
        let own = self.defined(|defined| defined.own_func_type(&self.engine, params, &[]))?;
        self.store
            .with(|cx| Tag::new(cx, &TagType::new(own)))
            .map_err(message)
    }

    fn tag_type(&self, tag: &Tag) -> Vec<ValType> {
        let own = self.own_tag_type(tag);
        self.defined(|defined| defined.val_types(own.ty().params()))
    }

    fn tag_key(&self, tag: &Tag) -> Key {
        Key::Tag(format!("{tag:?}"))
    }

    fn exn_new(&self, tag: &Tag, payload: Vec<Raw<Self>>) -> Result<Self::Exn, String> {
        let own = self.own_tag_type(tag);
        self.scoped(|cx| {
            let fields = lower_all(cx, payload, own.ty().params())?;
            let ty = ExnType::from_tag_type(&own)?;
            let pre = ExnRefPre::new(&mut *cx, ty);
            ExnRef::new(&mut *cx, &pre, tag, &fields)?.to_owned_rooted(&mut *cx)
        })
        .map_err(message)
    }

    fn exn_tag(&self, exn: &Self::Exn) -> Tag {
        self.scoped(|cx| exn.to_rooted(&mut *cx).tag(&mut *cx))
            .expect("an owned root stays rooted")
    }

    fn exn_payload(&self, exn: &Self::Exn) -> Vec<Raw<Self>> {
        self.scoped(|cx| {
            let exn = exn.to_rooted(&mut *cx);
            let fields: Vec<Val> = exn.fields(&mut *cx)?.collect();
            lift_all(cx, &fields)
        })
        .expect("an owned root stays rooted")
    }

    fn exn_key(&self, exn: &Self::Exn) -> Key {
        Key::Object(self.store.with(|cx| address(&cx, exn)))
    }

    fn object_key(&self, object: &Self::Object) -> Key {
        Key::Object(self.store.with(|cx| address(&cx, object)))
    }

    fn matches(&self, value: Raw<Self>, ty: RefType) -> bool {
        let Ok(own) = self.defined(|defined| defined.own_val_type(ValType::Ref(ty))) else {
            return false;
        };
        self.scoped(|cx| {
            let value = lower(cx.as_context_mut(), value, &own);
            value.and_then(|value| value.matches_ty(&*cx, &own))
        })
        .unwrap_or(false)
    }

    fn chars(&self) -> Option<RefType> {
        let own = self.chars_type();
        Some(self.defined(|defined| defined.ref_type(&own)))
    }

    fn read_chars(&self, object: &Self::Object, start: u32, end: u32) -> Option<Vec<u16>> {
        self.scoped(|cx| {
            let array = object.to_rooted(&mut *cx).as_array(&*cx).ok()??;
            let chars = array.elems(&mut *cx).ok()?;
            if start > end || end as usize > chars.len() {
                return None;
            }
            let wanted = chars.skip(start as usize).take((end - start) as usize);
            wanted.map(|char| Some(char.i32()? as u16)).collect()
        })
    }

    fn write_chars(&self, object: &Self::Object, start: u32, chars: &[u16]) -> bool {
        self.scoped(|cx| {
            let array = object.to_rooted(&mut *cx).as_array(&*cx).ok()??;
            let end = start as usize + chars.len();
            if end > array.len(&*cx).ok()? as usize {
                return None;
            }
            for (at, char) in (start..).zip(chars) {
                array.set(&mut *cx, at, Val::I32(i32::from(*char))).ok()?;
            }
            Some(())
        })
        .is_some()
    }

    fn moved(&self) -> bool {
        self.scoped(|cx| {
            let flag = cx.as_context().data().moved.clone();
            if !flag.swap(false, Ordering::Relaxed) {
                return false;
            }
            drop(ExternRef::new(&mut *cx, Canary(flag)));
            true
        })
    }

    fn host_new(&self, slot: usize) {
        self.store.with(|cx| cx.data().hosts.add(slot));
    }

    fn host_drop(&self, slot: usize) {
        self.store.with(|cx| cx.data().hosts.forget(slot));
    }

    fn idle_hosts(&self, collect: bool) -> Vec<usize> {
        self.store.with(|mut cx| {
            if collect {
                let _ = cx.gc(None);
            }
            cx.data().hosts.take_idle()
        })
    }
}
