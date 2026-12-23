use std::cmp::Ordering;
use std::ops::{Add, AddAssign, Range, Sub};

use crate::LogicalAxis;

pub const MAX_GRID_TRACKS: u16 = 10_000;
pub(crate) const MIN_LINE: i16 = -(MAX_GRID_TRACKS as i16);
pub(crate) const MAX_LINE: i16 = MAX_GRID_TRACKS as i16;

pub(crate) const fn other_axis(axis: LogicalAxis) -> LogicalAxis {
    match axis {
        LogicalAxis::Inline => LogicalAxis::Block,
        LogicalAxis::Block => LogicalAxis::Inline,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PerAxis<T> {
    pub inline: T,
    pub block: T,
}

impl<T> PerAxis<T> {
    pub const fn new(inline: T, block: T) -> Self {
        Self { inline, block }
    }

    pub const fn get(&self, axis: LogicalAxis) -> &T {
        match axis {
            LogicalAxis::Inline => &self.inline,
            LogicalAxis::Block => &self.block,
        }
    }

    pub fn get_mut(&mut self, axis: LogicalAxis) -> &mut T {
        match axis {
            LogicalAxis::Inline => &mut self.inline,
            LogicalAxis::Block => &mut self.block,
        }
    }
}

impl<T: Copy> PerAxis<T> {
    pub fn copied(&self, axis: LogicalAxis) -> T {
        *self.get(axis)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct LinePair<T> {
    pub start: T,
    pub end: T,
}

impl<T> LinePair<T> {
    pub const fn new(start: T, end: T) -> Self {
        Self { start, end }
    }

    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> LinePair<U> {
        LinePair::new(f(self.start), f(self.end))
    }
}

impl LinePair<OriginZeroLine> {
    pub(crate) fn span(self) -> u16 {
        (self.end.0 - self.start.0).max(0) as u16
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CssLine(pub i16);

impl CssLine {
    pub(crate) fn to_origin_zero(self, explicit_tracks: u16) -> Option<OriginZeroLine> {
        let explicit_lines = i32::from(explicit_tracks) + 1;
        let line = match self.0.cmp(&0) {
            Ordering::Greater => i32::from(self.0) - 1,
            Ordering::Less => i32::from(self.0) + explicit_lines,
            Ordering::Equal => return None,
        };
        Some(OriginZeroLine::clamped(line))
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct OriginZeroLine(pub i16);

impl OriginZeroLine {
    pub(crate) fn clamped(line: i32) -> Self {
        Self(line.clamp(MIN_LINE.into(), MAX_LINE.into()) as i16)
    }

    pub(crate) fn to_css(self, explicit_tracks: u16) -> CssLine {
        if self.0 >= 0 {
            CssLine(self.0 + 1)
        } else {
            CssLine(self.0 - explicit_tracks as i16 - 1)
        }
    }

    pub(crate) fn track_vec_index(self, counts: TrackCounts) -> Option<usize> {
        if self.0 < -(counts.negative_implicit as i16)
            || self.0 > (counts.explicit + counts.positive_implicit) as i16
        {
            return None;
        }
        Some(2 * (self.0 + counts.negative_implicit as i16) as usize)
    }

    pub(crate) fn implied_negative_tracks(self) -> u16 {
        if self.0 < 0 { self.0.unsigned_abs() } else { 0 }
    }

    pub(crate) fn implied_positive_tracks(self, explicit_tracks: u16) -> u16 {
        if self.0 > explicit_tracks as i16 {
            self.0 as u16 - explicit_tracks
        } else {
            0
        }
    }
}

impl Add for OriginZeroLine {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl Sub for OriginZeroLine {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

impl Add<u16> for OriginZeroLine {
    type Output = Self;
    fn add(self, rhs: u16) -> Self {
        Self(self.0 + rhs as i16)
    }
}

impl AddAssign<u16> for OriginZeroLine {
    fn add_assign(&mut self, rhs: u16) {
        self.0 += rhs as i16;
    }
}

impl Sub<u16> for OriginZeroLine {
    type Output = Self;
    fn sub(self, rhs: u16) -> Self {
        Self(self.0 - rhs as i16)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TrackCounts {
    pub negative_implicit: u16,
    pub explicit: u16,
    pub positive_implicit: u16,
}

impl TrackCounts {
    pub const fn new(negative_implicit: u16, explicit: u16, positive_implicit: u16) -> Self {
        Self {
            negative_implicit,
            explicit,
            positive_implicit,
        }
    }

    pub const fn len(self) -> usize {
        (self.negative_implicit + self.explicit + self.positive_implicit) as usize
    }

    pub const fn is_empty(self) -> bool {
        self.len() == 0
    }

    pub const fn implicit_start_line(self) -> OriginZeroLine {
        OriginZeroLine(-(self.negative_implicit as i16))
    }

    pub const fn implicit_end_line(self) -> OriginZeroLine {
        OriginZeroLine((self.explicit + self.positive_implicit) as i16)
    }

    pub(crate) const fn next_track(self, line: OriginZeroLine) -> i16 {
        line.0 + self.negative_implicit as i16
    }

    pub(crate) const fn track_range(self, lines: LinePair<OriginZeroLine>) -> Range<i16> {
        self.next_track(lines.start)..self.next_track(lines.end)
    }

    pub(crate) const fn line_before(self, index: u16) -> OriginZeroLine {
        OriginZeroLine(index as i16 - self.negative_implicit as i16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_lines_round_trip_through_origin_zero() {
        for (css, zero) in [(1, 0), (4, 3), (-1, 3), (-4, 0), (-5, -1)] {
            let line = CssLine(css).to_origin_zero(3).expect("non-zero line");
            assert_eq!(line, OriginZeroLine(zero));
            assert_eq!(
                line.to_css(3),
                if zero >= 0 {
                    CssLine(zero + 1)
                } else {
                    CssLine(css)
                }
            );
        }
        assert_eq!(CssLine(0).to_origin_zero(3), None);
    }

    #[test]
    fn track_vectors_interleave_lines_and_tracks() {
        let counts = TrackCounts::new(2, 3, 1);
        assert_eq!(OriginZeroLine(-2).track_vec_index(counts), Some(0));
        assert_eq!(OriginZeroLine(0).track_vec_index(counts), Some(4));
        assert_eq!(OriginZeroLine(4).track_vec_index(counts), Some(12));
        assert_eq!(OriginZeroLine(5).track_vec_index(counts), None);
        assert_eq!(OriginZeroLine(-3).track_vec_index(counts), None);
    }
}
