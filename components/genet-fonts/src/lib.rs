// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The font collection one scope (a document or a worker) shapes with:
//! system fonts, host-supplied web fonts and their face-level OpenType
//! defaults, and CSS generic bindings. Livery lays out text from it; canvas
//! text shapes single runs and draws glyph outlines from it. Nothing here
//! knows about layout, script engines or the GPU.

mod ledger;
mod outline;
mod run;

pub use ledger::{FaceRequest, FontLedger};
pub use outline::{GlyphOutline, GlyphOutlines, OutlineLimits};
pub use parley;
pub use run::{RunFont, RunGlyph, RunMetrics, RunShaper, RunStyle, ShapedRun, ink_bounds};

use parley::FontContext;
use parley::fontique::{
    Blob, Collection, CollectionOptions, FontInfoOverride, GenericFamily, SourceCache,
};
use std::collections::HashMap;
use std::sync::Arc;

/// One OpenType feature setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceFeature {
    pub tag: [u8; 4],
    pub value: u16,
}

/// Refusal to bind a face to a CSS generic family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenericFontError {
    InvalidGeneric,
    InvalidFont,
}

impl std::fmt::Display for GenericFontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidGeneric => "unsupported CSS generic family",
            Self::InvalidFont => "font bytes register no family",
        })
    }
}

impl std::error::Error for GenericFontError {}

/// A font collection plus the per-face defaults shaping applies. Cloning is
/// cheap (Fontique shares the system font cache), but a clone is a separate
/// set: later registrations on one do not reach the other.
#[derive(Clone)]
pub struct FontSet {
    context: FontContext,
    face_features: HashMap<String, Box<[FaceFeature]>>,
    generation: u64,
}

impl Default for FontSet {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for FontSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontSet")
            .field("faces_with_features", &self.face_features.len())
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl FontSet {
    /// System fonts plus whatever is registered later.
    pub fn new() -> Self {
        Self::from_context(FontContext::new())
    }

    /// Registered fonts only: deterministic, for tests and hosts that opt
    /// out of system fonts.
    pub fn without_system_fonts() -> Self {
        Self::from_context(FontContext {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            source_cache: SourceCache::default(),
        })
    }

    fn from_context(context: FontContext) -> Self {
        Self {
            context,
            face_features: HashMap::new(),
            generation: 0,
        }
    }

    pub fn context(&self) -> &FontContext {
        &self.context
    }

    /// Mutable access for shaping. Registering through the collection
    /// directly bypasses [`Self::generation`]; use the methods below.
    pub fn context_mut(&mut self) -> &mut FontContext {
        &mut self.context
    }

    /// Bumped by every registration that changed the collection.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// OpenType defaults from `@font-face` descriptors, by lowercase family.
    pub fn face_features(&self) -> &HashMap<String, Box<[FaceFeature]>> {
        &self.face_features
    }

    /// Register font bytes under the families they name. Returns false, and
    /// changes nothing, when the bytes are WOFF2 that OTS rejects (or any
    /// WOFF2 on wasm32). Other unreadable bytes register nothing but still
    /// count as a change.
    pub fn register_bytes(&mut self, bytes: Vec<u8>) -> bool {
        let Some(bytes) = normalized_font_bytes(bytes) else {
            return false;
        };
        self.context
            .collection
            .register_fonts(Blob::new(Arc::new(bytes)), None);
        self.bump();
        true
    }

    /// Register one `@font-face` source under its authored family, keeping
    /// the face's feature defaults for shaping.
    pub fn register_face(&mut self, bytes: Vec<u8>, family: &str, features: &[FaceFeature]) -> bool {
        let Some(bytes) = normalized_font_bytes(bytes) else {
            return false;
        };
        self.context.collection.register_fonts(
            Blob::new(Arc::new(bytes)),
            Some(FontInfoOverride {
                family_name: Some(family),
                ..Default::default()
            }),
        );
        self.face_features
            .insert(family.to_ascii_lowercase(), features.into());
        self.bump();
        true
    }

    /// Bind a face to one CSS generic. Invalid bytes leave the existing
    /// binding intact. Returns how many families the bytes registered.
    ///
    /// # Errors
    /// `InvalidGeneric` for a generic other than sans-serif, serif,
    /// monospace or system-ui; `InvalidFont` when the bytes register nothing.
    pub fn register_generic(&mut self, bytes: Vec<u8>, generic: &str) -> Result<usize, GenericFontError> {
        let generic = match generic {
            "sans-serif" => GenericFamily::SansSerif,
            "serif" => GenericFamily::Serif,
            "monospace" => GenericFamily::Monospace,
            "system-ui" => GenericFamily::SystemUi,
            _ => return Err(GenericFontError::InvalidGeneric),
        };
        let bytes = normalized_font_bytes(bytes).ok_or(GenericFontError::InvalidFont)?;
        let collection = &mut self.context.collection;
        let mut families = collection.register_fonts(Blob::new(Arc::new(bytes)), None);
        if families.is_empty() {
            return Err(GenericFontError::InvalidFont);
        }
        families.sort_by_key(|(id, _)| collection.family_name(*id).unwrap_or("").to_owned());
        let count = families.len();
        collection.set_generic_families(generic, families.into_iter().map(|(id, _)| id));
        self.bump();
        Ok(count)
    }

    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

/// Turn a supported web font container into the SFNT bytes Fontique reads.
/// OTS owns WOFF2 validation and decompression, so inputs it rejects never
/// enter the collection. Plain SFNT bytes pass through unchanged.
pub fn normalized_font_bytes(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.starts_with(b"wOF2") {
        #[cfg(not(target_arch = "wasm32"))]
        {
            fontsan::process(&bytes).ok()
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    } else {
        Some(bytes)
    }
}

#[cfg(test)]
mod tests;
