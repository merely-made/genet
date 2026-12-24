use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, SystemTime};

use super::super::{room_after_clearing, variants};
use super::{CachePart, EntryName, Job, Shared, record};

const BLOCK: u64 = 4096;
const USE_NOTED_EVERY: Duration = Duration::from_secs(60 * 60);
const LEFTOVER: &str = "new";

pub(super) struct Writer {
    shared: Arc<Shared>,
    files: HashMap<EntryName, Held>,
    bytes: u64,
}

struct Held {
    bytes: u64,
    used: SystemTime,
    noted: SystemTime,
}

impl Writer {
    pub(super) fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            files: HashMap::new(),
            bytes: 0,
        }
    }

    pub(super) fn run(mut self, jobs: Receiver<Job>) {
        self.list();
        self.make_room();
        for job in jobs {
            match job {
                Job::Write(name) => self.write(&name),
                Job::Used(name) => self.note_use(&name),
                Job::MakeRoom => self.make_room(),
                Job::Forget(part) => self.forget_part(part),
                Job::Clear => self.clear(),
                Job::Flush(done) => {
                    let _ = done.send(());
                },
            }
        }
    }

    fn list(&mut self) {
        let Ok(entries) = fs::read_dir(&self.shared.folder) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Ok(facts) = entry.metadata() else {
                continue;
            };
            let changed = facts.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if let Some(name) = name.to_str().and_then(|name| name.parse().ok()) {
                self.hold(name, facts.len(), changed);
            } else if Path::new(&name).extension().is_some_and(|e| e == LEFTOVER)
                && changed.elapsed().is_ok_and(|age| age > USE_NOTED_EVERY)
            {
                let _ = fs::remove_file(entry.path());
            }
        }
        self.publish();
    }

    fn hold(&mut self, name: EntryName, length: u64, used: SystemTime) {
        let bytes = length.next_multiple_of(BLOCK);
        let held = Held {
            bytes,
            used,
            noted: used,
        };
        self.bytes += bytes;
        if let Some(old) = self.files.insert(name, held) {
            self.bytes -= old.bytes;
        }
    }

    fn publish(&self) {
        self.shared.bytes.store(self.bytes, Ordering::Relaxed);
    }

    fn write(&mut self, name: &EntryName) {
        let Some(pending) = self
            .shared
            .waiting()
            .and_then(|waiting| waiting.entries.get(name).cloned())
        else {
            return;
        };
        let mut held = if pending.replaces {
            Vec::new()
        } else {
            self.shared.read_file(name, &pending.key)
        };
        for newer in pending.variants.iter().rev() {
            variants::add(&mut held, newer.clone());
        }
        if held.is_empty() {
            self.forget(name);
        } else if let Some(bytes) = record::write(&pending.key, &held) {
            match self.replace(name, &bytes) {
                Ok(()) => self.hold(*name, bytes.len() as u64, SystemTime::now()),
                Err(error) => {
                    tracing::debug!(target: "netfetcher", %error, "a cache file was not written");
                    self.forget(name);
                },
            }
        }
        if let Some(mut waiting) = self.shared.waiting()
            && waiting
                .entries
                .get(name)
                .is_some_and(|now| now.order == pending.order)
        {
            waiting.entries.remove(name);
            waiting.bytes -= pending.weight();
        }
        self.make_room();
    }

    fn replace(&self, name: &EntryName, bytes: &[u8]) -> io::Result<()> {
        let path = self.shared.path(name);
        let new = format!("{name}-{}.{LEFTOVER}", std::process::id());
        let new = self.shared.folder.join(new);
        fs::write(&new, bytes)
            .and_then(|()| fs::rename(&new, path))
            .inspect_err(|_| {
                let _ = fs::remove_file(&new);
            })
    }

    fn forget(&mut self, name: &EntryName) {
        let _ = fs::remove_file(self.shared.path(name));
        if let Some(held) = self.files.remove(name) {
            self.bytes -= held.bytes;
        }
        self.publish();
    }

    fn note_use(&mut self, name: &EntryName) {
        let now = SystemTime::now();
        let path = self.shared.path(name);
        let Some(held) = self.files.get_mut(name) else {
            return;
        };
        held.used = now;
        let noted = now.duration_since(held.noted).unwrap_or_default();
        if noted >= USE_NOTED_EVERY
            && File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(now))
                .is_ok()
        {
            held.noted = now;
        }
    }

    fn make_room(&mut self) {
        let limit = self.shared.limit.load(Ordering::Relaxed);
        if self.bytes > limit {
            let goal = room_after_clearing(limit);
            let mut oldest: Vec<(SystemTime, EntryName)> = self
                .files
                .iter()
                .map(|(name, held)| (held.used, *name))
                .collect();
            oldest.sort_unstable();
            for (_, name) in oldest {
                if self.bytes <= goal {
                    break;
                }
                self.forget(&name);
            }
        }
        self.publish();
    }

    fn clear(&mut self) {
        self.remove(|_| true);
        self.files.clear();
        self.bytes = 0;
        self.publish();
        self.shared.clearing.fetch_sub(1, Ordering::AcqRel);
    }

    fn forget_part(&mut self, part: CachePart) {
        self.remove(|name| part.holds(name));
        if let Some(mut waiting) = self.shared.waiting()
            && let Some(at) = waiting.leaving.iter().position(|leaving| *leaving == part)
        {
            waiting.leaving.remove(at);
        }
    }

    fn remove(&mut self, gone: impl Fn(&EntryName) -> bool) {
        let Ok(entries) = fs::read_dir(&self.shared.folder) else {
            return;
        };
        for entry in entries.flatten() {
            if let Some(name) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
                && gone(&name)
            {
                self.forget(&name);
            }
        }
    }
}
