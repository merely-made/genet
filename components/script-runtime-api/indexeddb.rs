use std::collections::BTreeMap;

use genet_idb::IdbService;
use genet_idb::schedule::AgentId;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::SharedHost;

#[path = "indexeddb/storage_key.rs"]
mod storage_key;
pub use storage_key::{FileStorage, StoragePartitioning};
pub(crate) use storage_key::{PartitionNonce, site};
pub(crate) use storage_key::storage_key_of;
use crate::dom::adoption::current_host;

const ESTIMATE: &str = r#"{"op":"estimate"}"#;

const BOOTSTRAPS: [&str; 8] = [
    concat!(
        include_str!("indexeddb/keys.js"),
        "(globalThis.__streamsFetch.core.sharedMap('idb.ranges'));"
    ),
    include_str!("indexeddb/requests.js"),
    include_str!("indexeddb/database.js"),
    include_str!("indexeddb/transaction.js"),
    include_str!("indexeddb/store.js"),
    include_str!("indexeddb/cursor.js"),
    include_str!("indexeddb/factory.js"),
    include_str!("indexeddb/storage_manager.js"),
];

#[derive(Default)]
pub(crate) struct IdbHost {
    agent: Option<(IdbService, AgentId)>,
    pub(crate) cleanup: bool,
    workers: BTreeMap<usize, (AgentId, bool)>,
}

impl Drop for IdbHost {
    fn drop(&mut self) {
        if let Some((service, agent)) = self.agent.take() {
            service.detach(agent);
            for (worker, _) in std::mem::take(&mut self.workers).into_values() {
                service.detach(worker);
            }
        }
    }
}

fn attach(host: &SharedHost) -> Option<(IdbService, AgentId)> {
    let mut state = host.borrow_mut();
    if let Some(found) = &state.idb.agent {
        return Some(found.clone());
    }
    let owner = state.agent.upgrade()?;
    let service = owner.borrow().page_storage.databases().clone();
    let agent = service.attach_with(state.worker_wake.clone());
    state.idb.agent = Some((service.clone(), agent));
    Some((service, agent))
}

fn unavailable() -> Vec<u16> {
    r#"{"err":"UnknownError","msg":"IndexedDB is unavailable in this global","ev":[]}"#
        .encode_utf16()
        .collect()
}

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

fn answer(
    host: &SharedHost,
    (service, agent): (&IdbService, AgentId),
    key: &str,
    command: &[u16],
) -> Vec<u16> {
    if !ESTIMATE.encode_utf16().eq(command.iter().copied()) {
        return service.call(agent, key, command);
    }
    let Some(owner) = host.borrow().agent.upgrade() else {
        return unavailable();
    };
    let storage = owner.borrow().page_storage.clone();
    let limits = storage.limits();
    let quota = limits.databases + 2 * limits.local as u64;
    let used = storage.held_by(key).unwrap_or_default().bytes().min(quota);
    format!(r#"{{"ok":[{used},{quota}],"ev":[]}}"#)
        .encode_utf16()
        .collect()
}

struct IdbCall;
impl<E: ScriptEngine> NativeFn<E> for IdbCall {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let command = cx.value_to_dom_string(&arg)?;
        let Some(host) = current_host(cx) else {
            return Err(cx.error("IndexedDB is unavailable in this global"));
        };
        host.borrow_mut().idb.cleanup = true;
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
            answer(&host, (&service, agent), &key, &command)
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
    pub fn set_storage_partitioning(&mut self, partitioning: StoragePartitioning) {
        self.agent.borrow_mut().storage_partitioning = partitioning;
    }

    pub fn set_file_storage(&mut self, files: FileStorage) {
        self.agent.borrow_mut().file_storage = files;
    }

    pub(crate) fn worker_closing(&self) -> bool {
        let link = self.host.borrow().worker_link.clone();
        link.is_some_and(|link| link.borrow().closed())
    }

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
}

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
        entry.1 = false;
        entry.0
    };
    let key = match realm_of(host) {
        Some(realm) => storage_key_of(host, realm),
        None => {
            let files = host.borrow().agent.upgrade().map(|a| a.borrow().file_storage);
            storage_key::base_url_key(host.borrow().base_url.as_deref(), files.unwrap_or_default())
        },
    };
    let Some(key) = key else {
        return opaque();
    };
    answer(host, (&service, agent), &key, command)
}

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
