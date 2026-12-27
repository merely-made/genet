use crate::{BlockDimensions, BlockSizeValue, BlockStyle, BoxRatio, PhysicalSize};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplacedBox {
    pub natural: PhysicalSize,
    pub ratio: Option<BoxRatio>,
    pub padding_border: PhysicalSize,
    pub preferred: BlockDimensions<Option<f32>>,
    pub minimum: BlockDimensions<Option<f32>>,
    pub maximum: BlockDimensions<Option<f32>>,
}

#[derive(Clone, Copy)]
struct Limits {
    minimum: f32,
    maximum: f32,
}

impl Limits {
    fn new(minimum: Option<f32>, maximum: Option<f32>) -> Self {
        let minimum = minimum.unwrap_or(0.0).max(0.0);
        Self {
            minimum,
            maximum: maximum.unwrap_or(f32::INFINITY).max(minimum),
        }
    }

    fn clamp(self, size: f32) -> f32 {
        size.min(self.maximum).max(self.minimum)
    }

    fn around(self, edges: f32) -> Self {
        Self {
            minimum: self.minimum + edges,
            maximum: self.maximum + edges,
        }
    }
}

impl ReplacedBox {
    pub fn content_size(self) -> PhysicalSize {
        let width_limits = Limits::new(self.minimum.width, self.maximum.width);
        let height_limits = Limits::new(self.minimum.height, self.maximum.height);
        let ratio = self.ratio;
        let (width, height) = match (self.preferred.width, self.preferred.height) {
            (Some(width), Some(height)) => (width_limits.clamp(width), height_limits.clamp(height)),
            (Some(width), None) => {
                let width = width_limits.clamp(width);
                let height =
                    ratio.map_or(self.natural.height, |ratio| self.height_for(width, ratio));
                (width, height_limits.clamp(height))
            },
            (None, Some(height)) => {
                let height = height_limits.clamp(height);
                let width = ratio.map_or(self.natural.width, |ratio| self.width_for(height, ratio));
                (width_limits.clamp(width), height)
            },
            (None, None) => match ratio.filter(|_| self.natural.width > 0.0) {
                Some(ratio) => self.within_both(ratio, width_limits, height_limits),
                None => (
                    width_limits.clamp(self.natural.width),
                    height_limits.clamp(self.natural.height),
                ),
            },
        };
        PhysicalSize { width, height }
    }

    pub(crate) fn limits_by_content(self, style: BlockStyle) -> [BlockDimensions<Option<f32>>; 2] {
        let automatic = |horizontal| {
            let mut free = self;
            for sizes in [&mut free.preferred, &mut free.minimum, &mut free.maximum] {
                if horizontal {
                    sizes.width = None;
                } else {
                    sizes.height = None;
                }
            }
            let size = free.content_size();
            if horizontal { size.width } else { size.height }
        };
        let limits = |sizes: BlockDimensions<BlockSizeValue>, known: BlockDimensions<_>| {
            let along = |horizontal| {
                if sizes.along(horizontal).is_keyword() {
                    Some(automatic(horizontal))
                } else {
                    known.along(horizontal)
                }
            };
            BlockDimensions::new(along(true), along(false))
        };
        [
            limits(style.min_size, self.minimum),
            limits(style.max_size, self.maximum),
        ]
    }

    fn within_both(self, ratio: BoxRatio, widths: Limits, heights: Limits) -> (f32, f32) {
        let edges = ratio.inside(self.padding_border);
        let (width, height) = within_limits(
            ratio.ratio(),
            self.natural.width + edges.width,
            widths.around(edges.width),
            heights.around(edges.height),
        );
        (
            (width - edges.width).max(0.0),
            (height - edges.height).max(0.0),
        )
    }

    fn height_for(self, width: f32, ratio: BoxRatio) -> f32 {
        ratio.content_size(false, width, self.padding_border)
    }

    fn width_for(self, height: f32, ratio: BoxRatio) -> f32 {
        ratio.content_size(true, height, self.padding_border)
    }
}

fn within_limits(ratio: f32, width: f32, widths: Limits, heights: Limits) -> (f32, f32) {
    let height = width / ratio;
    let by_width = |limit: f32| (limit, heights.clamp(limit / ratio));
    let by_height = |limit: f32| (widths.clamp(limit * ratio), limit);
    let too_wide = width > widths.maximum;
    let too_narrow = width < widths.minimum;
    if height > heights.maximum {
        return if too_narrow {
            (widths.minimum, heights.maximum)
        } else if too_wide && widths.maximum * height <= heights.maximum * width {
            by_width(widths.maximum)
        } else {
            by_height(heights.maximum)
        };
    }
    if height < heights.minimum {
        return if too_wide {
            (widths.maximum, heights.minimum)
        } else if too_narrow && widths.minimum * height > heights.minimum * width {
            by_width(widths.minimum)
        } else {
            by_height(heights.minimum)
        };
    }
    if too_wide {
        by_width(widths.maximum)
    } else if too_narrow {
        by_width(widths.minimum)
    } else {
        (width, height)
    }
}

#[cfg(test)]
mod tests;
