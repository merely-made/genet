/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! The command wire's JSON shapes: reading a command's fields and writing
//! schemas, keys and scheduler events. Keys travel as strings of one code
//! unit per encoded byte; values as the clone record's `{r, h}` object.

use crate::error::Error;
use crate::json::Json;
use crate::key::KeyBytes;
use crate::keypath::KeyPath;
use crate::range::{Edge, KeyRange};
use crate::schedule::Out;
use crate::schema::Schema;
use crate::value::CloneRecord;

pub(crate) fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

pub(crate) fn object(members: Vec<(&str, Json)>) -> Json {
    Json::Object(members.into_iter().map(|(k, v)| (units(k), v)).collect())
}

pub(crate) fn text(value: &str) -> Json {
    Json::String(units(value))
}

#[allow(clippy::cast_precision_loss)]
pub(crate) fn number(value: u64) -> Json {
    Json::Number(value as f64)
}

fn malformed(field: &str) -> Error {
    Error::Backend(format!("malformed command field `{field}`"))
}

/// A command's fields.
pub(crate) struct Args<'a>(pub &'a Json);

impl<'a> Args<'a> {
    pub fn get(&self, name: &str) -> Option<&'a Json> {
        self.0.get(name).filter(|v| !matches!(v, Json::Null))
    }

    pub fn op(&self) -> Result<String, Error> {
        match self.get("op") {
            Some(Json::String(u)) => Ok(String::from_utf16_lossy(u)),
            _ => Err(malformed("op")),
        }
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::float_cmp
    )]
    pub fn opt_id(&self, name: &str) -> Result<Option<u64>, Error> {
        match self.get(name) {
            None => Ok(None),
            Some(Json::Number(n)) if *n >= 0.0 && n.fract() == 0.0 => Ok(Some(*n as u64)),
            Some(_) => Err(malformed(name)),
        }
    }

    pub fn id(&self, name: &str) -> Result<u64, Error> {
        self.opt_id(name)?.ok_or_else(|| malformed(name))
    }

    pub fn flag(&self, name: &str) -> bool {
        matches!(self.get(name), Some(Json::Bool(true)))
    }

    pub fn units(&self, name: &str) -> Result<Vec<u16>, Error> {
        match self.get(name) {
            Some(Json::String(u)) => Ok(u.clone()),
            _ => Err(malformed(name)),
        }
    }

    pub fn ids(&self, name: &str) -> Result<Vec<u64>, Error> {
        let Some(Json::Array(items)) = self.get(name) else {
            return Err(malformed(name));
        };
        items.iter().map(|item| Args(item).as_id(name)).collect()
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::float_cmp
    )]
    fn as_id(&self, name: &str) -> Result<u64, Error> {
        match self.0 {
            Json::Number(n) if *n >= 0.0 && n.fract() == 0.0 => Ok(*n as u64),
            _ => Err(malformed(name)),
        }
    }

    pub fn opt_key(&self, name: &str) -> Result<Option<KeyBytes>, Error> {
        match self.get(name) {
            None => Ok(None),
            Some(Json::String(u)) => KeyBytes::from_units(u)
                .filter(|k| k.decode().is_ok())
                .map(Some)
                .ok_or_else(|| malformed(name)),
            Some(_) => Err(malformed(name)),
        }
    }

    /// `{lo, hi, loOpen, hiOpen}`, or absent for every key.
    pub fn range(&self, name: &str) -> Result<KeyRange, Error> {
        let Some(json) = self.get(name) else {
            return Ok(KeyRange::unbounded());
        };
        let fields = Args(json);
        let lower = fields.opt_key("lo")?.map(|key| Edge {
            key,
            open: fields.flag("loOpen"),
        });
        let upper = fields.opt_key("hi")?.map(|key| Edge {
            key,
            open: fields.flag("hiOpen"),
        });
        KeyRange::new(lower, upper).map_err(|_| Error::Data)
    }

    /// A key path: a string, an array of strings, or absent.
    pub fn key_path(&self, name: &str) -> Result<Option<KeyPath>, Error> {
        match self.get(name) {
            None => Ok(None),
            Some(Json::String(u)) => Ok(Some(KeyPath::String(u.clone()))),
            Some(Json::Array(items)) => items
                .iter()
                .map(|item| match item {
                    Json::String(u) => Ok(u.clone()),
                    _ => Err(malformed(name)),
                })
                .collect::<Result<_, _>>()
                .map(|paths| Some(KeyPath::Sequence(paths))),
            Some(_) => Err(malformed(name)),
        }
    }

    pub fn record(&self, name: &str) -> Result<CloneRecord, Error> {
        let json = self.get(name).ok_or_else(|| malformed(name))?;
        CloneRecord::from_json(json).map_err(|_| malformed(name))
    }
}

