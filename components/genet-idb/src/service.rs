use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use crate::backend::{Backend, MemoryBackend, grown};
use crate::error::Error;
use crate::json::Json;
use crate::schedule::{AgentId, Ask, Names, Out, Provision, Schedule};
use crate::wire::{self, Args, number, object, text};

pub trait Provider: Send {
    fn existing(&mut self, key: &str, name: &[u16]) -> Result<Option<Box<dyn Backend>>, Error>;
    fn create(&mut self, key: &str, name: &[u16]) -> Result<Box<dyn Backend>, Error>;
    fn delete(&mut self, key: &str, name: &[u16]) -> Result<(), Error>;
    fn names(&mut self, _key: &str) -> Result<Vec<Vec<u16>>, Error> {
        Ok(Vec::new())
    }
    fn sizes(&mut self, _key: Option<&str>) -> Result<BTreeMap<String, u64>, Error> {
        Ok(BTreeMap::new())
    }
}

#[derive(Debug, Default)]
pub struct MemoryProvider;

impl Provider for MemoryProvider {
    fn existing(&mut self, _: &str, _: &[u16]) -> Result<Option<Box<dyn Backend>>, Error> {
        Ok(None)
    }

    fn create(&mut self, _: &str, _: &[u16]) -> Result<Box<dyn Backend>, Error> {
        Ok(Box::new(MemoryBackend::new()))
    }

    fn delete(&mut self, _: &str, _: &[u16]) -> Result<(), Error> {
        Ok(())
    }
}

struct Bound<'a> {
    provider: &'a mut dyn Provider,
    key: &'a str,
    name: &'a [u16],
}

impl Provision for Bound<'_> {
    fn existing(&mut self) -> Result<Option<Box<dyn Backend>>, Error> {
        self.provider.existing(self.key, self.name)
    }

    fn create(&mut self) -> Result<Box<dyn Backend>, Error> {
        self.provider.create(self.key, self.name)
    }

    fn delete(&mut self) -> Result<(), Error> {
        self.provider.delete(self.key, self.name)
    }
}

struct Entry {
    key: String,
    name: Vec<u16>,
    schedule: Schedule,
}

pub const TRANSIENT_MARK: &str = "^transient";

fn provider_for<'a>(
    durable: &'a mut Box<dyn Provider>,
    transient: &'a mut MemoryProvider,
    key: &str,
) -> &'a mut dyn Provider {
    if key.ends_with(TRANSIENT_MARK) {
        transient
    } else {
        &mut **durable
    }
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

struct Registry {
    provider: Box<dyn Provider>,
    transient: MemoryProvider,
    entries: BTreeMap<u64, Entry>,
    next_handle: u64,
    outboxes: BTreeMap<AgentId, Vec<Json>>,
    wakes: BTreeMap<AgentId, Wake>,
    touched: BTreeSet<AgentId>,
    next_agent: AgentId,
    limit: Option<u64>,
    changes: u64,
}

#[derive(Clone)]
pub struct IdbService(Arc<Mutex<Registry>>);

impl Default for IdbService {
    fn default() -> Self {
        IdbService::new(Box::new(MemoryProvider))
    }
}

impl IdbService {
    pub fn new(provider: Box<dyn Provider>) -> Self {
        IdbService(Arc::new(Mutex::new(Registry {
            provider,
            transient: MemoryProvider,
            entries: BTreeMap::new(),
            next_handle: 0,
            outboxes: BTreeMap::new(),
            wakes: BTreeMap::new(),
            touched: BTreeSet::new(),
            next_agent: 0,
            limit: None,
            changes: 0,
        })))
    }

    #[must_use]
    pub fn with_limit(self, bytes: u64) -> Self {
        self.lock().limit = Some(bytes);
        self
    }

    /// # Errors
    ///
    /// Fails when the provider can't read its file.
    pub fn sizes(&self, key: Option<&str>) -> Result<BTreeMap<String, u64>, Error> {
        self.lock().sizes(key)
    }

    #[must_use]
    pub fn changes(&self) -> u64 {
        self.lock().changes
    }

    /// # Errors
    ///
    /// Fails when the provider can't change its file. Databases that a page has open are closed either way.
    pub fn forget(&self, wanted: impl Fn(&str) -> bool) -> Result<(), Error> {
        let mut r = self.lock();
        let result = r.forget(wanted);
        Self::wake(r, None);
        result
    }

    pub fn attach(&self) -> AgentId {
        self.attach_with(None)
    }

    pub fn attach_with(&self, wake: Option<Wake>) -> AgentId {
        let mut r = self.lock();
        r.next_agent += 1;
        let agent = r.next_agent;
        r.outboxes.insert(agent, Vec::new());
        if let Some(wake) = wake {
            r.wakes.insert(agent, wake);
        }
        agent
    }

