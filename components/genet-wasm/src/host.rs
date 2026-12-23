use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::builtins::{Options, Role};
use crate::json;
use crate::memory::MemoryEntry;
use crate::runtime::{Export, Extern, Import, Link, Raw, Runtime, Script, Stop};
use crate::script::{Imports, Refusal, Thrown};
use crate::sections::{FUNC_KIND, GLOBAL_KIND, MEMORY_KIND, Sections, TABLE_KIND, TAG_KIND};
use crate::slab::{Keyed, Slab};
use crate::types::{FuncType, RefType, ValType};
use crate::value::{Arg, Fault, Ret, Token, Val, type_fault};

pub(crate) const SCRIPT_LINK: u8 = 8;

pub(crate) struct ModuleEntry<R: Runtime> {
    module: R::Module,
    bytes: Vec<u8>,
    sections: Sections,
    imports: Vec<Import>,
    roles: Vec<Role>,
    exports: Rc<Vec<Export>>,
}

pub(crate) struct InstanceEntry<R: Runtime> {
    instance: R::Instance,
    exports: Rc<Vec<Export>>,
    imported: [Vec<usize>; 5],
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
    pub(crate) tags: RefCell<Keyed<R::Key, R::Tag>>,
    pub(crate) exns: RefCell<Keyed<R::Key, R::Exn>>,
    pub(crate) objects: RefCell<Keyed<R::Key, R::Object>>,
    pub(crate) js_tag: RefCell<Option<R::Tag>>,
    pub(crate) raised: RefCell<Option<Stop<R>>>,
    pub(crate) paused: RefCell<Slab<Option<R::Paused>>>,
    pub(crate) pausable: Cell<bool>,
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
    ) -> Result<Vec<Raw<R>>, Stop<R>> {
        let params: Vec<Val> = params.into_iter().map(|raw| self.host.val(raw)).collect();
        let answer = self.imports.call(slot, &params);
        let raised = self.host.raised.take();
        let answer = answer.map_err(|Thrown| Stop::Thrown)?;
        if let Some(raised) = raised {
            return Err(raised);
        }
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
            tags: RefCell::default(),
            exns: RefCell::default(),
            objects: RefCell::default(),
            js_tag: RefCell::default(),
            raised: RefCell::default(),
            paused: RefCell::default(),
            pausable: Cell::new(false),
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

    fn stopped(&self, stop: Stop<R>) -> Result<String, Thrown> {
        Ok(match stop {
            Stop::Thrown => return Err(Thrown),
            Stop::Raised(exn) => match self.thrown_value(&exn) {
                Some(Val::Ref(None)) => "thrown:".to_string(),
                Some(Val::Ref(Some(token))) => format!("thrown:{}", token.encode()),
                _ => format!("exn:{}", self.exn_handle(exn)),
            },
            Stop::Paused(call) => {
                format!("paused:{}", self.paused.borrow_mut().insert(Some(call)))
            },
            Stop::Pause => "trap:this call cannot wait".to_string(),
            Stop::Link(message) => format!("link:{message}"),
            Stop::Trap(message) => format!("trap:{message}"),
            Stop::Overflow(message) => format!("stack:{message}"),
        })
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
            Val::Ref(Some(Token::I31(n))) => Raw::I31(n),
            Val::Ref(Some(Token::Struct(handle))) => {
                Raw::Struct(self.objects.borrow().get(handle)?.clone())
            },
            Val::Ref(Some(Token::Array(handle))) => {
                Raw::Array(self.objects.borrow().get(handle)?.clone())
            },
            Val::Ref(Some(Token::Exn(handle))) => Raw::Exn(self.exn(handle)?),
        })
    }

    pub(crate) fn raws(&self, values: &[Val]) -> Option<Vec<Raw<R>>> {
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
            Raw::I31(n) => Val::Ref(Some(Token::I31(n))),
            Raw::Struct(object) => Val::Ref(Some(Token::Struct(self.object_handle(object)))),
            Raw::Array(object) => Val::Ref(Some(Token::Array(self.object_handle(object)))),
            Raw::Exn(exn) => Val::Ref(Some(Token::Exn(self.exn_handle(exn)))),
        }
    }

    fn run<T>(
        &self,
        imports: &mut dyn Imports,
        pausable: bool,
        work: impl FnOnce(&R, &mut dyn Script<R>) -> T,
    ) -> T {
        struct Running<'a, R: Runtime>(&'a Host<R>, bool);
        impl<R: Runtime> Drop for Running<'_, R> {
            fn drop(&mut self) {
                self.0.running.set(self.0.running.get() - 1);
                self.0.pausable.set(self.1);
            }
        }
        self.running.set(self.running.get() + 1);
        let _running = Running(self, self.pausable.replace(pausable));
        let mut bridge = Bridge {
            host: self,
            imports,
        };
        work(&self.runtime(), &mut bridge)
    }

    pub(crate) fn compile(&self, bytes: &[u8], options: &Options) -> Result<usize, String> {
        let runtime = self.runtime();
        let compiled = runtime.compile(bytes)?;
        let roles = options.roles(&*runtime, &compiled.module, &compiled.imports)?;
        Ok(self.modules.borrow_mut().insert(Rc::new(ModuleEntry {
            module: compiled.module,
            bytes: bytes.to_vec(),
            sections: Sections::read(bytes).unwrap_or_default(),
            imports: compiled.imports,
            roles,
            exports: Rc::new(compiled.exports),
        })))
    }

    pub(crate) fn describe(&self, module: usize) -> Option<String> {
        let module = self.modules.borrow().cloned(module)?;
        Some(json::module(
            &module.imports,
            &module.roles,
            &module.exports,
        ))
    }

    pub(crate) fn module_bytes(&self, module: usize) -> Option<Vec<u8>> {
        Some(self.modules.borrow().cloned(module)?.bytes.clone())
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
            TAG_KIND => Extern::Tag(self.tag(handle)?),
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
        let mut imported: [Vec<usize>; 5] = Default::default();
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
        let made = self.run(imports, false, |runtime, script| {
            runtime.instantiate(&module.module, links, script)
        });
        let instance = match made {
            Ok(instance) => instance,
            Err(stop) => return Ok(Ret::Text(self.stopped(stop)?)),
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
            (TAG_KIND, Extern::Tag(tag)) => return Some(self.tag_handle(tag)),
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

    pub(crate) fn tag(&self, handle: usize) -> Option<R::Tag> {
        self.tags.borrow().get(handle).cloned()
    }

    pub(crate) fn tag_handle(&self, tag: R::Tag) -> usize {
        let key = self.runtime().tag_key(&tag);
        let mut tags = self.tags.borrow_mut();
        tags.handle(&key).unwrap_or_else(|| tags.insert(key, tag))
    }

    pub(crate) fn js_tag(&self) -> Result<R::Tag, String> {
        if let Some(tag) = &*self.js_tag.borrow() {
            return Ok(tag.clone());
        }
        let tag = self.runtime().tag_new(&[ValType::Ref(RefType::EXTERN)])?;
        self.js_tag.replace(Some(tag.clone()));
        Ok(tag)
    }

    pub(crate) fn has_tag(&self, exn: &R::Exn, tag: &R::Tag) -> bool {
        let runtime = self.runtime();
        runtime.tag_key(&runtime.exn_tag(exn)) == runtime.tag_key(tag)
    }

    pub(crate) fn is_js_tag(&self, tag: &R::Tag) -> bool {
        let runtime = self.runtime();
        let js_tag = self.js_tag.borrow();
        js_tag
            .as_ref()
            .is_some_and(|js_tag| runtime.tag_key(js_tag) == runtime.tag_key(tag))
    }

    fn thrown_value(&self, exn: &R::Exn) -> Option<Val> {
        if !self.is_js_tag(&self.runtime().exn_tag(exn)) {
            return None;
        }
        let mut payload = self.runtime().exn_payload(exn);
        Some(self.val(payload.pop()?))
    }

    fn settle(&self) {
        let runtime = self.runtime();
        if runtime.moved() {
            self.exns.borrow_mut().rekey(|exn| runtime.exn_key(exn));
            self.objects
                .borrow_mut()
                .rekey(|object| runtime.object_key(object));
        }
    }

    pub(crate) fn exn(&self, handle: usize) -> Option<R::Exn> {
        self.exns.borrow().get(handle).cloned()
    }

    pub(crate) fn exn_handle(&self, exn: R::Exn) -> usize {
        self.settle();
        let key = self.runtime().exn_key(&exn);
        let mut exns = self.exns.borrow_mut();
        exns.handle(&key).unwrap_or_else(|| exns.insert(key, exn))
    }

    pub(crate) fn object_handle(&self, object: R::Object) -> usize {
        self.settle();
        let key = self.runtime().object_key(&object);
        let mut objects = self.objects.borrow_mut();
        objects
            .handle(&key)
            .unwrap_or_else(|| objects.insert(key, object))
    }

    pub(crate) fn signature(&self, func: usize) -> Option<String> {
        let funcs = self.funcs.borrow();
        let entry = funcs.get(func)?;
        Some(json::signature(entry.index, &entry.ty))
    }

    pub(crate) fn call(
        &self,
        args: &[Arg],
        imports: &mut dyn Imports,
        pausable: bool,
    ) -> Result<Ret, Refusal> {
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
            return Ok(Ret::Bool(false));
        };
        let done = self.run(imports, pausable, |runtime, script| {
            runtime.call(&func, values, script)
        });
        self.finish(done)
    }

    pub(crate) fn resume(&self, args: &[Arg], imports: &mut dyn Imports) -> Result<Ret, Refusal> {
        let raised = self.raised.take();
        let paused = args.first().and_then(Arg::handle);
        let paused = paused.and_then(|at| self.paused.borrow_mut().get_mut(at)?.take());
        let Some(paused) = paused else {
            return Ok(type_fault("not a paused call handle")?);
        };
        let answer = match raised {
            Some(stop) => Err(stop),
            None => {
                let values = Val::list(&args[1..], R::awaited(&paused));
                match values.and_then(|values| self.raws(&values)) {
                    Some(values) => Ok(values),
                    None => return Ok(type_fault("an answer of the wrong type")?),
                }
            },
        };
        let done = self.run(imports, true, |runtime, script| {
            runtime.resume(paused, answer, script)
        });
        self.finish(done)
    }

    fn finish(&self, done: Result<Vec<Raw<R>>, Stop<R>>) -> Result<Ret, Refusal> {
        match done {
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
                let stop = self.stopped(stop)?;
                self.stopped.replace(stop);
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
