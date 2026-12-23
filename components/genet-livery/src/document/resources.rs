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
        self.text = self
            .text
            .with_font_faces(&self.font_ledger, self.style_set.font_faces());
    }
}
