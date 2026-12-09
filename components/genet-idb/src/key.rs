/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! IndexedDB keys and their order-preserving byte encoding.
//!
//! <https://w3c.github.io/IndexedDB/#key-construct>. Comparison follows
//! "compare two keys": type first (array > binary > string > date > number),
//! then value. [`Key::encode`] maps keys to bytes whose lexicographic order is
//! that comparison, so any ordered byte store can hold records and index
//! entries, and the JS bootstrap can compare encoded keys as strings.
//!
//! Layout: a type tag, then
//! - number and date: the `f64` bits, sign-flipped and big-endian (`-0` is
//!   written as `+0`, since the two compare equal);
//! - string: each UTF-16 code unit big-endian, escaped, then `0x00`;
//! - binary: each byte, escaped, then `0x00`;
//! - array: each element's encoding, then `0x00`.
//!
//! Escaping writes `0x00` as `0x01 0x01` and `0x01` as `0x01 0x02`, so `0x00`
//! never occurs inside a string or binary body. Every tag is above `0x01`, so
//! the encoding is prefix-free: `index key ‖ primary key` orders by index key,
//! then primary key.

use std::cmp::Ordering;

pub const TAG_NUMBER: u8 = 0x10;
pub const TAG_DATE: u8 = 0x20;
pub const TAG_STRING: u8 = 0x30;
pub const TAG_BINARY: u8 = 0x40;
pub const TAG_ARRAY: u8 = 0x50;
const END: u8 = 0x00;
const ESC: u8 = 0x01;

/// A valid key. Numbers and dates are never NaN.
#[derive(Clone, Debug)]
pub enum Key {
    Number(f64),
    Date(f64),
    String(Vec<u16>),
    Binary(Vec<u8>),
    Array(Vec<Key>),
}

/// An encoded key. Byte order is key order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct KeyBytes(pub Vec<u8>);

/// Why a byte string is not an encoded key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Truncated,
    BadTag(u8),
    BadEscape,
    NotANumber,
    Trailing,
    /// Arrays nested deeper than [`MAX_DEPTH`].
    TooDeep,
}

/// The deepest array nesting a key may have, so decoding and comparing a
/// key never exhaust the stack.
pub const MAX_DEPTH: usize = 1000;

impl Key {
    fn rank(&self) -> u8 {
        match self {
            Key::Number(_) => 0,
            Key::Date(_) => 1,
            Key::String(_) => 2,
            Key::Binary(_) => 3,
            Key::Array(_) => 4,
        }
    }

    /// "Compare two keys".
    pub fn compare(&self, other: &Key) -> Ordering {
        match (self, other) {
            (Key::Number(a), Key::Number(b)) | (Key::Date(a), Key::Date(b)) => {
                a.partial_cmp(b).unwrap_or(Ordering::Equal)
            },
            (Key::String(a), Key::String(b)) => a.cmp(b),
            (Key::Binary(a), Key::Binary(b)) => a.cmp(b),
            (Key::Array(a), Key::Array(b)) => {
                for (x, y) in a.iter().zip(b) {
                    let order = x.compare(y);
                    if order != Ordering::Equal {
                        return order;
                    }
                }
                a.len().cmp(&b.len())
            },
            _ => self.rank().cmp(&other.rank()),
        }
    }

    pub fn encode(&self) -> KeyBytes {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        KeyBytes(out)
    }

    pub fn encode_into(&self, out: &mut Vec<u8>) {
        match self {
            Key::Number(n) => encode_f64(out, TAG_NUMBER, *n),
            Key::Date(n) => encode_f64(out, TAG_DATE, *n),
            Key::String(units) => {
                out.push(TAG_STRING);
                for unit in units {
                    let [hi, lo] = unit.to_be_bytes();
                    push_escaped(out, hi);
                    push_escaped(out, lo);
                }
                out.push(END);
            },
            Key::Binary(bytes) => {
                out.push(TAG_BINARY);
                for &byte in bytes {
                    push_escaped(out, byte);
                }
                out.push(END);
            },
            Key::Array(items) => {
                out.push(TAG_ARRAY);
                for item in items {
                    item.encode_into(out);
                }
                out.push(END);
            },
        }
    }

