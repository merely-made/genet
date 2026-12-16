/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Key paths over a stored value's clone record.
//! <https://w3c.github.io/IndexedDB/#key-path-construct>
//!
//! The spec evaluates key paths on the clone with HasOwnProperty and Get on
//! data properties, plus a few special identifiers, so reading the record is
//! exact and runs no author code.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use crate::json::Json;
use crate::key::Key;
use crate::value::{CloneRecord, Slot, number_slot};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyPath {
    String(Vec<u16>),
    Sequence(Vec<Vec<u16>>),
}

const DOT: u16 = 0x2E;

fn is_identifier(units: &[u16]) -> bool {
    let mut chars = char::decode_utf16(units.iter().copied());
    let start = |c: char| unicode_ident::is_xid_start(c) || c == '$' || c == '_';
    let part = |c: char| {
        unicode_ident::is_xid_continue(c) || c == '$' || c == '\u{200C}' || c == '\u{200D}'
    };
    match chars.next() {
        Some(Ok(c)) if start(c) => chars.all(|c| matches!(c, Ok(c) if part(c))),
        _ => false,
    }
}

fn valid_string(path: &[u16]) -> bool {
    path.is_empty() || path.split(|&u| u == DOT).all(is_identifier)
}

impl KeyPath {
    /// "Valid key path".
    pub fn is_valid(&self) -> bool {
        match self {
            KeyPath::String(path) => valid_string(path),
            KeyPath::Sequence(items) => !items.is_empty() && items.iter().all(|p| valid_string(p)),
        }
    }
}

/// An evaluated key path: a slot of the record, or a value the special
/// identifiers or a sequence path made.
#[derive(Clone, Debug)]
enum Eval<'a> {
    Slot(Slot<'a>),
    Number(f64),
    Units(Vec<u16>),
    List(Vec<Eval<'a>>),
}

fn eq(units: &[u16], text: &str) -> bool {
    units.iter().copied().eq(text.encode_utf16())
}

fn json_number(node: &Json, field: &str) -> Option<f64> {
    match node.get(field) {
        Some(Json::Number(n)) => Some(*n),
        _ => None,
    }
}

fn json_units(node: &Json, field: &str) -> Option<Vec<u16>> {
    match node.get(field) {
        Some(Json::String(s)) => Some(s.clone()),
        _ => None,
    }
}

fn blob_size(node: &Json) -> Option<f64> {
    let Some(Json::String(b64)) = node.get("b") else {
        return None;
    };
    let ascii: String = b64
        .iter()
        .map(|&u| char::from_u32(u32::from(u)).unwrap_or('!'))
        .collect();
    STANDARD.decode(ascii).ok().map(|bytes| bytes.len() as f64)
}

fn evaluate_string<'a>(record: &'a CloneRecord, start: Eval<'a>, path: &[u16]) -> Option<Eval<'a>> {
    if path.is_empty() {
        return Some(start);
    }
    let mut value = start;
    for identifier in path.split(|&u| u == DOT) {
        value = match value {
            Eval::Slot(Slot::String(s)) if eq(identifier, "length") => Eval::Number(s.len() as f64),
            Eval::Units(ref s) if eq(identifier, "length") => Eval::Number(s.len() as f64),
            Eval::Slot(Slot::Node(i)) => {
                let node = record.node(i)?;
                let file = record.node_is(i, "BL") && node.get("n").is_some();
                if record.node_is(i, "A") && eq(identifier, "length") {
                    Eval::Number(json_number(node, "n")?)
                } else if record.node_is(i, "BL") && eq(identifier, "size") {
                    Eval::Number(blob_size(node)?)
                } else if record.node_is(i, "BL") && eq(identifier, "type") {
                    Eval::Units(json_units(node, "ty")?)
                } else if file && eq(identifier, "name") {
                    Eval::Units(json_units(node, "n")?)
                } else if file && eq(identifier, "lastModified") {
                    Eval::Number(json_number(node, "lm")?)
                } else {
                    match record.own_property(i, identifier)? {
                        Slot::Undefined => return None,
                        slot => Eval::Slot(slot),
                    }
                }
            },
            _ => return None,
        };
    }
    Some(value)
}

fn evaluate<'a>(record: &'a CloneRecord, path: &KeyPath) -> Option<Eval<'a>> {
    let root = Eval::Slot(record.root()?);
    match path {
        KeyPath::String(p) => evaluate_string(record, root, p),
        KeyPath::Sequence(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(evaluate_string(record, root.clone(), item)?);
            }
            Some(Eval::List(out))
        },
    }
}

/// Bytes of an `AB` node, or of a `TV` node's window on its buffer.
fn binary(record: &CloneRecord, index: usize) -> Option<Vec<u8>> {
    let node = record.node(index)?;
    let decode = |node: &Json| {
        let Some(Json::String(b64)) = node.get("b") else {
            return None;
        };
        let ascii: String = b64
            .iter()
            .map(|&u| char::from_u32(u32::from(u)).unwrap_or('!'))
            .collect();
        STANDARD.decode(ascii).ok()
    };
    if record.node_is(index, "AB") {
        return decode(node);
    }
    if !record.node_is(index, "TV") {
        return None;
    }
    let Slot::Node(buffer) = record.read(node.get("buf")?)? else {
        return None;
    };
    let bytes = decode(record.node(buffer)?)?;
    let width = match json_units(node, "k")?.as_slice() {
        k if eq(k, "Int8Array")
            || eq(k, "Uint8Array")
            || eq(k, "Uint8ClampedArray")
            || eq(k, "DataView") =>
        {
            1
        },
        k if eq(k, "Int16Array") || eq(k, "Uint16Array") || eq(k, "Float16Array") => 2,
        k if eq(k, "Int32Array") || eq(k, "Uint32Array") || eq(k, "Float32Array") => 4,
        _ => 8,
    };
    let offset = json_number(node, "o")? as usize;
    let length = json_number(node, "l")? as usize * width;
    bytes
        .get(offset..offset.checked_add(length)?)
        .map(<[u8]>::to_vec)
}