    pub fn pending(&self, agent: AgentId) -> bool {
        self.lock().outboxes.get(&agent).is_some_and(|o| !o.is_empty())
    }

    pub fn detach(&self, agent: AgentId) {
        let mut r = self.lock();
        let handles: Vec<u64> = r.entries.keys().copied().collect();
        for handle in handles {
            r.drive(handle, |s, p, out| s.detach(agent, p, out));
        }
        r.outboxes.remove(&agent);
        r.wakes.remove(&agent);
        r.touched.remove(&agent);
        Self::wake(r, None);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Registry> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(mut r: std::sync::MutexGuard<'_, Registry>, caller: Option<AgentId>) {
        let touched = std::mem::take(&mut r.touched);
        let wakes: Vec<Wake> = touched
            .into_iter()
            .filter(|&a| Some(a) != caller)
            .filter_map(|a| r.wakes.get(&a).cloned())
            .collect();
        drop(r);
        for wake in wakes {
            wake();
        }
    }

    pub fn call(&self, agent: AgentId, storage_key: &str, command: &[u16]) -> Vec<u16> {
        let mut r = self.lock();
        let result = Json::parse(command)
            .map_err(|_| Error::Backend("malformed command".into()))
            .and_then(|json| r.run(agent, storage_key, &Args(&json)));
        let mut reply = match result {
            Ok(value) => vec![("ok", value)],
            Err(error) => vec![
                ("err", text(error.name())),
                ("msg", text(&error.to_string())),
            ],
        };
        let events = r
            .outboxes
            .get_mut(&agent)
            .map(std::mem::take)
            .unwrap_or_default();
        reply.push(("ev", Json::Array(events)));
        let reply = object(reply).to_units();
        Self::wake(r, Some(agent));
        reply
    }
}

impl Registry {
    fn run(&mut self, agent: AgentId, key: &str, a: &Args) -> Result<Json, Error> {
        let op = a.op()?;
        match op.as_str() {
            "open" | "delete" => {
                let name = a.units("name")?;
                let handle = self.handle(key, &name);
                let req = a.id("req")?;
                let ask = if op == "open" {
                    Ask::Open {
                        agent,
                        req,
                        version: a.opt_id("version")?,
                    }
                } else {
                    Ask::Delete { agent, req }
                };
                self.drive(handle, |s, p, out| s.request(ask, p, out));
                Ok(Json::Null)
            },
            "databases" => self.databases(key),
            "poll" => Ok(Json::Null),
            _ if !self.permitted(agent, key, a)? => Err(Error::InvalidState),
            "ack" => {
                let conn = a.id("conn")?;
                self.drive(a.id("db")?, |s, p, out| s.ack_versionchange(conn, p, out));
                Ok(Json::Null)
            },
            "close" => {
                let conn = a.id("conn")?;
                self.drive(a.id("db")?, |s, p, out| s.close(conn, p, out));
                Ok(Json::Null)
            },
            "begin" => {
                let (conn, stores) = (a.id("conn")?, a.ids("stores")?);
                let mode = if a.flag("readwrite") {
                    crate::Mode::ReadWrite
                } else {
                    crate::Mode::ReadOnly
                };
                self.drive(a.id("db")?, |s, _, out| {
                    s.create_transaction(conn, mode, stores, out)
                })
                .map(number)
            },
            "finish" => {
                let (db, txn, commit) = (a.id("db")?, a.id("txn")?, a.flag("commit"));
                let is_full = commit && self.is_full(key, db, txn)?;
                let finished = self.drive(db, |s, p, out| {
                    s.finish_transaction(txn, commit && !is_full, p, out)
                });
                finished.and(if is_full { Err(Error::Quota) } else { Ok(Json::Null) })
            },
            _ => {
                let entry = self.entry(a.id("db")?)?;
                crate::ops::run(&op, a, &mut entry.schedule)
                    .unwrap_or_else(|| Err(Error::Backend(format!("unknown command `{op}`"))))
            },
        }
    }

    fn permitted(&self, agent: AgentId, key: &str, a: &Args) -> Result<bool, Error> {
        let names = Names {
            conn: a.opt_id("conn")?,
            txn: a.opt_id("txn")?,
            store: a.opt_id("store")?,
            index: a.opt_id("index")?,
        };
        let Some(entry) = self.entries.get(&a.id("db")?) else {
            return Ok(true);
        };
        Ok(entry.key == key && entry.schedule.permits(agent, names))
    }

    fn entry(&mut self, handle: u64) -> Result<&mut Entry, Error> {
        self.entries.get_mut(&handle).ok_or(Error::InvalidState)
    }

