use std::collections::hash_map::Entry;

use super::*;

#[derive(Debug, Default)]
pub(super) struct FontOutlines {
    drawn: genet_fonts::GlyphOutlines,
    faces: HashMap<FontInstanceKey, genet_fonts::RunFont>,
}

impl TextSystem {
    pub(crate) fn glyph_outline(
        &mut self,
        font: FontInstanceKey,
        size: f32,
        glyph: u32,
    ) -> Option<genet_fonts::GlyphOutline> {
        let FontOutlines { drawn, faces } = &mut self.outlines;
        let face = match faces.entry(font) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(place) => {
                let resource = self.fonts.get(&font)?;
                let bytes = parley::fontique::Blob::new(resource.data.clone());
                let data = parley::FontData::new(bytes, resource.index);
                place.insert(genet_fonts::RunFont::at(data, size, &resource.axes))
            },
        };
        face.size = size;
        drawn.glyph(face, glyph)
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
