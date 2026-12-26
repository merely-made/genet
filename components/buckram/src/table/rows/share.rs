use super::{Group, Row};

pub(super) fn grow_rows(rows: &mut [Row], target: f32, percentage_basis: Option<f32>) {
    let mut rest = target - rows.iter().map(|row| row.size).sum::<f32>();
    if rest <= 0.0 || rows.is_empty() {
        return;
    }
    let spans = percentage_basis.is_none();
    if let Some(basis) = percentage_basis {
        rest -= grow_up_to(rows, rest, |row| row.percentage * basis);
        if rest <= 0.0 {
            return;
        }
    }
    let is_free = |row: &Row| !row.constrained && (spans || row.percentage == 0.0);
    let starts_span = |row: &Row| f32::from(row.starts_span);
    if spans && grow(&mut rows[1..], rest, starts_span) {
        return;
    }
    if grow(rows, rest, |row| if is_free(row) { row.size } else { 0.0 }) {
        return;
    }
    let is_empty = |row: &Row| row.size == 0.0;
    if spans {
        if rows.iter().all(is_empty)
            && let Some(last) = rows.last_mut()
        {
            last.size = rest;
            return;
        }
    } else if grow(rows, rest, |row| f32::from(is_empty(row) && is_free(row)))
        || grow(rows, rest, |row| f32::from(is_empty(row)))
    {
        return;
    }
    grow(rows, rest, |row| row.size);
}

pub(super) fn grow_groups(groups: &mut [Group], target: f32) {
    let mut rest = target - groups.iter().map(|group| group.size).sum::<f32>();
    if rest <= 0.0 {
        return;
    }
    rest -= grow_up_to(groups, rest, |group| group.percentage * target);
    if rest <= 0.0 {
        return;
    }
    let has_body = groups.iter().any(|group| group.is_body);
    let rank = |group: &Group| {
        if has_body && !group.is_body {
            3
        } else if group.percentage > 0.0 {
            2
        } else {
            usize::from(group.constrained)
        }
    };
    let first = groups.iter().map(rank).min();
    let grows = |group: &Group| Some(rank(group)) == first;
    let _ = grow(
        groups,
        rest,
        |group| if grows(group) { group.size } else { 0.0 },
    ) || grow(groups, rest, |group| f32::from(grows(group)));
}

trait Grows {
    fn size(&mut self) -> &mut f32;
}

impl Grows for Row {
    fn size(&mut self) -> &mut f32 {
        &mut self.size
    }
}

impl Grows for Group {
    fn size(&mut self) -> &mut f32 {
        &mut self.size
    }
}

fn grow<T: Grows>(items: &mut [T], rest: f32, weight: impl Fn(&T) -> f32) -> bool {
    let total = items.iter().map(&weight).sum::<f32>();
    if total <= 0.0 {
        return false;
    }
    for item in items {
        let share = rest * weight(item) / total;
        *item.size() += share;
    }
    true
}

fn grow_up_to<T: Grows>(items: &mut [T], rest: f32, wanted: impl Fn(&T) -> f32) -> f32 {
    let mut missing = |item: &mut T| (wanted(item) - *item.size()).max(0.0);
    let total = items.iter_mut().map(&mut missing).sum::<f32>();
    if total <= 0.0 {
        return 0.0;
    }
    let grown = total.min(rest);
    for item in items {
        let share = grown * missing(item) / total;
        *item.size() += share;
    }
    grown
}
