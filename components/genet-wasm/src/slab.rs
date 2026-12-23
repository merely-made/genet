use std::collections::HashMap;
use std::hash::Hash;

struct Slot<T> {
    item: Option<T>,
    refs: usize,
}

pub struct Slab<T> {
    slots: Vec<Slot<T>>,
    free: Vec<usize>,
    live: usize,
}

impl<T> Default for Slab<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }
}

impl<T> Slab<T> {
    pub fn insert(&mut self, item: T) -> usize {
        self.live += 1;
        let slot = Slot {
            item: Some(item),
            refs: 0,
        };
        match self.free.pop() {
            Some(handle) => {
                self.slots[handle] = slot;
                handle
            },
            None => {
                self.slots.push(slot);
                self.slots.len() - 1
            },
        }
    }

    pub fn get(&self, handle: usize) -> Option<&T> {
        self.slots.get(handle)?.item.as_ref()
    }

    pub fn get_mut(&mut self, handle: usize) -> Option<&mut T> {
        self.slots.get_mut(handle)?.item.as_mut()
    }

    pub fn retain(&mut self, handle: usize) -> bool {
        match self.slots.get_mut(handle) {
            Some(slot) if slot.item.is_some() => {
                slot.refs += 1;
                true
            },
            _ => false,
        }
    }

    pub fn release(&mut self, handle: usize) -> Option<Option<T>> {
        let slot = self.slots.get_mut(handle)?;
        slot.item.as_ref()?;
        slot.refs = slot.refs.saturating_sub(1);
        if slot.refs > 0 {
            return Some(None);
        }
        self.live -= 1;
        self.free.push(handle);
        Some(slot.item.take())
    }

    pub fn remove(&mut self, handle: usize) -> Option<T> {
        let item = self.slots.get_mut(handle)?.item.take()?;
        self.slots[handle].refs = 0;
        self.live -= 1;
        self.free.push(handle);
        Some(item)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (usize, &mut T)> {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(handle, slot)| Some((handle, slot.item.as_mut()?)))
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl<T: Clone> Slab<T> {
    pub fn cloned(&self, handle: usize) -> Option<T> {
        self.get(handle).cloned()
    }
}

pub struct Keyed<K, T> {
    items: Slab<(K, T)>,
    handles: HashMap<K, usize>,
}

impl<K, T> Default for Keyed<K, T> {
    fn default() -> Self {
        Self {
            items: Slab::default(),
            handles: HashMap::new(),
        }
    }
}

impl<K: Clone + Eq + Hash, T> Keyed<K, T> {
    pub fn handle(&self, key: &K) -> Option<usize> {
        self.handles.get(key).copied()
    }

    pub fn insert(&mut self, key: K, item: T) -> usize {
        let handle = self.items.insert((key.clone(), item));
        self.handles.insert(key, handle);
        handle
    }

    pub fn get(&self, handle: usize) -> Option<&T> {
        self.items.get(handle).map(|(_, item)| item)
    }

    pub fn retain(&mut self, handle: usize) -> bool {
        self.items.retain(handle)
    }

    pub fn rekey(&mut self, key: impl Fn(&T) -> K) {
        self.handles.clear();
        for (handle, (old, item)) in self.items.iter_mut() {
            *old = key(item);
            self.handles.insert(old.clone(), handle);
        }
    }

    pub fn release(&mut self, handle: usize) -> bool {
        match self.items.release(handle) {
            Some(freed) => {
                if let Some((key, _)) = freed {
                    self.handles.remove(&key);
                }
                true
            },
            None => false,
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::{Keyed, Slab};

    #[test]
    fn a_handle_is_reused_only_after_its_last_release() {
        let mut slab = Slab::default();
        let a = slab.insert("a");
        slab.retain(a);
        slab.retain(a);
        assert_eq!(slab.release(a), Some(None));
        assert_eq!(slab.insert("b"), a + 1, "still owned");
        assert_eq!(slab.release(a), Some(Some("a")));
        assert_eq!(slab.insert("c"), a, "freed, so reused");
        assert_eq!(slab.len(), 3 - 1);
        assert_eq!(slab.release(7), None);
    }

    #[test]
    fn a_key_names_one_handle_until_that_handle_is_freed() {
        let mut keyed = Keyed::default();
        let a = keyed.insert("a", 1);
        assert_eq!(keyed.handle(&"a"), Some(a));
        keyed.retain(a);
        keyed.retain(a);
        assert!(keyed.release(a));
        assert_eq!(keyed.handle(&"a"), Some(a), "still owned");
        assert!(keyed.release(a));
        assert_eq!(keyed.handle(&"a"), None);
        assert!(!keyed.release(a), "already freed");
        assert_eq!(keyed.insert("b", 2), a, "freed, so reused");
        assert_eq!(keyed.get(a), Some(&2));
    }

    #[test]
    fn new_keys_name_the_same_handles() {
        let mut keyed = Keyed::default();
        let a = keyed.insert(1, "a");
        let b = keyed.insert(2, "b");
        keyed.rekey(|item| if *item == "a" { 2 } else { 1 });
        assert_eq!(keyed.handle(&2), Some(a));
        assert_eq!(keyed.handle(&1), Some(b));
    }
}
