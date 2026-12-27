use crate::{BlockBoxSizing, PhysicalSize};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxRatio {
    ratio: f32,
    box_sizing: BlockBoxSizing,
}

impl BoxRatio {
    pub fn new(ratio: f32, box_sizing: BlockBoxSizing) -> Option<Self> {
        (ratio.is_finite() && ratio > 0.0).then_some(Self { ratio, box_sizing })
    }

    pub fn of_content(ratio: f32) -> Option<Self> {
        Self::new(ratio, BlockBoxSizing::ContentBox)
    }

    pub fn ratio(self) -> f32 {
        self.ratio
    }

    pub(crate) fn inside(self, edges: PhysicalSize) -> PhysicalSize {
        match self.box_sizing {
            BlockBoxSizing::ContentBox => PhysicalSize::default(),
            BlockBoxSizing::BorderBox => edges,
        }
    }

    pub fn content_size(self, horizontal: bool, across: f32, edges: PhysicalSize) -> f32 {
        let edges = self.inside(edges);
        let size = if horizontal {
            (across + edges.height) * self.ratio - edges.width
        } else {
            (across + edges.width) / self.ratio - edges.height
        };
        size.max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDGES: PhysicalSize = PhysicalSize {
        width: 10.0,
        height: 20.0,
    };

    #[test]
    fn a_ratio_holds_for_the_content_or_for_the_whole_box() {
        let content = BoxRatio::of_content(2.0).unwrap();
        assert_eq!(content.content_size(true, 30.0, EDGES), 60.0);
        assert_eq!(content.content_size(false, 30.0, EDGES), 15.0);

        let border = BoxRatio::new(2.0, BlockBoxSizing::BorderBox).unwrap();
        assert_eq!(border.content_size(true, 30.0, EDGES), 90.0);
        assert_eq!(border.content_size(false, 90.0, EDGES), 30.0);
        assert_eq!(border.content_size(false, 10.0, EDGES), 0.0);
    }

    #[test]
    fn a_ratio_without_a_size_is_none() {
        for ratio in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            assert_eq!(BoxRatio::of_content(ratio), None);
        }
    }
}
