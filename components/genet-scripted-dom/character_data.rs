// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

/// A DOMString preserves every UTF-16 code unit. Scalar-only readers borrow
/// UTF-8 with U+FFFD for each unpaired surrogate. Ordinary text needs one
/// allocation; only a value with an unpaired surrogate retains both forms.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CharacterData(Repr);

#[derive(Clone, Debug, Eq, PartialEq)]
enum Repr {
    Scalar(String),
    Unpaired(Box<NonScalar>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct NonScalar {
    units: Box<[u16]>,
    scalar: String,
}

impl CharacterData {
    pub fn from_units(units: Vec<u16>) -> Self {
        match String::from_utf16(&units) {
            Ok(text) => text.into(),
            Err(_) => {
                let scalar = String::from_utf16_lossy(&units);
                Self(Repr::Unpaired(Box::new(NonScalar {
                    units: units.into_boxed_slice(),
                    scalar,
                })))
            },
        }
    }

    pub(super) fn push_str(&mut self, suffix: &str) {
        match &mut self.0 {
            Repr::Scalar(text) => text.push_str(suffix),
            Repr::Unpaired(data) => {
                let mut units = std::mem::take(&mut data.units).into_vec();
                units.extend(suffix.encode_utf16());
                data.units = units.into_boxed_slice();
                data.scalar.push_str(suffix);
            },
        }
    }

    pub fn scalar_text(&self) -> &str {
        match &self.0 {
            Repr::Scalar(text) => text,
            Repr::Unpaired(data) => &data.scalar,
        }
    }

    pub fn non_scalar_units(&self) -> Option<&[u16]> {
        match &self.0 {
            Repr::Scalar(_) => None,
            Repr::Unpaired(data) => Some(&data.units),
        }
    }

    pub fn append_units_to(&self, dest: &mut Vec<u16>) {
        match &self.0 {
            Repr::Scalar(text) => dest.extend(text.encode_utf16()),
            Repr::Unpaired(data) => dest.extend_from_slice(&data.units),
        }
    }

    pub(super) fn heap_bytes(&self) -> usize {
        match &self.0 {
            Repr::Scalar(text) => text.capacity(),
            Repr::Unpaired(data) => {
                std::mem::size_of_val(&**data)
                    + std::mem::size_of_val(&*data.units)
                    + data.scalar.capacity()
            },
        }
    }
}

impl From<String> for CharacterData {
    fn from(value: String) -> Self {
        Self(Repr::Scalar(value))
    }
}

impl From<&str> for CharacterData {
    fn from(value: &str) -> Self {
        Self::from(value.to_owned())
    }
}
