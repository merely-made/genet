use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::json;
use crate::memory::MemoryEntry;
use crate::runtime::{Export, Extern, Import, Link, Raw, Runtime, Script, Stop};
use crate::script::{Imports, Refusal, Thrown};
use crate::sections::{FUNC_KIND, GLOBAL_KIND, MEMORY_KIND, Sections, TABLE_KIND};
use crate::slab::{Keyed, Slab};
use crate::types::{FuncType, ValType};
use crate::value::{Arg, Fault, Ret, Token, Val, type_fault};

pub(crate) const SCRIPT_LINK: u8 = 8;

pub(crate) struct ModuleEntry<R: Runtime> {
    module: R::Module,
    bytes: Vec<u8>,
    sections: Sections,
    imports: Vec<Import>,
    exports: Rc<Vec<Export>>,
}

pub(crate) struct InstanceEntry<R: Runtime> {
    instance: R::Instance,
    exports: Rc<Vec<Export>>,
    imported: [Vec<usize>; 4],
    defined: HashMap<(u8, u32), usize>,
}

pub(crate) struct FuncEntry<R: Runtime> {
    pub(crate) func: R::Func,
    pub(crate) ty: Rc<FuncType>,
    index: Option<u32>,
}

pub struct Host<R: Runtime> {
    pub(crate) runtime: RefCell<Rc<R>>,
    pub(crate) modules: RefCell<Slab<Rc<ModuleEntry<R>>>>,
    pub(crate) instances: RefCell<Slab<InstanceEntry<R>>>,
    pub(crate) funcs: RefCell<Keyed<R::Key, FuncEntry<R>>>,
    pub(crate) tables: RefCell<Slab<R::Table>>,
    pub(crate) memories: RefCell<Slab<MemoryEntry<R::Memory>>>,
    pub(crate) globals: RefCell<Slab<R::Global>>,
    pub(crate) hosts: RefCell<HashSet<usize>>,
    pub(crate) next_host: Cell<usize>,
    pub(crate) wrappers: Cell<usize>,
    pub(crate) buffers: Cell<usize>,
    pub(crate) resets: Cell<usize>,
    pub(crate) record_seq: Cell<u64>,
    pub(crate) results: RefCell<Vec<Val>>,
    pub(crate) staged: RefCell<Vec<Arg>>,
    pub(crate) stopped: RefCell<String>,
    running: Cell<usize>,
}

struct Bridge<'a, R: Runtime> {
    host: &'a Host<R>,
    imports: &'a mut dyn Imports,
}

impl<R: Runtime> Script<R> for Bridge<'_, R> {
    fn call(
        &mut self,
        slot: usize,
        params: Vec<Raw<R>>,
        results: &[ValType],
    ) -> Result<Vec<Raw<R>>, Stop> {
        let params: Vec<Val> = params.into_iter().map(|raw| self.host.val(raw)).collect();
        let answer = self
            .imports
            .call(slot, &params)
            .map_err(|Thrown| Stop::Thrown)?;
        let values = match results {
            [] => return Ok(Vec::new()),
            [_] => Val::list(&[answer], results),
            _ => Val::list(&self.host.staged.take(), results),
        };
        values
            .and_then(|values| self.host.raws(&values))
            .ok_or_else(|| Stop::Trap("a script function returned the wrong type".to_string()))
    }
}

fn stopped(stop: Stop) -> Result<String, Thrown> {
    Ok(match stop {
        Stop::Thrown => return Err(Thrown),
        Stop::Link(message) => format!("link:{message}"),
        Stop::Trap(message) => format!("trap:{message}"),
        Stop::Overflow(message) => format!("stack:{message}"),
    })
}

impl<R: Runtime> Host<R> {
    pub fn new(fuel: Option<u64>) -> Self {
        Self {
            runtime: RefCell::new(Rc::new(R::new(fuel))),
            modules: RefCell::default(),
            instances: RefCell::default(),
            funcs: RefCell::default(),
            tables: RefCell::default(),
            memories: RefCell::default(),
            globals: RefCell::default(),
            hosts: RefCell::default(),
            next_host: Cell::new(0),
            wrappers: Cell::new(0),
            buffers: Cell::new(0),
            resets: Cell::new(0),
            record_seq: Cell::new(0),
            results: RefCell::default(),
            staged: RefCell::default(),
            stopped: RefCell::default(),
            running: Cell::new(0),
        }
    }

