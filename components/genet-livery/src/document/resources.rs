// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Host-supplied image and font bytes.
//!
//! The document owns the ledgers; the host replaces them wholesale or
//! one entry at a time, and a font change rebuilds Parley's database.

use super::*;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    /// Supply host-resolved image bytes for a non-data URL. The CSS engine
    /// still owns decoding and paint-key allocation; the host owns URL
    /// resolution and fetching.
    pub fn set_image_resource(&mut self, url: impl Into<String>, bytes: Vec<u8>) {
        let url = url.into();
        if !self.image_sources.set(url, bytes) {
            return;
        }
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
    }

    /// Register a vector image under `url`, or remove it with `None`. An
    /// `<img>` naming `url` is laid out at the image's natural size and ratio
    /// and painted by the image itself; a vector entry wins over raster bytes
    /// under the same URL.
    pub fn set_vector_image(
        &mut self,
        url: impl Into<String>,
        image: Option<std::sync::Arc<dyn crate::VectorImage>>,
    ) {
        if !self.image_sources.set_vector(url.into(), image) {
            return;
        }
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
    }

    /// Supply host-resolved font bytes for a non-data URL. The host owns URL
    /// resolution and fetching. A source identity replaces prior bytes rather
    /// than registering another competing face in Parley's collection.
    pub fn set_font_resource(&mut self, url: impl Into<String>, bytes: Vec<u8>) {
        if !self.font_ledger.set_source(url.into(), bytes) {
            return;
        }
        self.rebuild_font_resources();
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
    }

    /// Replace the complete host image ledger. A missing prior key is removed,
    /// so a failed or deleted live image cannot remain painted from stale bytes.
    pub fn replace_image_resources(
        &mut self,
        resources: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) {
        if !self.image_sources.replace(resources) {
            return;
        }
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
    }

    /// Replace the complete host font ledger. Fontique has no per-blob removal
    /// operation, so a changed or removed source rebuilds this document's font
    /// context from the surviving ledger before the next layout.
    pub fn replace_font_resources(
        &mut self,
        resources: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) {
        if !self.font_ledger.replace_sources(resources) {
            return;
        }
        self.rebuild_font_resources();
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
    }

    /// Replace explicit CSS-generic bindings atomically. The ledger survives
    /// stylesheet and ordinary font-resource rebuilds; it never changes CSS.
    pub fn replace_generic_font_resources(
        &mut self,
        resources: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<(), crate::GenericFontError> {
        if !self.font_ledger.replace_generics(resources)? {
            return Ok(());
        }
        self.rebuild_font_resources();
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
        Ok(())
    }

    pub(in crate::document) fn rebuild_font_resources(&mut self) {
        let faces = self
            .style_set
            .font_faces()
            .iter()
            .filter(|face| face.is_host_loadable())
            .map(|face| genet_fonts::FaceRequest {
                family: face.family(),
                sources: face.sources().iter().map(AsRef::as_ref).collect(),
                features: crate::text::face_features(face.feature_settings()),
            });
        let fonts = self
            .font_ledger
            .build(genet_fonts::FontSet::new(), faces);
        self.text = self.text.with_fonts(fonts);
    }
}
