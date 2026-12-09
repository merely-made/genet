/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! IndexedDB's script binding. The database itself is `genet-idb`; this
//! module installs the WebIDL surface (JS bootstraps under `indexeddb/`) and
//! the one native, `__idbCall`, that carries a command to the agent's
//! [`IdbService`] and its reply back. Keys cross as their `genet-idb`
//! encoding, one code unit per byte. A worker's commands cross its link to the
//! owning page, which runs them as an agent of its own service. See
//! `design_docs/2026-12-08_indexeddb_plan.md`.

use std::collections::BTreeMap;

use genet_idb::IdbService;
use genet_idb::schedule::AgentId;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::SharedHost;
use crate::dom::adoption::current_host;

const BOOTSTRAPS: [&str; 7] = [
    include_str!("indexeddb/keys.js"),
    include_str!("indexeddb/requests.js"),
    include_str!("indexeddb/database.js"),
    include_str!("indexeddb/transaction.js"),
    include_str!("indexeddb/store.js"),
    include_str!("indexeddb/cursor.js"),
    include_str!("indexeddb/factory.js"),
];

/// A global's place in the agent's IndexedDB service.
#[derive(Default)]
pub(crate) struct IdbHost {
    /// This global's service and id with it, from its first command.
    agent: Option<(IdbService, AgentId)>,
    /// A command ran since the last microtask checkpoint, so the checkpoint
    /// must deactivate transactions (`__idbCleanup`).
    pub(crate) cleanup: bool,
    /// The agents this global runs for its dedicated workers, by worker
    /// index, and whether the worker was told events wait.
    workers: BTreeMap<usize, (AgentId, bool)>,
}

impl Drop for IdbHost {
    /// The global is gone: its connections close and its transactions abort,
    /// and so do its workers'.
    fn drop(&mut self) {
        if let Some((service, agent)) = self.agent.take() {
            service.detach(agent);
            for (worker, _) in std::mem::take(&mut self.workers).into_values() {
                service.detach(worker);
            }
        }
    }
}

/// The service and this global's agent in it, attaching on first use. The
/// service wakes the host's event loop when another agent leaves events here.
fn attach(host: &SharedHost) -> Option<(IdbService, AgentId)> {
    let mut state = host.borrow_mut();
    if let Some(found) = &state.idb.agent {
        return Some(found.clone());
    }
    let owner = state.agent.upgrade()?;
    let service = owner
        .borrow_mut()
        .idb
        .get_or_insert_with(IdbService::default)
        .clone();
    let agent = service.attach_with(state.worker_wake.clone());
    state.idb.agent = Some((service.clone(), agent));
    Some((service, agent))
}

fn unavailable() -> Vec<u16> {
    r#"{"err":"UnknownError","msg":"IndexedDB is unavailable in this global","ev":[]}"#
        .encode_utf16()
        .collect()
}

/// The origin of a URL, `null` when opaque.
fn storage_key(base_url: Option<&str>) -> String {
    base_url
        .and_then(|u| url::Url::parse(u).ok())
        .map_or_else(|| "null".to_owned(), |u| u.origin().ascii_serialization())
}

/// How a framed global's storage key relates to the page around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoragePartitioning {
    /// Keyed by origin and top-level site, with a mark for a cross-site
    /// ancestor, so a third-party frame cannot see what its origin stored as
    /// a first party (what Chrome, Firefox and Safari ship).
    #[default]
    ByTopLevelSite,
    /// Keyed by origin alone, wherever the global is framed.
    ByOrigin,
}

/// The site of a serialized origin: its scheme and registrable domain.
fn site(origin: &str) -> String {
    let Ok(url) = url::Url::parse(origin) else {
        return origin.to_owned();
    };
    let host = url.host_str().unwrap_or_default();
    let domain = psl::domain_str(host).unwrap_or(host);
    format!("{}://{domain}", url.scheme())
}

