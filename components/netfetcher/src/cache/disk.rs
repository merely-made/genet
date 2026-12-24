use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use super::{
    CacheFuture, CacheKey, CachePart, EntryName, Fingerprint, HttpCache, StoredResponse, variants,
};

mod record;
mod writer;

use writer::Writer;

const MOST_WAITING: u64 = 32 * 1024 * 1024;
const TAG: &str = "CACHEDIR.TAG";
const TAG_TEXT: &str = "Signature: 8a477f597d28d172789f06886806bc55\n";

pub struct DiskHttpCache {
    shared: Arc<Shared>,
    jobs: Option<Sender<Job>>,
    writer: Option<JoinHandle<()>>,
}

struct Shared {
    folder: PathBuf,
    limit: AtomicU64,
    bytes: AtomicU64,
    clearing: AtomicUsize,
    waiting: Mutex<Waiting>,
}

#[derive(Default)]
struct Waiting {
    entries: HashMap<EntryName, Pending>,
    leaving: Vec<CachePart>,
    bytes: u64,
    order: u64,
}

#[derive(Clone)]
struct Pending {
    key: CacheKey,
    replaces: bool,
    variants: Vec<StoredResponse>,
    order: u64,
}

impl Pending {
    fn weight(&self) -> u64 {
        self.variants.iter().map(StoredResponse::weight).sum()
    }
}

enum Job {
    Write(EntryName),
    Used(EntryName),
    MakeRoom,
    Forget(CachePart),
    Clear,
    Flush(Sender<()>),
}

impl DiskHttpCache {
    pub const DEFAULT_LIMIT: u64 = 320 * 1024 * 1024;

    pub fn open(folder: impl Into<PathBuf>, limit: u64) -> io::Result<Self> {
        let folder = folder.into();
        create_private(&folder)?;
        let tag = folder.join(TAG);
        if !tag.exists() {
            fs::write(tag, TAG_TEXT)?;
        }
        let shared = Arc::new(Shared {
            folder,
            limit: AtomicU64::new(limit),
            bytes: AtomicU64::new(0),
            clearing: AtomicUsize::new(0),
            waiting: Mutex::default(),
        });
        let (jobs, orders) = channel();
        let writer = Writer::new(shared.clone());
        let writer = std::thread::Builder::new()
            .name("page-cache".to_owned())
            .spawn(move || writer.run(orders))?;
        Ok(Self {
            shared,
            jobs: Some(jobs),
            writer: Some(writer),
        })
    }

    pub fn set_limit(&self, bytes: u64) {
        self.shared.limit.store(bytes, Ordering::Relaxed);
        self.send(Job::MakeRoom);
    }

    pub fn flush(&self) {
        let (done, finished) = channel();
        self.send(Job::Flush(done));
        let _ = finished.recv();
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    fn change(&self, key: &CacheKey, edit: impl FnOnce(&mut Pending)) {
        let name = key.name();
        {
            let Some(mut waiting) = self.shared.waiting() else {
                return;
            };
            waiting.order += 1;
            let order = waiting.order;
            let mut pending = waiting.entries.remove(&name).unwrap_or(Pending {
                key: key.clone(),
                replaces: false,
                variants: Vec::new(),
                order,
            });
            waiting.bytes -= pending.weight();
            edit(&mut pending);
            pending.order = order;
            waiting.bytes += pending.weight();
            waiting.entries.insert(name, pending);
        }
        self.send(Job::Write(name));
    }
}

impl Drop for DiskHttpCache {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

impl Shared {
    fn waiting(&self) -> Option<MutexGuard<'_, Waiting>> {
        self.waiting.lock().ok()
    }

    fn path(&self, name: &EntryName) -> PathBuf {
        self.folder.join(name.to_string())
    }

    fn read(&self, key: &CacheKey) -> Vec<StoredResponse> {
        let name = key.name();
        let (pending, leaves) = self.waiting().map_or((None, false), |waiting| {
            let leaves = waiting.leaving.iter().any(|part| part.holds(&name));
            (waiting.entries.get(&name).cloned(), leaves)
        });
        let (mut found, replaces) = pending.map_or((Vec::new(), leaves), |pending| {
            (pending.variants, leaves || pending.replaces)
        });
        if replaces || self.clearing.load(Ordering::Acquire) > 0 {
            return found;
        }
        let mut held = self.read_file(&name, key);
        for newer in found.drain(..).rev() {
            variants::add(&mut held, newer);
        }
        held
    }

    fn read_file(&self, name: &EntryName, key: &CacheKey) -> Vec<StoredResponse> {
        let path = self.path(name);
        let Ok(bytes) = fs::read(&path) else {
            return Vec::new();
        };
        match record::read(bytes.into(), key) {
            Some(variants) => variants,
            None => {
                tracing::debug!(target: "netfetcher", path = %path.display(), "unreadable cache file dropped");
                let _ = fs::remove_file(&path);
                Vec::new()
            },
        }
    }
}

impl HttpCache for DiskHttpCache {
    fn enabled(&self) -> bool {
        self.shared.limit.load(Ordering::Relaxed) > 0
    }

    fn get<'a>(&'a self, key: &'a CacheKey) -> CacheFuture<'a, Vec<StoredResponse>> {
        let shared = self.shared.clone();
        let wanted = key.clone();
        Box::pin(async move {
            let found = tokio::task::spawn_blocking(move || shared.read(&wanted))
                .await
                .unwrap_or_default();
            if !found.is_empty() {
                self.send(Job::Used(key.name()));
            }
            found
        })
    }

    fn put(&self, key: &CacheKey, response: StoredResponse) {
        let waiting = self.shared.waiting().map_or(u64::MAX, |held| held.bytes);
        if waiting.saturating_add(response.weight()) > MOST_WAITING {
            return self.remove(key);
        }
        self.change(key, |pending| {
            variants::add(&mut pending.variants, response);
        });
    }

    fn remove(&self, key: &CacheKey) {
        self.change(key, |pending| {
            pending.replaces = true;
            pending.variants.clear();
        });
    }

    fn forget(&self, part: CachePart) {
        if let Some(mut waiting) = self.shared.waiting() {
            waiting.leaving.push(part);
            let gone: u64 = waiting
                .entries
                .extract_if(|name, _| part.holds(name))
                .map(|(_, pending)| pending.weight())
                .sum();
            waiting.bytes -= gone;
        }
        self.send(Job::Forget(part));
    }

    fn clear(&self) {
        self.shared.clearing.fetch_add(1, Ordering::AcqRel);
        if let Some(mut waiting) = self.shared.waiting() {
            waiting.entries.clear();
            waiting.bytes = 0;
        }
        self.send(Job::Clear);
    }

    fn bytes(&self) -> u64 {
        if self.shared.clearing.load(Ordering::Acquire) > 0 {
            return 0;
        }
        self.shared.bytes.load(Ordering::Relaxed)
    }
}

#[cfg(unix)]
fn create_private(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
}

#[cfg(not(unix))]
fn create_private(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)
}
