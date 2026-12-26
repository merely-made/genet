use livery::stylesheet::{CssRule, ImportRule};

use super::{AuthorStylesheet, CssomImportOwner, CssomImportRule, StyleSet};

impl StyleSet {
    pub fn cssom_import_rule(&self, sheet: usize, index: usize) -> Option<CssomImportRule> {
        let CssRule::Import(rule) = self.authors.get(sheet)?.items().get(index)? else {
            return None;
        };
        let layer_name = rule.layer().map(|layer| {
            let name = layer.name().map(ToString::to_string);
            name.unwrap_or_default()
        });
        let child = self.imported_sheet(sheet, rule);
        Some(CssomImportRule {
            href: rule.url().to_owned(),
            media: rule.media().to_string(),
            layer_name,
            supports_text: rule.supports_text().map(str::to_owned),
            child_sheet_key: child.map(|child| self.authors[child].cssom_key.clone()),
        })
    }

    /// The rule that brings the sheet in, unless a script has removed it.
    pub fn cssom_import_owner(&self, sheet: usize) -> Option<CssomImportOwner> {
        let (importer, import_index) = self.import_place(sheet)?;
        Some(CssomImportOwner {
            parent_sheet_key: self.authors[importer].cssom_key.clone(),
            import_index,
        })
    }

    /// The importing sheet and the place of the rule among its items.
    pub(super) fn import_place(&self, sheet: usize) -> Option<(usize, usize)> {
        let importer = self.importer(sheet)?;
        let mut imports = self.authors[importer].imports();
        let (item, _) = imports.find(|(_, rule)| self.imported_sheet(importer, rule) == Some(sheet))?;
        Some((importer, item))
    }

    pub(super) fn importer(&self, sheet: usize) -> Option<usize> {
        let parent = self.authors.get(sheet)?.import_parent?;
        let mut authors = self.authors.iter();
        authors.position(|author| author.sheet_id == parent.sheet_id)
    }

    /// The place of the sheet that was loaded for the rule.
    pub(super) fn imported_sheet(&self, importer: usize, rule: &ImportRule) -> Option<usize> {
        let importer = &self.authors[importer];
        let import = &importer.resolved_imports[import_index(importer, rule)?];
        let child = import.child_sheet_id?;
        let mut authors = self.authors.iter();
        authors.position(|author| author.sheet_id == child)
    }

    /// Puts every imported sheet under the media queries of the rules that lead to it. A sheet
    /// that no rule leads to any more is out of use. Imported sheets stand before the sheet that
    /// imports them.
    pub(super) fn follow_imports(&mut self) {
        for sheet in 0..self.authors.len() {
            let is_outermost = self.importer(sheet).is_none();
            let sheet = &mut self.authors[sheet];
            sheet.in_use = is_outermost;
            if is_outermost {
                sheet.stylesheet.set_document_media(vec![sheet.condition.clone()]);
            }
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
                child.condition = media.last().cloned().unwrap_or_default();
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
