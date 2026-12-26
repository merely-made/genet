use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use genet_host_api::WindowId;
use genet_idb::Wake;

use crate::Limits;
use crate::area::{Area, Full, Text, Written};
use crate::keeper::{Keeper, Size};
use crate::key::{StorageKey, is_transient};

const MOST_NEWS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Local,
    Session,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocumentId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: Kind,
    pub name: Option<Text>,
    pub old: Option<Text>,
    pub new: Option<Text>,
    pub address: Arc<str>,
}

type Key = Arc<str>;

struct Document {
    key: Key,
    window: WindowId,
    wake: Option<Wake>,
    news: VecDeque<Change>,
}

#[derive(Default)]
pub(crate) struct Shared {
    limits: Limits,
    keeper: Option<Keeper>,
    local: HashMap<Key, Area>,
    session: HashMap<WindowId, HashMap<Key, Area>>,
    documents: BTreeMap<DocumentId, Document>,
    readers: HashMap<Key, Vec<DocumentId>>,
    entered: u64,
    changes: u64,
}

impl Shared {
    fn document(&self, id: DocumentId) -> Option<(Key, WindowId)> {
        let document = self.documents.get(&id)?;
        Some((document.key.clone(), document.window))
    }

    fn area(&mut self, id: DocumentId, kind: Kind) -> Option<&mut Area> {
        let (key, window) = self.document(id)?;
        Some(match kind {
            Kind::Session => self
                .session
                .entry(window)
                .or_default()
                .entry(key)
                .or_default(),
            Kind::Local => self.local(&key),
        })
    }

    fn local(&mut self, key: &Key) -> &mut Area {
        let keeper = self.keeper.as_ref().filter(|_| !is_transient(key));
        self.local
            .entry(key.clone())
            .or_insert_with(|| keeper.map(|k| k.read(key)).unwrap_or_default())
    }

    fn tell(
        &mut self,
        key: &Key,
        change: &Change,
        wants: impl Fn(DocumentId, WindowId) -> bool,
    ) -> Vec<Wake> {
        let readers = self.readers.get(key).map(Vec::as_slice).unwrap_or_default();
        let mut wakes = Vec::new();
        for id in readers {
            let Some(document) = self.documents.get_mut(id) else {
                continue;
            };
            if !wants(*id, document.window) {
                continue;
            }
            if document.news.len() == MOST_NEWS {
                document.news.pop_front();
            }
            if document.news.is_empty() {
                wakes.extend(document.wake.clone());
            }
            document.news.push_back(change.clone());
        }
        wakes
    }

    fn keep(&self, key: &Key, change: &Change) {
        if let Some(keeper) = self.keeper.as_ref().filter(|_| !is_transient(key)) {
            let size = self.local.get(key).map(Size::of).unwrap_or_default();
            keeper.keep(key, size, |unsaved| unsaved.note(change));
        }
    }

    fn put_away(&mut self) {
        let Self {
            local,
            readers,
            keeper,
            ..
        } = self;
        local.retain(|key, _| {
            let saved = || keeper.as_ref().is_some_and(|keeper| keeper.has_saved(key));
            readers.contains_key(key) || !(is_transient(key) || saved())
        });
    }
}

#[derive(Clone, Default)]
pub struct Areas(Arc<Mutex<Shared>>);

