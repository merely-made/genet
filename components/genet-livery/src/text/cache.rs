use super::{shape_input::ShapeInput, shaped::ShapedText};
use std::{
    collections::{BTreeMap, HashMap, hash_map::RandomState},
    hash::{BuildHasher, Hash, Hasher},
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ShapeKey {
    fingerprint: u64,
    input: Arc<ShapeInput>,
}

impl ShapeKey {
    pub(super) fn new(input: Arc<ShapeInput>, seed: &RandomState) -> Self {
        Self {
            fingerprint: seed.hash_one(&input),
            input,
        }
    }

    pub(super) fn input(&self) -> &ShapeInput {
        &self.input
    }

    #[cfg(test)]
    pub(super) fn force_fingerprint_from(&mut self, other: &Self) {
        self.fingerprint = other.fingerprint;
    }
}

impl Hash for ShapeKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.fingerprint.hash(state);
    }
}

#[derive(Default)]
pub(super) struct ShapeCache {
    entries: HashMap<Arc<ShapeKey>, (Arc<ShapedText>, u128)>,
    order: BTreeMap<u128, Arc<ShapeKey>>,
    clock: u128,
    bytes: usize,
    layout_bytes: usize,
}

fn fits(current: usize, incoming: usize, limit: usize) -> bool {
    current <= limit && incoming <= limit - current
}

impl ShapeCache {
    pub fn get(&mut self, key: &ShapeKey) -> Option<Arc<ShapedText>> {
        let (value, stamp) = self.entries.get_mut(key)?;
        let retained_key = self
            .order
            .remove(stamp)
            .expect("cache order matches entries");
        self.clock += 1;
        *stamp = self.clock;
        self.order.insert(*stamp, retained_key);
        Some(Arc::clone(value))
    }

    pub fn insert(
        &mut self,
        key: ShapeKey,
        value: Arc<ShapedText>,
        max_entries: usize,
        max_bytes: usize,
        max_layout_bytes: usize,
    ) {
        if let Some((old, stamp)) = self.entries.remove(&key) {
            self.order.remove(&stamp);
            self.bytes -= key.input.text.len();
            self.layout_bytes -= old.bytes();
        }
        let bytes = key.input.text.len();
        let layout_bytes = value.bytes();
        if max_entries == 0
            || max_bytes == 0
            || max_layout_bytes == 0
            || bytes > max_bytes
            || layout_bytes > max_layout_bytes
        {
            return;
        }
        while self.entries.len() >= max_entries
            || !fits(self.bytes, bytes, max_bytes)
            || !fits(self.layout_bytes, layout_bytes, max_layout_bytes)
        {
            self.evict_oldest();
        }
        self.clock += 1;
        let key = Arc::new(key);
        self.order.insert(self.clock, Arc::clone(&key));
        self.entries.insert(key, (value, self.clock));
        self.bytes += bytes;
        self.layout_bytes += layout_bytes;
    }

    fn evict_oldest(&mut self) {
        let (_, key) = self.order.pop_first().expect("cache order matches entries");
        self.bytes -= key.input.text.len();
        let (value, _) = self
            .entries
            .remove(key.as_ref())
            .expect("cache order matches entries");
        self.layout_bytes -= value.bytes();
    }

    pub fn trim(&mut self, max_entries: usize, max_bytes: usize, max_layout_bytes: usize) {
        while !self.entries.is_empty()
            && (self.entries.len() > max_entries
                || self.bytes > max_bytes
                || self.layout_bytes > max_layout_bytes
                || max_entries == 0
                || max_bytes == 0
                || max_layout_bytes == 0)
        {
            self.evict_oldest();
        }
    }
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
        self.layout_bytes = 0;
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn layout_bytes(&self) -> usize {
        self.layout_bytes
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

#[cfg(test)]
mod tests;
