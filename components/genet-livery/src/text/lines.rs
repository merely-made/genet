use buckram::FloatLineConstraints;
use parley::layout::{BreakLines, BreakReason, LineBreakData, YieldData};

use super::{Brush, InlineAtom};

const LINE_FIT_TOLERANCE: f32 = 1.0 / 64.0;
const MOST_FLOAT_BANDS: usize = 32;

#[derive(Clone, Copy)]
pub(super) struct LineIndent {
    pub(super) amount: f32,
    pub(super) each_line: bool,
    pub(super) hanging: bool,
}

impl LineIndent {
    pub(super) fn after(self, previous: Option<BreakReason>) -> f32 {
        let first =
            previous.is_none() || (self.each_line && previous == Some(BreakReason::Explicit));
        if first ^ self.hanging {
            self.amount
        } else {
            0.0
        }
    }
}

pub(super) fn break_inline_lines<Id>(
    layout: &mut parley::Layout<Brush>,
    atoms: &[InlineAtom<Id>],
    width: f32,
    wraps: bool,
    indent: LineIndent,
    constraints: Option<&FloatLineConstraints>,
) {
    let bounded = width.is_finite() && width >= 0.0;
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_layout_max_advance(f32::INFINITY);
    let mut previous = None;
    if let Some(constraints) = constraints.filter(|_| bounded) {
        while let Some(line) = break_line_beside_floats(
            &mut breaker,
            atoms,
            wraps,
            indent.after(previous),
            constraints,
        ) {
            previous = Some(line.reason);
        }
    } else {
        let width = if bounded && wraps { width } else { f32::MAX };
        while let Some(line) = break_line(&mut breaker, atoms, width, indent.after(previous)) {
            previous = Some(line.reason);
        }
    }
    breaker.finish();
}

fn break_line_beside_floats<Id>(
    breaker: &mut BreakLines<'_, Brush>,
    atoms: &[InlineAtom<Id>],
    wraps: bool,
    indent: f32,
    constraints: &FloatLineConstraints,
) -> Option<LineBreakData> {
    let start = breaker.state().clone();
    let mut line_top = breaker.committed_y() as f32;
    let mut available = constraints.horizontal_physical_space(line_top, 0.0);
    let mut tries = 0;
    loop {
        tries += 1;
        let settled = tries == MOST_FLOAT_BANDS;
        let state = breaker.state_mut();
        state.set_line_x(available.inline_start);
        state.set_line_y(f64::from(line_top));
        let width = if wraps {
            available.inline_size
        } else {
            f32::INFINITY
        };
        let line = break_line(breaker, atoms, width, indent)?;
        let height = line.line_height.max(0.0);

        let spanning = constraints.horizontal_physical_space(line_top, height);
        let narrower = (spanning.inline_start - available.inline_start).abs() > 0.01
            || (spanning.inline_size - available.inline_size).abs() > 0.01;
        if narrower && !settled {
            breaker.revert_to(start.clone());
            available = spanning;
            continue;
        }

        let content = line.advance - line.trailing_whitespace;
        if content > available.inline_size + LINE_FIT_TOLERANCE
            && !settled
            && let Some(next_top) = constraints.next_wider_block_start(line_top, height, content)
        {
            breaker.revert_to(start.clone());
            line_top = next_top;
            available = constraints.horizontal_physical_space(line_top, height);
            continue;
        }
        return Some(line);
    }
}

fn break_line<Id>(
    breaker: &mut BreakLines<'_, Brush>,
    atoms: &[InlineAtom<Id>],
    width: f32,
    indent: f32,
) -> Option<LineBreakData> {
    let start = breaker.state().clone();
    let mut most = width + LINE_FIT_TOLERANCE;
    breaker.state_mut().set_line_max_advance(most);
    loop {
        match breaker.break_next()? {
            YieldData::InlineBoxBreak(empty) => {
                let height = usize::try_from(empty.inline_box_id)
                    .ok()
                    .and_then(|index| atoms.get(index))
                    .map_or(0.0, |atom| atom.line_box_height);
                breaker
                    .state_mut()
                    .append_inline_box_to_line(empty.advance, height);
            },
            YieldData::LineBreak(line) => {
                let used = line.advance + indent;
                if line.reason == BreakReason::Emergency && used > most {
                    breaker.revert_to(start.clone());
                    most = used + LINE_FIT_TOLERANCE;
                    breaker.state_mut().set_line_max_advance(most);
                    continue;
                }
                if width < f32::MAX {
                    breaker.set_prior_line_width(width);
                }
                return Some(line);
            },
            YieldData::MaxHeightExceeded(_) => return None,
        }
    }
}
