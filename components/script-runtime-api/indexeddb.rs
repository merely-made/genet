/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! IndexedDB's script binding. The database itself is `genet-idb`; this
//! module installs the WebIDL surface (JS bootstraps under `indexeddb/`) and
//! the natives that forward to the engine. Keys cross as their `genet-idb`
//! encoding, one code unit per byte. See
//! `design_docs/2026-12-08_indexeddb_plan.md`.

use script_engine_api::ScriptEngine;

const BOOTSTRAPS: [&str; 2] = [
    include_str!("indexeddb/keys.js"),
    include_str!("indexeddb/factory.js"),
];

pub(crate) fn install_indexeddb_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    for source in BOOTSTRAPS {
        engine.eval(source)?;
    }
    engine.eval("delete globalThis.__idbPrivate")?;
    Ok(())
}

#[cfg(test)]
#[path = "indexeddb/tests.rs"]
mod tests;
