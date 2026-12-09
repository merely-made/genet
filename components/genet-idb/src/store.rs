/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Object store writes: "store a record into an object store", "delete
//! records from an object store", "clear an object store", and the key
//! generator. Each operation checks everything before it writes, so a failed
//! operation leaves the transaction as it was ("revert all changes made by
//! operation").

use std::ops::Bound;

use crate::backend::Direction;
use crate::database::{Database, GENERATOR, INDEX, RECORD, Transaction, join, prefix};
use crate::error::Error;
use crate::key::{Key, KeyBytes};
use crate::keypath::{Extracted, KeyPath, can_inject, extract, index_keys, inject};
use crate::range::KeyRange;
use crate::schema::{IndexId, IndexMeta, StoreId};
use crate::value::CloneRecord;

/// The largest key a generator produces: 2^53.
pub const GENERATOR_MAX: u64 = 1 << 53;

/// A put or add that passed its synchronous checks.
#[derive(Clone, Debug)]
pub struct PreparedPut {
    pub record: CloneRecord,
    /// The explicit or in-line key; `None` when the generator supplies one.
    pub key: Option<Key>,
}

/// The synchronous half of `put` and `add`: the checks that throw
/// `DataError` before a request exists. `key` is the explicit key argument,
/// already converted.
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn prepare_put(
    db: &Database,
    txn: &Transaction,
    store: StoreId,
    record: CloneRecord,
    key: Option<Key>,
) -> Result<PreparedPut, Error> {
    let meta = db.schema_for(txn).store(store)?;
    match &meta.key_path {
        Some(_) if key.is_some() => Err(Error::Data),
        None if key.is_none() && !meta.auto_increment => Err(Error::Data),
        None => Ok(PreparedPut { record, key }),
        Some(path) => match extract(&record, path) {
            Extracted::Key(k) => Ok(PreparedPut {
                record,
                key: Some(k),
            }),
            Extracted::Invalid => Err(Error::Data),
            Extracted::Failure if !meta.auto_increment => Err(Error::Data),
            Extracted::Failure => match path {
                KeyPath::String(p) if can_inject(&record, p) => {
                    Ok(PreparedPut { record, key: None })
                },
                _ => Err(Error::Data),
            },
        },
    }
}

fn generator_current(db: &Database, txn: &Transaction, store: StoreId) -> Result<u64, Error> {
    Ok(
        match txn.overlay.get(db.backend(), &prefix(GENERATOR, store))? {
            Some(bytes) => u64::from_be_bytes(
                bytes
                    .try_into()
                    .map_err(|_| Error::Backend("generator".into()))?,
            ),
            None => 1,
        },
    )
}

fn decode_value(bytes: &[u8]) -> Result<CloneRecord, Error> {
    CloneRecord::from_bytes(bytes).map_err(|e| Error::Backend(format!("stored value: {e:?}")))
}

/// Whether a unique index already holds `index_key` for a record other than
/// `primary`.
fn unique_taken(
    db: &Database,
    txn: &Transaction,
    index: IndexId,
    index_key: &KeyBytes,
    primary: &[u8],
) -> Result<bool, Error> {
    let start = join(&prefix(INDEX, index), &[&index_key.0]);
    let end = crate::range::successor(&start);
    let high = end.as_deref().map_or(Bound::Unbounded, Bound::Excluded);
    let mut low = Bound::Included(start.clone());
    loop {
        let found = txn.overlay.seek(
            db.backend(),
            low.as_ref().map(Vec::as_slice),
            high,
            Direction::Forward,
        )?;
        let Some((key, _)) = found else {
            return Ok(false);
        };
        if &key[start.len()..] != primary {
            return Ok(true);
        }
        low = Bound::Excluded(key);
    }
}

pub(crate) fn add_index_entries(
    db: &Database,
    txn: &mut Transaction,
    index: IndexId,
    meta: &IndexMeta,
    record: &CloneRecord,
    primary: &[u8],
) -> Result<(), Error> {
    let keys = index_keys(record, &meta.key_path, meta.multi_entry);
    for key in &keys {
        if meta.unique && unique_taken(db, txn, index, &key.encode(), primary)? {
            return Err(Error::Constraint);
        }
    }
    for key in keys {
        txn.overlay.put(
            join(&prefix(INDEX, index), &[&key.encode().0, primary]),
            Vec::new(),
        );
    }
    Ok(())
}

