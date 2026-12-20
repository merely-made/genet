use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use wasmi::{
    Config, Engine, Error, Extern, ExternRef, ExternType, Func, FuncType, Global, Instance, Module,
    Store, Table, Val, errors::HostError,
};

use crate::json;
use crate::memory::MemoryEntry;
use crate::sections::{self, FUNC_KIND, GLOBAL_KIND, MEMORY_KIND, START_EXPORT, TABLE_KIND};
use crate::slab::Slab;

#[derive(Debug)]
pub struct ImportCall {
    pub slot: usize,
    pub params: Vec<Val>,
}

impl fmt::Display for ImportCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "script function {} called", self.slot)
    }
}

impl HostError for ImportCall {}

const SCRIPT_KIND: u8 = 4;

pub enum ImportValue {
    Script(usize),
    Entity(u8, usize),
}

impl ImportValue {
    pub fn parse_plan(plan: &str) -> Option<Vec<Self>> {
        plan.split(',')
            .filter(|entry| !entry.is_empty())
            .map(|entry| {
                let (kind, handle) = entry.split_once(':')?;
                let (kind, handle) = (kind.parse::<u8>().ok()?, handle.parse().ok()?);
                Some(if kind == SCRIPT_KIND {
                    Self::Script(handle)
                } else {
                    Self::Entity(kind, handle)
                })
            })
            .collect()
    }
}

pub type Exports = Rc<Vec<(String, u8, u32)>>;

pub struct ModuleEntry {
    pub module: Module,
    has_start: bool,
    import_order: Vec<usize>,
    pub exports: Exports,
}

pub struct InstanceEntry {
    pub instance: Instance,
    exports: Exports,
    pub imported: [Vec<usize>; 4],
}

pub(crate) struct FuncEntry {
    func: Func,
    index: Option<u32>,
    pub(crate) key: String,
}

pub(crate) const UNBOUNDED_FUEL: u64 = u64::MAX;

pub struct WasmHost<V> {
    pub(crate) engine: RefCell<Engine>,
    pub store: RefCell<Store<()>>,
    pub(crate) modules: RefCell<Slab<ModuleEntry>>,
    pub(crate) instances: RefCell<Slab<InstanceEntry>>,
    pub(crate) funcs: RefCell<Slab<FuncEntry>>,
    pub(crate) func_handles: RefCell<HashMap<String, usize>>,
    pub(crate) externs: RefCell<HashMap<usize, ExternRef>>,
    pub(crate) next_extern: Cell<usize>,
    pub(crate) memories: RefCell<Slab<MemoryEntry>>,
    pub(crate) globals: RefCell<Slab<Global>>,
    pub(crate) tables: RefCell<Slab<Table>>,
    pub(crate) wrappers: Cell<usize>,
    pub(crate) buffers: Cell<usize>,
    pub(crate) resets: Cell<usize>,
    pub(crate) record_seq: Cell<u64>,
    pub(crate) defined: RefCell<HashMap<(usize, u8, u32), usize>>,
    pub results: RefCell<Vec<Val>>,
    pub staged: RefCell<Vec<V>>,
    pub trap: RefCell<String>,
}

fn kind_of(ty: &ExternType) -> u8 {
    match ty {
        ExternType::Func(_) => FUNC_KIND,
        ExternType::Table(_) => TABLE_KIND,
        ExternType::Memory(_) => MEMORY_KIND,
        ExternType::Global(_) => GLOBAL_KIND,
    }
}

fn import_order(module: &Module, original: &[(String, String, u8)]) -> Vec<usize> {
    let wasmi: Vec<(String, String, u8)> = module
        .imports()
        .map(|i| {
            (
                i.module().to_string(),
                i.name().to_string(),
                kind_of(i.ty()),
            )
        })
        .collect();
    let mut used = vec![false; wasmi.len()];
    let mut order = Vec::with_capacity(original.len());
    for entry in original {
        match (0..wasmi.len()).find(|&w| !used[w] && wasmi[w] == *entry) {
            Some(w) => {
                used[w] = true;
                order.push(w);
            },
            None => return (0..wasmi.len()).collect(),
        }
    }
    if order.len() == wasmi.len() {
        order
    } else {
        (0..wasmi.len()).collect()
    }
}

