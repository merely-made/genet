use std::rc::Rc;

use crate::host::Host;
use crate::runtime::Runtime;
use crate::sections::{FUNC_KIND, GLOBAL_KIND, MEMORY_KIND, TABLE_KIND, TAG_KIND};

pub(crate) const MODULE_KIND: u8 = 5;
pub(crate) const INSTANCE_KIND: u8 = 6;
pub(crate) const BUFFER_KIND: u8 = 7;
pub(crate) const HOST_KIND: u8 = 9;
pub(crate) const EXN_KIND: u8 = 10;
pub(crate) const OBJECT_KIND: u8 = 11;
pub(crate) const PAUSED_KIND: u8 = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub wrappers: usize,
    pub buffers: usize,
    pub handles: usize,
    pub externs: usize,
    pub resets: usize,
}

impl<R: Runtime> Host<R> {
    pub(crate) fn stats(&self) -> Stats {
        Stats {
            wrappers: self.wrappers.get(),
            buffers: self.buffers.get(),
            handles: self.modules.borrow().len()
                + self.instances.borrow().len()
                + self.funcs.borrow().len()
                + self.memories.borrow().len()
                + self.globals.borrow().len()
                + self.tables.borrow().len()
                + self.tags.borrow().len()
                + self.exns.borrow().len()
                + self.objects.borrow().len()
                + self.paused.borrow().len(),
            externs: self.hosts.borrow().len(),
            resets: self.resets.get(),
        }
    }

    pub(crate) fn retain(&self, kind: u8, handle: usize) {
        let held = match kind {
            FUNC_KIND => self.funcs.borrow_mut().retain(handle),
            TABLE_KIND => self.tables.borrow_mut().retain(handle),
            MEMORY_KIND | BUFFER_KIND => self.memories.borrow_mut().retain(handle),
            GLOBAL_KIND => self.globals.borrow_mut().retain(handle),
            MODULE_KIND => self.modules.borrow_mut().retain(handle),
            TAG_KIND => self.tags.borrow_mut().retain(handle),
            EXN_KIND => self.exns.borrow_mut().retain(handle),
            OBJECT_KIND => self.objects.borrow_mut().retain(handle),
            PAUSED_KIND => self.paused.borrow_mut().retain(handle),
            _ => false,
        };
        if held {
            let count = self.count(kind);
            count.set(count.get() + 1);
        }
    }

    fn count(&self, kind: u8) -> &std::cell::Cell<usize> {
        if kind == BUFFER_KIND {
            &self.buffers
        } else {
            &self.wrappers
        }
    }

    pub(crate) fn release(&self, kind: u8, handle: usize, current: bool) -> Vec<usize> {
        let dropped = match kind {
            FUNC_KIND => self.funcs.borrow_mut().release(handle),
            TAG_KIND => self.tags.borrow_mut().release(handle),
            EXN_KIND => self.exns.borrow_mut().release(handle),
            OBJECT_KIND => self.objects.borrow_mut().release(handle),
            TABLE_KIND => self.tables.borrow_mut().release(handle).is_some(),
            GLOBAL_KIND => self.globals.borrow_mut().release(handle).is_some(),
            MODULE_KIND => self.modules.borrow_mut().release(handle).is_some(),
            PAUSED_KIND => self.paused.borrow_mut().release(handle).is_some(),
            MEMORY_KIND => self.memories.borrow_mut().release(handle).is_some(),
            BUFFER_KIND => {
                if current {
                    self.clear_record(handle);
                }
                self.memories.borrow_mut().release(handle).is_some()
            },
            INSTANCE_KIND => {
                self.instances.borrow_mut().remove(handle);
                return Vec::new();
            },
            HOST_KIND => {
                if self.hosts.borrow_mut().remove(&handle) {
                    self.runtime().host_drop(handle);
                }
                return Vec::new();
            },
            _ => false,
        };
        if !dropped {
            return Vec::new();
        }
        let count = self.count(kind);
        count.set(count.get().saturating_sub(1));
        if self.wrappers.get() == 0 && self.buffers.get() == 0 && !self.is_running() {
            return self.reset();
        }
        Vec::new()
    }

    pub(crate) fn set_fuel(&self, fuel: Option<u64>) -> Result<(), String> {
        let held = self.stats();
        let unused = held.wrappers + held.buffers + held.handles == 0 && !self.is_running();
        match self.runtime().set_fuel(fuel) {
            Err(_) if unused => {
                self.runtime.replace(Rc::new(R::new(fuel)));
                Ok(())
            },
            set => set,
        }
    }

    fn reset(&self) -> Vec<usize> {
        let leftover = self.recorded();
        let fuel = self.runtime().fuel();
        self.modules.borrow_mut().clear();
        self.instances.borrow_mut().clear();
        self.funcs.borrow_mut().clear();
        self.memories.borrow_mut().clear();
        self.globals.borrow_mut().clear();
        self.tables.borrow_mut().clear();
        self.tags.borrow_mut().clear();
        self.exns.borrow_mut().clear();
        self.objects.borrow_mut().clear();
        self.js_tag.take();
        self.raised.take();
        self.paused.borrow_mut().clear();
        self.hosts.borrow_mut().clear();
        self.results.borrow_mut().clear();
        self.staged.borrow_mut().clear();
        self.stopped.borrow_mut().clear();
        self.runtime.replace(Rc::new(R::new(fuel)));
        self.resets.set(self.resets.get() + 1);
        leftover
    }

    pub(crate) fn host_new(&self) -> usize {
        let slot = self.next_host.get();
        self.next_host.set(slot + 1);
        self.hosts.borrow_mut().insert(slot);
        self.runtime().host_new(slot);
        slot
    }

    pub(crate) fn idle_hosts(&self, collect: bool) -> Vec<usize> {
        let idle = self.runtime().idle_hosts(collect);
        let mut hosts = self.hosts.borrow_mut();
        for slot in &idle {
            hosts.remove(slot);
        }
        idle
    }
}
