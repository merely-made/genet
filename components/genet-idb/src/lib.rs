/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Genet's IndexedDB engine. No script engine, no DOM: the binding in
//! `genet-runtime` converts JS values to [`key::Key`]s and clone records and
//! forwards operations here. See `design_docs/2026-12-08_indexeddb_plan.md`.

pub mod backend;
pub mod cursor;
pub mod database;
pub mod error;
pub mod json;
pub mod key;
pub mod keypath;
mod ops;
pub mod range;
#[cfg(feature = "redb")]
pub mod redb_store;
pub mod schedule;
pub mod schema;
pub mod service;
pub mod store;
pub mod value;
mod wire;

pub use database::{Database, Mode, Transaction};
pub use error::Error;
pub use key::{Key, KeyBytes};
pub use range::KeyRange;
pub use service::{IdbService, MemoryProvider, Provider, TRANSIENT_MARK, Wake};
