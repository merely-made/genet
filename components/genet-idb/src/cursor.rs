/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Reading by position: "iterate a cursor", and the reads built on it
//! (`get`, `getKey`, `getAll`, `getAllKeys`, `getAllRecords`, `count`) for
//! object stores and indexes alike.
//!
//! A cursor is stateless here: its position is a key (and, over an index, a
//! primary key), and each step is one ordered seek from that position. Writes
//! between steps therefore show up or drop out exactly as the spec's
//! "records which ... are greater than position" wording requires.

use std::ops::Bound;

use crate::backend::Direction;
use crate::database::{Database, INDEX, RECORD, Transaction, join, prefix};
use crate::error::Error;
use crate::key::{Key, KeyBytes};
use crate::range::{KeyRange, successor};
use crate::schema::{IndexId, StoreId};
use crate::value::CloneRecord;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Store(StoreId),
    Index(IndexId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorDirection {
    Next,
    NextUnique,
    Prev,
    PrevUnique,
}

impl CursorDirection {
    fn forward(self) -> bool {
        matches!(self, CursorDirection::Next | CursorDirection::NextUnique)
    }
}

/// A record found by a step: its key in the source and its primary key
/// (the same bytes for an object store).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub key: KeyBytes,
    pub primary: KeyBytes,
}

/// Where a step starts and what it must pass: the cursor's position and
/// object-store position, and `continue(key)` / `continuePrimaryKey` targets.
#[derive(Clone, Debug, Default)]
pub struct Seek {
    pub position: Option<Found>,
    pub key: Option<KeyBytes>,
    pub primary_key: Option<KeyBytes>,
}

fn tighter_lower(a: Bound<Vec<u8>>, b: Bound<Vec<u8>>) -> Bound<Vec<u8>> {
    match (&a, &b) {
        (Bound::Unbounded, _) => b,
        (_, Bound::Unbounded) => a,
        (Bound::Included(x) | Bound::Excluded(x), Bound::Included(y) | Bound::Excluded(y)) => {
            if x > y || (x == y && matches!(a, Bound::Excluded(_))) {
                a
            } else {
                b
            }
        },
    }
}

fn tighter_upper(a: Bound<Vec<u8>>, b: Bound<Vec<u8>>) -> Bound<Vec<u8>> {
    match (&a, &b) {
        (Bound::Unbounded, _) => b,
        (_, Bound::Unbounded) => a,
        (Bound::Included(x) | Bound::Excluded(x), Bound::Included(y) | Bound::Excluded(y)) => {
            if x < y || (x == y && matches!(a, Bound::Excluded(_))) {
                a
            } else {
                b
            }
        },
    }
}

fn as_slices(bound: &Bound<Vec<u8>>) -> Bound<&[u8]> {
    bound.as_ref().map(Vec::as_slice)
}

/// Everything that starts with `bytes`, as an exclusive upper bound.
fn past(bytes: &[u8]) -> Bound<Vec<u8>> {
    successor(bytes).map_or(Bound::Unbounded, Bound::Excluded)
}

fn source_prefix(source: Source) -> (Vec<u8>, bool) {
    match source {
        Source::Store(id) => (prefix(RECORD, id), false),
        Source::Index(id) => (prefix(INDEX, id), true),
    }
}

fn split(entry: &[u8], prefix_len: usize, is_index: bool) -> Result<Found, Error> {
    let body = &entry[prefix_len..];
    if !is_index {
        return Ok(Found {
            key: KeyBytes(body.to_vec()),
            primary: KeyBytes(body.to_vec()),
        });
    }
    let (_, len) =
        Key::decode_prefix(body).map_err(|e| Error::Backend(format!("index entry: {e:?}")))?;
    Ok(Found {
        key: KeyBytes(body[..len].to_vec()),
        primary: KeyBytes(body[len..].to_vec()),
    })
}

