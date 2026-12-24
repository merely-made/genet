mod ledger;
mod metrics;
mod names;
mod outline;
mod run;

pub use ledger::{FaceRequest, FaceSource, FontLedger, file_url};
pub use metrics::FontMetrics;
pub use outline::{GlyphOutline, GlyphOutlines, OutlineLimits};
pub use parley;
pub use parley::fontique::{Coverage, FaceDeclaration, FaceSlope, Span};
pub use run::{RunFont, RunGlyph, RunMetrics, RunShaper, RunStyle, ShapedRun, ink_bounds};

use parley::FontContext;
use parley::fontique::{
    AwaitedSource, Blob, Collection, CollectionOptions, FontInfo, GenericFamily, SourceCache,
    SourceId, SourceInfo, SourceKind,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceFeature {
    pub tag: [u8; 4],
    pub value: u16,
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

type InstalledFaces = Arc<Mutex<HashMap<String, Option<(SourceInfo, u32)>>>>;

const REMEMBERED_FACES: usize = 512;

#[derive(Clone)]
pub struct FontSet {
    context: FontContext,
    installed: InstalledFaces,
    awaited: Arc<[(String, AwaitedSource)]>,
    generation: u64,
}

static SYSTEM_FONTS: LazyLock<FontSet> =
    LazyLock::new(|| FontSet::from_context(FontContext::new()));

impl Default for FontSet {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for FontSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontSet")
            .field("awaited", &self.awaited)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl FontSet {
    pub fn new() -> Self {
        SYSTEM_FONTS.clone()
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
            installed: InstalledFaces::default(),
            awaited: Arc::default(),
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

    pub fn wanted_sources(&self) -> BTreeSet<&str> {
        self.awaited
            .iter()
            .filter(|(_, source)| source.is_wanted())
            .map(|(url, _)| url.as_str())
            .collect()
    }

    pub fn register_bytes(&mut self, bytes: Vec<u8>) -> bool {
        let Some(bytes) = normalized_font_bytes(bytes) else {
            return false;
        };
        self.install(Blob::new(Arc::new(bytes)));
        true
    }

    fn install(&mut self, font: Blob<u8>) {
        self.context.collection.register_fonts(font, None);
        self.installed_changed();
    }

    pub fn register_face(
        &mut self,
        bytes: Vec<u8>,
        family: &str,
        declaration: FaceDeclaration,
    ) -> bool {
        let Some(font) = normalized_font_bytes(bytes) else {
            return false;
        };
        let source = SourceInfo::new(
            SourceId::new(),
            SourceKind::Memory(Blob::new(Arc::new(font))),
        );
        let Some(face) = FontInfo::declared(source, 0, Arc::new(declaration)) else {
            return false;
        };
        let collection = &mut self.context.collection;
        let mut faces = collection
            .family_by_name(family)
            .map_or_else(Vec::new, |family| family.fonts().to_vec());
        faces.retain(|face| face.declaration().is_some());
        faces.push(face);
        collection.declare_family(family, faces);
        self.bump();
        true
    }

    fn declare<'a>(
        &mut self,
        families: impl IntoIterator<Item = (&'a str, Vec<FontInfo>)>,
        awaited: Vec<(String, AwaitedSource)>,
    ) {
        for (name, faces) in families {
            self.context.collection.declare_family(name, faces);
        }
        self.awaited = awaited.into();
        self.bump();
    }

    fn installed_face(&mut self, name: &str) -> Option<(SourceInfo, u32)> {
        let mut known = self
            .installed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(face) = known.get(name) {
            return face.clone();
        }
        let FontContext {
            collection,
            source_cache,
        } = &mut self.context;
        let face = names::installed_face(collection, source_cache, name);
        if known.len() >= REMEMBERED_FACES {
            known.clear();
        }
        known.insert(name.to_owned(), face.clone());
        face
    }

    fn installed_changed(&mut self) {
        self.installed = InstalledFaces::default();
        self.bump();
    }

    pub fn register_generic(&mut self, bytes: Vec<u8>, generic: &str) -> Result<usize, GenericFontError> {
        let generic = generic_family(generic)?;
        let bytes = normalized_font_bytes(bytes).ok_or(GenericFontError::InvalidFont)?;
        self.install_generic(Blob::new(Arc::new(bytes)), generic)
    }

    fn install_generic(
        &mut self,
        font: Blob<u8>,
        generic: GenericFamily,
    ) -> Result<usize, GenericFontError> {
        let collection = &mut self.context.collection;
        let mut families = collection.register_fonts(font, None);
        if families.is_empty() {
            return Err(GenericFontError::InvalidFont);
        }
        families.sort_by_key(|(id, _)| collection.family_name(*id).unwrap_or("").to_owned());
        let count = families.len();
        collection.set_generic_families(generic, families.into_iter().map(|(id, _)| id));
        self.installed_changed();
        Ok(count)
    }

    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

fn generic_family(name: &str) -> Result<GenericFamily, GenericFontError> {
    match name {
        "sans-serif" => Ok(GenericFamily::SansSerif),
        "serif" => Ok(GenericFamily::Serif),
        "monospace" => Ok(GenericFamily::Monospace),
        "system-ui" => Ok(GenericFamily::SystemUi),
        _ => Err(GenericFontError::InvalidGeneric),
    }
}

pub fn normalized_font_bytes(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if is_compressed(&bytes) {
        decompressed(&bytes)
    } else {
        Some(bytes)
    }
}

fn unpacked_font(file: &Arc<Vec<u8>>) -> Option<Arc<Vec<u8>>> {
    if is_compressed(file) {
        decompressed(file).map(Arc::new)
    } else {
        Some(file.clone())
    }
}

fn is_compressed(file: &[u8]) -> bool {
    file.starts_with(b"wOF2") || file.starts_with(b"wOFF")
}

#[cfg(not(target_arch = "wasm32"))]
fn decompressed(file: &[u8]) -> Option<Vec<u8>> {
    fontsan::process(file).ok()
}

#[cfg(target_arch = "wasm32")]
fn decompressed(_file: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests;
