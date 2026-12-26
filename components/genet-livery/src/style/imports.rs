use std::collections::HashMap;

use genet_document_resources::ResolvedStylesheet;
use livery::stylesheet::{CssRule, ImportRule, RuleEdit};

use super::{AuthorStylesheet, StyleSet};

impl StyleSet {
    /// The key of the sheet that an import rule has brought in, once it is loaded.
    pub fn cssom_imported_sheet(&self, sheet: u64, index: usize) -> Option<u64> {
        let sheet = self.sheet(sheet)?;
        let CssRule::Import(rule) = sheet.items().get(index)? else {
            return None;
        };
        let import_index = import_index(sheet, rule)?;
        let mut sheets = self.authors.iter().chain(self.kept.values());
        let imported = sheets.find(|candidate| is_imported(candidate, sheet, import_index));
        imported.map(AuthorStylesheet::key)
    }

    /// The importing sheet and the place of the rule in it, unless a script has removed the rule.
    fn import_place(&self, sheet: u64) -> Option<(u64, usize)> {
        let importer = self.sheet(sheet)?.importer?;
        let mut imports = self.sheet(importer)?.imports();
        let (item, _) =
            imports.find(|(item, _)| self.cssom_imported_sheet(importer, *item) == Some(sheet))?;
        Some((importer, item))
    }

    /// The media queries that stand beside the sheet: in its element or in the rule that imports
    /// it.
    pub fn cssom_sheet_media(&self, sheet: u64) -> Option<String> {
        if let Some((importer, item)) = self.import_place(sheet) {
            return self.cssom_rule(importer, &[item])?.condition_text();
        }
        Some(self.sheet(sheet)?.condition().to_string())
    }

    /// Gives the sheet other media queries, an imported one in the rule that imports it.
    pub fn set_cssom_sheet_media(&mut self, sheet: u64, text: &str) {
        if let Some((importer, item)) = self.import_place(sheet) {
            self.edit_cssom_rule(importer, &[item], RuleEdit::Media(text));
        } else if let Some(target) = self.sheet_mut(sheet) {
            target.set_condition(text);
            self.follow_change(sheet);
        }
    }

    /// Takes a sheet out of the cascade or puts it back. An imported sheet stays in it, as in
    /// browsers.
    pub fn set_cssom_sheet_disabled(&mut self, sheet: u64, is_disabled: bool) {
        let target = self.sheet_mut(sheet);
        if target.is_some_and(|target| target.set_disabled(is_disabled)) {
            self.follow_change(sheet);
        }
    }

    pub(super) fn importer(&self, sheet: usize) -> Option<usize> {
        let importer = self.authors.get(sheet)?.importer?;
        let mut authors = self.authors.iter();
        authors.position(|author| author.key() == importer)
    }

    /// The place of the sheet that was loaded for the rule among those of the document.
    pub(super) fn imported_sheet(&self, importer: usize, rule: &ImportRule) -> Option<usize> {
        let importer = &self.authors[importer];
        let import_index = import_index(importer, rule)?;
        let mut authors = self.authors.iter();
        authors.position(|author| is_imported(author, importer, import_index))
    }

    /// Puts every imported sheet under the media queries of the rules that lead to it. A sheet
    /// that no rule leads to any more is out of use. Imported sheets stand before the sheet that
    /// imports them.
    pub(super) fn follow_imports(&mut self) {
        for sheet in 0..self.authors.len() {
            let is_outermost = self.importer(sheet).is_none();
            let sheet = &mut self.authors[sheet];
            sheet.in_use = is_outermost && !sheet.is_disabled();
        }
        for sheet in (0..self.authors.len()).rev() {
            let importer = &self.authors[sheet];
            if !importer.in_use || importer.resolved_imports.is_empty() {
                continue;
            }
            let imported: Vec<_> = importer
                .imports()
                .filter_map(|(_, rule)| {
                    let mut media = importer.document_media().to_vec();
                    media.push(rule.media().clone());
                    Some((self.imported_sheet(sheet, rule)?, media))
                })
                .collect();
            for (child, media) in imported {
                let child = &mut self.authors[child];
                child.in_use = true;
                child.stylesheet.set_document_media(media);
            }
        }
    }
}

/// Which of the loaded imports the rule stands for. An edited text can have its imports at other
/// places than the text that was loaded.
fn import_index(importer: &AuthorStylesheet, rule: &ImportRule) -> Option<usize> {
    let imports = &importer.resolved_imports;
    let names_it = |index: &usize| {
        let import = imports.get(*index);
        import.is_some_and(|import| import.authored_url == rule.url())
    };
    Some(rule.number()?)
        .filter(names_it)
        .or_else(|| (0..imports.len()).find(names_it))
}

fn is_imported(sheet: &AuthorStylesheet, importer: &AuthorStylesheet, import_index: usize) -> bool {
    let parent = sheet.import_parent;
    sheet.importer == Some(importer.key())
        && parent.is_some_and(|parent| parent.import_index == import_index)
}

/// The sheets of the list `loaded`, taken from `present` with the changes that scripts have made
/// if the same text stands at the same place there, and what is left of `present`. New sheets get
/// their keys from `next_key` on, one for each place in the list.
pub(super) fn retain_author_sheets(
    present: Vec<AuthorStylesheet>,
    loaded: &[ResolvedStylesheet],
    next_key: u64,
) -> (Vec<AuthorStylesheet>, Vec<AuthorStylesheet>) {
    let mut present = present.into_iter().map(Some).collect::<Vec<_>>();
    let mut keys = HashMap::new();
    let mut authors = Vec::with_capacity(loaded.len());
    for (place, source) in loaded.iter().enumerate().rev() {
        let parent = source.import_parent;
        let importer = parent.and_then(|parent| keys.get(&parent.sheet_id).copied());
        let import_index = parent.map(|parent| parent.import_index);
        let stands_there = |sheet: &AuthorStylesheet| {
            sheet.importer == importer
                && sheet.import_parent.map(|parent| parent.import_index) == import_index
                && sheet.was_read_from(source)
        };
        let retained = present
            .iter_mut()
            .rfind(|sheet| sheet.as_ref().is_some_and(stands_there))
            .and_then(Option::take);
        let sheet = match retained {
            Some(mut sheet) => {
                sheet.refresh_resource_graph(source);
                sheet
            },
            None => AuthorStylesheet::from_resolved(source, next_key + place as u64, importer),
        };
        keys.insert(source.sheet_id, sheet.key());
        authors.push(sheet);
    }
    authors.reverse();
    (authors, present.into_iter().flatten().collect())
}
