// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Glyph outlines as kurbo paths, cached in font units per font instance
//! so every size shares one entry.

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

/// One glyph's outline in font units, y down, origin at the glyph origin on
/// the baseline. Scale by `scale` to reach the run's pixel size.
#[derive(Debug, Clone)]
pub struct GlyphOutline {
    pub path: Arc<BezPath>,
    pub scale: f64,
}

type OutlineKey = (u64, u32, u32, Arc<[i16]>);

#[derive(Debug, Default)]
pub struct GlyphOutlines {
    cache: HashMap<OutlineKey, Option<(Arc<BezPath>, f64)>>,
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

    /// Drop every entry, as after a font set rebuild.
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// `None` for a font skrifa cannot read or a glyph with no outline
    /// (bitmap-only). A space yields an empty path. Synthesis is the
    /// caller's to apply.
    pub fn glyph(&mut self, font: &RunFont, glyph: u32) -> Option<GlyphOutline> {
        let key = (font.data.data.id(), font.data.index, glyph, font.coords.clone());
        let entry = match self.cache.get(&key) {
            Some(entry) => entry.clone(),
            None => {
                if self.cache.len() >= self.limits.max_entries {
                    self.cache.clear();
                }
                let entry = draw(font, glyph).map(|(path, upem)| (Arc::new(path), upem));
                self.cache.insert(key, entry.clone());
                entry
            },
        };
        entry.map(|(path, upem)| GlyphOutline {
            path,
            scale: f64::from(font.size) / upem,
        })
    }
}

fn draw(font: &RunFont, glyph: u32) -> Option<(BezPath, f64)> {
    let font_ref = FontRef::from_index(font.data.data.data(), font.data.index).ok()?;
    let upem = f64::from(font_ref.metrics(Size::unscaled(), LocationRef::default()).units_per_em);
    let outline = font_ref.outline_glyphs().get(GlyphId::new(glyph))?;
    let coords: Vec<NormalizedCoord> = font.coords.iter().map(|c| NormalizedCoord::from_bits(*c)).collect();
    let mut pen = FlipPen(BezPath::new());
    outline
        .draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::new(&coords)), &mut pen)
        .ok()?;
    (upem > 0.0).then_some((pen.0, upem))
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
