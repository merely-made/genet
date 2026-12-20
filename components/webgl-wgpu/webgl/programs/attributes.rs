use super::*;

pub(super) fn assign_attribute_locations(
    reflection: &ProgramReflection,
    requested: &HashMap<String, u32>,
    limit: usize,
    essl300: bool,
) -> Option<Vec<Option<u32>>> {
    if reflection.attributes.len() > limit {
        return None;
    }
    let mut locations = vec![None; reflection.attributes.len()];
    let mut occupied = vec![false; limit];
    let mut automatic = Vec::new();
    let mut first = 0;
    for columns in reflection.attributes.chunk_by(|a, b| a.name == b.name) {
        let attribute = &columns[0];
        let slots = first..first + columns.len();
        first = slots.end;
        let active = reflection
            .active_attributes
            .iter()
            .any(|a| a.name == attribute.name);
        if !active && !essl300 {
            continue;
        }
        let explicit = reflection
            .explicit_attribute_locations
            .contains(&attribute.location);
        let assigned = if explicit {
            Some(attribute.location)
        } else {
            requested.get(&attribute.name).copied()
        };
        if let Some(base) = assigned {
            let range = occupied.get_mut(base as usize..base as usize + columns.len())?;
            if range.contains(&true) {
                return None;
            }
            range.fill(true);
            if active {
                for (column, slot) in locations[slots].iter_mut().enumerate() {
                    *slot = Some(base + column as u32);
                }
            }
        } else if active {
            automatic.push(slots);
        }
    }
    automatic.sort_by_key(|slots| std::cmp::Reverse(slots.len()));
    assign_free_columns(&mut locations, &mut occupied, &automatic).then_some(locations)
}

fn assign_free_columns(
    locations: &mut [Option<u32>],
    occupied: &mut [bool],
    pending: &[std::ops::Range<usize>],
) -> bool {
    let Some((slots, tail)) = pending.split_first() else {
        return true;
    };
    let count = slots.len();
    for base in 0..=occupied.len() - count {
        if (base != 0 && !occupied[base - 1]) || occupied[base..base + count].contains(&true) {
            continue;
        }
        occupied[base..base + count].fill(true);
        if assign_free_columns(locations, occupied, tail) {
            for (column, slot) in locations[slots.clone()].iter_mut().enumerate() {
                *slot = Some((base + column) as u32);
            }
            return true;
        }
        occupied[base..base + count].fill(false);
    }
    false
}
