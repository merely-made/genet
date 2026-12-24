use std::hash::Hash;

use crate::BoxId;
use crate::id_hash::{IdMap, IdSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridAxisGeometry {
    pub sizes: Box<[f32]>,
    pub line_names: Box<[Box<[Box<str>]>]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridGeometry {
    pub columns: GridAxisGeometry,
    pub rows: GridAxisGeometry,
}

impl GridAxisGeometry {
    pub fn names(&self, line: usize) -> &[Box<str>] {
        self.line_names.get(line).map_or(&[], |names| names)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct GridGeometryTable<K = BoxId>(IdMap<K, GridGeometry>);

impl<K: Eq + Hash> PartialEq for GridGeometryTable<K> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<K> Default for GridGeometryTable<K> {
    fn default() -> Self {
        Self(IdMap::default())
    }
}

impl<K: Copy + Eq + Hash> GridGeometryTable<K> {
    pub(crate) fn get(&self, box_id: K) -> Option<&GridGeometry> {
        self.0.get(&box_id)
    }

    pub(crate) fn insert(&mut self, box_id: K, geometry: GridGeometry) {
        self.0.insert(box_id, geometry);
    }

    pub(crate) fn forget(&mut self, retired: &IdSet<K>) {
        self.0.retain(|box_id, _| !retired.contains(box_id));
    }

    pub(crate) fn copy_from(&mut self, source: &Self, incoming: &IdSet<K>) {
        for box_id in incoming {
            if let Some(geometry) = source.get(*box_id) {
                self.insert(*box_id, geometry.clone());
            }
        }
    }

    pub(crate) fn replace(&mut self, retired: &IdSet<K>, incoming: &IdSet<K>, replacement: &Self) {
        self.forget(retired);
        self.forget(incoming);
        self.copy_from(replacement, incoming);
    }

    pub(crate) fn renumber(&mut self, box_ids: &IdMap<K, K>) {
        self.0 = std::mem::take(&mut self.0)
            .into_iter()
            .filter_map(|(box_id, geometry)| Some((*box_ids.get(&box_id)?, geometry)))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(columns: &[f32]) -> GridGeometry {
        GridGeometry {
            columns: GridAxisGeometry {
                sizes: columns.into(),
                line_names: Box::default(),
            },
            rows: GridAxisGeometry::default(),
        }
    }

    #[test]
    fn a_replacement_drops_retired_records_and_takes_incoming_ones() {
        let (kept, retired, incoming) = (1_u32, 2, 3);
        let mut table = GridGeometryTable::<u32>::default();
        table.insert(kept, geometry(&[1.0]));
        table.insert(retired, geometry(&[2.0]));
        table.insert(incoming, geometry(&[3.0]));
        let mut replacement = GridGeometryTable::default();
        replacement.insert(incoming, geometry(&[4.0]));
        replacement.insert(kept, geometry(&[5.0]));
        table.replace(
            &IdSet::from_iter([retired]),
            &IdSet::from_iter([incoming]),
            &replacement,
        );
        assert_eq!(table.get(kept), Some(&geometry(&[1.0])));
        assert_eq!(table.get(retired), None);
        assert_eq!(table.get(incoming), Some(&geometry(&[4.0])));
    }

    #[test]
    fn renumbering_follows_the_map_and_drops_unmapped_boxes() {
        let mut table = GridGeometryTable::<u32>::default();
        table.insert(1, geometry(&[1.0]));
        table.insert(2, geometry(&[2.0]));
        table.renumber(&IdMap::from_iter([(1, 7)]));
        assert_eq!(table.get(7), Some(&geometry(&[1.0])));
        assert_eq!(table.get(1), None);
        assert_eq!(table.get(2), None);
    }
}