/// The storage key the global `realm` keeps its databases under: its
/// environment's origin, which a sandboxed frame or a `data:` worker makes
/// opaque, partitioned by its top-level site. An opaque origin has no storage
/// key (`None`).
fn storage_key_of(host: &SharedHost, realm: script_engine_api::RealmId) -> Option<String> {
    let state = host.borrow();
    let agent = state.agent.upgrade();
    let agent = agent.as_ref().map(|agent| agent.borrow());
    let framed = agent.as_ref().and_then(|a| a.frames.environment_origin(realm));
    let origin = framed.unwrap_or_else(|| storage_key(state.base_url.as_deref()));
    if origin == "null" {
        return None;
    }
    let Some(agent) = agent else {
        return Some(origin);
    };
    let ancestors = agent.frames.ancestor_document_origins(realm);
    let (Some(top), StoragePartitioning::ByTopLevelSite) =
        (ancestors.last(), agent.storage_partitioning)
    else {
        return Some(origin);
    };
    let own = site(&origin);
    let top = site(top);
    Some(if top != own {
        format!("{origin}^top={top}")
    } else if ancestors.iter().any(|a| site(a) != own) {
        format!("{origin}^cross")
    } else {
        origin
    })
}

/// The realm `host` is the global of.
fn realm_of(host: &SharedHost) -> Option<script_engine_api::RealmId> {
    let agent = host.borrow().agent.upgrade()?;
    let agent = agent.borrow();
    agent
        .hosts
        .iter()
        .find(|(_, h)| std::rc::Rc::ptr_eq(h, host))
        .map(|(realm, _)| *realm)
}

fn opaque() -> Vec<u16> {
    r#"{"err":"SecurityError","msg":"IndexedDB is not available to an opaque origin","ev":[]}"#
        .encode_utf16()
        .collect()
}

/// `__idbCall(command)` → the reply, both JSON (`genet_idb::service`).
struct IdbCall;
impl<E: ScriptEngine> NativeFn<E> for IdbCall {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let command = cx.value_to_dom_string(&arg)?;
        let Some(host) = current_host(cx) else {
            return Err(cx.error("IndexedDB is unavailable in this global"));
        };
        host.borrow_mut().idb.cleanup = true;
        // An empty command only asks for the checkpoint hook.
        if command.is_empty() {
            return Ok(cx.undefined());
        }
        let realm = cx.current_realm();
        let Some(key) = storage_key_of(&host, realm) else {
            return cx.make_dom_string(&opaque());
        };
        let link = host.borrow().worker_link.clone();
        let reply = if let Some(link) = link {
            let reply = link.borrow_mut().idb_call(command);
            reply.unwrap_or_else(unavailable)
        } else if let Some((service, agent)) = attach(&host) {
            service.call(agent, &key, &command)
        } else {
            unavailable()
        };
        cx.make_dom_string(&reply)
    }
}

pub(crate) fn install_indexeddb_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<IdbCall>("__idbCall", 1)?;
    for source in BOOTSTRAPS {
        engine.eval(source)?;
    }
    engine.eval("delete globalThis.__idbPrivate; delete globalThis.__idbCall")?;
    Ok(())
}

impl<E: ScriptEngine> crate::Runtime<E> {
    /// Share `service` with this runtime's globals: every agent of a profile
    /// that should see the same databases gets a clone of one service. Until
    /// set, the runtime makes its own in-memory service at first use.
    pub fn set_indexeddb_service(&mut self, service: IdbService) {
        self.agent.borrow_mut().idb = Some(service);
    }

    /// Choose how framed globals' storage is keyed (partitioned by top-level
    /// site unless set).
    pub fn set_storage_partitioning(&mut self, partitioning: StoragePartitioning) {
        self.agent.borrow_mut().storage_partitioning = partitioning;
    }

    /// A worker's closing flag: `close()` ran or the owner terminated it.
    pub(crate) fn worker_closing(&self) -> bool {
        let link = self.host.borrow().worker_link.clone();
        link.is_some_and(|link| link.borrow().closed())
    }

