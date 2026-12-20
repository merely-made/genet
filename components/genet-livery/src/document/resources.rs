use super::*;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn set_image_resource(&mut self, url: impl Into<String>, bytes: Vec<u8>) {
        let url = url.into();
        if !self.image_sources.set(url, bytes) {
            return;
        }
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
    }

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

    pub fn set_font_resource(&mut self, url: impl Into<String>, bytes: Vec<u8>) {
        if !self.font_ledger.set_source(url.into(), bytes) {
            return;
        }
        self.rebuild_font_resources();
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
    }

    pub fn replace_image_resources(
        &mut self,
        resources: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) {
        if !self.image_sources.replace(resources) {
            return;
        }
        self.invalidate_with_layout_damage(LayoutDamageKind::Resource);
    }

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