impl Areas {
    pub(crate) fn new(limits: Limits, keeper: Option<Keeper>) -> Self {
        Self(Arc::new(Mutex::new(Shared {
            limits,
            keeper,
            ..Shared::default()
        })))
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn enter(&self, key: &str, window: WindowId, wake: Option<Wake>) -> DocumentId {
        let mut shared = self.lock();
        shared.entered += 1;
        let id = DocumentId(shared.entered);
        let key: Key = match shared.readers.get_key_value(key) {
            Some((key, _)) => key.clone(),
            None => key.into(),
        };
        shared.readers.entry(key.clone()).or_default().push(id);
        let news = VecDeque::new();
        shared.documents.insert(
            id,
            Document {
                key,
                window,
                wake,
                news,
            },
        );
        id
    }

    pub fn leave(&self, id: DocumentId) {
        let mut shared = self.lock();
        let Some(document) = shared.documents.remove(&id) else {
            return;
        };
        let Some(readers) = shared.readers.get_mut(&document.key) else {
            return;
        };
        readers.retain(|&reader| reader != id);
        if readers.is_empty() {
            shared.readers.remove(&document.key);
            shared.put_away();
        }
    }

    #[must_use]
    pub fn get(&self, id: DocumentId, kind: Kind, name: &[u16]) -> Option<Text> {
        self.lock().area(id, kind)?.get(name).cloned()
    }

    #[must_use]
    pub fn name(&self, id: DocumentId, kind: Kind, index: usize) -> Option<Text> {
        self.lock().area(id, kind)?.name(index).cloned()
    }

    #[must_use]
    pub fn names(&self, id: DocumentId, kind: Kind) -> Vec<Text> {
        let mut shared = self.lock();
        let area = shared.area(id, kind);
        area.map(|area| area.names().cloned().collect())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn len(&self, id: DocumentId, kind: Kind) -> usize {
        self.lock().area(id, kind).map_or(0, |area| area.len())
    }

    /// # Errors
    ///
    /// Refuses a write for which the area has no room.
    pub fn set(
        &self,
        id: DocumentId,
        kind: Kind,
        name: &[u16],
        value: &[u16],
        address: &str,
    ) -> Result<(), Full> {
        let mut shared = self.lock();
        let limit = match kind {
            Kind::Local => shared.limits.local,
            Kind::Session => shared.limits.session,
        };
        let Some(area) = shared.area(id, kind) else {
            return Ok(());
        };
        let Written::New { name, old, value } = area.set(name, value, limit)? else {
            return Ok(());
        };
        let change = Change {
            kind,
            name: Some(name),
            old,
            new: Some(value),
            address: address.into(),
        };
        Self::changed(shared, id, &change);
        Ok(())
    }

    pub fn remove(&self, id: DocumentId, kind: Kind, name: &[u16], address: &str) {
        let mut shared = self.lock();
        let Some((name, old)) = shared.area(id, kind).and_then(|area| area.remove(name)) else {
            return;
        };
        let change = Change {
            kind,
            name: Some(name),
            old: Some(old),
            new: None,
            address: address.into(),
        };
        Self::changed(shared, id, &change);
    }

    pub fn clear(&self, id: DocumentId, kind: Kind, address: &str) {
        let mut shared = self.lock();
        if shared.area(id, kind).is_some_and(Area::clear) {
            Self::changed(shared, id, &Change::cleared(kind, address));
        }
    }

    fn changed(mut shared: MutexGuard<'_, Shared>, id: DocumentId, change: &Change) {
        let Some((key, own)) = shared.document(id) else {
            return;
        };
        let local = change.kind == Kind::Local;
        if local {
            shared.changes += 1;
            shared.keep(&key, change);
        }
        let wakes = shared.tell(&key, change, |other, window| {
            other != id && (local || window == own)
        });
        drop(shared);
        wakes.iter().for_each(|wake| wake());
    }

    pub(crate) fn forget(&self, wanted: impl Fn(StorageKey<'_>) -> bool) {
        let mut shared = self.lock();
        shared.changes += 1;
        let mut wakes = Vec::new();
        let wanted = |key: &Key| wanted(StorageKey::read(key));
        let mut keys: BTreeSet<Key> = shared.local.keys().cloned().collect();
        keys.extend(
            shared
                .keeper
                .iter()
                .flat_map(|keeper| keeper.sizes().into_keys()),
        );
        let change = Change::cleared(Kind::Local, "");
        for key in keys.iter().filter(|key| wanted(key)) {
            shared.local.insert(key.clone(), Area::default());
            shared.keep(key, &change);
            wakes.extend(shared.tell(key, &change, |_, _| true));
        }
        let change = Change::cleared(Kind::Session, "");
        let mut emptied = Vec::new();
        for (&window, areas) in &mut shared.session {
            areas.retain(|key, _| {
                let keeps = !wanted(key);
                if !keeps {
                    emptied.push((window, key.clone()));
                }
                keeps
            });
        }
        for (own, key) in emptied {
            wakes.extend(shared.tell(&key, &change, |_, window| window == own));
        }
        drop(shared);
        wakes.iter().for_each(|wake| wake());
    }

    pub(crate) fn changes(&self) -> u64 {
        self.lock().changes
    }

    pub(crate) fn sizes(&self) -> BTreeMap<Key, Size> {
        let shared = self.lock();
        let mut sizes: BTreeMap<_, _> = shared.keeper.iter().flat_map(Keeper::sizes).collect();
        sizes.extend(
            shared
                .local
                .iter()
                .map(|(key, area)| (key.clone(), Size::of(area))),
        );
        sizes.retain(|_, size| size.items != 0);
        sizes
    }

    pub(crate) fn size(&self, key: &str) -> Size {
        self.sizes().get(key).copied().unwrap_or_default()
    }

    pub(crate) fn flush(&self) {
        let flush = self.lock().keeper.as_ref().map(Keeper::flusher);
        if let Some(flush) = flush {
            flush();
        }
    }

    #[must_use]
    pub fn has_news(&self, id: DocumentId) -> bool {
        let shared = self.lock();
        shared
            .documents
            .get(&id)
            .is_some_and(|document| !document.news.is_empty())
    }

    #[must_use]
    pub fn news(&self, id: DocumentId) -> Vec<Change> {
        let mut shared = self.lock();
        let document = shared.documents.get_mut(&id);
        document
            .map(|document| std::mem::take(&mut document.news).into())
            .unwrap_or_default()
    }

    pub fn copy_window(&self, from: WindowId, to: WindowId) {
        let mut shared = self.lock();
        if let Some(areas) = shared.session.get(&from).cloned() {
            shared.session.insert(to, areas);
        }
    }

    #[cfg(test)]
    pub(crate) fn loaded(&self) -> usize {
        self.lock().local.len()
    }

    pub fn close_window(&self, window: WindowId) {
        self.lock().session.remove(&window);
    }
}

impl Change {
    fn cleared(kind: Kind, address: &str) -> Self {
        Self {
            kind,
            name: None,
            old: None,
            new: None,
            address: address.into(),
        }
    }
}
