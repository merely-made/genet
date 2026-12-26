use livery::media::MediaQueryList;

use super::StyleSet;

impl StyleSet {
    pub fn cssom_media(&self, sheet: usize) -> Option<String> {
        let author = self.authors.get(sheet)?;
        Some(author.condition.to_string())
    }

    /// Gives a sheet or a rule other media queries. Those of an imported sheet stand in the rule
    /// that imports it.
    pub fn set_cssom_media(&mut self, sheet: usize, path: &[usize], text: &str) -> bool {
        let place = match path {
            [] => self
                .import_place(sheet)
                .map(|(importer, item)| (importer, vec![item])),
            path => Some((sheet, path.to_vec())),
        };
        let Some(author) = self.authors.get_mut(place.as_ref().map_or(sheet, |place| place.0))
        else {
            return false;
        };
        let is_set = match &place {
            Some((_, path)) => author.stylesheet.set_media_text(path, text),
            None => {
                author.condition = MediaQueryList::parse(text);
                true
            },
        };
        if is_set {
            self.rebuild();
        }
        is_set
    }
}
