use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::area::{Area, Text};
use crate::areas::Change;

const COLLECT: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub items: usize,
    pub units: usize,
}

impl Size {
    pub(crate) fn of(area: &Area) -> Self {
        Self {
            items: area.len(),
            units: area.units(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Unsaved {
    pub(crate) cleared: bool,
    pub(crate) items: HashMap<Text, Option<Text>>,
    pub(crate) size: Size,
}

impl Unsaved {
    pub(crate) fn note(&mut self, change: &Change) {
        match &change.name {
            Some(name) => {
                self.items.insert(name.clone(), change.new.clone());
            },
            None => {
                self.cleared = true;
                self.items.clear();
            },
        }
    }

    fn onto(self, older: Self) -> Self {
        if self.cleared {
            return self;
        }
        let mut items = older.items;
        items.extend(self.items);
        Self {
            cleared: older.cleared,
            items,
            size: self.size,
        }
    }
}

pub(crate) type Batch = HashMap<Arc<str>, Unsaved>;

pub(crate) trait Store: Send + Sync {
    fn read(&self, key: &str) -> Result<Area, String>;
    fn sizes(&self) -> Result<Vec<(Arc<str>, Size)>, String>;
    fn save(&self, batch: &Batch) -> Result<(), String>;
}

#[derive(Default)]
struct Pending {
    batch: Batch,
    writing: Vec<Arc<str>>,
    rounds: u64,
    hurry: bool,
    closing: bool,
}

struct Desk {
    store: Box<dyn Store>,
    pending: Mutex<Pending>,
    turn: Condvar,
}

impl Desk {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, held: MutexGuard<'a, Pending>) -> MutexGuard<'a, Pending> {
        self.turn.wait(held).unwrap_or_else(PoisonError::into_inner)
    }

    fn rest<'a>(&self, held: MutexGuard<'a, Pending>, time: Duration) -> MutexGuard<'a, Pending> {
        self.turn
            .wait_timeout_while(held, time, |pending| !pending.closing && !pending.hurry)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }

    fn work(&self) {
        let mut pause = COLLECT;
        let mut pending = self.lock();
        loop {
            while pending.batch.is_empty() {
                pending.hurry = false;
                if pending.closing {
                    return;
                }
                pending = self.wait(pending);
            }
            pending = self.rest(pending, pause);
            pending.hurry = false;
            let last = pending.closing;
            let batch = std::mem::take(&mut pending.batch);
            pending.writing = batch.keys().cloned().collect();
            drop(pending);
            let saved = self.store.save(&batch);
            pending = self.lock();
            pending.writing.clear();
            pending.rounds += 1;
            pause = COLLECT;
            if let Err(error) = saved {
                tracing::warn!(%error, "what pages store could not be written");
                pause = RETRY;
                for (key, older) in batch {
                    let newer = pending.batch.remove(&key);
                    let whole = match newer {
                        Some(newer) => newer.onto(older),
                        None => older,
                    };
                    pending.batch.insert(key, whole);
                }
            }
            self.turn.notify_all();
            if last {
                return;
            }
        }
    }
}

pub(crate) struct Keeper {
    desk: Arc<Desk>,
    writer: Option<JoinHandle<()>>,
}

impl Keeper {
    pub(crate) fn new(store: Box<dyn Store>) -> std::io::Result<Self> {
        let desk = Arc::new(Desk {
            store,
            pending: Mutex::default(),
            turn: Condvar::new(),
        });
        let worker = desk.clone();
        let writer = std::thread::Builder::new()
            .name("page storage".into())
            .spawn(move || worker.work())?;
        Ok(Self {
            desk,
            writer: Some(writer),
        })
    }

    pub(crate) fn read(&self, key: &str) -> Area {
        self.desk.store.read(key).unwrap_or_else(|error| {
            tracing::warn!(%error, "what a page stored could not be read");
            Area::default()
        })
    }

    pub(crate) fn keep(&self, key: &Arc<str>, size: Size, note: impl FnOnce(&mut Unsaved)) {
        let mut pending = self.desk.lock();
        let first = pending.batch.is_empty();
        let unsaved = pending.batch.entry(key.clone()).or_default();
        note(unsaved);
        unsaved.size = size;
        drop(pending);
        if first {
            self.desk.turn.notify_all();
        }
    }

    pub(crate) fn has_saved(&self, key: &str) -> bool {
        let pending = self.desk.lock();
        !pending.batch.contains_key(key) && !pending.writing.iter().any(|held| **held == *key)
    }

    pub(crate) fn sizes(&self) -> HashMap<Arc<str>, Size> {
        let stored = self.desk.store.sizes().unwrap_or_else(|error| {
            tracing::warn!(%error, "the size of what pages store could not be read");
            Vec::new()
        });
        let mut sizes: HashMap<_, _> = stored.into_iter().collect();
        let pending = self.desk.lock();
        sizes.extend(
            pending
                .batch
                .iter()
                .map(|(key, unsaved)| (key.clone(), unsaved.size)),
        );
        sizes
    }

    pub(crate) fn flusher(&self) -> impl FnOnce() + use<> {
        let desk = self.desk.clone();
        move || {
            let mut pending = desk.lock();
            if pending.batch.is_empty() && pending.writing.is_empty() {
                return;
            }
            let started = u64::from(!pending.writing.is_empty());
            let done = pending.rounds + started + u64::from(!pending.batch.is_empty());
            pending.hurry = true;
            desk.turn.notify_all();
            while pending.rounds < done {
                pending = desk.wait(pending);
            }
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.desk.lock().closing = true;
        self.desk.turn.notify_all();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}
