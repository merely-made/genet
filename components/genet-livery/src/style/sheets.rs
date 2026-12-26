use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use genet_document_resources::{
    ResolvedImportRule, ResolvedStylesheet, StylesheetImportParent, StylesheetOwner, resolve_url,
};
use livery::cascade::Origin;
use livery::media::MediaQueryList;
use livery::stylesheet::{
    Conditional, CssomRule, FontFaceRule, RuleEdit, RuleMutationError, Stylesheet,
};

use super::StyleSet;

#[derive(Clone, Debug, PartialEq)]
pub struct AuthorStylesheet {
    key: u64,
    pub(super) sheet_id: u64,
    pub(super) document_order: u64,
    pub(super) owner: StylesheetOwner,
    pub(super) owner_node: Option<u64>,
    pub(super) owner_version: u64,
    pub(super) source_url: Option<Arc<str>>,
    pub(super) requested_url: Option<String>,
    pub(super) content_type: Option<String>,
    pub(super) media: Option<String>,
    /// The media queries that count for a sheet that nothing imports.
    condition: MediaQueryList,
    pub(super) resolved_imports: Vec<ResolvedImportRule>,
    pub(super) import_parent: Option<StylesheetImportParent>,
    /// The key of the sheet that imports this one.
    pub(super) importer: Option<u64>,
    pub(super) authored_text: String,
    pub(super) stylesheet: Stylesheet,
    is_disabled: bool,
    /// Whether its rules count. An imported sheet needs the rule that imports it.
    pub(super) in_use: bool,
    is_held: bool,
}

impl AuthorStylesheet {
    pub(super) fn from_resolved(
        sheet: &ResolvedStylesheet,
        key: u64,
        importer: Option<u64>,
    ) -> Self {
        let media = sheet.media.as_deref();
        Self {
            key,
            sheet_id: sheet.sheet_id,
            document_order: sheet.document_order,
            owner: sheet.owner,
            owner_node: sheet.owner_node,
            owner_version: sheet.owner_version,
            source_url: sheet.source_url.as_deref().map(Arc::from),
            requested_url: sheet.requested_url.clone(),
            content_type: sheet.content_type.clone(),
            media: sheet.media.clone(),
            condition: media.map(MediaQueryList::parse).unwrap_or_default(),
            resolved_imports: sheet.imports.clone(),
            import_parent: sheet.import_parent,
            importer,
            authored_text: sheet.text.clone(),
            stylesheet: Stylesheet::parse(&sheet.text, Origin::Author).with_document_media(media),
            is_disabled: false,
            in_use: true,
            is_held: false,
        }
    }

    /// The sheet of a rule that a script has removed.
    fn of_removed_rule(key: u64, stylesheet: Stylesheet) -> Self {
        Self {
            key,
            sheet_id: 0,
            document_order: 0,
            owner: StylesheetOwner::Inline,
            owner_node: None,
            owner_version: 0,
            source_url: None,
            requested_url: None,
            content_type: None,
            media: None,
            condition: MediaQueryList::default(),
            resolved_imports: Vec::new(),
            import_parent: None,
            importer: None,
            authored_text: String::new(),
            stylesheet,
            is_disabled: false,
            in_use: false,
            is_held: true,
        }
    }

    /// Names the sheet within its [`StyleSet`]. A sheet that is read anew, because its text or
    /// its element has changed, gets another key, and no key comes twice.
    pub fn key(&self) -> u64 {
        self.key
    }

    pub fn owner(&self) -> StylesheetOwner {
        self.owner
    }

    pub fn owner_node(&self) -> Option<u64> {
        self.owner_node
    }

    pub fn source_url(&self) -> Option<&str> {
        self.source_url.as_deref()
    }

    pub fn requested_url(&self) -> Option<&str> {
        self.requested_url.as_deref()
    }

    pub fn media(&self) -> Option<&str> {
        self.media.as_deref()
    }

    pub fn is_disabled(&self) -> bool {
        self.is_disabled
    }