pub(crate) fn fresh_store(fuel: u64) -> (Engine, Store<()>) {
    let mut config = Config::default();
    config
        .consume_fuel(true)
        .wasm_simd(true)
        .wasm_relaxed_simd(true)
        .wasm_memory64(true);
    let engine = Engine::new(&config);
    let mut store = Store::new(&engine, ());
    store.set_fuel(fuel).expect("fuel is enabled");
    (engine, store)
}

fn func_key(func: &Func) -> String {
    format!("{func:?}")
}

impl<V> Default for WasmHost<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> WasmHost<V> {
    pub fn new() -> Self {
        let (engine, store) = fresh_store(UNBOUNDED_FUEL);
        Self {
            engine: RefCell::new(engine),
            store: RefCell::new(store),
            modules: RefCell::default(),
            instances: RefCell::default(),
            funcs: RefCell::default(),
            func_handles: RefCell::default(),
            externs: RefCell::default(),
            next_extern: Cell::new(0),
            memories: RefCell::default(),
            globals: RefCell::default(),
            tables: RefCell::default(),
            wrappers: Cell::new(0),
            buffers: Cell::new(0),
            resets: Cell::new(0),
            record_seq: Cell::new(0),
            defined: RefCell::default(),
            results: RefCell::default(),
            staged: RefCell::default(),
            trap: RefCell::default(),
        }
    }

    pub fn set_budget(&self, fuel: Option<u64>) {
        let fuel = fuel.unwrap_or(UNBOUNDED_FUEL);
        let mut store = self.store.borrow_mut();
        store.set_fuel(fuel).expect("fuel is enabled");
    }

    pub fn compile(&self, bytes: Vec<u8>) -> Result<usize, String> {
        let prepared = sections::prepare(bytes);
        let module =
            Module::new(&self.engine.borrow(), &prepared.bytes).map_err(|e| e.to_string())?;
        let import_order = import_order(&module, &prepared.imports);
        Ok(self.modules.borrow_mut().insert(ModuleEntry {
            module,
            has_start: prepared.has_start,
            import_order,
            exports: Rc::new(prepared.exports),
        }))
    }

