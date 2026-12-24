use std::sync::LazyLock;

use crate::PropertyId;

const WORD: usize = u128::BITS as usize;

static INHERITED: LazyLock<PropertySet> = LazyLock::new(|| {
    let mut inherited = PropertySet::default();
    for property in PropertyId::ALL {
        if property.metadata().inherited {
            inherited.insert(*property);
        }
    }
    inherited
});

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PropertySet([u128; 2]);

impl PropertySet {
    pub fn inherited() -> Self {
        *INHERITED
    }

    pub fn insert(&mut self, property: PropertyId) {
        self.0[property as usize / WORD] |= 1 << (property as usize % WORD);
    }

    pub fn remove(&mut self, property: PropertyId) {
        self.0[property as usize / WORD] &= !(1 << (property as usize % WORD));
    }

    pub fn contains(self, property: PropertyId) -> bool {
        self.0[property as usize / WORD] & (1 << (property as usize % WORD)) != 0
    }

    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    pub fn without(self, other: Self) -> Self {
        Self(std::array::from_fn(|word| self.0[word] & !other.0[word]))
    }

    pub fn iter(self) -> impl Iterator<Item = PropertyId> {
        self.0.into_iter().enumerate().flat_map(|(word, mut left)| {
            std::iter::from_fn(move || {
                let bit = left.trailing_zeros() as usize;
                left &= left.wrapping_sub(1);
                (bit < WORD).then(|| PropertyId::ALL[word * WORD + bit])
            })
        })
    }
}
