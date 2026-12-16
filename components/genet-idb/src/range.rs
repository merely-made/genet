/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Key ranges over encoded keys. <https://w3c.github.io/IndexedDB/#range-construct>

use std::ops::Bound;

use crate::key::KeyBytes;

/// One end of a range: absent (unbounded), or a key and whether it is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub key: KeyBytes,
    pub open: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyRange {
    pub lower: Option<Edge>,
    pub upper: Option<Edge>,
}

/// Why a range cannot be built (`DataError` in the binding).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeError {
    LowerAboveUpper,
    EmptyOpenPoint,
}

impl KeyRange {
    pub fn unbounded() -> Self {
        Self::default()
    }

    pub fn only(key: KeyBytes) -> Self {
        let edge = Edge { key, open: false };
        Self {
            lower: Some(edge.clone()),
            upper: Some(edge),
        }
    }

    /// `IDBKeyRange.bound`'s checks: lower must not exceed upper, and equal
    /// ends must both be closed.
    ///
    /// # Errors
    ///
    /// [`RangeError`] for the bounds `IDBKeyRange.bound` rejects.
    pub fn new(lower: Option<Edge>, upper: Option<Edge>) -> Result<Self, RangeError> {
        if let (Some(low), Some(high)) = (&lower, &upper) {
            if low.key > high.key {
                return Err(RangeError::LowerAboveUpper);
            }
            if low.key == high.key && (low.open || high.open) {
                return Err(RangeError::EmptyOpenPoint);
            }
        }
        Ok(Self { lower, upper })
    }

    /// "Key in range".
    pub fn contains(&self, key: &KeyBytes) -> bool {
        let above = match &self.lower {
            None => true,
            Some(edge) if edge.open => key > &edge.key,
            Some(edge) => key >= &edge.key,
        };
        let below = match &self.upper {
            None => true,
            Some(edge) if edge.open => key < &edge.key,
            Some(edge) => key <= &edge.key,
        };
        above && below
    }

    /// Byte bounds for an ordered store whose keys are `prefix ‖ key`.
    ///
    /// The upper bound of a closed edge must also admit `prefix ‖ key ‖ more`
    /// for index entries (`index key ‖ primary key`), so it becomes "everything
    /// that starts with `prefix ‖ key`" via the successor of that byte string.
    pub fn byte_bounds(&self, prefix: &[u8], suffixed: bool) -> (Bound<Vec<u8>>, Bound<Vec<u8>>) {
        let join = |key: &KeyBytes| {
            let mut out = prefix.to_vec();
            out.extend_from_slice(&key.0);
            out
        };
        let lower = match &self.lower {
            None => Bound::Included(prefix.to_vec()),
            Some(edge) if edge.open && suffixed => match successor(&join(&edge.key)) {
                Some(next) => Bound::Included(next),
                None => Bound::Unbounded,
            },
            Some(edge) if edge.open => Bound::Excluded(join(&edge.key)),
            Some(edge) => Bound::Included(join(&edge.key)),
        };
        let upper = match &self.upper {
            None => successor(prefix).map_or(Bound::Unbounded, Bound::Excluded),
            Some(edge) if edge.open => Bound::Excluded(join(&edge.key)),
            Some(edge) if suffixed => {
                successor(&join(&edge.key)).map_or(Bound::Unbounded, Bound::Excluded)
            },
            Some(edge) => Bound::Included(join(&edge.key)),
        };
        (lower, upper)
    }
}

/// The least byte string greater than every string that starts with `bytes`,
/// or `None` if there is none (all `0xFF`).
pub fn successor(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = bytes.to_vec();
    while let Some(last) = out.pop() {
        if last < 0xFF {
            out.push(last + 1);
            return Some(out);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key::Key;

    fn n(v: f64) -> KeyBytes {
        Key::Number(v).encode()
    }

    #[test]
    fn construction_checks() {
        let edge = |v, open| Some(Edge { key: n(v), open });
        assert_eq!(
            KeyRange::new(edge(2.0, false), edge(1.0, false)),
            Err(RangeError::LowerAboveUpper)
        );
        assert_eq!(
            KeyRange::new(edge(1.0, true), edge(1.0, false)),
            Err(RangeError::EmptyOpenPoint)
        );
        assert!(KeyRange::new(edge(1.0, false), edge(1.0, false)).is_ok());
    }

    #[test]
    fn contains_respects_open_ends() {
        let range = KeyRange::new(
            Some(Edge {
                key: n(1.0),
                open: true,
            }),
            Some(Edge {
                key: n(3.0),
                open: false,
            }),
        )
        .unwrap();
        assert!(!range.contains(&n(1.0)));
        assert!(range.contains(&n(2.0)));
        assert!(range.contains(&n(3.0)));
        assert!(!range.contains(&n(3.5)));
    }

    #[test]
    fn suffixed_bounds_cover_index_entries() {
        let range = KeyRange::only(n(2.0));
        let (low, high) = range.byte_bounds(&[9], true);
        let mut entry = vec![9];
        entry.extend_from_slice(&n(2.0).0);
        entry.extend_from_slice(&n(100.0).0);
        let within = |bytes: &Vec<u8>| {
            (match &low {
                Bound::Included(b) => bytes >= b,
                Bound::Excluded(b) => bytes > b,
                Bound::Unbounded => true,
            }) && (match &high {
                Bound::Included(b) => bytes <= b,
                Bound::Excluded(b) => bytes < b,
                Bound::Unbounded => true,
            })
        };
        assert!(within(&entry));
        let mut other = vec![9];
        other.extend_from_slice(&n(3.0).0);
        assert!(!within(&other));
    }
}