    fn handle(&mut self, key: &str, name: &[u16]) -> u64 {
        if let Some((&h, _)) = self
            .entries
            .iter()
            .find(|(_, e)| e.key == key && e.name == name)
        {
            return h;
        }
        self.next_handle += 1;
        let h = self.next_handle;
        self.entries.insert(
            h,
            Entry {
                key: key.to_owned(),
                name: name.to_vec(),
                schedule: Schedule::new(name.to_vec()),
            },
        );
        h
    }

    fn drive<T: IntoResult>(
        &mut self,
        handle: u64,
        f: impl FnOnce(&mut Schedule, &mut dyn Provision, &mut Vec<Out>) -> T,
    ) -> T {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return T::missing();
        };
        self.changes += 1;
        let mut out = Vec::new();
        let mut bound = Bound {
            provider: provider_for(&mut self.provider, &mut self.transient, &entry.key),
            key: &entry.key,
            name: &entry.name,
        };
        let result = f(&mut entry.schedule, &mut bound, &mut out);
        let schema = entry
            .schedule
            .database()
            .map(|db| wire::schema(db.schema()));
        for event in &out {
            let with_schema = matches!(event, Out::Opened { .. } | Out::Upgrade { .. });
            let json = wire::event(event, handle, schema.clone().filter(|_| with_schema));
            if let Some(outbox) = self.outboxes.get_mut(&wire::agent_of(event)) {
                outbox.push(json);
                self.touched.insert(wire::agent_of(event));
            }
        }
        if entry.schedule.is_idle() && entry.schedule.database().is_none() {
            self.entries.remove(&handle);
        }
        result
    }

    fn sizes(&mut self, key: Option<&str>) -> Result<BTreeMap<String, u64>, Error> {
        let mut sizes = self.provider.sizes(key)?;
        let loaded = self.entries.values().filter(|e| key.is_none_or(|key| e.key == key));
        for entry in loaded {
            let held = entry.schedule.database().map_or(0, |db| db.backend().held_in_memory());
            if held > 0 {
                *sizes.entry(entry.key.clone()).or_default() += held;
            }
        }
        Ok(sizes)
    }

    fn is_full(&mut self, key: &str, db: u64, txn: u64) -> Result<bool, Error> {
        let Some(limit) = self.limit else {
            return Ok(false);
        };
        let (_, writing) = self.entry(db)?.schedule.peek(txn)?;
        let grown = grown(&writing.overlay.writes);
        Ok(grown > 0 && self.sizes(Some(key))?.values().sum::<u64>() + grown > limit)
    }

    fn forget(&mut self, wanted: impl Fn(&str) -> bool) -> Result<(), Error> {
        let handles: Vec<u64> = self
            .entries
            .iter()
            .filter(|(_, entry)| wanted(&entry.key))
            .map(|(&handle, _)| handle)
            .collect();
        self.changes += 1;
        let mut result = Ok(());
        let stored = self.provider.sizes(None).unwrap_or_else(|error| {
            result = Err(error);
            BTreeMap::new()
        });
        for key in stored.into_keys().filter(|key| wanted(key)) {
            for name in self.provider.names(&key)? {
                if !self.loaded(&key, &name) {
                    self.provider.delete(&key, &name)?;
                }
            }
        }
        for handle in handles {
            result = result.and(self.drive(handle, |s, p, out| s.forget(p, out)));
        }
        result
    }

    fn databases(&mut self, key: &str) -> Result<Json, Error> {
        let mut found: BTreeMap<Vec<u16>, u64> = self
            .entries
            .values()
            .filter(|e| e.key == key)
            .filter_map(|e| e.schedule.database())
            .map(|db| (db.name.clone(), db.version()))
            .collect();
        let stored = provider_for(&mut self.provider, &mut self.transient, key).names(key)?;
        for name in stored {
            if found.contains_key(&name) || self.loaded(key, &name) {
                continue;
            }
            let provider = provider_for(&mut self.provider, &mut self.transient, key);
            if let Some(backend) = provider.existing(key, &name)? {
                let version = crate::Database::open(name.clone(), backend)?.version();
                found.insert(name, version);
            }
        }
        Ok(Json::Array(
            found
                .into_iter()
                .filter(|&(_, version)| version > 0)
                .map(|(name, version)| {
                    object(vec![("name", Json::String(name)), ("version", number(version))])
                })
                .collect(),
        ))
    }

    fn loaded(&self, key: &str, name: &[u16]) -> bool {
        self.entries.values().any(|e| e.key == key && e.name == name)
    }
}

trait IntoResult {
    fn missing() -> Self;
}

impl IntoResult for () {
    fn missing() -> Self {}
}

impl<T> IntoResult for Result<T, Error> {
    fn missing() -> Self {
        Err(Error::InvalidState)
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
