// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! A grid container's used track geometry, retained beside its fragment so
//! CSSOM resolved values and later consumers read layout, not style.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::BoxId;

/// One axis of a laid-out grid: every track in grid order, implicit ones
/// included, and the names of each line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridAxisGeometry {
    /// Used size of each track (a collapsed `auto-fit` track is zero).
    pub sizes: Box<[f32]>,
    /// Names of each line of the full grid, `sizes.len() + 1` entries.
    /// Implicit lines carry no names.
    pub line_names: Box<[Box<[Box<str>]>]>,
}

/// The used geometry of a grid container, in its own column and row axes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridGeometry {
    pub columns: GridAxisGeometry,
    pub rows: GridAxisGeometry,
}

impl GridAxisGeometry {
    /// The names of grid line `line`, counted from the first track's start.
    pub fn names(&self, line: usize) -> &[Box<str>] {
        self.line_names.get(line).map_or(&[], |names| names)
    }
}

/// Grid geometry keyed by the container's box, kept in step with the
/// fragment tree through subtree replacement and box renumbering.
#[derive(Clone, Debug)]
pub(crate) struct GridGeometryTable<K = BoxId>(HashMap<K, GridGeometry>);

impl<K: Eq + Hash> PartialEq for GridGeometryTable<K> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<K> Default for GridGeometryTable<K> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Copy + Eq + Hash> GridGeometryTable<K> {
    pub(crate) fn get(&self, box_id: K) -> Option<&GridGeometry> {
        self.0.get(&box_id)
    }

    pub(crate) fn insert(&mut self, box_id: K, geometry: GridGeometry) {
        self.0.insert(box_id, geometry);
    }

    /// Drop the records of the boxes a subtree replacement retires or brings
    /// in, then take the incoming boxes' new records.
    pub(crate) fn replace(
        &mut self,
        retired: &HashSet<K>,
        incoming: &HashSet<K>,
        replacement: &Self,
    ) {
        self.0
            .retain(|box_id, _| !retired.contains(box_id) && !incoming.contains(box_id));
        for (box_id, geometry) in &replacement.0 {
            if incoming.contains(box_id) {
                self.0.insert(*box_id, geometry.clone());
            }
        }
    }

    pub(crate) fn renumber(&mut self, box_ids: &HashMap<K, K>) {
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
            &HashSet::from([retired]),
            &HashSet::from([incoming]),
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
        table.renumber(&HashMap::from([(1, 7)]));
        assert_eq!(table.get(7), Some(&geometry(&[1.0])));
        assert_eq!(table.get(1), None);
        assert_eq!(table.get(2), None);
    }
}