pub(crate) fn key(bytes: &KeyBytes) -> Json {
    Json::String(bytes.0.iter().map(|&b| u16::from(b)).collect())
}

pub(crate) fn key_path(path: Option<&KeyPath>) -> Json {
    match path {
        None => Json::Null,
        Some(KeyPath::String(p)) => Json::String(p.clone()),
        Some(KeyPath::Sequence(items)) => {
            Json::Array(items.iter().map(|p| Json::String(p.clone())).collect())
        },
    }
}

/// `{version, stores: [{id, name, keyPath, auto, indexes: [...]}]}`.
pub(crate) fn schema(schema: &Schema) -> Json {
    let stores = schema
        .stores
        .iter()
        .map(|(&id, store)| {
            let indexes = schema
                .indexes_of(id)
                .map(|(index_id, index)| {
                    object(vec![
                        ("id", number(index_id)),
                        ("name", Json::String(index.name.clone())),
                        ("keyPath", key_path(Some(&index.key_path))),
                        ("unique", Json::Bool(index.unique)),
                        ("multi", Json::Bool(index.multi_entry)),
                    ])
                })
                .collect();
            object(vec![
                ("id", number(id)),
                ("name", Json::String(store.name.clone())),
                ("keyPath", key_path(store.key_path.as_ref())),
                ("auto", Json::Bool(store.auto_increment)),
                ("indexes", Json::Array(indexes)),
            ])
        })
        .collect();
    object(vec![
        ("version", number(schema.version)),
        ("stores", Json::Array(stores)),
    ])
}

fn version(new: Option<u64>) -> Json {
    new.map_or(Json::Null, number)
}

/// A scheduler event for the binding. `db` is the database's handle and
/// `schema` its schema as the event's connection sees it.
pub(crate) fn event(out: &Out, db: u64, schema: Option<Json>) -> Json {
    let schema = schema.unwrap_or(Json::Null);
    match out {
        Out::VersionChange { conn, old, new, .. } => object(vec![
            ("t", text("versionchange")),
            ("db", number(db)),
            ("conn", number(*conn)),
            ("old", number(*old)),
            ("new", version(*new)),
        ]),
        Out::Blocked { req, old, new, .. } => object(vec![
            ("t", text("blocked")),
            ("req", number(*req)),
            ("old", number(*old)),
            ("new", version(*new)),
        ]),
        Out::Upgrade {
            req,
            conn,
            txn,
            old,
            new,
            ..
        } => object(vec![
            ("t", text("upgrade")),
            ("req", number(*req)),
            ("db", number(db)),
            ("conn", number(*conn)),
            ("txn", number(*txn)),
            ("old", number(*old)),
            ("new", number(*new)),
            ("schema", schema),
        ]),
        Out::Opened {
            req, conn, version, ..
        } => object(vec![
            ("t", text("opened")),
            ("req", number(*req)),
            ("db", number(db)),
            ("conn", number(*conn)),
            ("version", number(*version)),
            ("schema", schema),
        ]),
        Out::Deleted { req, old, .. } => object(vec![
            ("t", text("deleted")),
            ("req", number(*req)),
            ("old", number(*old)),
        ]),
        Out::Failed { req, error, .. } => object(vec![
            ("t", text("failed")),
            ("req", number(*req)),
            ("err", text(error.name())),
        ]),
        Out::Started { txn, .. } => object(vec![
            ("t", text("started")),
            ("db", number(db)),
            ("txn", number(*txn)),
        ]),
    }
}

/// The agent an event is for.
pub(crate) fn agent_of(out: &Out) -> u64 {
    match out {
        Out::VersionChange { agent, .. }
        | Out::Blocked { agent, .. }
        | Out::Upgrade { agent, .. }
        | Out::Opened { agent, .. }
        | Out::Deleted { agent, .. }
        | Out::Failed { agent, .. }
        | Out::Started { agent, .. } => *agent,
    }
}
