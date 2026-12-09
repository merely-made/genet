/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! IndexedDB's script binding. The database itself is `genet-idb`; this
//! module installs the WebIDL surface (JS bootstraps under `indexeddb/`) and
//! the one native, `__idbCall`, that carries a command to the agent's
//! [`IdbService`] and its reply back. Keys cross as their `genet-idb`
//! encoding, one code unit per byte. See
//! `design_docs/2026-12-08_indexeddb_plan.md`.

use genet_idb::IdbService;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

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
    /// This global's id with the service, from its first command.
    agent: Option<u64>,
    /// A command ran since the last microtask checkpoint, so the checkpoint
    /// must deactivate transactions (`__idbCleanup`).
    pub(crate) cleanup: bool,
}

/// The storage key a global's databases live under: its origin.
fn storage_key(base_url: Option<&str>) -> String {
    base_url
        .and_then(|u| url::Url::parse(u).ok())
        .map_or_else(|| "null".to_owned(), |u| u.origin().ascii_serialization())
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
        let (service, agent, key) = {
            let mut state = host.borrow_mut();
            let Some(owner) = state.agent.upgrade() else {
                return Err(cx.error("IndexedDB is unavailable in this global"));
            };
            let service = owner
                .borrow_mut()
                .idb
                .get_or_insert_with(IdbService::default)
                .clone();
            let agent = *state.idb.agent.get_or_insert_with(|| service.attach());
            state.idb.cleanup = true;
            (service, agent, storage_key(state.base_url.as_deref()))
        };
        // An empty command only asks for the checkpoint hook.
        if command.is_empty() {
            return Ok(cx.undefined());
        }
        let reply = service.call(agent, &key, &command);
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

#[cfg(test)]
#[path = "indexeddb/tests.rs"]
mod tests;
