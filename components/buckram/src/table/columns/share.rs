use super::Column;

const GUESSES: usize = 4;

fn guesses(column: &Column, target: f32) -> [f32; GUESSES] {
    let Column { min, max, .. } = *column;
    if column.dropped {
        [0.0; GUESSES]
    } else if column.percentage > 0.0 {
        let share = (column.percentage * target).max(min);
        [min, share, share, share]
    } else if column.constrained {
        [min, min, max, max]
    } else {
        [min, min, min, max]
    }
}

pub(super) fn share_among_columns(
    columns: &[Column],
    target: f32,
    grows_constrained: bool,
    sizes: &mut Vec<f32>,
) {
    let mut totals = [0.0_f32; GUESSES];
    for column in columns {
        for (total, size) in totals.iter_mut().zip(guesses(column, target)) {
            *total += size;
        }
    }
    let above = totals.iter().position(|total| *total >= target);
    let guess = above.unwrap_or(GUESSES - 1);
    sizes.clear();
    sizes.extend(columns.iter().map(|column| guesses(column, target)[guess]));
    if above.is_none() {
        let rest = target - totals[guess];
        let _ = grow(columns, rest, sizes, |column| {
            automatic(column) * column.max
        }) || grow(columns, rest, sizes, automatic)
            || (grows_constrained
                && (grow(columns, rest, sizes, |column| {
                    constrained(column) * column.max
                }) || grow(columns, rest, sizes, constrained)))
            || grow(columns, rest, sizes, |column| column.percentage);
    } else if guess > 0 && totals[guess] > target {
        let weight = (target - totals[guess - 1]) / (totals[guess] - totals[guess - 1]);
        for (size, column) in sizes.iter_mut().zip(columns) {
            let smaller = guesses(column, target)[guess - 1];
            *size = smaller + (*size - smaller) * weight;
        }
    }
}

pub(super) fn share_among_fixed_columns(columns: &[Column], target: f32, sizes: &mut Vec<f32>) {
    let by_percentage = |column: &Column| {
        if column.percentage > 0.0 {
            (column.percentage * target + column.percentage_edges).max(column.min)
        } else {
            0.0
        }
    };
    let constrained_total = columns
        .iter()
        .map(|column| constrained(column) * column.max)
        .sum::<f32>();
    let percentage_total = columns.iter().map(by_percentage).sum::<f32>();
    let room = (target - constrained_total).max(0.0);
    let scale = if percentage_total > room {
        room / percentage_total
    } else {
        1.0
    };
    sizes.clear();
    sizes.extend(
        columns
            .iter()
            .map(|column| constrained(column) * column.max + by_percentage(column) * scale),
    );
    let rest = room - percentage_total * scale;
    if rest > 0.0 {
        let _ = grow(columns, rest, sizes, automatic)
            || grow(columns, rest, sizes, |column| {
                constrained(column) * column.max
            })
            || grow(columns, rest, sizes, constrained)
            || grow(columns, rest, sizes, by_percentage);
    }
}

fn automatic(column: &Column) -> f32 {
    f32::from(!column.dropped && !column.constrained && column.percentage == 0.0)
}

fn constrained(column: &Column) -> f32 {
    f32::from(!column.dropped && column.constrained && column.percentage == 0.0)
}

fn grow(columns: &[Column], rest: f32, sizes: &mut [f32], weight: impl Fn(&Column) -> f32) -> bool {
    let total = columns.iter().map(&weight).sum::<f32>();
    if total <= 0.0 {
        return false;
    }
    for (size, column) in sizes.iter_mut().zip(columns) {
        *size += rest * weight(column) / total;
    }
    true
}
