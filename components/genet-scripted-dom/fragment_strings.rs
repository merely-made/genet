// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Scalar keys for DOMString identity and the scalar-only HTML fragment parser.
//! Each literal marker is escaped, and no Unicode scalar aliases a surrogate.
//! Markup also guards numeric references to the marker, which HTML can decode
//! inside values but must preserve literally in raw text, comments and names.

use crate::CharacterData;
use markup5ever::{LocalName, Namespace, Prefix, QualName};
use std::borrow::Cow;

const MARK: char = '\u{e000}';
const LITERAL: char = '\u{e001}';
const REFERENCE: char = '\u{e002}';
const UNIT_BASE: u32 = 0xe100;

/// Encode a scalar string for exact DOM identity without allocating its common form.
pub fn scalar_key(value: &str) -> Cow<'_, str> {
    if value.contains(MARK) {
        Cow::Owned(value.replace(MARK, "\u{e000}\u{e001}"))
    } else {
        Cow::Borrowed(value)
    }
}

/// Encode any Web IDL DOMString, including lone UTF-16 surrogate code units.
pub fn units_key(units: &[u16]) -> String {
    let mut out = String::new();
    for item in char::decode_utf16(units.iter().copied()) {
        match item {
            Ok(MARK) => {
                out.push(MARK);
                out.push(LITERAL);
            },
            Ok(c) => out.push(c),
            Err(e) => {
                out.push(MARK);
                out.push(
                    char::from_u32(UNIT_BASE + u32::from(e.unpaired_surrogate() - 0xd800)).unwrap(),
                );
            },
        }
    }
    out
}

/// Recover the original units of a key produced by this module.
pub fn key_units(key: &str) -> Vec<u16> {
    let mut units = Vec::new();
    let mut chars = key.chars();
    while let Some(c) = chars.next() {
        if c == MARK {
            match chars.next() {
                Some(LITERAL) => units.push(MARK as u16),
                Some(code) if (UNIT_BASE..UNIT_BASE + 0x800).contains(&(code as u32)) => {
                    units.push((code as u32 - UNIT_BASE) as u16 + 0xd800)
                },
                _ => unreachable!("invalid DOMString key"),
            }
        } else {
            units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        }
    }
    units
}

/// Convert an exact key to scalar text for Rust-only layout and text consumers.
pub fn key_projection(key: &str) -> Cow<'_, str> {
    if key.contains(MARK) {
        Cow::Owned(String::from_utf16_lossy(&key_units(key)))
    } else {
        Cow::Borrowed(key)
    }
}

pub(crate) fn map_name(name: &QualName, map: impl Fn(&str) -> String) -> QualName {
    if !name_has_marker(name) {
        return name.clone();
    }
    QualName::new(
        name.prefix.as_ref().map(|p| Prefix::from(map(p.as_str()))),
        Namespace::from(map(name.ns.as_str())),
        LocalName::from(map(name.local.as_str())),
    )
}

pub(crate) fn scalar_name_key(name: &QualName) -> QualName {
    map_name(name, |s| scalar_key(s).into_owned())
}

pub(crate) fn name_has_marker(name: &QualName) -> bool {
    name.local.contains(MARK)
        || name.ns.contains(MARK)
        || name.prefix.as_ref().is_some_and(|p| p.contains(MARK))
}

pub(crate) fn name_projection(name: &QualName) -> Option<Box<QualName>> {
    name_has_marker(name).then(|| Box::new(map_name(name, |s| key_projection(s).into_owned())))
}

impl CharacterData {
    /// Return the unambiguous scalar encoding used by the HTML writer.
    pub fn key(&self) -> Cow<'_, str> {
        match self.non_scalar_units() {
            Some(units) => Cow::Owned(units_key(units)),
            None => scalar_key(self.scalar_text()),
        }
    }

    /// Construct character data from an exact DOMString key.
    pub fn from_key(key: &str) -> Self {
        if key.contains(MARK) {
            Self::from_units(key_units(key))
        } else {
            key.into()
        }
    }
}

/// HTML has no named character reference for the private-use marker. Guard
/// numeric forms, including semicolonless, padded, decimal and hexadecimal.
fn marker_reference(input: &str) -> Option<usize> {
    let digits = input.strip_prefix("&#")?;
    let hex = digits.starts_with(['x', 'X']);
    let digits = &digits[usize::from(hex)..];
    let base = if hex { 16 } else { 10 };
    let mut value = 0u32;
    let mut count = 0;
    for ch in digits.chars() {
        let Some(digit) = ch.to_digit(base) else {
            break;
        };
        value = value.saturating_mul(base).saturating_add(digit);
        count += 1;
    }
    if value != MARK as u32 {
        return None;
    }
    Some(2 + usize::from(hex) + count + usize::from(digits[count..].starts_with(';')))
}

pub(crate) fn fragment_source(units: &[u16]) -> String {
    let encoded = units_key(units);
    let mut input = encoded.as_str();
    let mut out = String::new();
    while let Some(amp) = input.find("&#") {
        out.push_str(&input[..amp]);
        input = &input[amp..];
        if let Some(n) = marker_reference(input) {
            out.push_str(&input[..n]);
            out.extend([MARK, REFERENCE]);
            input = &input[n..];
        } else {
            out.push('&');
            input = &input[1..];
        }
    }
    out.push_str(input);
    out
}

/// Return the canonical key after tokenization. A consumed reference emits a
/// marker before its guard. An unconsumed reference still contains its original
/// ASCII spelling, so only its guard is removed.
pub(crate) fn fragment_key(parsed: &str) -> String {
    let mut out = String::with_capacity(parsed.len());
    let mut it = parsed.chars();
    while let Some(c) = it.next() {
        if c != MARK {
            out.push(c);
            continue;
        }
        match it.next() {
            Some(MARK) => {
                let guard = it.next();
                debug_assert_eq!(guard, Some(REFERENCE));
                out.extend([MARK, LITERAL]);
            },
            Some(REFERENCE) => {},
            Some(code) => out.extend([MARK, code]),
            None => unreachable!("fragment parser divided an encoded DOMString"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_surrogate_and_marker_neighbor_round_trips_without_aliasing() {
        for unit in 0xd800..=0xdfff {
            let input = [0xe000, unit, 0xe001, 0xe002, 0xe100, 0xe8ff, 0xfffd];
            let key = units_key(&input);
            assert_eq!(key_units(&key), input);
            assert_eq!(key_projection(&key), String::from_utf16_lossy(&input));
            assert_eq!(fragment_key(&fragment_source(&input)), key);
        }
        let paired = [0xd83d, 0xde80];
        assert_eq!(units_key(&paired), "🚀");
        assert_eq!(
            key_units(&scalar_key("\u{e000}🚀")),
            [0xe000, 0xd83d, 0xde80]
        );
    }
}
