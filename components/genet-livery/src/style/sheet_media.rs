use genet_document_resources::ResolvedImportRule;
use livery::media::MediaQueryList;

use super::{AuthorStylesheet, StyleSet};

impl StyleSet {
    pub fn cssom_media(&self, sheet: usize) -> Option<String> {
        let author = self.authors.get(sheet)?;
        Some(author.condition.to_string())
    }

    pub fn set_cssom_media(&mut self, sheet: usize, path: &[usize], text: &str) -> bool {
        let Some(author) = self.authors.get_mut(sheet) else {
            return false;
        };
        let condition = MediaQueryList::parse(text);
        match path {
            [] => author.condition = condition,
            [index] if *index < author.imports.len() => {
                let import = &mut author.imports[*index];
                import.media = Some(condition.to_string());
                let child = import.child_sheet_id;
                let mut authors = self.authors.iter_mut();
                if let Some(child) = authors.find(|author| Some(author.sheet_id) == child) {
                    child.condition = condition;
                }
            },
            _ => {
                let set = self
                    .cssom_group(sheet, path)
                    .is_ok_and(|(target, _, path)| target.set_media_text(&path, text));
                if !set {
                    return false;
                }
            },
        }
        self.rebuild();
        true
    }

    pub(super) fn imported_sheet(&self, import: &ResolvedImportRule) -> Option<&AuthorStylesheet> {
        let child = import.child_sheet_id?;
        self.authors.iter().find(|sheet| sheet.sheet_id == child)
    }

    pub(super) fn import_media(&self, import: &ResolvedImportRule) -> Option<String> {
        self.imported_sheet(import)
            .map(|sheet| sheet.condition.to_string())
            .or_else(|| import.media.clone())
    }

    pub(super) fn apply_sheet_media(&mut self) {
        let media = self
            .authors
            .iter()
            .map(|author| self.media_around(author))
            .collect::<Vec<_>>();
        for (author, media) in self.authors.iter_mut().zip(media) {
            author.stylesheet.set_document_media(media);
        }
    }

    fn media_around(&self, author: &AuthorStylesheet) -> Vec<MediaQueryList> {
        let mut media = Vec::new();
        let mut around = Some(author);
        for _ in 0..self.authors.len() {
            let Some(author) = around else {
                break;
            };
            if !author.condition.queries().is_empty() {
                media.push(author.condition.clone());
            }
            around = author.import_parent.and_then(|parent| {
                let mut authors = self.authors.iter();
                authors.find(|author| author.sheet_id == parent.sheet_id)
            });
        }
        media.reverse();
        media
    }
}
