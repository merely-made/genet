const LARGEST_LENGTH: f32 = (1 << 25) as f32;

pub(crate) fn within_layout(length: f32) -> f32 {
    if length.is_nan() {
        0.0
    } else {
        length.clamp(-LARGEST_LENGTH, LARGEST_LENGTH)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowLength {
    pub px: f32,
    pub percentage: f32,
    pub at_least: f32,
    pub at_most: f32,
}

impl Default for FlowLength {
    fn default() -> Self {
        Self::ZERO
    }
}

impl FlowLength {
    pub const ZERO: Self = Self::new(0.0, 0.0);

    pub const fn new(px: f32, percentage: f32) -> Self {
        Self {
            px,
            percentage,
            at_least: f32::NEG_INFINITY,
            at_most: f32::INFINITY,
        }
    }

    pub const fn px(px: f32) -> Self {
        Self::new(px, 0.0)
    }

    pub const fn percent(percentage: f32) -> Self {
        Self::new(0.0, percentage)
    }

    pub fn resolve(self, basis: f32) -> f32 {
        let length = self.px + self.percentage * basis;
        within_layout(length.min(self.at_most).max(self.at_least))
    }

    pub fn has_percentage(self) -> bool {
        self.percentage != 0.0
    }

    pub fn definite_px(self) -> Option<f32> {
        (!self.has_percentage()).then(|| self.resolve(0.0))
    }

    pub fn only_percentage(self) -> Option<f32> {
        (self.has_percentage() && self == Self::percent(self.percentage)).then_some(self.percentage)
    }

    pub(crate) fn may_be_negative(self) -> bool {
        let falls = self.px < 0.0 || self.percentage < 0.0;
        self.at_most < 0.0 || (falls && self.at_least < 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_hold_after_the_percentage_is_known() {
        let length = FlowLength {
            at_least: 20.0,
            at_most: 60.0,
            ..FlowLength::new(10.0, 0.5)
        };
        assert_eq!(
            [0.0, 50.0, 1000.0].map(|basis| length.resolve(basis)),
            [20.0, 35.0, 60.0]
        );
        assert_eq!(length.definite_px(), None);
        assert_eq!(length.only_percentage(), None);
        assert_eq!(FlowLength::percent(0.5).only_percentage(), Some(0.5));
        assert_eq!(FlowLength::px(7.0).definite_px(), Some(7.0));
    }

    #[test]
    fn a_bound_can_keep_a_length_from_being_negative() {
        let falling = FlowLength::new(10.0, -0.5);
        assert!(falling.may_be_negative());
        assert!(
            !FlowLength {
                at_least: 0.0,
                ..falling
            }
            .may_be_negative()
        );
        assert!(
            FlowLength {
                at_most: -3.0,
                ..FlowLength::percent(0.5)
            }
            .may_be_negative()
        );
    }
}
