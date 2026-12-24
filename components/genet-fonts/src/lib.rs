mod ledger;
mod outline;
mod run;

pub use ledger::{FaceRequest, FontLedger};
pub use outline::{GlyphOutline, GlyphOutlines, OutlineLimits};
pub use parley;
pub use run::{RunFont, RunGlyph, RunMetrics, RunShaper, RunStyle, ShapedRun, ink_bounds};

use parley::{FontContext, FontStyle, FontWeight, FontWidth};
use parley::fontique::{
    Blob, Collection, CollectionOptions, FontInfoOverride, GenericFamily, SourceCache,
};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceFeature {
    pub tag: [u8; 4],
    pub value: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceTraits {
    pub weight: Option<FontWeight>,
    pub style: Option<FontStyle>,
    pub width: Option<FontWidth>,
}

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
    pub fn new() -> Self {
        Self::from_context(FontContext::new())
    }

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

    pub fn context_mut(&mut self) -> &mut FontContext {
        &mut self.context
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn face_features(&self) -> &HashMap<String, Box<[FaceFeature]>> {
        &self.face_features
    }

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

    pub fn register_face(
        &mut self,
        bytes: Vec<u8>,
        family: &str,
        traits: FaceTraits,
        features: &[FaceFeature],
    ) -> bool {
        let Some(bytes) = normalized_font_bytes(bytes) else {
            return false;
        };
        let registered = self.context.collection.register_fonts(
            Blob::new(Arc::new(bytes)),
            Some(FontInfoOverride {
                family_name: Some(family),
                width: traits.width,
                style: traits.style,
                weight: traits.weight,
                axes: None,
            }),
        );
        if registered.is_empty() {
            return false;
        }
        self.face_features
            .insert(family.to_ascii_lowercase(), features.into());
        self.bump();
        true
    }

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

pub fn normalized_font_bytes(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.starts_with(b"wOF2") || bytes.starts_with(b"wOFF") {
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
