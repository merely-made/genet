/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! A stored value: the structured-clone record `genet-runtime` serializes
//! (`structured_clone.rs`, `__scSerializeRecord`), held as its JSON tree.
//!
//! The record is `{ r: slot, h: [node, ...] }`. A slot is `["u"]`, `["z"]`,
//! `["b", bool]`, `["d", number | "+I" | "-I" | "N" | "-0"]`, `["s", string]`,
//! `["g", digits]` or `["r", heap index]`; a node is an object tagged `t`
//! (`O` object, `A` array, `D` date, `AB` buffer, `TV` view, `BL` blob or
//! file, and the rest). Key paths read it through [`Slot`] and write into it
//! with [`CloneRecord::set_property`].
//!
//! At rest a record is one version byte and postcard of the tree.

use serde::{Deserialize, Serialize};

use crate::json::Json;

const FORMAT_VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CloneRecord {
    pub root: Json,
    pub heap: Vec<Json>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueError {
    Malformed,
    Version(u8),
}

/// A slot, read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot<'a> {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(&'a [u16]),
    BigInt,
    Node(usize),
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn tag_is(value: &Json, tag: &str) -> bool {
    matches!(value, Json::String(t) if t.iter().copied().eq(tag.encode_utf16()))
}

impl CloneRecord {
    /// # Errors
    ///
    /// [`ValueError`] for malformed or unknown-version input.
    pub fn from_units(text: &[u16]) -> Result<Self, ValueError> {
        Self::from_json(&Json::parse(text).map_err(|_| ValueError::Malformed)?)
    }

    /// The record from its parsed JSON (`{r, h}`).
    ///
    /// # Errors
    ///
    /// [`ValueError`] for malformed input.
    pub fn from_json(json: &Json) -> Result<Self, ValueError> {
        let root = json.get("r").cloned().ok_or(ValueError::Malformed)?;
        let Some(Json::Array(heap)) = json.get("h").cloned() else {
            return Err(ValueError::Malformed);
        };
        let record = CloneRecord { root, heap };
        record.check()?;
        Ok(record)
    }

    pub fn to_json(&self) -> Json {
        Json::Object(vec![
            (units("r"), self.root.clone()),
            (units("h"), Json::Array(self.heap.clone())),
        ])
    }

    pub fn to_units(&self) -> Vec<u16> {
        self.to_json().to_units()
    }

    /// # Errors
    ///
    /// Fails when postcard cannot encode the record.
    pub fn to_bytes(&self) -> Result<Vec<u8>, postcard::Error> {
        let mut out = vec![FORMAT_VERSION];
        out.extend(postcard::to_stdvec(self)?);
        Ok(out)
    }

    /// # Errors
    ///
    /// [`ValueError`] for malformed or unknown-version input.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ValueError> {
        match bytes.split_first() {
            Some((&FORMAT_VERSION, body)) => {
                postcard::from_bytes(body).map_err(|_| ValueError::Malformed)
            },
            Some((&other, _)) => Err(ValueError::Version(other)),
            None => Err(ValueError::Malformed),
        }
    }

    /// Every slot is well formed and every reference lands in the heap.
    fn check(&self) -> Result<(), ValueError> {
        let slot_ok = |slot: &Json| match self.read(slot) {
            Some(Slot::Node(i)) => i < self.heap.len(),
            Some(_) => true,
            None => false,
        };
        if !slot_ok(&self.root) {
            return Err(ValueError::Malformed);
        }
        for node in &self.heap {
            if !matches!(node, Json::Object(_)) {
                return Err(ValueError::Malformed);
            }
        }
        Ok(())
    }

    /// Read a slot. `None` if it is malformed.
    pub fn read<'a>(&self, slot: &'a Json) -> Option<Slot<'a>> {
        let Json::Array(parts) = slot else {
            return None;
        };
        let (tag, rest) = parts.split_first()?;
        let Json::String(tag) = tag else { return None };
        Some(match (tag.as_slice(), rest) {
            ([0x75], []) => Slot::Undefined,
            ([0x7A], []) => Slot::Null,
            ([0x62], [Json::Bool(b)]) => Slot::Bool(*b),
            ([0x64], [Json::Number(n)]) => Slot::Number(*n),
            ([0x64], [Json::String(s)]) => Slot::Number(match s.as_slice() {
                [0x2B, 0x49] => f64::INFINITY,
                [0x2D, 0x49] => f64::NEG_INFINITY,
                [0x2D, 0x30] => -0.0,
                _ => f64::NAN,
            }),
            ([0x73], [Json::String(s)]) => Slot::String(s),
            ([0x67], [Json::String(_)]) => Slot::BigInt,
            ([0x72], [Json::Number(i)]) if *i >= 0.0 && i.fract() == 0.0 => Slot::Node(*i as usize),
            _ => return None,
        })
    }

    pub fn root(&self) -> Option<Slot<'_>> {
        self.read(&self.root)
    }

    pub fn node(&self, index: usize) -> Option<&Json> {
        self.heap.get(index)
    }

    /// The node's `t` tag, e.g. `"O"`.
    pub fn node_is(&self, index: usize, tag: &str) -> bool {
        self.node(index)
            .and_then(|n| n.get("t"))
            .is_some_and(|t| tag_is(t, tag))
    }

    /// The `[name, slot]` property list of an object, array, map or set node.
    fn props(&self, index: usize) -> Option<&Vec<Json>> {
        let node = self.node(index)?;
        let list = if self.node_is(index, "O") || self.node_is(index, "A") {
            node.get("p")
        } else {
            node.get("x2")
        };
        match list {
            Some(Json::Array(items)) => Some(items),
            _ => None,
        }
    }

    /// An own data property of a node, by name.
    pub fn own_property(&self, index: usize, name: &[u16]) -> Option<Slot<'_>> {
        for pair in self.props(index)? {
            if let Json::Array(kv) = pair
                && let [Json::String(key), value] = kv.as_slice()
                && key.as_slice() == name
            {
                return self.read(value);
            }
        }
        None
    }

    /// An array's own elements below `length`, in index order, read in one
    /// pass over its properties.
    pub fn elements(&self, index: usize, length: usize) -> Vec<(usize, Slot<'_>)> {
        let mut found: Vec<(usize, Slot<'_>)> = self
            .props(index)
            .into_iter()
            .flatten()
            .filter_map(|pair| {
                let Json::Array(kv) = pair else { return None };
                let [Json::String(key), value] = kv.as_slice() else {
                    return None;
                };
                let at = array_index(key)?;
                (at < length).then_some((at, self.read(value)?))
            })
            .collect();
        found.sort_unstable_by_key(|&(at, _)| at);
        found
    }

    /// Whether a node can hold own properties in the record (objects, arrays,
    /// maps, sets). Other objects clone without their own properties.
    pub fn holds_properties(&self, index: usize) -> bool {
        ["O", "A", "M", "E"].iter().any(|t| self.node_is(index, t))
    }

    /// CreateDataProperty on a node that holds properties.
    pub fn set_property(&mut self, index: usize, name: &[u16], value: Json) -> bool {
        if !self.holds_properties(index) {
            return false;
        }
        let is_list_node = self.node_is(index, "O") || self.node_is(index, "A");
        let Some(Json::Object(members)) = self.heap.get_mut(index) else {
            return false;
        };
        let field = if is_list_node { "p" } else { "x2" };
        let list = match members
            .iter_mut()
            .find(|(k, _)| k.iter().copied().eq(field.encode_utf16()))
        {
            Some((_, Json::Array(list))) => list,
            _ => return false,
        };
        for pair in list.iter_mut() {
            if let Json::Array(kv) = pair
                && let [Json::String(key), slot] = kv.as_mut_slice()
                && key.as_slice() == name
            {
                *slot = value;
                return true;
            }
        }
        list.push(Json::Array(vec![Json::String(name.to_vec()), value]));
        true
    }

    /// Append an empty plain object to the heap and return its slot.
    pub fn new_object(&mut self) -> Json {
        let index = self.heap.len();
        self.heap.push(Json::Object(vec![
            (units("t"), Json::String(units("O"))),
            (units("p"), Json::Array(vec![])),
        ]));
        ref_slot(index)
    }
}

