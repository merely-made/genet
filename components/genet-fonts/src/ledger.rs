// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The host's font ledger: fetched bytes by source URL, and explicit CSS
//! generic bindings. Any change rebuilds a fresh [`FontSet`] from the
//! surviving ledger, so a removed face cannot stay reachable through a
//! family it shared with another. Ordered maps keep registration order, and
//! so which of two same-named faces wins, stable across runs.

use crate::{FaceFeature, FontSet, GenericFontError};
use std::collections::{BTreeMap, HashSet};

/// One `@font-face` (or `FontFace`) asking for bytes from the ledger.
#[derive(Debug, Clone)]
pub struct FaceRequest<'a> {
    pub family: &'a str,
    /// Source URLs in preference order; the first the ledger holds wins.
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

    /// Set one source. Returns whether the ledger changed.
    pub fn set_source(&mut self, url: String, bytes: Vec<u8>) -> bool {
        if self.sources.get(&url) == Some(&bytes) {
            return false;
        }
        self.sources.insert(url, bytes);
        true
    }

    /// Replace every source. Returns whether the ledger changed.
    pub fn replace_sources(&mut self, sources: impl IntoIterator<Item = (String, Vec<u8>)>) -> bool {
        let next: BTreeMap<_, _> = sources.into_iter().collect();
        if self.sources == next {
            return false;
        }
        self.sources = next;
        true
    }

    /// Replace the generic bindings atomically, after checking every entry.
    /// Returns whether the ledger changed.
    ///
    /// # Errors
    /// The first entry [`FontSet::register_generic`] rejects; the ledger is
    /// left as it was.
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

    /// Build the font set: generic bindings, then each face from its first
    /// held source, then every source no face claimed under its own names.
    pub fn build<'a>(&self, base: FontSet, faces: impl IntoIterator<Item = FaceRequest<'a>>) -> FontSet {
        let mut fonts = base;
        for (generic, bytes) in &self.generics {
            // Admitted by `replace_generics`.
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
