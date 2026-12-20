use wasmi::ExternRef;

use crate::host::{UNBOUNDED_FUEL, WasmHost, fresh_store};
use crate::sections::{FUNC_KIND, GLOBAL_KIND, MEMORY_KIND, TABLE_KIND};

pub const MODULE_KIND: u8 = 4;
pub const INSTANCE_KIND: u8 = 5;
pub const BUFFER_KIND: u8 = 6;
pub const EXTERN_KIND: u8 = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub wrappers: usize,
    pub buffers: usize,
    pub handles: usize,
    pub externs: usize,
    pub resets: usize,
}

impl<V> WasmHost<V> {
    pub fn stats(&self) -> Stats {
        Stats {
            wrappers: self.wrappers.get(),
            buffers: self.buffers.get(),
            handles: self.modules.borrow().len()
                + self.instances.borrow().len()
                + self.funcs.borrow().len()
                + self.memories.borrow().len()
                + self.globals.borrow().len()
                + self.tables.borrow().len(),
            externs: self.externs.borrow().len(),
            resets: self.resets.get(),
        }
    }

    pub fn is_live(&self) -> bool {
        let stats = self.stats();
        stats.wrappers + stats.buffers + stats.handles > 0
    }

    pub fn retain(&self, kind: u8, handle: usize) {
        let held = match kind {
            FUNC_KIND => self.funcs.borrow_mut().retain(handle),
            TABLE_KIND => self.tables.borrow_mut().retain(handle),
            MEMORY_KIND | BUFFER_KIND => self.memories.borrow_mut().retain(handle),
            GLOBAL_KIND => self.globals.borrow_mut().retain(handle),
            MODULE_KIND => self.modules.borrow_mut().retain(handle),
            _ => false,
        };
        if held {
            let count = if kind == BUFFER_KIND {
                &self.buffers
            } else {
                &self.wrappers
            };
            count.set(count.get() + 1);
        }
    }

    pub fn release(&self, kind: u8, handle: usize, current: bool) -> Vec<usize> {
        let dropped = match kind {
            FUNC_KIND => self
                .funcs
                .borrow_mut()
                .release(handle)
                .inspect(|freed| {
                    if let Some(entry) = freed {
                        self.func_handles.borrow_mut().remove(&entry.key);
                    }
                })
                .is_some(),
            TABLE_KIND => self.tables.borrow_mut().release(handle).is_some(),
            GLOBAL_KIND => self.globals.borrow_mut().release(handle).is_some(),
            MODULE_KIND => self.modules.borrow_mut().release(handle).is_some(),
            MEMORY_KIND => self.memories.borrow_mut().release(handle).is_some(),
            BUFFER_KIND => {
                if current {
                    self.clear_record(handle);
                }
                self.memories.borrow_mut().release(handle).is_some()
            },
            INSTANCE_KIND => {
                self.instances.borrow_mut().remove(handle);
                self.defined
                    .borrow_mut()
                    .retain(|&(i, _, _), _| i != handle);
                return Vec::new();
            },
            EXTERN_KIND => {
                self.externs.borrow_mut().remove(&handle);
                return Vec::new();
            },
            _ => false,
        };
        if !dropped {
            return Vec::new();
        }
        let count = if kind == BUFFER_KIND {
            &self.buffers
        } else {
            &self.wrappers
        };
        count.set(count.get().saturating_sub(1));
        if self.wrappers.get() == 0 && self.buffers.get() == 0 {
            return self.reset();
        }
        Vec::new()
    }

    fn reset(&self) -> Vec<usize> {
        let leftover = self.recorded();
        let fuel = self.store.borrow().get_fuel().unwrap_or(UNBOUNDED_FUEL);
        let (engine, store) = fresh_store(fuel);
        *self.engine.borrow_mut() = engine;
        *self.store.borrow_mut() = store;
        self.modules.borrow_mut().clear();
        self.instances.borrow_mut().clear();
        self.funcs.borrow_mut().clear();
        self.memories.borrow_mut().clear();
        self.globals.borrow_mut().clear();
        self.tables.borrow_mut().clear();
        self.func_handles.borrow_mut().clear();
        self.defined.borrow_mut().clear();
        self.externs.borrow_mut().clear();
        self.results.borrow_mut().clear();
        self.trap.borrow_mut().clear();
        self.resets.set(self.resets.get() + 1);
        leftover
    }

    pub fn extern_new(&self) -> usize {
        let slot = self.next_extern.get();
        self.next_extern.set(slot + 1);
        let extern_ref = ExternRef::new(&mut *self.store.borrow_mut(), slot);
        self.externs.borrow_mut().insert(slot, extern_ref);
        slot
    }

    pub fn extern_ref(&self, slot: usize) -> Option<ExternRef> {
        self.externs.borrow().get(&slot).copied()
    }

    pub fn extern_slot(&self, extern_ref: &ExternRef) -> Option<usize> {
        let store = self.store.borrow();
        extern_ref.data(&*store).downcast_ref::<usize>().copied()
    }
}
