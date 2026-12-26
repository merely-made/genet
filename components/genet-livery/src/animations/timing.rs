use livery::values::{AnimationDirection, AnimationFillMode};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Timing {
    pub delay_ms: f64,
    pub duration_ms: f64,
    pub count: f64,
    pub direction: AnimationDirection,
    pub fill: AnimationFillMode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Moment {
    pub progress: f64,
    pub before: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Before,
    Active,
    After,
}

impl Timing {
    fn active_ms(&self) -> f64 {
        if self.duration_ms == 0.0 || self.count == 0.0 {
            0.0
        } else {
            self.duration_ms * self.count
        }
    }

    pub(super) fn end_ms(&self) -> f64 {
        (self.delay_ms + self.active_ms()).max(0.0)
    }

    fn phase(&self, at_ms: f64) -> Phase {
        let end = self.end_ms();
        if at_ms < self.delay_ms.clamp(0.0, end) {
            Phase::Before
        } else if at_ms >= end {
            Phase::After
        } else {
            Phase::Active
        }
    }

    pub(super) fn at(&self, at_ms: f64) -> Option<Moment> {
        let phase = self.phase(at_ms);
        let active_ms = self.active_ms();
        let elapsed = match phase {
            Phase::Before if self.fill.fills_before() => 0.0,
            Phase::After if self.fill.fills_after() => {
                (at_ms - self.delay_ms).clamp(0.0, active_ms)
            },
            Phase::Active => at_ms - self.delay_ms,
            Phase::Before | Phase::After => return None,
        };
        let rounds = match (self.duration_ms == 0.0, phase) {
            (false, _) => elapsed / self.duration_ms,
            (true, Phase::Before) => 0.0,
            (true, _) => self.count,
        };
        let share = if rounds.is_infinite() {
            0.0
        } else {
            rounds.fract()
        };
        let ends_a_round =
            share == 0.0 && phase != Phase::Before && elapsed == active_ms && self.count != 0.0;
        let (share, round) = match ends_a_round {
            true => (1.0, (rounds - 1.0).max(0.0)),
            false => (share, rounds.floor()),
        };
        let even = rounds.is_infinite() || round % 2.0 == 0.0;
        let forwards = match self.direction {
            AnimationDirection::Normal => true,
            AnimationDirection::Reverse => false,
            AnimationDirection::Alternate => even,
            AnimationDirection::AlternateReverse => !even || rounds.is_infinite(),
        };
        Some(Moment {
            progress: if forwards { share } else { 1.0 - share },
            before: phase
                == match forwards {
                    true => Phase::Before,
                    false => Phase::After,
                },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Clock {
    Runs { since_ms: f64 },
    Held { at_ms: f64 },
}

impl Clock {
    pub(super) fn new(now_ms: f64, runs: bool) -> Self {
        Self::Held { at_ms: 0.0 }.playing(now_ms, runs)
    }

    pub(super) fn time(self, now_ms: f64) -> f64 {
        match self {
            Self::Runs { since_ms } => now_ms - since_ms,
            Self::Held { at_ms } => at_ms,
        }
    }

    pub(super) fn playing(self, now_ms: f64, runs: bool) -> Self {
        match (self, runs) {
            (Self::Held { at_ms }, true) => Self::Runs {
                since_ms: now_ms - at_ms,
            },
            (Self::Runs { .. }, false) => Self::Held {
                at_ms: self.time(now_ms),
            },
            (same, _) => same,
        }
    }

    pub(super) fn held_to(self, now_ms: f64, end_ms: f64) -> Self {
        match self {
            Self::Runs { .. } if self.time(now_ms) > end_ms => Self::Runs {
                since_ms: now_ms - end_ms,
            },
            same => same,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONCE: Timing = Timing {
        delay_ms: 0.0,
        duration_ms: 100.0,
        count: 1.0,
        direction: AnimationDirection::Normal,
        fill: AnimationFillMode::Both,
    };

    #[track_caller]
    fn passes(timing: Timing, expected: &[(f64, f64)]) {
        for (at_ms, progress) in expected {
            let moment = timing.at(*at_ms).expect("the animation fills both ways");
            assert!(
                (moment.progress - progress).abs() < 1e-9,
                "{} instead of {progress} at {at_ms}ms",
                moment.progress
            );
        }
    }

    #[test]
    fn rounds_repeat_and_turn() {
        let turning = |direction| Timing {
            count: 3.0,
            direction,
            ..ONCE
        };
        let at = [0.0, 25.0, 125.0, 225.0, 300.0, 900.0];
        for (direction, expected) in [
            (
                AnimationDirection::Normal,
                [0.0, 0.25, 0.25, 0.25, 1.0, 1.0],
            ),
            (
                AnimationDirection::Reverse,
                [1.0, 0.75, 0.75, 0.75, 0.0, 0.0],
            ),
            (
                AnimationDirection::Alternate,
                [0.0, 0.25, 0.75, 0.25, 1.0, 1.0],
            ),
            (
                AnimationDirection::AlternateReverse,
                [1.0, 0.75, 0.25, 0.75, 0.0, 0.0],
            ),
        ] {
            let pairs: Vec<_> = at.into_iter().zip(expected).collect();
            passes(turning(direction), &pairs);
        }
    }

    #[test]
    fn a_part_of_a_round_stops_where_it_is() {
        let rounds = |count, direction| Timing {
            count,
            direction,
            ..ONCE
        };
        passes(rounds(1.5, AnimationDirection::Normal), &[(1_000.0, 0.5)]);
        passes(rounds(3.25, AnimationDirection::Normal), &[(1_000.0, 0.25)]);
        passes(rounds(0.75, AnimationDirection::Normal), &[(1_000.0, 0.75)]);
        passes(
            rounds(1.75, AnimationDirection::Alternate),
            &[(1_000.0, 0.25)],
        );
        passes(
            rounds(2.0, AnimationDirection::Alternate),
            &[(1_000.0, 0.0)],
        );
        passes(rounds(0.0, AnimationDirection::Normal), &[(1_000.0, 0.0)]);
        passes(rounds(0.0, AnimationDirection::Reverse), &[(1_000.0, 1.0)]);
    }

    #[test]
    fn nothing_shows_outside_unless_it_fills() {
        let with = |fill| Timing {
            delay_ms: 50.0,
            fill,
            ..ONCE
        };
        let shows = |fill| [0.0, 100.0, 200.0].map(|at| with(fill).at(at).is_some());
        assert_eq!(shows(AnimationFillMode::None), [false, true, false]);
        assert_eq!(shows(AnimationFillMode::Backwards), [true, true, false]);
        assert_eq!(shows(AnimationFillMode::Forwards), [false, true, true]);
        assert_eq!(shows(AnimationFillMode::Both), [true, true, true]);
    }

    #[test]
    fn a_time_of_zero_is_over_at_once() {
        let nothing = Timing {
            duration_ms: 0.0,
            count: f64::INFINITY,
            ..ONCE
        };
        assert_eq!(nothing.end_ms(), 0.0);
        passes(nothing, &[(0.0, 1.0)]);
        let early = Timing {
            delay_ms: -300.0,
            ..ONCE
        };
        assert_eq!(early.end_ms(), 0.0);
        passes(early, &[(0.0, 1.0)]);
    }

    #[test]
    fn the_side_before_the_first_keyframe_follows_the_direction() {
        let late = |direction| Timing {
            delay_ms: 50.0,
            direction,
            ..ONCE
        };
        let before = |timing: Timing| [0.0, 100.0, 200.0].map(|at| timing.at(at).unwrap().before);
        assert_eq!(
            before(late(AnimationDirection::Normal)),
            [true, false, false]
        );
        assert_eq!(
            before(late(AnimationDirection::Reverse)),
            [false, false, true]
        );
    }

    #[test]
    fn a_paused_clock_goes_on_from_where_it_stopped() {
        let clock = Clock::new(1_000.0, true);
        assert_eq!(clock.time(1_040.0), 40.0);
        let held = clock.playing(1_040.0, false);
        assert_eq!(held.time(5_000.0), 40.0);
        assert_eq!(held.playing(5_000.0, true).time(5_010.0), 50.0);
        assert_eq!(clock.held_to(9_000.0, 100.0).time(9_010.0), 110.0);
    }
}
