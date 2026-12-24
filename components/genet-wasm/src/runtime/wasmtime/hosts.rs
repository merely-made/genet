use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Default)]
struct Book {
    live: HashMap<usize, usize>,
    idle: HashSet<usize>,
}

#[derive(Clone, Default)]
pub(super) struct Hosts(Arc<Mutex<Book>>);

pub(super) struct Host {
    pub(super) slot: usize,
    hosts: Hosts,
}

impl Drop for Host {
    fn drop(&mut self) {
        let mut book = self.hosts.book();
        if let Some(refs) = book.live.get_mut(&self.slot) {
            *refs -= 1;
            if *refs == 0 {
                book.live.remove(&self.slot);
                book.idle.insert(self.slot);
            }
        }
    }
}

impl Hosts {
    fn book(&self) -> MutexGuard<'_, Book> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn add(&self, slot: usize) {
        self.book().idle.insert(slot);
    }

    pub(super) fn refer(&self, slot: usize) -> Host {
        let mut book = self.book();
        book.idle.remove(&slot);
        *book.live.entry(slot).or_default() += 1;
        Host {
            slot,
            hosts: self.clone(),
        }
    }

    pub(super) fn forget(&self, slot: usize) {
        let mut book = self.book();
        book.live.remove(&slot);
        book.idle.remove(&slot);
    }

    pub(super) fn take_idle(&self) -> Vec<usize> {
        self.book().idle.drain().collect()
    }
}
