use std::ptr;

use crate::host::Host;
use crate::runtime::Runtime;

struct BufferRecord {
    ptr: *mut u8,
    len: usize,
    resizable: bool,
}

pub(crate) struct MemoryEntry<M> {
    memory: M,
    address_when_empty: Box<u64>,
    record: Option<BufferRecord>,
}

impl<M> MemoryEntry<M> {
    fn bytes(&self, runtime: &impl Runtime<Memory = M>) -> (*mut u8, usize) {
        match runtime.memory_bytes(&self.memory) {
            (_, 0) => (
                ptr::from_ref(&*self.address_when_empty).cast_mut().cast(),
                0,
            ),
            bytes => bytes,
        }
    }
}

impl<R: Runtime> Host<R> {
    pub(crate) fn push_memory(&self, memory: R::Memory) -> usize {
        self.memories.borrow_mut().insert(MemoryEntry {
            memory,
            address_when_empty: Box::default(),
            record: None,
        })
    }

    pub(crate) fn memory(&self, handle: usize) -> Option<R::Memory> {
        let memories = self.memories.borrow();
        Some(memories.get(handle)?.memory.clone())
    }

    pub(crate) fn memory_bytes(&self, handle: usize) -> Option<(*mut u8, usize)> {
        let runtime = self.runtime();
        Some(self.memories.borrow().get(handle)?.bytes(&*runtime))
    }

    pub(crate) fn memory_grow(&self, handle: usize, delta: u64) -> Result<u64, String> {
        let memory = self.memory(handle).ok_or("not a memory handle")?;
        self.runtime().memory_grow(&memory, delta)
    }

    pub(crate) fn memory_maximum(&self, handle: usize) -> Option<u64> {
        let memory = self.memory(handle)?;
        self.runtime().memory_type(&memory).limits.maximum
    }

    pub(crate) fn set_record(&self, handle: usize, resizable: bool) {
        let Some((ptr, len)) = self.memory_bytes(handle) else {
            return;
        };
        if let Some(entry) = self.memories.borrow_mut().get_mut(handle) {
            entry.record = Some(BufferRecord {
                ptr,
                len,
                resizable,
            });
        }
    }

    pub(crate) fn sync_record(&self, handle: usize) {
        let Some((ptr, len)) = self.memory_bytes(handle) else {
            return;
        };
        if let Some(record) = self
            .memories
            .borrow_mut()
            .get_mut(handle)
            .and_then(|entry| entry.record.as_mut())
        {
            (record.ptr, record.len) = (ptr, len);
        }
    }

    pub(crate) fn clear_record(&self, handle: usize) {
        if let Some(entry) = self.memories.borrow_mut().get_mut(handle) {
            entry.record = None;
        }
    }

    pub(crate) fn stale(&self, force: Option<usize>) -> Vec<(usize, bool)> {
        let runtime = self.runtime();
        let mut memories = self.memories.borrow_mut();
        let mut out = Vec::new();
        for (handle, entry) in memories.iter_mut() {
            let now = entry.bytes(&*runtime);
            let Some(record) = &mut entry.record else {
                continue;
            };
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

    pub(crate) fn resizable_memory(&self, ptr: *const u8, len: usize) -> Option<usize> {
        self.memories
            .borrow_mut()
            .iter_mut()
            .find_map(|(handle, entry)| {
                let record = entry.record.as_ref()?;
                (record.resizable && record.len == len && record.ptr.cast_const() == ptr)
                    .then_some(handle)
            })
    }

    pub(crate) fn recorded(&self) -> Vec<usize> {
        let mut memories = self.memories.borrow_mut();
        memories
            .iter_mut()
            .filter(|(_, entry)| entry.record.is_some())
            .map(|(handle, _)| handle)
            .collect()
    }
}
