use alloc::sync::Arc;
use alloc::vec::Vec;
use parlance::{FontFeature, FontVariation, Tag};

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Span {
    pub low: f32,
    pub high: f32,
}

impl Span {
    pub fn new(start: f32, end: f32) -> Self {
        Self {
            low: start.min(end),
            high: start.max(end),
        }
    }

    pub fn at(value: f32) -> Self {
        Self {
            low: value,
            high: value,
        }
    }

    pub fn contains(self, value: f32) -> bool {
        self.low <= value && value <= self.high
    }

    pub fn clamp(self, value: f32) -> f32 {
        value.max(self.low).min(self.high)
    }

    pub(crate) fn mirrored(self) -> Self {
        Self {
            low: -self.high,
            high: -self.low,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum FaceSlope {
    Italic,
    Oblique(Span),
}

impl FaceSlope {
    pub const UPRIGHT: Self = Self::Oblique(Span {
        low: 0.0,
        high: 0.0,
    });
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Coverage(Arc<[(u32, u32)]>);

impl Coverage {
    pub fn new(ranges: impl IntoIterator<Item = (u32, u32)>) -> Self {
        let mut ranges = ranges
            .into_iter()
            .filter(|(start, end)| start <= end)
            .collect::<Vec<_>>();
        ranges.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
        for (start, end) in ranges {
            match merged.last_mut() {
                Some(last) if start <= last.1.saturating_add(1) => last.1 = last.1.max(end),
                _ => merged.push((start, end)),
            }
        }
        Self(merged.into())
    }

    pub fn ranges(&self) -> &[(u32, u32)] {
        &self.0
    }

    pub fn contains(&self, character: char) -> bool {
        let code = u32::from(character);
        let after = self.0.partition_point(|&(start, _)| start <= code);
        after > 0 && code <= self.0[after - 1].1
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FaceDeclaration {
    pub weight: Option<Span>,
    pub width: Option<Span>,
    pub style: Option<FaceSlope>,
    pub coverage: Option<Coverage>,
    pub language_system: Option<Tag>,
    pub features: Arc<[FontFeature]>,
    pub variations: Arc<[FontVariation]>,
    pub size_adjust: f32,
    pub ascent: Option<f32>,
    pub descent: Option<f32>,
    pub line_gap: Option<f32>,
}

impl Default for FaceDeclaration {
    fn default() -> Self {
        Self {
            weight: None,
            width: None,
            style: None,
            coverage: None,
            language_system: None,
            features: Arc::new([]),
            variations: Arc::new([]),
            size_adjust: 1.0,
            ascent: None,
            descent: None,
            line_gap: None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LineMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
}

const LARGEST_LENGTH: f32 = (1 << 25) as f32;

fn bounded(length: f32) -> f32 {
    length.clamp(-LARGEST_LENGTH, LARGEST_LENGTH)
}

impl FaceDeclaration {
    pub fn used_size(&self, font_size: f32) -> f32 {
        bounded(font_size * self.size_adjust)
    }

    pub fn line_metrics(&self, font_size: f32, measured: LineMetrics) -> LineMetrics {
        LineMetrics {
            ascent: self
                .ascent
                .map_or(measured.ascent, |part| bounded(part * font_size)),
            descent: self
                .descent
                .map_or(measured.descent, |part| bounded(-part * font_size)),
            leading: self
                .line_gap
                .map_or(measured.leading, |part| bounded(part * font_size)),
        }
    }

    pub fn covers(&self, character: char) -> bool {
        self.coverage
            .as_ref()
            .is_none_or(|coverage| coverage.contains(character))
    }
}
