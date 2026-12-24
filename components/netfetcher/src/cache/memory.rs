use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{CacheFuture, CacheKey, CachePart, HttpCache, StoredResponse, variants};

pub struct InMemoryHttpCache {
    held: Mutex<Held>,
    limit: AtomicU64,
}

#[derive(Default)]
struct Held {
    entries: HashMap<CacheKey, Slot>,
    bytes: u64,
    turn: u64,
}

struct Slot {
    variants: Vec<StoredResponse>,
    bytes: u64,
    used: u64,
}

impl InMemoryHttpCache {
    pub const DEFAULT_LIMIT: u64 = 64 * 1024 * 1024;

    pub fn new() -> Self {
        Self::with_limit(Self::DEFAULT_LIMIT)
    }

    pub fn with_limit(bytes: u64) -> Self {
        Self {
            held: Mutex::default(),
            limit: AtomicU64::new(bytes),
        }
    }

    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, Ordering::Relaxed);
        if let Ok(mut held) = self.held.lock() {
            held.make_room(bytes);
        }
    }
}

impl Default for InMemoryHttpCache {
    fn default() -> Self {
        Self::new()
    }
}

impl Held {
    fn next_turn(&mut self) -> u64 {
        self.turn += 1;
        self.turn
    }

    fn make_room(&mut self, limit: u64) {
        if self.bytes <= limit {
            return;
        }
        let mut oldest: Vec<(u64, CacheKey)> = self
            .entries
            .iter()
            .map(|(key, slot)| (slot.used, key.clone()))
            .collect();
        oldest.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in oldest {
            if self.bytes <= super::room_after_clearing(limit) {
                break;
            }
            self.drop_entry(&key);
        }
    }

    fn drop_entry(&mut self, key: &CacheKey) {
        if let Some(slot) = self.entries.remove(key) {
            self.bytes -= slot.bytes;
        }
    }
}

impl HttpCache for InMemoryHttpCache {
    fn enabled(&self) -> bool {
        self.limit.load(Ordering::Relaxed) > 0
    }

    fn get<'a>(&'a self, key: &'a CacheKey) -> CacheFuture<'a, Vec<StoredResponse>> {
        let found = self.held.lock().ok().and_then(|mut held| {
            let turn = held.next_turn();
            let slot = held.entries.get_mut(key)?;
            slot.used = turn;
            Some(slot.variants.clone())
        });
        Box::pin(std::future::ready(found.unwrap_or_default()))
    }

    fn put(&self, key: &CacheKey, response: StoredResponse) {
        let limit = self.limit.load(Ordering::Relaxed);
        if response.weight() > limit {
            return self.remove(key);
        }
        let Ok(mut held) = self.held.lock() else {
            return;
        };
        let turn = held.next_turn();
        let mut slot = held.entries.remove(key).unwrap_or(Slot {
            variants: Vec::new(),
            bytes: 0,
            used: turn,
        });
        held.bytes -= slot.bytes;
        variants::add(&mut slot.variants, response);
        slot.bytes = slot.variants.iter().map(StoredResponse::weight).sum();
        slot.used = turn;
        held.bytes += slot.bytes;
        held.entries.insert(key.clone(), slot);
        held.make_room(limit);
    }

    fn remove(&self, key: &CacheKey) {
        if let Ok(mut held) = self.held.lock() {
            held.drop_entry(key);
        }
    }

    fn forget(&self, part: CachePart) {
        if let Ok(mut held) = self.held.lock() {
            let gone: u64 = held
                .entries
                .extract_if(|key, _| part.holds(&key.name()))
                .map(|(_, slot)| slot.bytes)
                .sum();
            held.bytes -= gone;
        }
    }

    fn clear(&self) {
        if let Ok(mut held) = self.held.lock() {
            *held = Held::default();
        }
    }

    fn bytes(&self) -> u64 {
        self.held.lock().map_or(0, |held| held.bytes)
    }
}