    /// Fire a task in each global that events wait for (another agent's
    /// versionchange, a transaction that may now start): `__idbPoll` takes
    /// them from the service. Returns how many tasks ran.
    pub(crate) fn deliver_indexeddb_events(&mut self) -> usize {
        let realms = std::iter::once((self.top_realm(), self.host.clone()))
            .chain(self.child_hosts().into_iter())
            .filter(|(_, host)| {
                let link = host.borrow().worker_link.clone();
                match link {
                    Some(link) => link.borrow_mut().take_idb_wanted(),
                    None => host
                        .borrow()
                        .idb
                        .agent
                        .as_ref()
                        .is_some_and(|(service, agent)| service.pending(*agent)),
                }
            })
            .map(|(realm, _)| realm)
            .collect::<Vec<_>>();
        for &realm in &realms {
            if let Err(error) = self.call_task(realm, "__idbPoll", &[]) {
                self.report_script_exception(&format!("IndexedDB events: {error}"), None);
            }
        }
        realms.len()
    }

    /// "Cleanup Indexed Database transactions", at the end of a microtask
    /// checkpoint: transactions made since the last one become inactive, and
    /// those with nothing left to do commit.
    pub(crate) fn cleanup_indexeddb_transactions(&mut self) {
        let realms = std::iter::once((self.top_realm(), self.host.clone()))
            .chain(
                self.child_hosts()
                    .iter()
                    .map(|(&realm, host)| (realm, host.clone())),
            )
            .filter_map(|(realm, host)| {
                std::mem::take(&mut host.borrow_mut().idb.cleanup).then_some(realm)
            })
            .collect::<Vec<_>>();
        for realm in realms {
            if let Err(error) = self.call_task(realm, "__idbCleanup", &[]) {
                self.report_script_exception(&format!("IndexedDB cleanup: {error}"), None);
            }
        }
    }
}

/// Run a command for the dedicated worker at `worker` in the global `host`
/// owns, as that worker's own agent under the owner's storage key. A worker
/// that owns a worker of its own does not serve it (no route back to the
/// page's service yet).
pub(crate) fn serve_worker(host: &SharedHost, worker: usize, command: &[u16]) -> Vec<u16> {
    if host.borrow().worker_link.is_some() {
        return unavailable();
    }
    let Some((service, _)) = attach(host) else {
        return unavailable();
    };
    let agent = {
        let mut state = host.borrow_mut();
        let wake = state.worker_wake.clone();
        let entry = state
            .idb
            .workers
            .entry(worker)
            .or_insert_with(|| (service.attach_with(wake), false));
        // The reply carries the worker's waiting events.
        entry.1 = false;
        entry.0
    };
    // A worker keeps its databases where its owner does.
    let key = match realm_of(host) {
        Some(realm) => storage_key_of(host, realm),
        None => Some(storage_key(host.borrow().base_url.as_deref())).filter(|k| k != "null"),
    };
    let Some(key) = key else {
        return opaque();
    };
    service.call(agent, &key, command)
}

/// Workers owned by `host` that events now wait for and that have not been
/// told; and detach the agents of workers `alive` says are gone.
pub(crate) fn workers_to_notify(host: &SharedHost, alive: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut state = host.borrow_mut();
    let Some((service, _)) = state.idb.agent.clone() else {
        return Vec::new();
    };
    let workers = &mut state.idb.workers;
    let gone: Vec<usize> = workers.keys().copied().filter(|&w| !alive(w)).collect();
    for worker in gone {
        if let Some((agent, _)) = workers.remove(&worker) {
            service.detach(agent);
        }
    }
    workers
        .iter_mut()
        .filter(|(_, (agent, told))| !*told && service.pending(*agent))
        .map(|(&worker, entry)| {
            entry.1 = true;
            worker
        })
        .collect()
}

#[cfg(test)]
#[path = "indexeddb/tests.rs"]
mod tests;