/// "Convert a value to a key" on a record value; `None` is invalid.
fn to_key(record: &CloneRecord, value: &Eval<'_>, seen: &mut Vec<usize>) -> Option<Key> {
    match value {
        Eval::Number(n) | Eval::Slot(Slot::Number(n)) => (!n.is_nan()).then_some(Key::Number(*n)),
        Eval::Units(s) => Some(Key::String(s.clone())),
        Eval::Slot(Slot::String(s)) => Some(Key::String(s.to_vec())),
        Eval::List(items) => items
            .iter()
            .map(|item| to_key(record, item, seen))
            .collect::<Option<_>>()
            .map(Key::Array),
        Eval::Slot(Slot::Node(i)) => {
            let i = *i;
            if seen.contains(&i) {
                return None;
            }
            let node = record.node(i)?;
            if record.node_is(i, "D") {
                return json_number(node, "v")
                    .filter(|v| !v.is_nan())
                    .map(Key::Date);
            }
            if record.node_is(i, "AB") || record.node_is(i, "TV") {
                return binary(record, i).map(Key::Binary);
            }
            if !record.node_is(i, "A") {
                return None;
            }
            let length = json_number(node, "n")? as usize;
            if seen.len() >= crate::key::MAX_DEPTH {
                return None;
            }
            // The spec appends to `seen` and never removes, so an array met
            // twice anywhere in one key is invalid (as `keys.js` does).
            seen.push(i);
            let elements = record.elements(i, length);
            // A hole makes the key invalid.
            if elements.len() != length {
                return None;
            }
            elements
                .into_iter()
                .map(|(_, slot)| to_key(record, &Eval::Slot(slot), seen))
                .collect::<Option<_>>()
                .map(Key::Array)
        },
        Eval::Slot(_) => None,
    }
}

/// The result of "extract a key from a value using a key path".
#[derive(Clone, Debug, PartialEq)]
pub enum Extracted {
    Key(Key),
    /// The path evaluated but its value is not a valid key.
    Invalid,
    /// The path did not evaluate.
    Failure,
}

pub fn extract(record: &CloneRecord, path: &KeyPath) -> Extracted {
    match evaluate(record, path) {
        None => Extracted::Failure,
        Some(value) => {
            to_key(record, &value, &mut Vec::new()).map_or(Extracted::Invalid, Extracted::Key)
        },
    }
}

/// Index keys for one record: one key, or for a multiEntry index the
/// distinct valid members of an array ("convert a value to a multiEntry
/// key"). Empty when the record has no entry in the index.
pub fn index_keys(record: &CloneRecord, path: &KeyPath, multi_entry: bool) -> Vec<Key> {
    let Some(value) = evaluate(record, path) else {
        return Vec::new();
    };
    if multi_entry
        && let Eval::Slot(Slot::Node(i)) = value
        && record.node_is(i, "A")
    {
        let length = record
            .node(i)
            .and_then(|n| json_number(n, "n"))
            .unwrap_or(0.0) as usize;
        let mut keys: Vec<Key> = Vec::new();
        let mut distinct = std::collections::BTreeSet::new();
        let mut seen = vec![i];
        for (_, slot) in record.elements(i, length) {
            if let Some(key) = to_key(record, &Eval::Slot(slot), &mut seen)
                && distinct.insert(key.encode())
            {
                keys.push(key);
            }
        }
        return keys;
    }
    to_key(record, &value, &mut Vec::new())
        .into_iter()
        .collect()
}

/// "Check that a key could be injected into a value". Objects that clone
/// without their own properties (dates, blobs, buffers) cannot take one.
pub fn can_inject(record: &CloneRecord, path: &[u16]) -> bool {
    let mut identifiers: Vec<&[u16]> = path.split(|&u| u == DOT).collect();
    identifiers.pop();
    let Some(mut slot) = record.root() else {
        return false;
    };
    for identifier in identifiers {
        let Slot::Node(i) = slot else { return false };
        match record.own_property(i, identifier) {
            None => return record.holds_properties(i),
            Some(next) => slot = next,
        }
    }
    matches!(slot, Slot::Node(i) if record.holds_properties(i))
}

/// "Inject a key into a value using a key path", for a generated key. The
/// caller has checked [`can_inject`].
pub fn inject(record: &mut CloneRecord, path: &[u16], key: f64) -> bool {
    let identifiers: Vec<&[u16]> = path.split(|&u| u == DOT).collect();
    let Some((last, walk)) = identifiers.split_last() else {
        return false;
    };
    let Some(Slot::Node(mut at)) = record.root() else {
        return false;
    };
    for identifier in walk {
        let next = match record.own_property(at, identifier) {
            Some(Slot::Node(n)) => n,
            Some(_) => return false,
            None => {
                let object = record.new_object();
                if !record.set_property(at, identifier, object) {
                    return false;
                }
                record.heap.len() - 1
            },
        };
        at = next;
    }
    record.set_property(at, last, number_slot(key))
}

#[cfg(test)]
#[path = "keypath_tests.rs"]
mod tests;
