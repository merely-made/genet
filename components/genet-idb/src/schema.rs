/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! A database's schema: its version, object stores and indexes.
//!
//! Stores and indexes are named by ids that are never reused within a
//! database, so a handle held across a rename, a deletion or an aborted
//! upgrade can never name a successor. Names are DOMStrings, kept as UTF-16.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::keypath::KeyPath;

pub type StoreId = u64;
pub type IndexId = u64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreMeta {
    pub name: Vec<u16>,
    pub key_path: Option<KeyPath>,
    pub auto_increment: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexMeta {
    pub store: StoreId,
    pub name: Vec<u16>,
    pub key_path: KeyPath,
    pub unique: bool,
    pub multi_entry: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schema {
    pub version: u64,
    /// The next id for a store or an index; both draw from it.
    pub next_id: u64,
    pub stores: BTreeMap<StoreId, StoreMeta>,
    pub indexes: BTreeMap<IndexId, IndexMeta>,
}

impl Schema {
    pub fn store_named(&self, name: &[u16]) -> Option<StoreId> {
        self.stores
            .iter()
            .find(|(_, s)| s.name == name)
            .map(|(&id, _)| id)
    }

    pub fn index_named(&self, store: StoreId, name: &[u16]) -> Option<IndexId> {
        self.indexes
            .iter()
            .find(|(_, i)| i.store == store && i.name == name)
            .map(|(&id, _)| id)
    }

    /// # Errors
    ///
    /// The [`Error`] the binding raises as a DOMException.
    pub fn store(&self, id: StoreId) -> Result<&StoreMeta, Error> {
        self.stores.get(&id).ok_or(Error::InvalidState)
    }

    /// # Errors
    ///
    /// The [`Error`] the binding raises as a DOMException.
    pub fn index(&self, id: IndexId) -> Result<&IndexMeta, Error> {
        self.indexes.get(&id).ok_or(Error::InvalidState)
    }

    /// The store's indexes in id order.
    pub fn indexes_of(&self, store: StoreId) -> impl Iterator<Item = (IndexId, &IndexMeta)> {
        self.indexes
            .iter()
            .filter(move |(_, i)| i.store == store)
            .map(|(&id, i)| (id, i))
    }

    /// Store names sorted by code unit, as `objectStoreNames` lists them.
    pub fn store_names(&self) -> Vec<Vec<u16>> {
        let mut names: Vec<Vec<u16>> = self.stores.values().map(|s| s.name.clone()).collect();
        names.sort();
        names
    }

    pub fn index_names(&self, store: StoreId) -> Vec<Vec<u16>> {
        let mut names: Vec<Vec<u16>> = self
            .indexes_of(store)
            .map(|(_, i)| i.name.clone())
            .collect();
        names.sort();
        names
    }

    fn next(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// `createObjectStore`'s schema checks, in the spec's order after the
    /// transaction checks: the key path's validity, then the name, then an
    /// auto-incrementing store with an empty or sequence key path.
    ///
    /// # Errors
    ///
    /// The [`Error`] the binding raises as a DOMException.
    pub fn create_store(
        &mut self,
        name: Vec<u16>,
        key_path: Option<KeyPath>,
        auto_increment: bool,
    ) -> Result<StoreId, Error> {
        if key_path.as_ref().is_some_and(|path| !path.is_valid()) {
            return Err(Error::Syntax);
        }
        if self.store_named(&name).is_some() {
            return Err(Error::Constraint);
        }
        if auto_increment && key_path.as_ref().is_some_and(is_empty_or_sequence) {
            return Err(Error::InvalidAccess);
        }
        let id = self.next();
        self.stores.insert(
            id,
            StoreMeta {
                name,
                key_path,
                auto_increment,
            },
        );
        Ok(id)
    }

    /// # Errors
    ///
    /// The [`Error`] the binding raises as a DOMException.
    pub fn delete_store(&mut self, id: StoreId) -> Result<StoreMeta, Error> {
        let meta = self.stores.remove(&id).ok_or(Error::NotFound)?;
        self.indexes.retain(|_, index| index.store != id);
        Ok(meta)
    }

    /// # Errors
    ///
    /// The [`Error`] the binding raises as a DOMException.
    pub fn rename_store(&mut self, id: StoreId, name: Vec<u16>) -> Result<(), Error> {
        if self.store(id)?.name == name {
            return Ok(());
        }
        if self.store_named(&name).is_some() {
            return Err(Error::Constraint);
        }
        self.stores.get_mut(&id).ok_or(Error::InvalidState)?.name = name;
        Ok(())
    }

    /// `createIndex`'s schema checks: name taken, key path validity, then a
    /// multiEntry index over a sequence key path.
    ///
    /// # Errors
    ///
    /// The [`Error`] the binding raises as a DOMException.
    pub fn create_index(
        &mut self,
        store: StoreId,
        name: Vec<u16>,
        key_path: KeyPath,
        unique: bool,
        multi_entry: bool,
    ) -> Result<IndexId, Error> {
        self.store(store)?;
        if self.index_named(store, &name).is_some() {
            return Err(Error::Constraint);
        }
        if !key_path.is_valid() {
            return Err(Error::Syntax);
        }
        if multi_entry && matches!(key_path, KeyPath::Sequence(_)) {
            return Err(Error::InvalidAccess);
        }
        let id = self.next();
        self.indexes.insert(
            id,
            IndexMeta {
                store,
                name,
                key_path,
                unique,
                multi_entry,
            },
        );
        Ok(id)
    }

    /// # Errors
    ///
    /// The [`Error`] the binding raises as a DOMException.
    pub fn delete_index(&mut self, id: IndexId) -> Result<IndexMeta, Error> {
        self.indexes.remove(&id).ok_or(Error::NotFound)
    }

    /// # Errors
    ///
    /// The [`Error`] the binding raises as a DOMException.
    pub fn rename_index(&mut self, id: IndexId, name: Vec<u16>) -> Result<(), Error> {
        let store = self.index(id)?.store;
        if self.index(id)?.name == name {
            return Ok(());
        }
        if self.index_named(store, &name).is_some() {
            return Err(Error::Constraint);
        }
        self.indexes.get_mut(&id).ok_or(Error::InvalidState)?.name = name;
        Ok(())
    }
}

fn is_empty_or_sequence(path: &KeyPath) -> bool {
    match path {
        KeyPath::String(p) => p.is_empty(),
        KeyPath::Sequence(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn create_checks_and_ids_never_reuse() {
        let mut schema = Schema::default();
        let a = schema.create_store(u("a"), None, false).unwrap();
        assert_eq!(
            schema.create_store(u("a"), None, false),
            Err(Error::Constraint)
        );
        assert_eq!(
            schema.create_store(u("b"), Some(KeyPath::String(u("1x"))), false),
            Err(Error::Syntax)
        );
        assert_eq!(
            schema.create_store(u("b"), Some(KeyPath::String(vec![])), true),
            Err(Error::InvalidAccess)
        );
        assert_eq!(
            schema.create_store(u("b"), Some(KeyPath::Sequence(vec![u("x")])), true),
            Err(Error::InvalidAccess)
        );
        let index = schema
            .create_index(a, u("i"), KeyPath::String(u("x")), false, false)
            .unwrap();
        assert_eq!(
            schema.create_index(a, u("j"), KeyPath::Sequence(vec![u("x")]), false, true),
            Err(Error::InvalidAccess)
        );
        schema.delete_store(a).unwrap();
        assert!(schema.indexes.is_empty());
        let again = schema.create_store(u("a"), None, false).unwrap();
        assert!(again > index);
    }

    #[test]
    fn renames() {
        let mut schema = Schema::default();
        let a = schema.create_store(u("a"), None, false).unwrap();
        schema.create_store(u("b"), None, false).unwrap();
        assert_eq!(schema.rename_store(a, u("b")), Err(Error::Constraint));
        schema.rename_store(a, u("a")).unwrap();
        schema.rename_store(a, u("c")).unwrap();
        assert_eq!(schema.store_names(), vec![u("b"), u("c")]);
    }
}
