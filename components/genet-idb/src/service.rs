/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! `IdbService`: every database of a profile, keyed by storage key and name,
//! behind one lock that every agent shares. Agents speak to it in commands
//! (JSON, UTF-16) and get a reply plus the events addressed to them; events
//! for other agents wait in their outboxes. The same commands are what a
//! worker sends over its link.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use crate::backend::{Backend, MemoryBackend};
use crate::error::Error;
use crate::json::Json;
use crate::schedule::{AgentId, Ask, Names, Out, Provision, Schedule};
use crate::wire::{self, Args, number, object, text};

/// Where databases live, per storage key and name.
pub trait Provider: Send {
    /// The stored database, or `None` if it does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    fn existing(&mut self, key: &str, name: &[u16]) -> Result<Option<Box<dyn Backend>>, Error>;
    /// # Errors
    ///
    /// Fails when the store does.
    fn create(&mut self, key: &str, name: &[u16]) -> Result<Box<dyn Backend>, Error>;
    /// # Errors
    ///
    /// Fails when the store does.
    fn delete(&mut self, key: &str, name: &[u16]) -> Result<(), Error>;
    /// The names of the databases stored under `key`.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    fn names(&mut self, _key: &str) -> Result<Vec<Vec<u16>>, Error> {
        Ok(Vec::new())
    }
}

/// Databases that last as long as the service.
#[derive(Debug, Default)]
pub struct MemoryProvider;

impl Provider for MemoryProvider {
    fn existing(&mut self, _: &str, _: &[u16]) -> Result<Option<Box<dyn Backend>>, Error> {
        // An open database stays in its schedule; nothing else holds one.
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

/// A storage key ending in this mark never reaches the provider: its
/// databases live in memory for the service's life. The runtime marks a
/// partition no later document can name again (one under an opaque top-level
/// page), so nothing of it is written to disk.
pub const TRANSIENT_MARK: &str = "^transient";

/// The provider that keeps databases under `key`.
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

/// Tells an agent's event loop that events wait for it.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

struct Registry {
    provider: Box<dyn Provider>,
    transient: MemoryProvider,
    /// Databases by handle, the id a command names its database by.
    entries: BTreeMap<u64, Entry>,
    next_handle: u64,
    outboxes: BTreeMap<AgentId, Vec<Json>>,
    wakes: BTreeMap<AgentId, Wake>,
    /// Agents given events since the last command finished.
    touched: BTreeSet<AgentId>,
    next_agent: AgentId,
}

/// The shared database service; clones share it.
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
        })))
    }

    /// A new agent (a window or worker global) that will send commands.
    pub fn attach(&self) -> AgentId {
        self.attach_with(None)
    }

    /// A new agent whose event loop `wake` rouses when events wait for it
    /// that another agent's command produced. The agent then sends any
    /// command (`{"op":"poll"}` does nothing else) to take them.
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

    /// Whether events wait for `agent`.
    pub fn pending(&self, agent: AgentId) -> bool {
        self.lock().outboxes.get(&agent).is_some_and(|o| !o.is_empty())
    }

    /// `agent` is gone: its requests are dropped, its transactions abort and
    /// its connections close. Events it was owed are discarded.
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

    /// Rouse the agents other than `caller` that were given events, after
    /// letting go of the lock.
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

    /// Run one command for `agent` in `storage_key`. The reply is
    /// `{ok: result}` or `{err: DOMException name, msg}`, with `ev`: the
    /// events now waiting for this agent, oldest first.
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
                let (txn, commit) = (a.id("txn")?, a.flag("commit"));
                self.drive(a.id("db")?, |s, p, out| {
                    s.finish_transaction(txn, commit, p, out)
                })
                .map(|()| Json::Null)
            },
            _ => {
                let entry = self.entry(a.id("db")?)?;
                crate::ops::run(&op, a, &mut entry.schedule)
                    .unwrap_or_else(|| Err(Error::Backend(format!("unknown command `{op}`"))))
            },
        }
    }

    /// The command's database is in the caller's storage key, and its
    /// connection, transaction, store and index are the caller's to use.
    fn permitted(&self, agent: AgentId, key: &str, a: &Args) -> Result<bool, Error> {
        let names = Names {
            conn: a.opt_id("conn")?,
            txn: a.opt_id("txn")?,
            store: a.opt_id("store")?,
            index: a.opt_id("index")?,
        };
        // A database already gone has nothing to protect; the command
        // itself answers (a late ack is a no-op).
        let Some(entry) = self.entries.get(&a.id("db")?) else {
            return Ok(true);
        };
        Ok(entry.key == key && entry.schedule.permits(agent, names))
    }

    fn entry(&mut self, handle: u64) -> Result<&mut Entry, Error> {
        self.entries.get_mut(&handle).ok_or(Error::InvalidState)
    }

    /// The handle for `name` in `key`, making the entry on first use.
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

    /// Run a schedule operation and route the events it made. An unknown
    /// handle is `InvalidStateError` for operations that return a result and
    /// nothing for those that do not.
    fn drive<T: IntoResult>(
        &mut self,
        handle: u64,
        f: impl FnOnce(&mut Schedule, &mut dyn Provision, &mut Vec<Out>) -> T,
    ) -> T {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return T::missing();
        };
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
            // A detached agent has no outbox; its events go nowhere.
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

    /// `databases()`: name and version of each database in `key`, open or
    /// only stored.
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
                // Committed versions only: a first upgrade still running has
                // not created the database yet.
                .filter(|&(_, version)| version > 0)
                .map(|(name, version)| {
                    object(vec![("name", Json::String(name)), ("version", number(version))])
                })
                .collect(),
        ))
    }

    /// An entry for `name` exists, so its schedule is the authority.
    fn loaded(&self, key: &str, name: &[u16]) -> bool {
        self.entries.values().any(|e| e.key == key && e.name == name)
    }
}

/// What [`Registry::drive`] returns for a handle it does not know.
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
