use crate::{FaceFeature, FontSet, GenericFontError};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone)]
pub struct FaceRequest<'a> {
    pub family: &'a str,
    pub sources: Vec<&'a str>,
    pub features: Vec<FaceFeature>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontLedger {
    sources: BTreeMap<String, Vec<u8>>,
    generics: BTreeMap<String, Vec<u8>>,
}

impl FontLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn source(&self, url: &str) -> Option<&[u8]> {
        self.sources.get(url).map(Vec::as_slice)
    }

    pub fn set_source(&mut self, url: String, bytes: Vec<u8>) -> bool {
        if self.sources.get(&url) == Some(&bytes) {
            return false;
        }
        self.sources.insert(url, bytes);
        true
    }

    pub fn replace_sources(&mut self, sources: impl IntoIterator<Item = (String, Vec<u8>)>) -> bool {
        let next: BTreeMap<_, _> = sources.into_iter().collect();
        if self.sources == next {
            return false;
        }
        self.sources = next;
        true
    }

    pub fn replace_generics(
        &mut self,
        generics: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<bool, GenericFontError> {
        let next: BTreeMap<_, _> = generics.into_iter().collect();
        if self.generics == next {
            return Ok(false);
        }
        let mut validation = FontSet::without_system_fonts();
        for (generic, bytes) in &next {
            validation.register_generic(bytes.clone(), generic)?;
        }
        self.generics = next;
        Ok(true)
    }

    pub fn build<'a>(&self, base: FontSet, faces: impl IntoIterator<Item = FaceRequest<'a>>) -> FontSet {
        let mut fonts = base;
        for (generic, bytes) in &self.generics {
            let _ = fonts.register_generic(bytes.clone(), generic);
        }
        let mut claimed = HashSet::new();
        for face in faces {
            let Some((source, bytes)) = face
                .sources
                .iter()
                .find_map(|source| self.sources.get(*source).map(|bytes| (*source, bytes)))
            else {
                continue;
            };
            claimed.insert(source);
            fonts.register_face(bytes.clone(), face.family, &face.features);
        }
        for (source, bytes) in &self.sources {
            if !claimed.contains(source.as_str()) {
                fonts.register_bytes(bytes.clone());
            }
        }
        fonts
    }
}
