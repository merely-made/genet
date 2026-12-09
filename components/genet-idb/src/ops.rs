/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Commands that run inside a transaction: schema changes during an upgrade,
//! and the request operations of object stores, indexes and cursors.

use crate::cursor::{self, CursorDirection, Found, Seek, Source};
use crate::error::Error;
use crate::json::Json;
use crate::key::{Key, KeyBytes};
use crate::schedule::{Schedule, TxnId};
use crate::store;
use crate::wire::{Args, key, number, object};

fn source(a: &Args) -> Result<Source, Error> {
    Ok(match a.opt_id("index")? {
        Some(index) => Source::Index(index),
        None => Source::Store(a.id("store")?),
    })
}

fn direction(a: &Args) -> Result<CursorDirection, Error> {
    let Some(Json::String(u)) = a.get("dir") else {
        return Ok(CursorDirection::Next);
    };
    Ok(match String::from_utf16_lossy(u).as_str() {
        "next" => CursorDirection::Next,
        "nextunique" => CursorDirection::NextUnique,
        "prev" => CursorDirection::Prev,
        "prevunique" => CursorDirection::PrevUnique,
        _ => return Err(Error::Backend("malformed command field `dir`".into())),
    })
}

fn decoded(bytes: Option<KeyBytes>) -> Result<Option<Key>, Error> {
    bytes
        .map(|k| k.decode().map_err(|_| Error::Data))
        .transpose()
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn count(a: &Args) -> Result<u32, Error> {
    Ok(a.opt_id("count")?.unwrap_or(0).min(u64::from(u32::MAX)) as u32)
}

fn found(
    db: &crate::Database,
    txn: &crate::Transaction,
    src: Source,
    f: &Found,
    with_value: bool,
) -> Result<Json, Error> {
    let mut members = vec![("key", key(&f.key)), ("primary", key(&f.primary))];
    if with_value {
        let store = cursor::store_of(db, txn, src)?;
        let value = cursor::value_of(db, txn, store, &f.primary)?;
        members.push(("value", value.map_or(Json::Null, |v| v.to_json())));
    }
    Ok(object(members))
}

/// Run `op` against its transaction. `None` when `op` is not one of these.
pub(crate) fn run(op: &str, a: &Args, schedule: &mut Schedule) -> Option<Result<Json, Error>> {
    let txn: TxnId = match a.id("txn") {
        Ok(t) => t,
        Err(e) => return Some(Err(e)),
    };
    let result = match op {
        "prepare" => prepare(a, schedule, txn),
        "createStore" | "deleteStore" | "renameStore" | "createIndex" | "deleteIndex"
        | "renameIndex" => schema_op(op, a, schedule, txn),
        "put" | "get" | "getKey" | "getAll" | "count" | "remove" | "clear" | "cursor" => {
            request(op, a, schedule, txn)
        },
        _ => return None,
    };
    Some(result)
}

/// The synchronous `DataError` checks of `put` and `add`, which run before
/// the transaction may have started. Returns the in-line key, if any.
fn prepare(a: &Args, schedule: &Schedule, txn: TxnId) -> Result<Json, Error> {
    let (db, t) = schedule.peek(txn)?;
    let put = store::prepare_put(
        db,
        t,
        a.id("store")?,
        a.record("value")?,
        decoded(a.opt_key("key")?)?,
    )?;
    Ok(put.key.map_or(Json::Null, |k| key(&k.encode())))
}

fn schema_op(op: &str, a: &Args, schedule: &mut Schedule, txn: TxnId) -> Result<Json, Error> {
    let (db, t) = schedule.transaction(txn)?;
    match op {
        "createStore" => {
            let id =
                db.create_store(t, a.units("name")?, a.key_path("keyPath")?, a.flag("auto"))?;
            Ok(number(id))
        },
        "deleteStore" => db.delete_store(t, a.id("store")?).map(|()| Json::Null),
        "renameStore" => db
            .rename_store(t, a.id("store")?, a.units("name")?)
            .map(|()| Json::Null),
        "createIndex" => {
            let path = a.key_path("keyPath")?.ok_or(Error::Syntax)?;
            let id = db.create_index(
                t,
                a.id("store")?,
                a.units("name")?,
                path,
                a.flag("unique"),
                a.flag("multi"),
            )?;
            // A unique index over records that collide still exists; the
            // binding aborts the upgrade with ConstraintError.
            let failed = match db.populate_index(t, id) {
                Ok(()) => false,
                Err(Error::Constraint) => true,
                Err(other) => return Err(other),
            };
            Ok(object(vec![
                ("id", number(id)),
                ("failed", Json::Bool(failed)),
            ]))
        },
        "deleteIndex" => db.delete_index(t, a.id("index")?).map(|()| Json::Null),
        _ => db
            .rename_index(t, a.id("index")?, a.units("name")?)
            .map(|()| Json::Null),
    }
}

fn request(op: &str, a: &Args, schedule: &mut Schedule, txn: TxnId) -> Result<Json, Error> {
    let (db, t) = schedule.transaction(txn)?;
    match op {
        "put" => {
            let store = a.id("store")?;
            let put = store::prepare_put(
                db,
                t,
                store,
                a.record("value")?,
                decoded(a.opt_key("key")?)?,
            )?;
            let k = store::store_record(db, t, store, put, a.flag("add"))?;
            Ok(key(&k.encode()))
        },
        "remove" => {
            store::delete_records(db, t, a.id("store")?, &a.range("range")?).map(|()| Json::Null)
        },
        "clear" => store::clear(db, t, a.id("store")?).map(|()| Json::Null),
        "get" | "getKey" => {
            let src = source(a)?;
            let first = cursor::collect(db, t, src, &a.range("range")?, CursorDirection::Next, 1)?;
            match first.first() {
                None => Ok(Json::Null),
                Some(f) if op == "getKey" => Ok(key(&f.primary)),
                Some(f) => {
                    let store = cursor::store_of(db, t, src)?;
                    Ok(cursor::value_of(db, t, store, &f.primary)?
                        .map_or(Json::Null, |v| v.to_json()))
                },
            }
        },
        "getAll" => {
            let src = source(a)?;
            let all = cursor::collect(db, t, src, &a.range("range")?, direction(a)?, count(a)?)?;
            let kind = a.units("kind")?;
            let items = all
                .iter()
                .map(|f| match String::from_utf16_lossy(&kind).as_str() {
                    "keys" => Ok(key(&f.primary)),
                    "values" => {
                        let store = cursor::store_of(db, t, src)?;
                        Ok(cursor::value_of(db, t, store, &f.primary)?
                            .map_or(Json::Null, |v| v.to_json()))
                    },
                    _ => found(db, t, src, f, true),
                })
                .collect::<Result<_, Error>>()?;
            Ok(Json::Array(items))
        },
        "count" => {
            let all = cursor::collect(
                db,
                t,
                source(a)?,
                &a.range("range")?,
                CursorDirection::Next,
                0,
            )?;
            Ok(number(all.len() as u64))
        },
        _ => {
            let src = source(a)?;
            let position = match (a.opt_key("posKey")?, a.opt_key("posPrimary")?) {
                (Some(key), Some(primary)) => Some(Found { key, primary }),
                _ => None,
            };
            let seek = Seek {
                position,
                key: a.opt_key("target")?,
                primary_key: a.opt_key("targetPrimary")?,
            };
            let range = a.range("range")?;
            match cursor::iterate(db, t, src, &range, direction(a)?, seek, count(a)?.max(1))? {
                None => Ok(Json::Null),
                Some(f) => found(db, t, src, &f, a.flag("values")),
            }
        },
    }
}
