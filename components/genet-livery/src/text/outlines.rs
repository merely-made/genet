use super::*;

#[derive(Debug, Default)]
pub(super) struct FontOutlines {
    drawn: genet_fonts::GlyphOutlines,
    faces: HashMap<FontInstanceKey, parley::FontData>,
}

impl TextSystem {
    pub(crate) fn glyph_outline(
        &mut self,
        font: FontInstanceKey,
        size: f32,
        glyph: u32,
    ) -> Option<genet_fonts::GlyphOutline> {
        let FontOutlines { drawn, faces } = &mut self.outlines;
        let data = match faces.get(&font) {
            Some(face) => face.clone(),
            None => {
                let resource = self.fonts.get(&font)?;
                let bytes = parley::fontique::Blob::new(resource.data.clone());
                let face = parley::FontData::new(bytes, resource.index);
                faces.insert(font, face.clone());
                face
            },
        };
        let font = genet_fonts::RunFont {
            data,
            size,
            coords: Arc::default(),
            synthesis: parley::fontique::Synthesis::default(),
        };
        drawn.glyph(&font, glyph)
    }
}

impl<Id: Copy + Eq + Hash> TextFrame<Id> {
    pub(crate) fn peek(
        &self,
        source: Id,
        decorators: &Decorators<'_, Id>,
        commands: &mut Vec<PaintCmd>,
    ) -> bool {
        if let Some(group) = self.source_groups.get(&source) {
            for prepared in &self.prepared_groups[*group] {
                if prepared.source == source {
                    prepared.clone().emit(decorators, commands);
                }
            }
        }
        self.prepared_sources.contains(&source)
    }
}