    /// Whether anything had to be loaded for the sheet.
    pub fn was_asked_for(&self) -> bool {
        let is_there = |import: &ResolvedImportRule| import.child_sheet_id.is_some();
        self.owner != StylesheetOwner::Inline || self.resolved_imports.iter().any(is_there)
    }

    pub(super) fn set_disabled(&mut self, is_disabled: bool) -> bool {
        std::mem::replace(&mut self.is_disabled, is_disabled) != is_disabled
    }

    pub(super) fn condition(&self) -> &MediaQueryList {
        &self.condition
    }

    /// Takes other media queries for a sheet that nothing imports.
    pub(super) fn set_condition(&mut self, text: &str) {
        self.condition = MediaQueryList::parse(text);
        let media = vec![self.condition.clone()];
        self.stylesheet.set_document_media(media);
    }

    pub(super) fn resolved_font_faces(
        &self,
    ) -> impl Iterator<Item = Conditional<FontFaceRule>> + '_ {
        let source_url = self.source_url.as_deref();
        self.stylesheet
            .font_faces()
            .iter()
            .cloned()
            .map(move |face| {
                face.map(|face| face.remap_source_urls(|source| resolve_url(source_url, source)))
            })
    }

    pub(super) fn refresh_resource_graph(&mut self, source: &ResolvedStylesheet) {
        self.sheet_id = source.sheet_id;
        self.resolved_imports = source.imports.clone();
        self.import_parent = source.import_parent;
        if self.media != source.media {
            self.media.clone_from(&source.media);
            self.set_condition(source.media.as_deref().unwrap_or_default());
        }
    }

    pub(super) fn was_read_from(&self, source: &ResolvedStylesheet) -> bool {
        self.owner == source.owner
            && self.owner_node == source.owner_node
            && self.owner_version == source.owner_version
            && self.source_url() == source.source_url.as_deref()
            && self.requested_url == source.requested_url
            && self.content_type == source.content_type
            && self.authored_text == source.text
    }
}

impl Deref for AuthorStylesheet {
    type Target = Stylesheet;

    fn deref(&self) -> &Self::Target {
        &self.stylesheet
    }
}

impl DerefMut for AuthorStylesheet {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.stylesheet
    }
}

/// Scripts name a sheet by its key and a rule by the indices that lead to it.
impl StyleSet {
    /// The sheets that the document has at present, also those of its shadow trees.
    pub fn author_sheets(&self) -> &[AuthorStylesheet] {
        &self.authors
    }

    /// Those of them that no other sheet imports.
    pub fn document_sheets(&self) -> impl Iterator<Item = &AuthorStylesheet> {
        let sheets = self.authors.iter();
        sheets.filter(|sheet| sheet.owner != StylesheetOwner::Imported)
    }

    /// The sheet with the key, also one that only a script still holds.
    pub fn sheet(&self, key: u64) -> Option<&AuthorStylesheet> {
        let present = self.authors.iter().find(|sheet| sheet.key == key);
        present.or_else(|| self.kept.get(&key))
    }

    pub(super) fn sheet_mut(&mut self, key: u64) -> Option<&mut AuthorStylesheet> {
        let present = self.authors.iter_mut().find(|sheet| sheet.key == key);
        present.or_else(|| self.kept.get_mut(&key))
    }

    /// Keeps a sheet for a script until [`Self::release_sheet`], also when its element goes away
    /// or gets another text.
    pub fn hold_sheet(&mut self, key: u64) {
        if let Some(sheet) = self.sheet_mut(key) {
            sheet.is_held = true;
        }
    }

    /// Lets go of a sheet that no script holds any more.
    pub fn release_sheet(&mut self, key: u64) {
        let Some(sheet) = self.kept.remove(&key) else {
            if let Some(sheet) = self.sheet_mut(key) {
                sheet.is_held = false;
            }
            return;
        };
        if sheet.resolved_imports.is_empty() {
            return;
        }
        let kept = self.kept.values();
        let imported = kept.filter(|sheet| sheet.importer == Some(key) && !sheet.is_held);
        let imported = imported.map(AuthorStylesheet::key).collect::<Vec<_>>();
        for key in imported {
            self.release_sheet(key);
        }
    }

