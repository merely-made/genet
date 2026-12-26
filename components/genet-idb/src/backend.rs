use std::collections::BTreeMap;
use std::ops::Bound;

use crate::error::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Reverse,
}

pub type Entry = (Vec<u8>, Vec<u8>);

pub type Batch = BTreeMap<Vec<u8>, Option<Vec<u8>>>;

pub trait Backend: Send {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, Error>;

    fn seek(
        &self,
        lower: Bound<&[u8]>,
        upper: Bound<&[u8]>,
        direction: Direction,
    ) -> Result<Option<Entry>, Error>;

    fn commit(&mut self, batch: &Batch) -> Result<(), Error>;

    fn held_in_memory(&self) -> u64 {
        0
    }
}

pub(crate) fn grown(batch: &Batch) -> u64 {
    let written = batch
        .iter()
        .filter_map(|(key, value)| Some(key.len() + value.as_ref()?.len()));
    written.sum::<usize>() as u64
}

#[derive(Debug, Default)]
pub struct MemoryBackend {
    entries: BTreeMap<Vec<u8>, Vec<u8>>,
    bytes: u64,
}

impl MemoryBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn first_in<'a, V>(
    map: &'a BTreeMap<Vec<u8>, V>,
    lower: Bound<&[u8]>,
    upper: Bound<&[u8]>,
    direction: Direction,
) -> Option<(&'a Vec<u8>, &'a V)> {
    if let (Bound::Included(l) | Bound::Excluded(l), Bound::Included(u) | Bound::Excluded(u)) =
        (lower, upper)
    {
        if l > u
            || (l == u
                && !(matches!(lower, Bound::Included(_)) && matches!(upper, Bound::Included(_))))
        {
            return None;
        }
    }
    let mut range = map.range::<[u8], _>((lower, upper));
    match direction {
        Direction::Forward => range.next(),
        Direction::Reverse => range.next_back(),
    }
}

impl Backend for MemoryBackend {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.entries.get(key).cloned())
    }

    fn seek(
        &self,
        lower: Bound<&[u8]>,
        upper: Bound<&[u8]>,
        direction: Direction,
    ) -> Result<Option<Entry>, Error> {
        Ok(first_in(&self.entries, lower, upper, direction).map(|(k, v)| (k.clone(), v.clone())))
    }

    fn commit(&mut self, batch: &Batch) -> Result<(), Error> {
        for (key, value) in batch {
            let old = match value {
                Some(value) => {
                    self.bytes += (key.len() + value.len()) as u64;
                    self.entries.insert(key.clone(), value.clone())
                },
                None => self.entries.remove(key),
            };
            self.bytes -= old.map_or(0, |old| (key.len() + old.len()) as u64);
        }
        Ok(())
    }

    fn held_in_memory(&self) -> u64 {
        self.bytes
    }
}

#[derive(Debug, Default)]
pub struct Overlay {
    pub writes: Batch,
}

impl Overlay {
    pub fn put(&mut self, key: Vec<u8>, value: Vec<u8>) {
        self.writes.insert(key, Some(value));
    }

    pub fn delete(&mut self, key: Vec<u8>) {
        self.writes.insert(key, None);
    }

    pub fn get(&self, backend: &dyn Backend, key: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        match self.writes.get(key) {
            Some(value) => Ok(value.clone()),
            None => backend.get(key),
        }
    }

    pub fn seek(
        &self,
        backend: &dyn Backend,
        lower: Bound<&[u8]>,
        upper: Bound<&[u8]>,
        direction: Direction,
    ) -> Result<Option<Entry>, Error> {
        let mut low: Bound<Vec<u8>> = lower.map(<[u8]>::to_vec);
        let mut high: Bound<Vec<u8>> = upper.map(<[u8]>::to_vec);
        loop {
            let (l, h) = (
                low.as_ref().map(Vec::as_slice),
                high.as_ref().map(Vec::as_slice),
            );
            let stored = backend.seek(l, h, direction)?;
            let pending = first_in(&self.writes, l, h, direction);
            let Some((key, value)) = pending else {
                return Ok(stored);
            };
            let shadows = match (&stored, direction) {
                (None, _) => true,
                (Some((sk, _)), Direction::Forward) => key <= sk,
                (Some((sk, _)), Direction::Reverse) => key >= sk,
            };
            if !shadows {
                return Ok(stored);
            }
            if let Some(value) = value {
                return Ok(Some((key.clone(), value.clone())));
            }
            match direction {
                Direction::Forward => low = Bound::Excluded(key.clone()),
                Direction::Reverse => high = Bound::Excluded(key.clone()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(k: &[u8], v: &[u8]) -> Option<Entry> {
        Some((k.to_vec(), v.to_vec()))
    }

    #[test]
    fn overlay_merges_and_hides() {
        let mut backend = MemoryBackend::new();
        let mut batch = Batch::new();
        for k in [1u8, 3, 5] {
            batch.insert(vec![k], Some(vec![k]));
        }
        backend.commit(&batch).unwrap();
        let mut overlay = Overlay::default();
        overlay.delete(vec![3]);
        overlay.put(vec![4], vec![40]);
        overlay.put(vec![5], vec![50]);
        let all = (Bound::Unbounded, Bound::Unbounded);
        assert_eq!(
            overlay
                .seek(&backend, all.0, all.1, Direction::Forward)
                .unwrap(),
            entry(&[1], &[1])
        );
        let after_one = Bound::Excluded(&[1u8][..]);
        assert_eq!(
            overlay
                .seek(&backend, after_one, Bound::Unbounded, Direction::Forward)
                .unwrap(),
            entry(&[4], &[40])
        );
        assert_eq!(
            overlay
                .seek(&backend, all.0, all.1, Direction::Reverse)
                .unwrap(),
            entry(&[5], &[50])
        );
        let below_four = Bound::Excluded(&[4u8][..]);
        assert_eq!(
            overlay
                .seek(&backend, Bound::Unbounded, below_four, Direction::Reverse)
                .unwrap(),
            entry(&[1], &[1])
        );
        assert_eq!(overlay.get(&backend, &[3]).unwrap(), None);
        backend.commit(&overlay.writes).unwrap();
        assert_eq!(backend.len(), 3);
        assert_eq!(backend.get(&[5]).unwrap(), Some(vec![50]));
    }

    #[test]
    fn empty_and_inverted_bounds_find_nothing() {
        let backend = MemoryBackend::new();
        let two = [2u8];
        let one = [1u8];
        assert_eq!(
            backend
                .seek(
                    Bound::Included(&two),
                    Bound::Included(&one),
                    Direction::Forward
                )
                .unwrap(),
            None
        );
        assert_eq!(
            backend
                .seek(
                    Bound::Excluded(&one),
                    Bound::Excluded(&one),
                    Direction::Forward
                )
                .unwrap(),
            None
        );
    }
}
