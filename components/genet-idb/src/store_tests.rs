/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;
use crate::backend::MemoryBackend;
use crate::cursor::{CursorDirection, Source, collect, value_of};
use crate::database::Mode;

pub(crate) fn u(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// A record `{ id: <id>, tag: "<tag>" }`, or `{ tag }` when `id` is `None`.
pub(crate) fn rec(id: Option<f64>, tag: &str) -> CloneRecord {
    let id = id
        .map(|n| format!(r#"["id",["d",{n}]],"#))
        .unwrap_or_default();
    CloneRecord::from_units(&u(&format!(
        r#"{{"r":["r",0],"h":[{{"t":"O","p":[{id}["tag",["s","{tag}"]]]}}]}}"#
    )))
    .unwrap()
}

pub(crate) fn fresh() -> Database {
    Database::open(u("db"), Box::new(MemoryBackend::new())).unwrap()
}

fn put(
    db: &Database,
    txn: &mut Transaction,
    store: StoreId,
    value: CloneRecord,
    key: Option<Key>,
    add: bool,
) -> Result<Key, Error> {
    let prepared = prepare_put(db, txn, store, value, key)?;
    store_record(db, txn, store, prepared, add)
}

#[test]
fn key_generator_and_inline_keys() {
    let mut db = fresh();
    let mut up = db.begin_upgrade(1);
    let store = db
        .create_store(&mut up, u("s"), Some(KeyPath::String(u("id"))), true)
        .unwrap();
    assert_eq!(
        put(&db, &mut up, store, rec(None, "a"), None, true),
        Ok(Key::Number(1.0))
    );
    assert_eq!(
        put(&db, &mut up, store, rec(Some(10.5), "b"), None, true),
        Ok(Key::Number(10.5))
    );
    assert_eq!(
        put(&db, &mut up, store, rec(None, "c"), None, true),
        Ok(Key::Number(11.0))
    );
    // The generated key was injected into the stored value.
    let stored = value_of(&db, &up, store, &Key::Number(11.0).encode())
        .unwrap()
        .unwrap();
    assert_eq!(
        crate::keypath::extract(&stored, &KeyPath::String(u("id"))),
        crate::keypath::Extracted::Key(Key::Number(11.0))
    );
    // Inline store with an explicit key, and a duplicate add.
    assert_eq!(
        prepare_put(&db, &up, store, rec(None, "d"), Some(Key::Number(1.0))).err(),
        Some(Error::Data)
    );
    assert_eq!(
        put(&db, &mut up, store, rec(Some(1.0), "e"), None, true),
        Err(Error::Constraint)
    );
    assert_eq!(
        put(&db, &mut up, store, rec(Some(1.0), "e"), None, false),
        Ok(Key::Number(1.0))
    );
    db.commit(up).unwrap();
    assert_eq!(db.version(), 1);

    let mut rw = db.begin(Mode::ReadWrite, vec![store]);
    assert_eq!(
        put(
            &db,
            &mut rw,
            store,
            rec(Some(2f64.powi(53)), "max"),
            None,
            false
        ),
        Ok(Key::Number(2f64.powi(53)))
    );
    assert_eq!(
        put(&db, &mut rw, store, rec(None, "over"), None, false),
        Err(Error::Constraint)
    );
}

#[test]
fn out_of_line_store_needs_a_key() {
    let db = fresh();
    let mut up = db.begin_upgrade(1);
    let store = db.create_store(&mut up, u("s"), None, false).unwrap();
    assert_eq!(
        prepare_put(&db, &up, store, rec(None, "a"), None).err(),
        Some(Error::Data)
    );
    assert!(
        put(
            &db,
            &mut up,
            store,
            rec(None, "a"),
            Some(Key::String(u("k"))),
            true
        )
        .is_ok()
    );
}

#[test]
fn unique_index_rejects_without_writing() {
    let db = fresh();
    let mut up = db.begin_upgrade(1);
    let store = db
        .create_store(&mut up, u("s"), Some(KeyPath::String(u("id"))), false)
        .unwrap();
    let index = db
        .create_index(
            &mut up,
            store,
            u("by_tag"),
            KeyPath::String(u("tag")),
            true,
            false,
        )
        .unwrap();
    put(&db, &mut up, store, rec(Some(1.0), "x"), None, true).unwrap();
    assert_eq!(
        put(&db, &mut up, store, rec(Some(2.0), "x"), None, true),
        Err(Error::Constraint)
    );
    assert!(
        value_of(&db, &up, store, &Key::Number(2.0).encode())
            .unwrap()
            .is_none()
    );
    // Replacing the record that owns the key is not a collision.
    put(&db, &mut up, store, rec(Some(1.0), "x"), None, false).unwrap();
    put(&db, &mut up, store, rec(Some(1.0), "y"), None, false).unwrap();
    let entries = collect(
        &db,
        &up,
        Source::Index(index),
        &KeyRange::unbounded(),
        CursorDirection::Next,
        0,
    )
    .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].key, Key::String(u("y")).encode());
}

#[test]
fn populating_a_unique_index_over_duplicates_fails() {
    let db = fresh();
    let mut up = db.begin_upgrade(1);
    let store = db
        .create_store(&mut up, u("s"), Some(KeyPath::String(u("id"))), false)
        .unwrap();
    put(&db, &mut up, store, rec(Some(1.0), "x"), None, true).unwrap();
    put(&db, &mut up, store, rec(Some(2.0), "x"), None, true).unwrap();
    let index = db
        .create_index(
            &mut up,
            store,
            u("i"),
            KeyPath::String(u("tag")),
            true,
            false,
        )
        .unwrap();
    assert_eq!(db.populate_index(&mut up, index), Err(Error::Constraint));
    let loose = db
        .create_index(
            &mut up,
            store,
            u("j"),
            KeyPath::String(u("tag")),
            false,
            false,
        )
        .unwrap();
    db.populate_index(&mut up, loose).unwrap();
    assert_eq!(
        collect(
            &db,
            &up,
            Source::Index(loose),
            &KeyRange::unbounded(),
            CursorDirection::Next,
            0
        )
        .unwrap()
        .len(),
        2
    );
}

#[test]
fn delete_and_clear_remove_index_entries_and_abort_discards() {
    let mut db = fresh();
    let mut up = db.begin_upgrade(1);
    let store = db
        .create_store(&mut up, u("s"), Some(KeyPath::String(u("id"))), false)
        .unwrap();
    let index = db
        .create_index(
            &mut up,
            store,
            u("i"),
            KeyPath::String(u("tag")),
            false,
            false,
        )
        .unwrap();
    for n in 1..=4 {
        put(
            &db,
            &mut up,
            store,
            rec(Some(f64::from(n)), "t"),
            None,
            true,
        )
        .unwrap();
    }
    db.commit(up).unwrap();

    let mut rw = db.begin(Mode::ReadWrite, vec![store]);
    let two_three = KeyRange::new(
        Some(crate::range::Edge {
            key: Key::Number(2.0).encode(),
            open: false,
        }),
        Some(crate::range::Edge {
            key: Key::Number(3.0).encode(),
            open: false,
        }),
    )
    .unwrap();
    delete_records(&db, &mut rw, store, &two_three).unwrap();
    let all = KeyRange::unbounded();
    assert_eq!(
        collect(
            &db,
            &rw,
            Source::Store(store),
            &all,
            CursorDirection::Next,
            0
        )
        .unwrap()
        .len(),
        2
    );
    assert_eq!(
        collect(
            &db,
            &rw,
            Source::Index(index),
            &all,
            CursorDirection::Next,
            0
        )
        .unwrap()
        .len(),
        2
    );
    clear(&db, &mut rw, store).unwrap();
    assert!(
        collect(
            &db,
            &rw,
            Source::Index(index),
            &all,
            CursorDirection::Next,
            0
        )
        .unwrap()
        .is_empty()
    );
    drop(rw);

    // Abort is dropping the transaction: the committed state is untouched.
    let ro = db.begin(Mode::ReadOnly, vec![store]);
    assert_eq!(
        collect(
            &db,
            &ro,
            Source::Store(store),
            &all,
            CursorDirection::Next,
            0
        )
        .unwrap()
        .len(),
        4
    );
    let mut ro = ro;
    assert_eq!(clear(&db, &mut ro, store), Err(Error::ReadOnly));
}

#[test]
fn upgrade_abort_restores_schema_and_commit_persists_it() {
    let mut db = fresh();
    let mut up = db.begin_upgrade(1);
    let store = db.create_store(&mut up, u("s"), None, true).unwrap();
    put(&db, &mut up, store, rec(None, "a"), None, true).unwrap();
    db.commit(up).unwrap();

    let mut up = db.begin_upgrade(2);
    db.rename_store(&mut up, store, u("renamed")).unwrap();
    db.delete_store(&mut up, store).unwrap();
    assert!(db.schema_for(&up).stores.is_empty());
    drop(up);
    assert_eq!(db.version(), 1);
    assert_eq!(db.schema().store_names(), vec![u("s")]);

    // Delete then recreate: a new id, no old records, a fresh generator.
    let mut up = db.begin_upgrade(2);
    db.delete_store(&mut up, store).unwrap();
    let again = db.create_store(&mut up, u("s"), None, true).unwrap();
    assert_ne!(again, store);
    assert_eq!(
        put(&db, &mut up, again, rec(None, "b"), None, true),
        Ok(Key::Number(1.0))
    );
    db.commit(up).unwrap();
    assert_eq!(db.version(), 2);
}