/// One step of "iterate a cursor".
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn step(
    db: &Database,
    txn: &Transaction,
    source: Source,
    range: &KeyRange,
    direction: CursorDirection,
    seek: &Seek,
) -> Result<Option<Found>, Error> {
    let (pre, is_index) = source_prefix(source);
    let (mut low, mut high) = range.byte_bounds(&pre, is_index);
    let at = |parts: &[&[u8]]| join(&pre, parts);
    if direction.forward() {
        if let Some(key) = &seek.key {
            low = tighter_lower(
                low,
                Bound::Included(match &seek.primary_key {
                    Some(pk) => at(&[&key.0, &pk.0]),
                    None => at(&[&key.0]),
                }),
            );
        }
        if let Some(pos) = &seek.position {
            low = tighter_lower(
                low,
                match (direction, is_index) {
                    (CursorDirection::Next, true) => {
                        Bound::Excluded(at(&[&pos.key.0, &pos.primary.0]))
                    },
                    (_, true) => successor(&at(&[&pos.key.0]))
                        .map_or(Bound::Excluded(at(&[&pos.key.0])), Bound::Included),
                    (_, false) => Bound::Excluded(at(&[&pos.key.0])),
                },
            );
        }
    } else {
        if let Some(key) = &seek.key {
            high = tighter_upper(
                high,
                match (&seek.primary_key, is_index) {
                    (Some(pk), true) => Bound::Included(at(&[&key.0, &pk.0])),
                    (_, true) => past(&at(&[&key.0])),
                    (_, false) => Bound::Included(at(&[&key.0])),
                },
            );
        }
        if let Some(pos) = &seek.position {
            high = tighter_upper(
                high,
                match (direction, is_index) {
                    (CursorDirection::Prev, true) => {
                        Bound::Excluded(at(&[&pos.key.0, &pos.primary.0]))
                    },
                    _ => Bound::Excluded(at(&[&pos.key.0])),
                },
            );
        }
    }
    let dir = if direction.forward() {
        Direction::Forward
    } else {
        Direction::Reverse
    };
    let Some((entry, _)) =
        txn.overlay
            .seek(db.backend(), as_slices(&low), as_slices(&high), dir)?
    else {
        return Ok(None);
    };
    let found = split(&entry, pre.len(), is_index)?;
    if direction == CursorDirection::PrevUnique && is_index {
        // The first record (lowest primary key) with the found key.
        let start = Bound::Included(at(&[&found.key.0]));
        let first = txn.overlay.seek(
            db.backend(),
            as_slices(&start),
            as_slices(&high),
            Direction::Forward,
        )?;
        if let Some((entry, _)) = first {
            return split(&entry, pre.len(), is_index).map(Some);
        }
    }
    Ok(Some(found))
}

/// `count` steps from `seek` (the spec's `advance(count)` is `count` steps;
/// `continue` is one).
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn iterate(
    db: &Database,
    txn: &Transaction,
    source: Source,
    range: &KeyRange,
    direction: CursorDirection,
    mut seek: Seek,
    count: u32,
) -> Result<Option<Found>, Error> {
    let mut found = None;
    for _ in 0..count.max(1) {
        found = step(db, txn, source, range, direction, &seek)?;
        let Some(f) = &found else { return Ok(None) };
        seek = Seek {
            position: Some(f.clone()),
            key: None,
            primary_key: None,
        };
    }
    Ok(found)
}

/// The value of the record with this primary key in `store`.
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn value_of(
    db: &Database,
    txn: &Transaction,
    store: StoreId,
    primary: &KeyBytes,
) -> Result<Option<CloneRecord>, Error> {
    let bytes = txn
        .overlay
        .get(db.backend(), &join(&prefix(RECORD, store), &[&primary.0]))?;
    bytes
        .map(|b| {
            CloneRecord::from_bytes(&b).map_err(|e| Error::Backend(format!("stored value: {e:?}")))
        })
        .transpose()
}

/// Up to `count` records in direction order (`0` means all): the basis of
/// `getAll`, `getAllKeys`, `getAllRecords` and `count`.
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn collect(
    db: &Database,
    txn: &Transaction,
    source: Source,
    range: &KeyRange,
    direction: CursorDirection,
    count: u32,
) -> Result<Vec<Found>, Error> {
    let mut out = Vec::new();
    let mut seek = Seek::default();
    while count == 0 || out.len() < count as usize {
        let Some(found) = step(db, txn, source, range, direction, &seek)? else {
            break;
        };
        seek = Seek {
            position: Some(found.clone()),
            key: None,
            primary_key: None,
        };
        out.push(found);
    }
    Ok(out)
}

/// The store an index or store source reads values from.
///
/// # Errors
///
/// The [`Error`] the binding raises as a DOMException.
pub fn store_of(db: &Database, txn: &Transaction, source: Source) -> Result<StoreId, Error> {
    match source {
        Source::Store(id) => Ok(id),
        Source::Index(id) => Ok(db.schema_for(txn).index(id)?.store),
    }
}

#[cfg(test)]
#[path = "cursor_tests.rs"]
mod tests;
