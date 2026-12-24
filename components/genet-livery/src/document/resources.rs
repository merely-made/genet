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
        let url = url.into();
        let changed = if self.style_set.names_font_file(&url) {
            self.font_ledger.set_source(url, bytes)
        } else {
            self.font_ledger.install(url, bytes)
        };
        if !changed {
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
        let (named, installed): (Vec<_>, Vec<_>) = resources
            .into_iter()
            .partition(|(url, _)| self.style_set.names_font_file(url));
        let named_changed = self.font_ledger.replace_sources(named);
        if !self.font_ledger.replace_installed(installed) && !named_changed {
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
        self.font_faces.follow(&self.style_set, &self.device);
        self.text = self
            .text
            .with_font_faces(&self.font_ledger, self.font_faces.rules());
    }

    pub(super) fn follow_font_faces(&mut self) -> bool {
        let changed = self.font_faces.follow(&self.style_set, &self.device);
        if changed {
            self.rebuild_font_resources();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use genet_scripted_dom::ScriptedDom;
    use paint_list_api::PaintList;

    use super::*;
    use crate::{Device, LiveryPaintList, StyleSet};

    const AHEM: &[u8] = include_bytes!("../../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");

    fn draws_ahem(list: &LiveryPaintList) -> bool {
        list.fonts().iter().any(|font| font.data.as_slice() == AHEM)
    }

    #[test]
    fn a_font_no_rule_names_belongs_to_the_host() {
        let page = |family: &str| {
            let dom = ScriptedDom::from_serialized_document("<html><body>X</body></html>");
            let sheet = format!(
                "@font-face {{ font-family: Named; src: url(named.ttf) }}\
                 @media print {{ @font-face {{ font-family: Print; src: url(print.ttf) }} }}\
                 body {{ font: 16px {family} }}"
            );
            LiveryDocument::new(
                dom,
                StyleSet::cambium(&[&sheet]),
                Device::screen(300.0, 100.0),
            )
        };
        for (family, url, drawn) in [
            ("Ahem", "host/0", true),
            ("Ahem", "named.ttf", false),
            ("Ahem", "print.ttf", false),
            ("Named", "named.ttf", true),
        ] {
            let mut document = page(family);
            document.set_font_resource(url, AHEM.to_vec());
            assert_eq!(
                draws_ahem(&document.frame(300, 100).unwrap()),
                drawn,
                "{family} from {url}"
            );
            document.replace_font_resources([]);
            assert!(!draws_ahem(&document.frame(300, 100).unwrap()));
            document.replace_font_resources([(url.to_owned(), AHEM.to_vec())]);
            assert_eq!(draws_ahem(&document.frame(300, 100).unwrap()), drawn);
        }
    }
}