    pub fn describe(&self, handle: usize) -> Option<String> {
        let modules = self.modules.borrow();
        let entry = modules.get(handle)?;
        let imports: Vec<_> = entry.module.imports().collect();
        let mut out = String::from("{\"imports\":[");
        for (i, import) in entry.import_order.iter().map(|&w| &imports[w]).enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"module\":");
            json::string(&mut out, import.module());
            out.push_str(",\"name\":");
            json::string(&mut out, import.name());
            out.push(',');
            json::extern_type(&mut out, import.ty());
            out.push('}');
        }
        out.push_str("],\"exports\":[");
        let exports = entry
            .exports
            .iter()
            .filter(|(name, _, _)| name != START_EXPORT);
        for (i, (name, _, _)) in exports.enumerate() {
            let ty = entry.module.get_export(name)?;
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            json::string(&mut out, name);
            out.push(',');
            json::extern_type(&mut out, &ty);
            out.push('}');
        }
        out.push_str("]}");
        Some(out)
    }

    pub fn custom_section(&self, module: usize, name: &str, nth: usize) -> Option<Vec<u8>> {
        let modules = self.modules.borrow();
        let module = &modules.get(module)?.module;
        let section = module
            .custom_sections()
            .filter(|s| s.name() == name)
            .nth(nth)?;
        Some(section.data().to_vec())
    }

    pub fn script_func(&self, store: &mut Store<()>, ty: FuncType, slot: usize) -> Func {
        Func::new(store, ty, move |_, params, _| {
            Err(Error::host(ImportCall {
                slot,
                params: params.to_vec(),
            }))
        })
    }

    fn entity(&self, kind: u8, handle: usize) -> Option<Extern> {
        Some(match kind {
            FUNC_KIND => Extern::Func(self.func(handle)?),
            TABLE_KIND => Extern::Table(self.tables.borrow().copied(handle)?),
            MEMORY_KIND => Extern::Memory(self.memory(handle)?),
            GLOBAL_KIND => Extern::Global(self.globals.borrow().copied(handle)?),
            _ => return None,
        })
    }

    pub fn instantiate(
        &self,
        module: usize,
        values: Vec<ImportValue>,
    ) -> Result<(usize, Option<Func>), String> {
        let modules = self.modules.borrow();
        let entry = modules.get(module).ok_or("link:not a module")?;
        let imports: Vec<_> = entry.module.imports().collect();
        if values.len() != imports.len() {
            return Err("link:the wrong number of imports".to_string());
        }
        let mut externs: Vec<Option<Extern>> = vec![None; imports.len()];
        let mut imported: [Vec<usize>; 4] = Default::default();
        for (value, &w) in values.into_iter().zip(&entry.import_order) {
            let ext = match (imports[w].ty(), value) {
                (ExternType::Func(ty), ImportValue::Script(slot)) => {
                    let mut store = self.store.borrow_mut();
                    let func = self.script_func(&mut store, ty.clone(), slot);
                    Extern::Func(func)
                },
                (_, ImportValue::Entity(kind, handle)) => {
                    let ext = self
                        .entity(kind, handle)
                        .ok_or("link:not a WebAssembly object")?;
                    if kind != FUNC_KIND {
                        imported[kind as usize].push(handle);
                    }
                    ext
                },
                (ty, ImportValue::Script(_)) => {
                    return Err(format!(
                        "link:a {} import needs a WebAssembly object",
                        json::kind_name(ty)
                    ));
                },
            };
            externs[w] = Some(ext);
        }
        let externs: Vec<Extern> = externs.into_iter().flatten().collect();
        let mut store = self.store.borrow_mut();
        let instance = Instance::new(&mut *store, &entry.module, &externs).map_err(|e| {
            let prefix = if e.as_trap_code().is_some() {
                "trap"
            } else {
                "link"
            };
            format!("{prefix}:{e}")
        })?;
        let start = entry
            .has_start
            .then(|| instance.get_func(&*store, START_EXPORT))
            .flatten();
        let exports = entry.exports.clone();
        let handle = self.instances.borrow_mut().insert(InstanceEntry {
            instance,
            exports,
            imported,
        });
        Ok((handle, start))
    }

    pub fn export_of(&self, instance: usize, name: &str, kind: u8) -> Option<usize> {
        let (exports, inst) = {
            let instances = self.instances.borrow();
            let entry = instances.get(instance)?;
            (entry.exports.clone(), entry.instance)
        };
        let index = exports
            .iter()
            .find(|(export, k, _)| export == name && *k == kind)
            .map(|(_, _, index)| *index)?;
        if kind == FUNC_KIND {
            let func = inst.get_func(&*self.store.borrow(), name)?;
            return Some(self.func_handle(func, Some(index)));
        }
        let imported = self.instances.borrow().get(instance)?.imported[kind as usize]
            .get(index as usize)
            .copied();
        if imported.is_some() {
            return imported;
        }
        if let Some(handle) = self.defined.borrow().get(&(instance, kind, index)) {
            return Some(*handle);
        }
        let handle = {
            let store = self.store.borrow();
            match kind {
                MEMORY_KIND => self.push_memory(inst.get_memory(&*store, name)?),
                TABLE_KIND => self
                    .tables
                    .borrow_mut()
                    .insert(inst.get_table(&*store, name)?),
                GLOBAL_KIND => self
                    .globals
                    .borrow_mut()
                    .insert(inst.get_global(&*store, name)?),
                _ => return None,
            }
        };
        self.defined
            .borrow_mut()
            .insert((instance, kind, index), handle);
        Some(handle)
    }

    pub fn func_handle(&self, func: Func, index: Option<u32>) -> usize {
        let key = func_key(&func);
        if let Some(handle) = self.func_handles.borrow().get(&key) {
            return *handle;
        }
        let handle = self.funcs.borrow_mut().insert(FuncEntry {
            func,
            index,
            key: key.clone(),
        });
        self.func_handles.borrow_mut().insert(key, handle);
        handle
    }

    pub fn func(&self, handle: usize) -> Option<Func> {
        self.funcs.borrow().get(handle).map(|e| e.func)
    }

    pub fn signature(&self, handle: usize) -> Option<String> {
        let funcs = self.funcs.borrow();
        let entry = funcs.get(handle)?;
        let ty = entry.func.ty(&*self.store.borrow());
        let mut out = String::from("{\"index\":");
        match entry.index {
            Some(index) => out.push_str(&index.to_string()),
            None => out.push_str("null"),
        }
        out.push(',');
        json::func(&mut out, &ty);
        out.push('}');
        Some(out)
    }

    pub fn func_type(&self, func: &Func) -> FuncType {
        func.ty(&*self.store.borrow())
    }
}
