use super::*;

const LEAST_SHOWN: f32 = 4.0 / 64.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Pixels {
    per_unit: f32,
}

impl Pixels {
    pub(crate) fn per_unit(per_unit: f32) -> Self {
        Self { per_unit }
    }

    fn nearest(self, place: f32) -> f32 {
        (place * self.per_unit + 0.5).floor()
    }

    pub(crate) fn shift_of(self, place: f32) -> f32 {
        self.nearest(place) / self.per_unit - place
    }

    pub(super) fn along(self, start: f32, size: f32) -> (f32, f32) {
        let near = self.nearest(start);
        let mut far = self.nearest(start + size);
        if size > LEAST_SHOWN {
            far = far.max(near + 1.0);
        }
        (near / self.per_unit, far / self.per_unit)
    }

    pub(crate) fn snapped(self, fragment: &Fragment) -> Fragment {
        let (left, right) = self.along(fragment.x, fragment.width);
        let (top, bottom) = self.along(fragment.y, fragment.height);
        Fragment {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }

    pub(super) fn rect(self, rect: LayoutRect) -> LayoutRect {
        let (left, right) = self.along(rect.min.x, rect.width());
        let (top, bottom) = self.along(rect.min.y, rect.height());
        LayoutRect::new(LayoutPoint::new(left, top), LayoutPoint::new(right, bottom))
    }

    pub(super) fn content_box(
        self,
        style: &ComputedValues,
        fragment: &buckram::Fragment,
    ) -> (f32, f32, f32, f32) {
        let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
        let (left, right) = self.along(x, width);
        let (top, bottom) = self.along(y, height);
        (left, top, right - left, bottom - top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapped(per_unit: f32, [x, y, width, height]: [f32; 4]) -> [f32; 4] {
        let fragment = Fragment {
            x,
            y,
            width,
            height,
        };
        let Fragment {
            x,
            y,
            width,
            height,
        } = Pixels::per_unit(per_unit).snapped(&fragment);
        [x, y, width, height]
    }

    #[test]
    fn both_edges_go_to_the_nearest_pixel() {
        assert_eq!(snapped(1.0, [0.4, 0.5, 10.0, 10.0]), [0.0, 1.0, 10.0, 10.0]);
        assert_eq!(snapped(1.0, [0.4, 7.0, 10.2, 3.0]), [0.0, 7.0, 11.0, 3.0]);
        assert_eq!(snapped(1.0, [-0.5, -1.6, 1.0, 2.0]), [0.0, -2.0, 1.0, 2.0]);
        assert_eq!(snapped(2.0, [0.4, 0.5, 10.0, 10.2]), [0.5, 0.5, 10.0, 10.0]);
    }

    #[test]
    fn neighbours_share_an_edge() {
        let [x, _, width, _] = snapped(1.0, [0.0, 0.0, 33.3, 1.0]);
        let [next, ..] = snapped(1.0, [33.3, 0.0, 33.3, 1.0]);
        assert_eq!(x + width, next);
    }

    #[test]
    fn a_thin_box_keeps_one_pixel_and_an_empty_one_none() {
        assert_eq!(snapped(1.0, [2.0, 2.0, 0.3, 0.0]), [2.0, 2.0, 1.0, 0.0]);
        assert_eq!(snapped(4.0, [2.0, 2.0, 0.1, 5.0]), [2.0, 2.0, 0.25, 5.0]);
    }
}