fn remove_index_entries(
    db: &Database,
    txn: &mut Transaction,
    store: StoreId,
    record: &CloneRecord,
    primary: &[u8],
) -> Result<(), Error> {
    let indexes: Vec<(IndexId, IndexMeta)> = db
        .schema_for(txn)
        .indexes_of(store)
        .map(|(id, m)| (id, m.clone()))
        .collect();
    for (index, meta) in indexes {
        for key in index_keys(record, &meta.key_path, meta.multi_entry) {
            txn.overlay
                .delete(join(&prefix(INDEX, index), &[&key.encode().0, primary]));
        }
    }
    Ok(())
}

/// "Store a record into an object store". Returns the record's key.
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn store_record(
    db: &Database,
    txn: &mut Transaction,
    store: StoreId,
    put: PreparedPut,
    no_overwrite: bool,
) -> Result<Key, Error> {
    if txn.mode == crate::database::Mode::ReadOnly {
        return Err(Error::ReadOnly);
    }
    let meta = db.schema_for(txn).store(store)?.clone();
    let PreparedPut { mut record, key } = put;
    let mut generator = None;
    let key = match key {
        None => {
            let current = generator_current(db, txn, store)?;
            if current > GENERATOR_MAX {
                return Err(Error::Constraint);
            }
            if let Some(KeyPath::String(path)) = &meta.key_path
                && !inject(&mut record, path, current as f64)
            {
                return Err(Error::Data);
            }
            generator = Some(current + 1);
            Key::Number(current as f64)
        },
        Some(key) => {
            if meta.auto_increment
                && let Key::Number(n) = key
            {
                let value = n.min(GENERATOR_MAX as f64).floor();
                let current = generator_current(db, txn, store)?;
                if value >= current as f64 {
                    generator = Some(value as u64 + 1);
                }
            }
            key
        },
    };
    let primary = key.encode();
    let record_key = join(&prefix(RECORD, store), &[&primary.0]);
    let existing = txn.overlay.get(db.backend(), &record_key)?;
    if no_overwrite && existing.is_some() {
        return Err(Error::Constraint);
    }
    // Unique checks before any write. Index entries of the record this one
    // replaces are mapped to the same primary key, so they do not collide.
    let indexes: Vec<(IndexId, IndexMeta)> = db
        .schema_for(txn)
        .indexes_of(store)
        .map(|(id, m)| (id, m.clone()))
        .collect();
    for (index, index_meta) in indexes.iter().filter(|(_, m)| m.unique) {
        for index_key in index_keys(&record, &index_meta.key_path, index_meta.multi_entry) {
            if unique_taken(db, txn, *index, &index_key.encode(), &primary.0)? {
                return Err(Error::Constraint);
            }
        }
    }
    if let Some(old) = existing {
        remove_index_entries(db, txn, store, &decode_value(&old)?, &primary.0)?;
    }
    for (index, index_meta) in &indexes {
        add_index_entries(db, txn, *index, index_meta, &record, &primary.0)?;
    }
    let bytes = record
        .to_bytes()
        .map_err(|e| Error::Backend(e.to_string()))?;
    txn.overlay.put(record_key, bytes);
    if let Some(next) = generator {
        txn.overlay
            .put(prefix(GENERATOR, store), next.to_be_bytes().to_vec());
    }
    Ok(key)
}

/// "Delete records from an object store".
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn delete_records(
    db: &Database,
    txn: &mut Transaction,
    store: StoreId,
    range: &KeyRange,
) -> Result<(), Error> {
    if txn.mode == crate::database::Mode::ReadOnly {
        return Err(Error::ReadOnly);
    }
    let records = prefix(RECORD, store);
    let (mut low, high) = range.byte_bounds(&records, false);
    loop {
        let found = txn.overlay.seek(
            db.backend(),
            low.as_ref().map(Vec::as_slice),
            high.as_ref().map(Vec::as_slice),
            Direction::Forward,
        )?;
        let Some((key, bytes)) = found else {
            return Ok(());
        };
        remove_index_entries(
            db,
            txn,
            store,
            &decode_value(&bytes)?,
            &key[records.len()..],
        )?;
        txn.overlay.delete(key.clone());
        low = Bound::Excluded(key);
    }
}

/// "Clear an object store": its records and every entry of its indexes.
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn clear(db: &Database, txn: &mut Transaction, store: StoreId) -> Result<(), Error> {
    if txn.mode == crate::database::Mode::ReadOnly {
        return Err(Error::ReadOnly);
    }
    let indexes: Vec<IndexId> = db
        .schema_for(txn)
        .indexes_of(store)
        .map(|(id, _)| id)
        .collect();
    db.delete_prefix(txn, &prefix(RECORD, store))?;
    for index in indexes {
        db.delete_prefix(txn, &prefix(INDEX, index))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "store_tests.rs"]
pub(crate) mod tests;