    /// Keeps those of the sheets that a script holds, and what they import. Imported sheets stand
    /// before the sheet that imports them.
    pub(super) fn keep_held(&mut self, gone: Vec<AuthorStylesheet>) {
        for mut sheet in gone.into_iter().rev() {
            let importer = sheet.importer.and_then(|key| self.kept.get(&key));
            if sheet.is_held || importer.is_some() {
                sheet.owner_node = None;
                sheet.in_use = false;
                self.kept.insert(sheet.key, sheet);
            }
        }
    }

    pub fn cssom_rule(&self, sheet: u64, path: &[usize]) -> Option<CssomRule<'_>> {
        let (first, rest) = path.split_first()?;
        let rule = self.sheet(sheet)?.items().get(*first)?;
        rule.cssom_rule().at(rest)
    }

    pub fn insert_author_rule(
        &mut self,
        index_of_sheet: usize,
        rule: &str,
        index: usize,
    ) -> Result<usize, RuleMutationError> {
        self.insert_cssom_rule(self.key_at(index_of_sheet)?, &[], rule, index)
    }

    pub fn delete_author_rule(
        &mut self,
        index_of_sheet: usize,
        index: usize,
    ) -> Result<(), RuleMutationError> {
        self.delete_cssom_rule(self.key_at(index_of_sheet)?, &[], index)
    }

    fn key_at(&self, index_of_sheet: usize) -> Result<u64, RuleMutationError> {
        let sheet = self.authors.get(index_of_sheet);
        let key = sheet.map(AuthorStylesheet::key);
        key.ok_or(RuleMutationError::IndexSize)
    }

    pub fn insert_cssom_rule(
        &mut self,
        sheet: u64,
        group: &[usize],
        rule: &str,
        index: usize,
    ) -> Result<usize, RuleMutationError> {
        self.change_rules(sheet, |sheet| sheet.insert_rule_in(group, rule, index))
    }

    pub fn delete_cssom_rule(
        &mut self,
        sheet: u64,
        group: &[usize],
        index: usize,
    ) -> Result<(), RuleMutationError> {
        self.change_rules(sheet, |sheet| sheet.delete_rule_in(group, index))
    }

    /// Removes a rule that a script holds. The script finds it in the sheet whose key comes back,
    /// where the way to it is as long as before and every step is 0.
    pub fn take_cssom_rule(
        &mut self,
        sheet: u64,
        group: &[usize],
        index: usize,
    ) -> Result<u64, RuleMutationError> {
        let alone = self.change_rules(sheet, |sheet| sheet.take_rule_in(group, index))?;
        let key = self.next_key;
        self.next_key += 1;
        let alone = AuthorStylesheet::of_removed_rule(key, alone);
        self.kept.insert(key, alone);
        Ok(key)
    }

    fn change_rules<T>(
        &mut self,
        sheet: u64,
        change: impl FnOnce(&mut Stylesheet) -> Result<T, RuleMutationError>,
    ) -> Result<T, RuleMutationError> {
        let target = self.sheet_mut(sheet).ok_or(RuleMutationError::IndexSize)?;
        let result = change(target)?;
        self.follow_change(sheet);
        Ok(result)
    }

    /// Changes a rule. A text that can't stand there changes nothing.
    pub fn edit_cssom_rule(&mut self, sheet: u64, path: &[usize], edit: RuleEdit<'_>) -> bool {
        let target = self.sheet_mut(sheet);
        let changed = target.is_some_and(|sheet| sheet.edit_rule(path, edit));
        if changed {
            self.follow_change(sheet);
        }
        changed
    }

    pub(super) fn follow_change(&mut self, sheet: u64) {
        if !self.kept.contains_key(&sheet) {
            self.rebuild();
        }
    }
}
