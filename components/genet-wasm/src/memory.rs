use wasmi::{Memory, MemoryType};

use crate::host::WasmHost;

struct BufferRecord {
    seq: u64,
    ptr: *mut u8,
    len: usize,
    resizable: bool,
    max: usize,
}

pub struct MemoryEntry {
    memory: Memory,
    record: Option<BufferRecord>,
}

impl<V> WasmHost<V> {
    pub fn push_memory(&self, memory: Memory) -> usize {
        self.memories.borrow_mut().insert(MemoryEntry {
            memory,
            record: None,
        })
    }

    pub fn memory(&self, handle: usize) -> Option<Memory> {
        self.memories.borrow().get(handle).map(|e| e.memory)
    }

    pub fn memory_new(
        &self,
        initial: u64,
        maximum: Option<u64>,
        is64: bool,
    ) -> Result<usize, String> {
        let mut builder = MemoryType::builder();
        builder.memory64(is64).min(initial).max(maximum);
        let ty = builder.build().map_err(|e| e.to_string())?;
        let memory = Memory::new(&mut *self.store.borrow_mut(), ty).map_err(|e| e.to_string())?;
        Ok(self.push_memory(memory))
    }

    pub fn memory_grow(&self, handle: usize, delta: u64) -> Result<u64, String> {
        let memory = self.memory(handle).ok_or("not a memory")?;
        let mut store = self.store.borrow_mut();
        memory.grow(&mut *store, delta).map_err(|e| e.to_string())
    }

    pub fn memory_type(&self, handle: usize) -> Option<MemoryType> {
        Some(self.memory(handle)?.ty(&*self.store.borrow()))
    }

    pub fn memory_bytes(&self, handle: usize) -> Option<(*mut u8, usize)> {
        let memory = self.memory(handle)?;
        let store = self.store.borrow();
        Some((memory.data_ptr(&*store), memory.data_size(&*store)))
    }

    pub fn set_record(&self, handle: usize, resizable: bool, max: usize) {
        let Some((ptr, len)) = self.memory_bytes(handle) else {
            return;
        };
        if let Some(entry) = self.memories.borrow_mut().get_mut(handle) {
            self.record_seq.set(self.record_seq.get() + 1);
            entry.record = Some(BufferRecord {
                seq: self.record_seq.get(),
                ptr,
                len,
                resizable,
                max,
            });
        }
    }

    pub fn sync_record(&self, handle: usize) {
        let Some((ptr, len)) = self.memory_bytes(handle) else {
            return;
        };
        if let Some(record) = self
            .memories
            .borrow_mut()
            .get_mut(handle)
            .and_then(|e| e.record.as_mut())
        {
            (record.ptr, record.len) = (ptr, len);
        }
    }

    pub fn clear_record(&self, handle: usize) {
        if let Some(entry) = self.memories.borrow_mut().get_mut(handle) {
            entry.record = None;
        }
    }

    pub fn buffer_is_resizable(&self, handle: usize) -> Option<bool> {
        let memories = self.memories.borrow();
        Some(memories.get(handle)?.record.as_ref()?.resizable)
    }

    pub fn stale(&self, force: Option<usize>) -> Vec<(usize, bool)> {
        let store = self.store.borrow();
        let mut memories = self.memories.borrow_mut();
        let mut out = Vec::new();
        for (handle, entry) in memories.iter_mut() {
            let Some(record) = &mut entry.record else {
                continue;
            };
            let now = (
                entry.memory.data_ptr(&*store),
                entry.memory.data_size(&*store),
            );
            let moved = now != (record.ptr, record.len);
            if record.resizable {
                if moved {
                    (record.ptr, record.len) = now;
                    out.push((handle, false));
                }
            } else if moved || force == Some(handle) {
                entry.record = None;
                out.push((handle, true));
            }
        }
        out
    }

    pub fn resizable_memory(
        &self,
        ptr: *const u8,
        len: usize,
        max: Option<usize>,
    ) -> Option<usize> {
        let mut memories = self.memories.borrow_mut();
        memories
            .iter_mut()
            .filter_map(|(handle, e)| Some((handle, e.record.as_ref()?)))
            .filter(|(_, r)| {
                r.resizable
                    && max.is_none_or(|m| r.max == m)
                    && r.len == len
                    && (len == 0 || r.ptr.cast_const() == ptr)
            })
            .max_by_key(|(_, r)| r.seq)
            .map(|(handle, _)| handle)
    }

    pub(crate) fn recorded(&self) -> Vec<usize> {
        let mut memories = self.memories.borrow_mut();
        memories
            .iter_mut()
            .filter(|(_, e)| e.record.is_some())
            .map(|(handle, _)| handle)
            .collect()
    }
}