    pub(crate) fn runtime(&self) -> Rc<R> {
        self.runtime.borrow().clone()
    }

    pub(crate) fn is_running(&self) -> bool {
        self.running.get() > 0
    }

    pub(crate) fn raw(&self, value: Val) -> Option<Raw<R>> {
        Some(match value {
            Val::I32(n) => Raw::I32(n),
            Val::I64(n) => Raw::I64(n),
            Val::F32(n) => Raw::F32(n),
            Val::F64(n) => Raw::F64(n),
            Val::V128 => Raw::V128,
            Val::Ref(None) => Raw::Null,
            Val::Ref(Some(Token::Func(handle))) => {
                Raw::Func(self.funcs.borrow().get(handle)?.func.clone())
            },
            Val::Ref(Some(Token::Host(slot))) => {
                Raw::Host(self.hosts.borrow().get(&slot).copied()?)
            },
            Val::Ref(Some(_)) => return None,
        })
    }

    fn raws(&self, values: &[Val]) -> Option<Vec<Raw<R>>> {
        values.iter().map(|value| self.raw(*value)).collect()
    }

    pub(crate) fn val(&self, raw: Raw<R>) -> Val {
        match raw {
            Raw::I32(n) => Val::I32(n),
            Raw::I64(n) => Val::I64(n),
            Raw::F32(n) => Val::F32(n),
            Raw::F64(n) => Val::F64(n),
            Raw::V128 => Val::V128,
            Raw::Null => Val::Ref(None),
            Raw::Func(func) => Val::Ref(Some(Token::Func(self.func_handle(func, None)))),
            Raw::Host(slot) => Val::Ref(Some(Token::Host(slot))),
        }
    }

