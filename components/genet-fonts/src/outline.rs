// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Glyph outlines as kurbo paths, cached per font instance and size.

use crate::RunFont;
use kurbo::BezPath;
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutlineLimits {
    /// Cached outlines before the cache is dropped and refilled.
    pub max_entries: usize,
}

impl Default for OutlineLimits {
    fn default() -> Self {
        Self { max_entries: 4096 }
    }
}

type OutlineKey = (u64, u32, u32, u32, Vec<i16>);

#[derive(Debug, Default)]
pub struct GlyphOutlines {
    cache: HashMap<OutlineKey, Option<Arc<BezPath>>>,
    limits: OutlineLimits,
}

impl GlyphOutlines {
    pub fn new(limits: OutlineLimits) -> Self {
        Self {
            cache: HashMap::new(),
            limits,
        }
    }

    pub fn len(&self) -> usize {
        self.cache.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }

    /// The glyph's outline at the font's size, y down, origin at the glyph
    /// origin on the baseline. `None` for a glyph with no outline (a space,
    /// a bitmap-only glyph) or a font skrifa cannot read. Synthesis is the
    /// caller's to apply.
    pub fn glyph(&mut self, font: &RunFont, glyph: u32) -> Option<Arc<BezPath>> {
        let key = (
            font.data.data.id(),
            font.data.index,
            glyph,
            font.size.to_bits(),
            font.coords.clone(),
        );
        if let Some(path) = self.cache.get(&key) {
            return path.clone();
        }
        if self.cache.len() >= self.limits.max_entries {
            self.cache.clear();
        }
        let path = draw(font, glyph).map(Arc::new);
        self.cache.insert(key, path.clone());
        path
    }
}

fn draw(font: &RunFont, glyph: u32) -> Option<BezPath> {
    let font_ref = FontRef::from_index(font.data.data.data(), font.data.index).ok()?;
    let outline = font_ref.outline_glyphs().get(GlyphId::new(glyph))?;
    let coords: Vec<NormalizedCoord> = font.coords.iter().map(|c| NormalizedCoord::from_bits(*c)).collect();
    let mut pen = FlipPen(BezPath::new());
    outline
        .draw(DrawSettings::unhinted(Size::new(font.size), LocationRef::new(&coords)), &mut pen)
        .ok()?;
    Some(pen.0)
}

/// Font outlines are y up; canvas space is y down.
struct FlipPen(BezPath);

impl OutlinePen for FlipPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((f64::from(x), -f64::from(y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((f64::from(x), -f64::from(y)));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0
            .quad_to((f64::from(cx), -f64::from(cy)), (f64::from(x), -f64::from(y)));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to(
            (f64::from(cx0), -f64::from(cy0)),
            (f64::from(cx1), -f64::from(cy1)),
            (f64::from(x), -f64::from(y)),
        );
    }

    fn close(&mut self) {
        self.0.close_path();
    }
}
