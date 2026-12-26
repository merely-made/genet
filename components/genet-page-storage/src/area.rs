use std::sync::Arc;

use indexmap::IndexMap;

pub type Text = Arc<[u16]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full {
    pub limit: usize,
    pub needed: usize,
}

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Full { limit, needed } = self;
        write!(f, "the page needs {needed} of {limit} characters")
    }
}

impl std::error::Error for Full {}

#[derive(Clone, Debug, Default)]
pub struct Area {
    items: IndexMap<Text, Text>,
    units: usize,
}

impl Area {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn units(&self) -> usize {
        self.units
    }

    pub fn get(&self, name: &[u16]) -> Option<&Text> {
        self.items.get(name)
    }

    pub fn name(&self, index: usize) -> Option<&Text> {
        self.items.get_index(index).map(|(name, _)| name)
    }

    pub fn names(&self) -> impl Iterator<Item = &Text> {
        self.items.keys()
    }

    /// # Errors
    ///
    /// Returns how much room the write needs when that is more than `limit`.
    pub fn set(&mut self, name: &[u16], value: &[u16], limit: usize) -> Result<Written, Full> {
        let old = self.items.get(name);
        if old.is_some_and(|old| **old == *value) {
            return Ok(Written::Same);
        }
        let before = old.map_or(0, |old| name.len() + old.len());
        let needed = self.units - before + name.len() + value.len();
        if needed > limit && needed > self.units {
            return Err(Full { limit, needed });
        }
        self.units = needed;
        let value: Text = value.into();
        if let Some(place) = self.items.get_mut(name) {
            let old = std::mem::replace(place, value.clone());
            let (name, _) = self.items.get_key_value(name).expect("just found");
            return Ok(Written::New {
                name: name.clone(),
                old: Some(old),
                value,
            });
        }
        let name: Text = name.into();
        self.items.insert(name.clone(), value.clone());
        Ok(Written::New {
            name,
            old: None,
            value,
        })
    }

    pub fn remove(&mut self, name: &[u16]) -> Option<(Text, Text)> {
        let (name, old) = self.items.swap_remove_entry(name)?;
        self.units -= name.len() + old.len();
        Some((name, old))
    }

    pub fn clear(&mut self) -> bool {
        self.units = 0;
        !std::mem::take(&mut self.items).is_empty()
    }
}

impl FromIterator<(Text, Text)> for Area {
    fn from_iter<I: IntoIterator<Item = (Text, Text)>>(items: I) -> Self {
        let items: IndexMap<Text, Text> = items.into_iter().collect();
        let units = items
            .iter()
            .map(|(name, value)| name.len() + value.len())
            .sum();
        Self { items, units }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    Same,
    New {
        name: Text,
        old: Option<Text>,
        value: Text,
    },
}