    fn run<T>(
        &self,
        imports: &mut dyn Imports,
        work: impl FnOnce(&R, &mut dyn Script<R>) -> T,
    ) -> T {
        struct Running<'a>(&'a Cell<usize>);
        impl Drop for Running<'_> {
            fn drop(&mut self) {
                self.0.set(self.0.get() - 1);
            }
        }
        self.running.set(self.running.get() + 1);
        let _running = Running(&self.running);
        let mut bridge = Bridge {
            host: self,
            imports,
        };
        work(&self.runtime(), &mut bridge)
    }

    pub(crate) fn compile(&self, bytes: &[u8]) -> Result<usize, String> {
        let compiled = self.runtime().compile(bytes)?;
        Ok(self.modules.borrow_mut().insert(Rc::new(ModuleEntry {
            module: compiled.module,
            bytes: bytes.to_vec(),
            sections: Sections::read(bytes).unwrap_or_default(),
            imports: compiled.imports,
            exports: Rc::new(compiled.exports),
        })))
    }

    pub(crate) fn describe(&self, module: usize) -> Option<String> {
        let module = self.modules.borrow().cloned(module)?;
        Some(json::module(&module.imports, &module.exports))
    }

    pub(crate) fn custom_section(&self, module: usize, name: &str, nth: usize) -> Option<Vec<u8>> {
        let module = self.modules.borrow().cloned(module)?;
        let section = module.sections.custom(&module.bytes, name, nth)?;
        Some(section.to_vec())
    }

    fn entity(&self, kind: u8, handle: usize) -> Option<Extern<R>> {
        Some(match kind {
            FUNC_KIND => Extern::Func(self.funcs.borrow().get(handle)?.func.clone()),
            TABLE_KIND => Extern::Table(self.tables.borrow().cloned(handle)?),
            MEMORY_KIND => Extern::Memory(self.memory(handle)?),
            GLOBAL_KIND => Extern::Global(self.globals.borrow().cloned(handle)?),
            _ => return None,
        })
    }

    pub(crate) fn instantiate(
        &self,
        args: &[Arg],
        imports: &mut dyn Imports,
    ) -> Result<Ret, Refusal> {
        let [module, Arg::Text(plan)] = args else {
            return Ok(type_fault("expected a module and a plan")?);
        };
        let module = module
            .handle()
            .and_then(|h| self.modules.borrow().cloned(h));
        let Some(module) = module else {
            return Ok(type_fault("not a module handle")?);
        };
        let mut links = Vec::new();
        let mut imported: [Vec<usize>; 4] = Default::default();
        for entry in plan.split(',').filter(|entry| !entry.is_empty()) {
            let link = entry.split_once(':').and_then(|(kind, handle)| {
                let (kind, handle) = (kind.parse::<u8>().ok()?, handle.parse().ok()?);
                if kind == SCRIPT_LINK {
                    return Some(Link::Script(handle));
                }
                let entity = self.entity(kind, handle)?;
                imported[usize::from(kind)].push(handle);
                Some(Link::Extern(entity))
            });
            let Some(link) = link else {
                return Ok(type_fault("malformed import plan")?);
            };
            links.push(link);
        }
        if links.len() != module.imports.len() {
            return Ok(type_fault("the wrong number of imports")?);
        }
        let made = self.run(imports, |runtime, script| {
            runtime.instantiate(&module.module, links, script)
        });
        let instance = match made {
            Ok(instance) => instance,
            Err(stop) => return Ok(Ret::Text(stopped(stop)?)),
        };
        Ok(Ret::handle(self.instances.borrow_mut().insert(
            InstanceEntry {
                instance,
                exports: module.exports.clone(),
                imported,
                defined: HashMap::new(),
            },
        )))
    }

    pub(crate) fn export_of(&self, instance: usize, name: &str, kind: u8) -> Option<usize> {
        let (made, index) = {
            let instances = self.instances.borrow();
            let entry = instances.get(instance)?;
            let export = entry.exports.iter().find(|export| export.name == name)?;
            let index = export.index;
            let known = entry
                .imported
                .get(usize::from(kind))?
                .get(index as usize)
                .or_else(|| entry.defined.get(&(kind, index)));
            if kind != FUNC_KIND && known.is_some() {
                return known.copied();
            }
            (entry.instance.clone(), index)
        };
        let handle = match (kind, self.runtime().export(&made, name)?) {
            (FUNC_KIND, Extern::Func(func)) => return Some(self.func_handle(func, Some(index))),
            (TABLE_KIND, Extern::Table(table)) => self.tables.borrow_mut().insert(table),
            (MEMORY_KIND, Extern::Memory(memory)) => self.push_memory(memory),
            (GLOBAL_KIND, Extern::Global(global)) => self.globals.borrow_mut().insert(global),
            _ => return None,
        };
        let mut instances = self.instances.borrow_mut();
        instances
            .get_mut(instance)?
            .defined
            .insert((kind, index), handle);
        Some(handle)
    }

    pub(crate) fn func_handle(&self, func: R::Func, index: Option<u32>) -> usize {
        let runtime = self.runtime();
        let key = runtime.func_key(&func);
        if let Some(handle) = self.funcs.borrow().handle(&key) {
            return handle;
        }
        let ty = Rc::new(runtime.func_type(&func));
        self.funcs
            .borrow_mut()
            .insert(key, FuncEntry { func, ty, index })
    }

    pub(crate) fn signature(&self, func: usize) -> Option<String> {
        let funcs = self.funcs.borrow();
        let entry = funcs.get(func)?;
        Some(json::signature(entry.index, &entry.ty))
    }

    pub(crate) fn call(&self, args: &[Arg], imports: &mut dyn Imports) -> Result<Ret, Refusal> {
        let found = args.first().and_then(Arg::handle).and_then(|handle| {
            let funcs = self.funcs.borrow();
            let entry = funcs.get(handle)?;
            Some((entry.func.clone(), entry.ty.clone()))
        });
        let Some((func, ty)) = found else {
            return Ok(type_fault("not a function handle")?);
        };
        let values = Val::list(&args[1..], &ty.params).and_then(|values| self.raws(&values));
        let Some(values) = values else {
            return Ok(type_fault("an argument of the wrong type")?);
        };
        match self.run(imports, |runtime, script| {
            runtime.call(&func, values, script)
        }) {
            Ok(results) => {
                let mut results: Vec<Val> = results.into_iter().map(|raw| self.val(raw)).collect();
                Ok(match results.len() {
                    0 => Ret::Undefined,
                    1 => results.remove(0).into(),
                    many => {
                        self.results.replace(results);
                        Ret::handle(many)
                    },
                })
            },
            Err(stop) => {
                self.stopped.replace(stopped(stop)?);
                Err(Refusal::Stopped)
            },
        }
    }
}

impl From<Fault> for Refusal {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<Thrown> for Refusal {
    fn from(_: Thrown) -> Self {
        Self::Thrown
    }
}