pub fn ref_slot(index: usize) -> Json {
    Json::Array(vec![Json::String(units("r")), Json::Number(index as f64)])
}

pub fn number_slot(value: f64) -> Json {
    Json::Array(vec![Json::String(units("d")), Json::Number(value)])
}

/// A canonical array index name (`0`, `17`; not `01` or `-0`).
fn array_index(name: &[u16]) -> Option<usize> {
    let digits = name.iter().all(|&u| (u16::from(b'0')..=u16::from(b'9')).contains(&u));
    if name.is_empty() || !digits || (name.len() > 1 && name[0] == u16::from(b'0')) {
        return None;
    }
    String::from_utf16(name).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(text: &str) -> CloneRecord {
        CloneRecord::from_units(&units(text)).expect("record")
    }

    #[test]
    fn reads_slots_and_properties() {
        let r = record(
            r#"{"r":["r",0],"h":[{"t":"O","p":[["a",["d",1]],["b",["s","x"]],["c",["d","-I"]]]}]}"#,
        );
        assert_eq!(r.root(), Some(Slot::Node(0)));
        assert_eq!(r.own_property(0, &units("a")), Some(Slot::Number(1.0)));
        assert_eq!(
            r.own_property(0, &units("b")),
            Some(Slot::String(&units("x")))
        );
        assert_eq!(
            r.own_property(0, &units("c")),
            Some(Slot::Number(f64::NEG_INFINITY))
        );
        assert_eq!(r.own_property(0, &units("z")), None);
    }

    #[test]
    fn rejects_dangling_and_bad_slots() {
        assert!(CloneRecord::from_units(&units(r#"{"r":["r",3],"h":[]}"#)).is_err());
        assert!(CloneRecord::from_units(&units(r#"{"r":["q"],"h":[]}"#)).is_err());
        assert!(CloneRecord::from_units(&units(r#"{"r":["u"]}"#)).is_err());
    }

    #[test]
    fn bytes_round_trip_and_version() {
        let r = record(r#"{"r":["r",0],"h":[{"t":"O","p":[["k",["s","\ud800"]]]}]}"#);
        let bytes = r.to_bytes().expect("encode");
        assert_eq!(CloneRecord::from_bytes(&bytes), Ok(r.clone()));
        let mut wrong = bytes;
        wrong[0] = 9;
        assert_eq!(CloneRecord::from_bytes(&wrong), Err(ValueError::Version(9)));
        assert_eq!(CloneRecord::from_units(&r.to_units()), Ok(r));
    }

    #[test]
    fn set_property_adds_and_replaces() {
        let mut r = record(r#"{"r":["r",0],"h":[{"t":"O","p":[]},{"t":"D","v":0}]}"#);
        assert!(r.set_property(0, &units("id"), number_slot(1.0)));
        assert!(r.set_property(0, &units("id"), number_slot(2.0)));
        assert_eq!(r.own_property(0, &units("id")), Some(Slot::Number(2.0)));
        assert!(!r.set_property(1, &units("id"), number_slot(1.0)));
    }
}

