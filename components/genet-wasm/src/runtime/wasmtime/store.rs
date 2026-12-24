use std::cell::{Cell, UnsafeCell};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ::wasmtime::{
    self as vm, AsContextMut, Caller, Engine, ResourceLimiter, RootScope, Store, StoreContextMut,
};

use super::hosts::Hosts;
use super::types::Defined;
use super::{Stop, Wasmtime};

const MAX_MEMORY_BYTES: u64 = 262_144 << 16;
const MAX_TABLE_ELEMENTS: usize = 10_000_000;

pub(super) type Cx<'a> = StoreContextMut<'a, Data>;
pub(super) type Scope<'a> = RootScope<Cx<'a>>;

pub(super) struct Caps;

impl ResourceLimiter for Caps {
    fn memory_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> vm::Result<bool> {
        Ok(desired as u64 <= MAX_MEMORY_BYTES)
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> vm::Result<bool> {
        Ok(desired <= MAX_TABLE_ELEMENTS)
    }

    fn instances(&self) -> usize {
        usize::MAX
    }

    fn tables(&self) -> usize {
        usize::MAX
    }

    fn memories(&self) -> usize {
        usize::MAX
    }
}

pub(super) struct Data {
    caps: Caps,
    pub(super) lender: Lender,
    pub(super) script: Option<NonNull<()>>,
    pub(super) stop: Option<Stop<Wasmtime>>,
    pub(super) hosts: Hosts,
    pub(super) aliases: HashMap<usize, usize>,
    pub(super) defined: Defined,
    pub(super) moved: Arc<AtomicBool>,
}

#[derive(Clone, Copy)]
enum Holder {
    Cell,
    Caller(NonNull<Caller<'static, Data>>),
    Taken,
}

struct Restore<'a> {
    holder: &'a Cell<Holder>,
    was: Holder,
}

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        self.holder.set(self.was);
    }
}

#[derive(Clone)]
pub(super) struct Lender(Rc<Cell<Holder>>);

impl Lender {
    pub(super) fn lend<T>(&self, caller: &mut Caller<'_, Data>, work: impl FnOnce() -> T) -> T {
        let lent = NonNull::from(caller).cast::<Caller<'static, Data>>();
        let _restore = Restore {
            holder: &self.0,
            was: self.0.replace(Holder::Caller(lent)),
        };
        work()
    }
}

pub(super) struct StoreCell {
    store: UnsafeCell<Store<Data>>,
    lender: Lender,
}

impl StoreCell {
    pub(super) fn new(engine: &Engine) -> Self {
        let lender = Lender(Rc::new(Cell::new(Holder::Cell)));
        let data = Data {
            caps: Caps,
            lender: lender.clone(),
            script: None,
            stop: None,
            hosts: Hosts::default(),
            aliases: HashMap::new(),
            defined: Defined::default(),
            moved: Arc::new(AtomicBool::new(true)),
        };
        let mut store = Store::new(engine, data);
        store.limiter(|data| &mut data.caps);
        Self {
            store: UnsafeCell::new(store),
            lender,
        }
    }

    pub(super) fn with<T>(&self, work: impl FnOnce(Cx<'_>) -> T) -> T {
        let holder = &self.lender.0;
        let was = holder.replace(Holder::Taken);
        let _restore = Restore { holder, was };
        match was {
            Holder::Cell => work(unsafe { &mut *self.store.get() }.as_context_mut()),
            Holder::Caller(mut caller) => work(unsafe { caller.as_mut() }.as_context_mut()),
            Holder::Taken => unreachable!("the store is already in use"),
        }
    }
}