    /// Decode one whole key.
    ///
    /// # Errors
    ///
    /// [`DecodeError`] when the bytes are not one encoded key.
    pub fn decode(bytes: &[u8]) -> Result<Key, DecodeError> {
        let mut reader = Reader { bytes, at: 0, depth: 0 };
        let key = reader.key()?;
        if reader.at != bytes.len() {
            return Err(DecodeError::Trailing);
        }
        Ok(key)
    }

    /// Decode the key at the front of `bytes`, returning it and its length.
    /// Splits `index key ‖ primary key`.
    ///
    /// # Errors
    ///
    /// [`DecodeError`] when the bytes are not one encoded key.
    pub fn decode_prefix(bytes: &[u8]) -> Result<(Key, usize), DecodeError> {
        let mut reader = Reader { bytes, at: 0, depth: 0 };
        let key = reader.key()?;
        Ok((key, reader.at))
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        self.compare(other) == Ordering::Equal
    }
}

impl KeyBytes {
    /// # Errors
    ///
    /// [`DecodeError`] when the bytes are not one encoded key.
    pub fn decode(&self) -> Result<Key, DecodeError> {
        Key::decode(&self.0)
    }

    /// One char per byte: the form keys take across the script boundary.
    pub fn to_latin1(&self) -> String {
        self.0.iter().map(|&b| char::from(b)).collect()
    }

    /// The inverse of [`to_latin1`](Self::to_latin1). `None` if a unit is
    /// above `0xFF`.
    pub fn from_units(units: &[u16]) -> Option<KeyBytes> {
        units
            .iter()
            .map(|&u| u8::try_from(u).ok())
            .collect::<Option<Vec<u8>>>()
            .map(KeyBytes)
    }
}

fn encode_f64(out: &mut Vec<u8>, tag: u8, value: f64) {
    let value = if value == 0.0 { 0.0 } else { value };
    let bits = value.to_bits();
    let ordered = if bits >> 63 == 1 {
        !bits
    } else {
        bits | (1 << 63)
    };
    out.push(tag);
    out.extend_from_slice(&ordered.to_be_bytes());
}

fn push_escaped(out: &mut Vec<u8>, byte: u8) {
    match byte {
        END => out.extend_from_slice(&[ESC, 0x01]),
        ESC => out.extend_from_slice(&[ESC, 0x02]),
        other => out.push(other),
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    fn next(&mut self) -> Result<u8, DecodeError> {
        let byte = *self.bytes.get(self.at).ok_or(DecodeError::Truncated)?;
        self.at += 1;
        Ok(byte)
    }

    fn key(&mut self) -> Result<Key, DecodeError> {
        match self.next()? {
            TAG_NUMBER => self.float().map(Key::Number),
            TAG_DATE => self.float().map(Key::Date),
            TAG_STRING => {
                let body = self.body()?;
                if body.len() % 2 != 0 {
                    return Err(DecodeError::Truncated);
                }
                Ok(Key::String(
                    body.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&pair| u16::from_be_bytes(pair))
                        .collect(),
                ))
            },
            TAG_BINARY => self.body().map(Key::Binary),
            TAG_ARRAY => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(DecodeError::TooDeep);
                }
                let mut items = Vec::new();
                loop {
                    if *self.bytes.get(self.at).ok_or(DecodeError::Truncated)? == END {
                        self.at += 1;
                        self.depth -= 1;
                        return Ok(Key::Array(items));
                    }
                    items.push(self.key()?);
                }
            },
            other => Err(DecodeError::BadTag(other)),
        }
    }

    fn float(&mut self) -> Result<f64, DecodeError> {
        let end = self.at + 8;
        let raw: [u8; 8] = self
            .bytes
            .get(self.at..end)
            .ok_or(DecodeError::Truncated)?
            .try_into()
            .map_err(|_| DecodeError::Truncated)?;
        self.at = end;
        let ordered = u64::from_be_bytes(raw);
        let bits = if ordered >> 63 == 1 {
            ordered & !(1 << 63)
        } else {
            !ordered
        };
        let value = f64::from_bits(bits);
        if value.is_nan() {
            Err(DecodeError::NotANumber)
        } else {
            Ok(value)
        }
    }

    fn body(&mut self) -> Result<Vec<u8>, DecodeError> {
        let mut out = Vec::new();
        loop {
            match self.next()? {
                END => return Ok(out),
                ESC => match self.next()? {
                    0x01 => out.push(END),
                    0x02 => out.push(ESC),
                    _ => return Err(DecodeError::BadEscape),
                },
                byte => out.push(byte),
            }
        }
    }
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod tests;
