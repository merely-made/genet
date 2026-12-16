/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;
use crate::database::Mode;
use crate::keypath::KeyPath;
use crate::store::tests::{fresh, rec, u};
use crate::store::{prepare_put, store_record};

fn n(v: f64) -> KeyBytes {
    Key::Number(v).encode()
}

fn t(text: &str) -> KeyBytes {
    Key::String(u(text)).encode()
}

/// Store `s` (key path `id`) with index `i` on `tag`:
/// 1:a 2:b 3:b 4:b 5:c
fn fixture() -> (Database, StoreId, IndexId) {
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
    for (id, tag) in [(1.0, "a"), (2.0, "b"), (3.0, "b"), (4.0, "b"), (5.0, "c")] {
        let prepared = prepare_put(&db, &up, store, rec(Some(id), tag), None).unwrap();
        store_record(&db, &mut up, store, prepared, true).unwrap();
    }
    db.commit(up).unwrap();
    (db, store, index)
}

fn walk(
    db: &Database,
    txn: &Transaction,
    source: Source,
    direction: CursorDirection,
) -> Vec<(KeyBytes, KeyBytes)> {
    collect(db, txn, source, &KeyRange::unbounded(), direction, 0)
        .unwrap()
        .into_iter()
        .map(|f| (f.key, f.primary))
        .collect()
}

#[test]
fn directions_over_an_index() {
    let (db, store, index) = fixture();
    let txn = db.begin(Mode::ReadOnly, vec![store]);
    let src = Source::Index(index);
    let next: Vec<_> = walk(&db, &txn, src, CursorDirection::Next)
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    assert_eq!(next, vec![n(1.0), n(2.0), n(3.0), n(4.0), n(5.0)]);
    let prev: Vec<_> = walk(&db, &txn, src, CursorDirection::Prev)
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    assert_eq!(prev, vec![n(5.0), n(4.0), n(3.0), n(2.0), n(1.0)]);
    let unique = walk(&db, &txn, src, CursorDirection::NextUnique);
    assert_eq!(
        unique,
        vec![(t("a"), n(1.0)), (t("b"), n(2.0)), (t("c"), n(5.0))]
    );
    // prevunique visits each key once, at its lowest primary key.
    let prev_unique = walk(&db, &txn, src, CursorDirection::PrevUnique);
    assert_eq!(
        prev_unique,
        vec![(t("c"), n(5.0)), (t("b"), n(2.0)), (t("a"), n(1.0))]
    );
}

#[test]
fn continue_targets_and_advance() {
    let (db, store, index) = fixture();
    let txn = db.begin(Mode::ReadOnly, vec![store]);
    let src = Source::Index(index);
    let all = KeyRange::unbounded();
    let at = |key, primary| Some(Found { key, primary });
    // continue('b') from a:1 lands on b:2.
    let seek = Seek {
        position: at(t("a"), n(1.0)),
        key: Some(t("b")),
        primary_key: None,
    };
    assert_eq!(
        step(&db, &txn, src, &all, CursorDirection::Next, &seek).unwrap(),
        at(t("b"), n(2.0))
    );
    // continuePrimaryKey('b', 3) lands on b:3.
    let seek = Seek {
        position: at(t("a"), n(1.0)),
        key: Some(t("b")),
        primary_key: Some(n(3.0)),
    };
    assert_eq!(
        step(&db, &txn, src, &all, CursorDirection::Next, &seek).unwrap(),
        at(t("b"), n(3.0))
    );
    // prev with continuePrimaryKey('b', 3) from c:5 lands on b:3.
    let seek = Seek {
        position: at(t("c"), n(5.0)),
        key: Some(t("b")),
        primary_key: Some(n(3.0)),
    };
    assert_eq!(
        step(&db, &txn, src, &all, CursorDirection::Prev, &seek).unwrap(),
        at(t("b"), n(3.0))
    );
    // advance(3) from the start of the store.
    let seek = Seek {
        position: at(n(1.0), n(1.0)),
        key: None,
        primary_key: None,
    };
    assert_eq!(
        iterate(
            &db,
            &txn,
            Source::Store(store),
            &all,
            CursorDirection::Next,
            seek,
            3
        )
        .unwrap(),
        at(n(4.0), n(4.0))
    );
    let seek = Seek {
        position: at(n(4.0), n(4.0)),
        key: None,
        primary_key: None,
    };
    assert_eq!(
        iterate(
            &db,
            &txn,
            Source::Store(store),
            &all,
            CursorDirection::Next,
            seek,
            3
        )
        .unwrap(),
        None
    );
}

#[test]
fn ranges_and_counts() {
    let (db, store, index) = fixture();
    let txn = db.begin(Mode::ReadOnly, vec![store]);
    let only_b = KeyRange::only(t("b"));
    assert_eq!(
        collect(
            &db,
            &txn,
            Source::Index(index),
            &only_b,
            CursorDirection::Next,
            0
        )
        .unwrap()
        .len(),
        3
    );
    assert_eq!(
        collect(
            &db,
            &txn,
            Source::Index(index),
            &only_b,
            CursorDirection::Next,
            2
        )
        .unwrap()
        .len(),
        2
    );
    let open = KeyRange::new(
        Some(crate::range::Edge {
            key: t("a"),
            open: true,
        }),
        Some(crate::range::Edge {
            key: t("c"),
            open: true,
        }),
    )
    .unwrap();
    assert_eq!(
        collect(
            &db,
            &txn,
            Source::Index(index),
            &open,
            CursorDirection::Prev,
            0
        )
        .unwrap()
        .len(),
        3
    );
    let store_tail = KeyRange::new(
        Some(crate::range::Edge {
            key: n(4.0),
            open: false,
        }),
        None,
    )
    .unwrap();
    assert_eq!(
        collect(
            &db,
            &txn,
            Source::Store(store),
            &store_tail,
            CursorDirection::Next,
            0
        )
        .unwrap()
        .len(),
        2
    );
}

#[test]
fn writes_between_steps_are_seen() {
    let (db, store, index) = fixture();
    let mut txn = db.begin(Mode::ReadWrite, vec![store]);
    let all = KeyRange::unbounded();
    let first = step(
        &db,
        &txn,
        Source::Index(index),
        &all,
        CursorDirection::Next,
        &Seek::default(),
    )
    .unwrap()
    .unwrap();
    // Insert a record that sorts right after the cursor, and delete the next one.
    let prepared = prepare_put(&db, &txn, store, rec(Some(0.5), "a"), None).unwrap();
    store_record(&db, &mut txn, store, prepared, true).unwrap();
    crate::store::delete_records(&db, &mut txn, store, &KeyRange::only(n(2.0))).unwrap();
    let seek = Seek {
        position: Some(first),
        key: None,
        primary_key: None,
    };
    let second = step(
        &db,
        &txn,
        Source::Index(index),
        &all,
        CursorDirection::Next,
        &seek,
    )
    .unwrap()
    .unwrap();
    assert_eq!((second.key, second.primary), (t("b"), n(3.0)));
    let seek = Seek::default();
    let head = step(
        &db,
        &txn,
        Source::Index(index),
        &all,
        CursorDirection::Next,
        &seek,
    )
    .unwrap()
    .unwrap();
    assert_eq!(head.primary, n(0.5));
    assert_eq!(store_of(&db, &txn, Source::Index(index)).unwrap(), store);
}
