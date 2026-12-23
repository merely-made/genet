use crate::host::Host;
use crate::runtime::Runtime;

struct BufferRecord {
    seq: u64,
    ptr: *mut u8,
    len: usize,
    resizable: bool,
    max: usize,
}

pub(crate) struct MemoryEntry<M> {
    memory: M,
    record: Option<BufferRecord>,
}

impl<R: Runtime> Host<R> {
    pub(crate) fn push_memory(&self, memory: R::Memory) -> usize {
        self.memories.borrow_mut().insert(MemoryEntry {
            memory,
            record: None,
        })
    }

    pub(crate) fn memory(&self, handle: usize) -> Option<R::Memory> {
        let memories = self.memories.borrow();
        Some(memories.get(handle)?.memory.clone())
    }

    pub(crate) fn memory_bytes(&self, handle: usize) -> Option<(*mut u8, usize)> {
        Some(self.runtime().memory_bytes(&self.memory(handle)?))
    }

    pub(crate) fn memory_grow(&self, handle: usize, delta: u64) -> Result<u64, String> {
        let memory = self.memory(handle).ok_or("not a memory handle")?;
        self.runtime().memory_grow(&memory, delta)
    }

    pub(crate) fn memory_maximum(&self, handle: usize) -> Option<u64> {
        let memory = self.memory(handle)?;
        self.runtime().memory_type(&memory).limits.maximum
    }

    pub(crate) fn set_record(&self, handle: usize, resizable: bool, max: usize) {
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
            let Some(record) = &mut entry.record else {
                continue;
            };
            let now = runtime.memory_bytes(&entry.memory);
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

    pub(crate) fn resizable_memory(
        &self,
        ptr: *const u8,
        len: usize,
        max: Option<usize>,
    ) -> Option<usize> {
        let mut memories = self.memories.borrow_mut();
        memories
            .iter_mut()
            .filter_map(|(handle, entry)| Some((handle, entry.record.as_ref()?)))
            .filter(|(_, record)| {
                record.resizable
                    && max.is_none_or(|max| record.max == max)
                    && record.len == len
                    && (len == 0 || record.ptr.cast_const() == ptr)
            })
            .max_by_key(|(_, record)| record.seq)
            .map(|(handle, _)| handle)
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
