use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
    ops::{Deref, DerefMut},
    sync::{Arc, OnceLock},
};

mod batch_patch;
mod page;
mod positional;
pub(crate) use batch_patch::StylePatch;
pub use page::{PageColors, PageDefaults};
mod counters;
mod resolved_grid;
pub(crate) use resolved_grid::resolved_track_list;
#[cfg(test)]
mod used_color_tests;
pub(crate) use counters::resolve as resolve_counters;

use genet_document_resources::{
    ResolvedImportRule, ResolvedStylesheet, StylesheetImportParent, StylesheetOwner, resolve_url,
};
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};
use livery::{
    ComputedValues, PropertyId, PropertyValue, ShorthandId,
    cascade::{
        CascadeLayer, ColorComputeContext, DeclarationError, MatchedCustomDeclaration,
        MatchedDeclaration, Origin, Specificity, cascade_reporting_explicit_inheritance,
        parse_declaration_block,
    },
    custom::CustomProperties,
    media::{Device, ViewportSizes},
    selector::{RelationalDependency, SelectorKey},
    stylesheet::{
        ContainerSnapshot, CssomRule, FontFaceRule, Keyframes, RuleMutationError, StyleRule,
        Stylesheet, StylesheetDiagnostic,
    },
    values::{
        AutoColor, BackgroundImage, BorderStyle, BorderWidth, BoxShadow, ColumnWidth,
        ComputedColor, CounterStyles, FlexBasis, FontSize, Length, LengthPercentage, LengthUnit,
        LineHeight, Margin, OutlineOffset, OutlineStyle, Padding, Position, Size, SystemColor,
        TreeCounts, UsedColorContext,
    },
};

use crate::{
    CAMBIUM_UA_DEFAULTS, InteractionStates, LegacyDescendantAlignment,
    PresentationalHintDiagnostic, PresentationalHintProvider, PresentationalHints, SelectorTree,
};

#[derive(Clone, Debug, PartialEq)]
pub struct UsedValueContext {
    pub border_box: (f32, f32),
    pub containing_inline_size: Option<f32>,
    pub grid: Option<buckram::GridGeometry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthorStylesheet {
    sheet_id: u64,
    document_order: u64,
    owner: StylesheetOwner,
    owner_node: Option<u64>,
    source_url: Option<String>,
    requested_url: Option<String>,
    content_type: Option<String>,
    media: Option<String>,
    imports: Vec<ResolvedImportRule>,
    import_parent: Option<StylesheetImportParent>,
    cssom_key: String,
    authored_text: String,
    stylesheet: Stylesheet,
}

impl AuthorStylesheet {
    fn from_resolved(sheet: &ResolvedStylesheet, cssom_key: String) -> Self {
        Self {
            sheet_id: sheet.sheet_id,
            document_order: sheet.document_order,
            owner: sheet.owner,
            owner_node: sheet.owner_node,
            source_url: sheet.source_url.clone(),
            requested_url: sheet.requested_url.clone(),
            content_type: sheet.content_type.clone(),
            media: sheet.media.clone(),
            imports: sheet.imports.clone(),
            import_parent: sheet.import_parent,
            cssom_key,
            authored_text: sheet.text.clone(),
            stylesheet: Stylesheet::parse(&sheet.text, Origin::Author)
                .with_document_media(sheet.media.as_deref()),
        }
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

    pub fn cssom_key(&self) -> &str {
        &self.cssom_key
    }

    fn resolved_font_faces(&self) -> impl Iterator<Item = FontFaceRule> + '_ {
        let source_url = self.source_url.as_deref();
        self.stylesheet
            .font_faces()
            .iter()
            .cloned()
            .map(move |face| face.remap_source_urls(|source| resolve_url(source_url, source)))
    }

    fn refresh_resource_graph(&mut self, source: &ResolvedStylesheet, cssom_key: String) {
        self.sheet_id = source.sheet_id;
        self.imports = source.imports.clone();
        self.import_parent = source.import_parent;
        self.cssom_key = cssom_key;
    }

    fn can_retain_live_cssom(&self, source: &ResolvedStylesheet) -> bool {
        self.owner != StylesheetOwner::Imported
            && source.owner != StylesheetOwner::Imported
            && self.owner == source.owner
            && self.owner_node == source.owner_node
            && self.source_url == source.source_url
            && self.requested_url == source.requested_url
            && self.content_type == source.content_type
            && self.media == source.media
            && self.authored_text == source.text
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CssomImportRule {
    pub href: String,
    pub media: Option<String>,
    pub child_sheet_key: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CssomImportOwner {
    pub parent_sheet_key: String,
    pub import_index: usize,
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

#[derive(Clone, Debug, Default, PartialEq)]
struct SelectorIndex {
    by_id: HashMap<Box<str>, Vec<u32>>,
    by_class: HashMap<Box<str>, Vec<u32>>,
    by_local_name: HashMap<Box<str>, Vec<u32>>,
    universal: Vec<u32>,
}

impl SelectorIndex {
    fn build(rules: &[StyleRule]) -> Self {
        let mut index = Self::default();
        for (position, rule) in rules.iter().enumerate() {
            let position = position as u32;
            let mut keys = rule.selector_keys();
            keys.sort();
            keys.dedup();
            for key in keys {
                match key {
                    SelectorKey::Id(name) => index.by_id.entry(name).or_default().push(position),
                    SelectorKey::Class(name) => {
                        index.by_class.entry(name).or_default().push(position)
                    },
                    SelectorKey::LocalName(name) => {
                        index.by_local_name.entry(name).or_default().push(position)
                    },
                    SelectorKey::Universal => index.universal.push(position),
                }
            }
        }
        index
    }

    fn candidates(
        &self,
        local_name: Option<&str>,
        id: Option<&str>,
        classes: Option<&str>,
        out: &mut Vec<u32>,
    ) {
        out.clear();
        out.extend_from_slice(&self.universal);
        if let Some(local_name) = local_name {
            if let Some(bucket) = self.by_local_name.get(local_name) {
                out.extend_from_slice(bucket);
            }
        }
        if let Some(id) = id {
            if let Some(bucket) = self.by_id.get(id) {
                out.extend_from_slice(bucket);
            }
        }
        if let Some(classes) = classes {
            for class in classes.split_ascii_whitespace() {
                if let Some(bucket) = self.by_class.get(class) {
                    out.extend_from_slice(bucket);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyleSet {
    pub(crate) page_defaults: Option<PageDefaults>,
    ua: Stylesheet,
    authors: Vec<AuthorStylesheet>,
    document_base_url: Option<String>,
    rules: Vec<StyleRule>,
    index: SelectorIndex,
    positional: positional::PositionalRules,
    relational: Vec<RelationalDependency>,
    rule_sheets: Vec<Option<usize>>,
    font_faces: Vec<FontFaceRule>,
    keyframes: Vec<SourcedKeyframes>,
    counter_styles: Arc<CounterStyles>,
    diagnostics: Vec<StylesheetDiagnostic>,
    generation: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct SourcedKeyframes {
    rule: Keyframes,
    source_url: Option<String>,
}

fn cssom_keys(sheets: &[ResolvedStylesheet]) -> Vec<String> {
    fn resolve(
        index: usize,
        sheets: &[ResolvedStylesheet],
        by_id: &HashMap<u64, usize>,
        keys: &mut [Option<String>],
        active: &mut Vec<usize>,
    ) -> String {
        if let Some(key) = &keys[index] {
            return key.clone();
        }
        let sheet = &sheets[index];
        if active.contains(&index) {
            return format!("orphan-import:{}", sheet.sheet_id);
        }
        active.push(index);
        let key = match sheet.import_parent {
            None => sheet.owner_node.map_or_else(
                || format!("document:{}", sheet.document_order),
                |owner_node| format!("node:{owner_node}"),
            ),
            Some(parent) => by_id
                .get(&parent.sheet_id)
                .copied()
                .map(|parent_index| {
                    let parent_key = resolve(parent_index, sheets, by_id, keys, active);
                    format!("{parent_key}/import:{}", parent.import_index)
                })
                .unwrap_or_else(|| format!("orphan-import:{}", sheet.sheet_id)),
        };
        active.pop();
        keys[index] = Some(key.clone());
        key
    }

    let by_id = sheets
        .iter()
        .enumerate()
        .map(|(index, sheet)| (sheet.sheet_id, index))
        .collect::<HashMap<_, _>>();
    let mut keys = vec![None; sheets.len()];
    for index in 0..sheets.len() {
        let _ = resolve(index, sheets, &by_id, &mut keys, &mut Vec::new());
    }
    keys.into_iter()
        .enumerate()
        .map(|(index, key)| {
            key.unwrap_or_else(|| format!("orphan-import:{}", sheets[index].sheet_id))
        })
        .collect()
}

impl StyleSet {
    pub fn cambium(author_sheets: &[&str]) -> Self {
        Self::parse(CAMBIUM_UA_DEFAULTS, author_sheets)
    }

    pub fn parse(ua_sheet: &str, author_sheets: &[&str]) -> Self {
        let author_sheets = author_sheets
            .iter()
            .enumerate()
            .map(|(document_order, text)| ResolvedStylesheet {
                sheet_id: document_order as u64,
                owner: StylesheetOwner::Inline,
                owner_node: None,
                source_url: None,
                requested_url: None,
                content_type: None,
                media: None,
                imports: Vec::new(),
                import_parent: None,
                text: (*text).to_owned(),
                document_order: document_order as u64,
            })
            .collect::<Vec<_>>();
        Self::parse_resolved(ua_sheet, &author_sheets)
    }

    pub fn cambium_resources(author_sheets: &[ResolvedStylesheet]) -> Self {
        Self::parse_resolved(CAMBIUM_UA_DEFAULTS, author_sheets)
    }

    pub fn parse_resolved(ua_sheet: &str, author_sheets: &[ResolvedStylesheet]) -> Self {
        let mut result = Self {
            ua: Stylesheet::parse(ua_sheet, Origin::UserAgent),
            document_base_url: author_sheets
                .iter()
                .filter(|sheet| sheet.owner == StylesheetOwner::Inline)
                .find_map(|sheet| sheet.source_url.clone()),
            ..Self::default()
        };
        let cssom_keys = cssom_keys(author_sheets);
        for (source, cssom_key) in author_sheets.iter().zip(cssom_keys) {
            result
                .authors
                .push(AuthorStylesheet::from_resolved(source, cssom_key));
        }
        result.rebuild();
        result
    }

    pub fn replace_author_sheets(&mut self, author_sheets: &[ResolvedStylesheet]) {
        let cssom_keys = cssom_keys(author_sheets);
        let mut previous = self
            .authors
            .drain(..)
            .map(Some)
            .collect::<Vec<Option<AuthorStylesheet>>>();
        let mut authors = Vec::with_capacity(author_sheets.len());
        for (source, cssom_key) in author_sheets.iter().zip(cssom_keys) {
            let retained = previous
                .iter()
                .position(|candidate| {
                    candidate
                        .as_ref()
                        .is_some_and(|candidate| candidate.can_retain_live_cssom(source))
                })
                .and_then(|index| previous[index].take());
            let author = match retained {
                Some(mut retained) => {
                    retained.refresh_resource_graph(source, cssom_key);
                    retained
                },
                None => AuthorStylesheet::from_resolved(source, cssom_key),
            };
            authors.push(author);
        }
        self.authors = authors;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.rules.clear();
        self.rule_sheets.clear();
        self.font_faces.clear();
        self.keyframes.clear();
        self.diagnostics.clear();
        self.diagnostics.extend_from_slice(self.ua.diagnostics());
        self.rules.extend(self.ua.reindexed_rules(0));
        self.rule_sheets.resize(self.rules.len(), None);
        self.font_faces.extend(self.ua.font_faces().iter().cloned());
        self.keyframes.extend(
            self.ua
                .keyframes()
                .iter()
                .cloned()
                .map(|rule| SourcedKeyframes {
                    rule,
                    source_url: None,
                }),
        );
        let mut source_order = 0_u64;
        for (index, author) in self.authors.iter().enumerate() {
            self.diagnostics.extend_from_slice(author.diagnostics());
            self.rules.extend(author.reindexed_rules(source_order));
            self.rule_sheets.resize(self.rules.len(), Some(index));
            source_order = source_order.saturating_add(author.rules().len() as u64);
            self.font_faces.extend(author.resolved_font_faces());
            let source_url = author
                .source_url()
                .or(self.document_base_url.as_deref())
                .map(str::to_owned);
            self.keyframes
                .extend(
                    author
                        .keyframes()
                        .iter()
                        .cloned()
                        .map(|rule| SourcedKeyframes {
                            rule,
                            source_url: source_url.clone(),
                        }),
                );
        }
        self.counter_styles = CounterStyles::with_rules(
            self.ua
                .counter_styles()
                .iter()
                .chain(self.authors.iter().flat_map(|sheet| sheet.counter_styles())),
        );
        self.index = SelectorIndex::build(&self.rules);
        self.positional = positional::PositionalRules::of(&self.rules);
        self.relational.clear();
        for dependency in self.rules.iter().flat_map(StyleRule::relational_dependencies) {
            if !self.relational.contains(&dependency) {
                self.relational.push(dependency);
            }
        }
        self.generation = self.generation.saturating_add(1);
    }

    pub fn rule_sheets(&self) -> &[Option<usize>] {
        &self.rule_sheets
    }

    pub fn author_sheets(&self) -> &[AuthorStylesheet] {
        &self.authors
    }

    pub fn document_sheet_indexes(&self) -> Vec<usize> {
        self.authors
            .iter()
            .enumerate()
            .filter_map(|(index, sheet)| {
                (sheet.owner != StylesheetOwner::Imported).then_some(index)
            })
            .collect()
    }

    pub fn author_index_by_cssom_key(&self, key: &str) -> Option<usize> {
        self.authors
            .iter()
            .position(|sheet| sheet.cssom_key() == key)
    }

    pub fn cssom_key(&self, sheet: usize) -> Option<&str> {
        self.authors.get(sheet).map(AuthorStylesheet::cssom_key)
    }

    pub fn cssom_rule_count(&self, sheet: usize) -> Option<usize> {
        self.authors
            .get(sheet)
            .map(|sheet| sheet.imports.len().saturating_add(sheet.items().len()))
    }

    pub fn cssom_rule(&self, sheet: usize, path: &[usize]) -> Option<CssomRule> {
        let (first, rest) = path.split_first()?;
        let parent = self.authors.get(sheet)?;
        if *first < parent.imports.len() {
            return rest.is_empty().then(|| {
                let import = &parent.imports[*first];
                CssomRule::import(&import.authored_url, import.media.as_deref())
            });
        }
        parent
            .items()
            .get(first.saturating_sub(parent.imports.len()))?
            .cssom_rule_at(rest)
    }

    pub fn cssom_import_rule(&self, sheet: usize, index: usize) -> Option<CssomImportRule> {
        let parent = self.authors.get(sheet)?;
        let import = parent.imports.get(index)?;
        let child_sheet_key = import.child_sheet_id.and_then(|child_sheet_id| {
            self.authors
                .iter()
                .find(|sheet| sheet.sheet_id == child_sheet_id)
                .map(|sheet| sheet.cssom_key.clone())
        });
        Some(CssomImportRule {
            href: import.authored_url.clone(),
            media: import.media.clone(),
            child_sheet_key,
        })
    }

    pub fn cssom_import_owner(&self, sheet: usize) -> Option<CssomImportOwner> {
        let parent = self.authors.get(sheet)?.import_parent?;
        let parent_sheet = self
            .authors
            .iter()
            .find(|sheet| sheet.sheet_id == parent.sheet_id)?;
        Some(CssomImportOwner {
            parent_sheet_key: parent_sheet.cssom_key.clone(),
            import_index: parent.import_index,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn relational_dependencies(&self) -> &[RelationalDependency] {
        &self.relational
    }

    pub(crate) fn depends_on_text_content(&self) -> bool {
        self.rules.iter().any(StyleRule::depends_on_text_content)
    }

    pub(crate) fn tests_attribute(&self, name: &str) -> bool {
        self.rules.iter().any(|rule| rule.tests_attribute(name))
    }

    pub(crate) fn has_container_queries(&self) -> bool {
        self.rules.iter().any(StyleRule::has_container_query)
    }

    pub fn insert_author_rule(
        &mut self,
        sheet: usize,
        rule: &str,
        index: usize,
    ) -> Result<usize, RuleMutationError> {
        let target = self
            .authors
            .get_mut(sheet)
            .ok_or(RuleMutationError::IndexSize)?;
        let inserted = target.insert_rule(rule, index)?;
        self.rebuild();
        Ok(inserted)
    }

    pub fn insert_cssom_rule(
        &mut self,
        sheet: usize,
        group: &[usize],
        rule: &str,
        index: usize,
    ) -> Result<usize, RuleMutationError> {
        let (target, import_count, group) = self.cssom_group(sheet, group)?;
        let local = index.checked_sub(import_count).ok_or_else(|| {
            RuleMutationError::Syntax(
                "inserting before a retained @import rule is not supported".to_owned(),
            )
        })?;
        target.insert_rule_in(&group, rule, local)?;
        self.rebuild();
        Ok(index)
    }

    fn cssom_group(
        &mut self,
        sheet: usize,
        path: &[usize],
    ) -> Result<(&mut Stylesheet, usize, Vec<usize>), RuleMutationError> {
        let target = self
            .authors
            .get_mut(sheet)
            .ok_or(RuleMutationError::IndexSize)?;
        let import_count = target.imports.len();
        let Some((first, rest)) = path.split_first() else {
            return Ok((&mut target.stylesheet, import_count, Vec::new()));
        };
        let first = first
            .checked_sub(import_count)
            .ok_or(RuleMutationError::IndexSize)?;
        let group = std::iter::once(first).chain(rest.iter().copied()).collect();
        Ok((&mut target.stylesheet, 0, group))
    }

    pub fn set_cssom_selector_text(&mut self, sheet: usize, path: &[usize], text: &str) -> bool {
        let changed = self
            .cssom_group(sheet, path)
            .is_ok_and(|(target, _, path)| target.set_selector_text(&path, text));
        if changed {
            self.rebuild();
        }
        changed
    }

    pub fn set_cssom_declaration_text(
        &mut self,
        sheet: usize,
        path: &[usize],
        text: &str,
    ) -> bool {
        let changed = self
            .cssom_group(sheet, path)
            .is_ok_and(|(target, _, path)| target.set_declaration_text(&path, text));
        if changed {
            self.rebuild();
        }
        changed
    }

    pub fn delete_author_rule(
        &mut self,
        sheet: usize,
        index: usize,
    ) -> Result<(), RuleMutationError> {
        let target = self
            .authors
            .get_mut(sheet)
            .ok_or(RuleMutationError::IndexSize)?;
        target.delete_rule(index)?;
        self.rebuild();
        Ok(())
    }

    pub fn delete_cssom_rule(
        &mut self,
        sheet: usize,
        group: &[usize],
        index: usize,
    ) -> Result<(), RuleMutationError> {
        let (target, import_count, group) = self.cssom_group(sheet, group)?;
        let local = index.checked_sub(import_count).ok_or_else(|| {
            RuleMutationError::Syntax(
                "deleting a retained @import rule is not supported".to_owned(),
            )
        })?;
        target.delete_rule_in(&group, local)?;
        self.rebuild();
        Ok(())
    }

    pub fn rules(&self) -> &[StyleRule] {
        &self.rules
    }

    pub fn font_faces(&self) -> &[FontFaceRule] {
        &self.font_faces
    }

    pub fn counter_styles(&self) -> &CounterStyles {
        &self.counter_styles
    }

    pub fn diagnostics(&self) -> &[StylesheetDiagnostic] {
        &self.diagnostics
    }

    pub(crate) fn keyframes(&self, name: &str) -> Option<&Keyframes> {
        self.keyframes_with_source(name)
            .map(|(keyframes, _)| keyframes)
    }

    pub(crate) fn keyframes_with_source(&self, name: &str) -> Option<(&Keyframes, Option<&str>)> {
        self.keyframes
            .iter()
            .rev()
            .find(|entry| entry.rule.name().eq_ignore_ascii_case(name))
            .map(|entry| (&entry.rule, entry.source_url.as_deref()))
    }
}

mod author_sheets;
pub use author_sheets::{DraftRefusal, prepare_stylesheet_draft, write_inline_stylesheet};
mod explanation;
pub use explanation::explain_element_cascade;
use explanation::{ExplanationProbe, with_source_url};

#[derive(Clone, Debug)]
pub struct StylePlane<Id> {
    values: HashMap<Id, ComputedValues>,
    generated: HashMap<(Id, buckram::PseudoElement), (ComputedValues, String)>,
    markers: HashMap<Id, String>,
    first_letter: HashMap<Id, FirstLetterCascade>,
    custom: HashMap<Id, CustomProperties>,
    inline_diagnostics: HashMap<Id, Vec<DeclarationError>>,
    presentational_hint_diagnostics: HashMap<Id, Vec<PresentationalHintDiagnostic>>,
    legacy_descendant_alignment: HashMap<Id, LegacyDescendantAlignment>,
    explicit_inheritance: HashSet<Id>,
    place_marks: HashMap<Id, u64>,
    explanation_probe: Option<ExplanationProbe<Id>>,
    page: Option<page::PageMatch<Id>>,
    color_context: ColorComputeContext,
    used_colors: OnceLock<Arc<Self>>,
}

#[derive(Clone, Debug, PartialEq)]
struct FirstLetterCascade {
    declarations: Vec<MatchedDeclaration>,
    custom: Vec<MatchedCustomDeclaration>,
    device: Device,
    tree_counts: TreeCounts,
}

impl<Id> PartialEq for StylePlane<Id>
where
    Id: Eq + Hash,
{
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values
            && self.same_generated_text(other)
            && self.first_letter == other.first_letter
            && self.custom == other.custom
            && self.inline_diagnostics == other.inline_diagnostics
            && self.presentational_hint_diagnostics == other.presentational_hint_diagnostics
            && self.legacy_descendant_alignment == other.legacy_descendant_alignment
            && self.explicit_inheritance == other.explicit_inheritance
            && self.page == other.page
            && self.color_context == other.color_context
    }
}

impl<Id> Default for StylePlane<Id> {
    fn default() -> Self {
        Self {
            values: HashMap::new(),
            generated: HashMap::new(),
            markers: HashMap::new(),
            first_letter: HashMap::new(),
            custom: HashMap::new(),
            inline_diagnostics: HashMap::new(),
            presentational_hint_diagnostics: HashMap::new(),
            legacy_descendant_alignment: HashMap::new(),
            explicit_inheritance: HashSet::new(),
            place_marks: HashMap::new(),
            explanation_probe: None,
            page: None,
            color_context: ColorComputeContext::default(),
            used_colors: OnceLock::new(),
        }
    }
}

impl<Id> StylePlane<Id>
where
    Id: Eq + Hash,
{
    pub fn get(&self, id: Id) -> Option<&ComputedValues> {
        self.values.get(&id)
    }

    pub(crate) fn title_used_in_generated_content(&self, id: Id) -> bool
    where
        Id: Copy,
    {
        use buckram::PseudoElement::{After, Before, Marker};
        use livery::values::{Content, ContentItem};
        [Before, After, Marker].iter().any(|pseudo| {
            self.generated.get(&(id, *pseudo)).is_some_and(|(style, _)| {
                matches!(&style.content, Content::Items(items) if items.iter().any(|item|
                    matches!(item, ContentItem::Attribute(name) if name.eq_ignore_ascii_case("title"))))
            })
        })
    }

    pub(crate) fn background_image_urls(&self) -> impl Iterator<Item = &str> {
        self.values
            .values()
            .chain(self.generated.values().map(|(style, _)| style))
            .filter_map(|style| match &style.background_image {
                BackgroundImage::Url(url) => Some(url.as_ref()),
                _ => None,
            })
    }

    fn same_generated_text(&self, other: &Self) -> bool {
        self.generated == other.generated && self.markers == other.markers
    }

    pub fn marker_text(&self, id: Id) -> Option<&str> {
        self.markers.get(&id).map(String::as_str)
    }

    pub fn generated_text(&self, id: Id, pseudo: buckram::PseudoElement) -> Option<&str> {
        self.generated
            .get(&(id, pseudo))
            .map(|(_, text)| text.as_str())
    }

    pub(crate) fn generated_image(&self, id: Id, pseudo: buckram::PseudoElement) -> Option<&str> {
        self.generated_style(id, pseudo)?.content.single_image()
    }

    pub(crate) fn generated_style(
        &self,
        id: Id,
        pseudo: buckram::PseudoElement,
    ) -> Option<&ComputedValues> {
        self.generated.get(&(id, pseudo)).map(|(style, _)| style)
    }

    pub(crate) fn has_first_letter(&self, id: Id) -> bool {
        self.first_letter.contains_key(&id)
    }

    pub(crate) fn first_letter_style(
        &self,
        origin: Id,
        parent: Id,
        inherited: &ComputedValues,
    ) -> Option<ComputedValues> {
        let rule = self.first_letter.get(&origin)?;
        let (mut style, _, _) = cascade_reporting_logical_properties(
            Some(inherited),
            self.custom.get(&parent),
            rule.declarations.clone(),
            rule.custom.clone(),
            self.color_context,
        );
        if style.float != livery::values::Float::None {
            return None;
        }
        resolve_viewport_units(&mut style, &rule.device, rule.tree_counts);
        resolve_font_metrics(&mut style, Some(inherited));
        style.resolve_used_colors_in_place(self.used_color_context_for(&style));
        Some(style)
    }

    pub(crate) fn differs_only_in_background_color(&self, previous: &Self) -> bool {
        let mut changed = false;
        let only_background = self.values.len() == previous.values.len()
            && self.same_generated_text(previous)
            && self.first_letter == previous.first_letter
            && self.custom == previous.custom
            && self.inline_diagnostics == previous.inline_diagnostics
            && self.color_context == previous.color_context
            && self.values.iter().all(|(id, current)| {
                let Some(previous) = previous.values.get(id) else {
                    return false;
                };
                changed |= current != previous;
                let mut normalized = previous.clone();
                normalized.background_color = current.background_color.clone();
                normalized == *current
            });
        only_background && changed
    }

    /// Whether boxes laid out with `previous` are also right for these styles.
    pub fn keeps_layout(&self, previous: &Self) -> bool {
        use livery::values::{Transform, TransformStyle, Visibility, ZIndex};

        let two_dimensional = |transform: &Transform| {
            matches!(transform, Transform::Functions(functions)
                if !functions.is_empty() && functions.iter().all(|function| !function.is_3d()))
        };
        let keeps_boxes =
            |visibility: Visibility| matches!(visibility, Visibility::Visible | Visibility::Hidden);
        self.values.len() == previous.values.len()
            && self.same_generated_text(previous)
            && self.first_letter == previous.first_letter
            && self.custom == previous.custom
            && self.inline_diagnostics == previous.inline_diagnostics
            && self.color_context == previous.color_context
            && self.values.iter().all(|(id, current)| {
                let Some(previous) = previous.values.get(id) else {
                    return false;
                };
                if current == previous {
                    return true;
                }
                let mut normalized = previous.clone();
                normalized.background_color = current.background_color.clone();
                normalized.accent_color = current.accent_color.clone();
                normalized.outline_color = current.outline_color.clone();
                normalized.outline_style = current.outline_style;
                normalized.outline_width = current.outline_width;
                normalized.outline_offset = current.outline_offset;
                if self.first_letter.is_empty()
                    && keeps_boxes(current.visibility)
                    && keeps_boxes(previous.visibility)
                {
                    normalized.visibility = current.visibility;
                }
                if normalized == *current {
                    return true;
                }
                if !matches!(current.position, Position::Absolute | Position::Fixed) {
                    return false;
                }
                normalized.border_top_left_radius = current.border_top_left_radius;
                normalized.border_top_right_radius = current.border_top_right_radius;
                normalized.border_bottom_right_radius = current.border_bottom_right_radius;
                normalized.border_bottom_left_radius = current.border_bottom_left_radius;
                if normalized == *current {
                    return true;
                }
                if current.transform_style != TransformStyle::Flat
                    || !two_dimensional(&current.transform)
                    || !two_dimensional(&previous.transform)
                    || !matches!(current.z_index, ZIndex::Integer(_))
                    || !matches!(previous.z_index, ZIndex::Integer(_))
                {
                    return false;
                }
                normalized.transform = current.transform.clone();
                normalized.z_index = current.z_index;
                normalized == *current
            })
    }

    pub(crate) fn only_positioned_insets_changed(&self, previous: &Self) -> Option<Id>
    where
        Id: Copy,
    {
        if self.values.len() != previous.values.len()
            || !self.same_generated_text(previous)
            || self.first_letter != previous.first_letter
            || self.custom != previous.custom
            || self.inline_diagnostics != previous.inline_diagnostics
            || self.color_context != previous.color_context
        {
            return None;
        }

        let mut changed = None;
        for (id, current) in &self.values {
            let previous = previous.values.get(id)?;
            if current == previous {
                continue;
            }
            if !matches!(current.position, Position::Absolute | Position::Fixed)
                || current.position != previous.position
            {
                return None;
            }
            let mut normalized = previous.clone();
            normalized.top = current.top;
            normalized.right = current.right;
            normalized.bottom = current.bottom;
            normalized.left = current.left;
            if normalized != *current || changed.replace(*id).is_some() {
                return None;
            }
        }
        changed
    }

    pub(crate) fn only_positioned_leaf_geometry_changed(&self, previous: &Self) -> Option<Id>
    where
        Id: Copy,
    {
        if self.values.len() != previous.values.len()
            || !self.same_generated_text(previous)
            || self.first_letter != previous.first_letter
            || self.custom != previous.custom
            || self.inline_diagnostics != previous.inline_diagnostics
            || self.color_context != previous.color_context
        {
            return None;
        }

        let mut changed = None;
        for (id, current) in &self.values {
            let previous = previous.values.get(id)?;
            if current == previous {
                continue;
            }
            if !matches!(current.position, Position::Absolute | Position::Fixed)
                || current.position != previous.position
                || (current.width == previous.width && current.height == previous.height)
            {
                return None;
            }
            let mut normalized = previous.clone();
            normalized.top = current.top;
            normalized.right = current.right;
            normalized.bottom = current.bottom;
            normalized.left = current.left;
            normalized.width = current.width;
            normalized.height = current.height;
            if normalized != *current || changed.replace(*id).is_some() {
                return None;
            }
        }
        changed
    }

    pub(crate) fn used_color_context(&self, id: Id) -> Option<UsedColorContext> {
        self.get(id)
            .map(|values| self.used_color_context_for(values))
    }

    pub(crate) fn used_canvas_color(&self, id: Id) -> Option<livery::values::Color> {
        let context = self.used_color_context(id)?;
        Some(ComputedColor::System(SystemColor::Canvas).resolve_used(context))
    }

    pub fn used_color(&self, id: Id) -> Option<[f32; 4]>
    where
        Id: Copy,
    {
        let color = self
            .get(id)?
            .color
            .resolve_used(self.used_color_context(id)?);
        let (r, g, b, a) = color.to_srgb()?;
        Some([r, g, b, a])
    }

    pub(crate) fn with_used_colors(&self) -> &Self
    where
        Id: Clone,
    {
        self.used_colors
            .get_or_init(|| {
                let mut used = self.clone();
                for values in used.values.values_mut() {
                    values.resolve_used_colors_in_place(self.used_color_context_for(values));
                }
                for (values, _) in used.generated.values_mut() {
                    values.resolve_used_colors_in_place(self.used_color_context_for(values));
                }
                Arc::new(used)
            })
            .as_ref()
    }

    fn invalidate_used_colors(&mut self) {
        self.used_colors.take();
    }

    pub(crate) fn resolve_used_color_value(&self, id: Id, value: PropertyValue) -> PropertyValue {
        if let Some(context) = self.used_color_context(id) {
            resolve_property_used_colors(value, context)
        } else {
            value
        }
    }

    pub fn custom_properties(&self, id: Id) -> Option<&CustomProperties> {
        self.custom.get(&id)
    }

    pub fn computed_style(&self, id: Id, property: &str) -> Option<String> {
        self.computed_style_with_used_size(id, property, None)
    }

    pub fn computed_style_with_used_size(
        &self,
        id: Id,
        property: &str,
        used_size: Option<(f32, f32)>,
    ) -> Option<String> {
        self.computed_style_with_used_values(
            id,
            property,
            used_size.map(|border_box| UsedValueContext {
                border_box,
                containing_inline_size: None,
                grid: None,
            }),
        )
    }

    pub fn computed_style_with_used_values(
        &self,
        id: Id,
        property: &str,
        used: Option<UsedValueContext>,
    ) -> Option<String> {
        if property.starts_with("--") {
            return self.custom_properties(id)?.get(property).cloned();
        }
        let property_name = property.to_ascii_lowercase();
        let values = self.get(id)?;
        if let Some(shorthand) = ShorthandId::from_css_name(&property_name) {
            return self.computed_box_shorthand(values, shorthand);
        }
        let property = PropertyId::from_css_name(&property_name)?;
        let property = property.to_physical(values.writing_mode, values.direction);
        if let Some(grid) = used.as_ref().and_then(|used| used.grid.as_ref()) {
            match property {
                PropertyId::GridTemplateColumns => return Some(resolved_track_list(&grid.columns)),
                PropertyId::GridTemplateRows => return Some(resolved_track_list(&grid.rows)),
                _ => {},
            }
        }
        if let Some(used) = &used
            && box_is_unadorned(values)
        {
            let value = match property {
                PropertyId::Width => Some(used.border_box.0),
                PropertyId::Height => Some(used.border_box.1),
                PropertyId::MarginTop => used_margin(values.margin_top, values, used),
                PropertyId::MarginRight => used_margin(values.margin_right, values, used),
                PropertyId::MarginBottom => used_margin(values.margin_bottom, values, used),
                PropertyId::MarginLeft => used_margin(values.margin_left, values, used),
                _ => None,
            };
            if let Some(value) = value {
                return Some(used_px(value));
            }
        }
        if property == PropertyId::Transform {
            let em = match values.font_size {
                FontSize::Value(LengthPercentage::Length(Length {
                    value,
                    unit: LengthUnit::Px,
                })) => value,
                _ => 16.0,
            };
            let reference_box = definite_transform_reference_box(values, em);
            return Some(values.transform.to_computed_css(em, reference_box));
        }
        if property == PropertyId::FlexBasis {
            return Some(computed_flex_basis_css(values.get(property)));
        }
        if property == PropertyId::ColumnWidth
            && let ColumnWidth::Length(LengthPercentage::Length(length)) = values.column_width
            && length.value == 0.0
        {
            return Some("0px".to_owned());
        }
        let value = match values.get(property) {
            PropertyValue::AutoColor(AutoColor::Auto)
                if property == PropertyId::OutlineColor
                    && values.outline_style != OutlineStyle::Auto =>
            {
                PropertyValue::Color(ComputedColor::CURRENT_COLOR)
            },
            value => value,
        };
        Some(computed_value_css(resolve_property_used_colors(
            value,
            self.used_color_context_for(values),
        )))
    }

    fn computed_box_shorthand(
        &self,
        values: &ComputedValues,
        shorthand: ShorthandId,
    ) -> Option<String> {
        if shorthand == ShorthandId::Flex {
            return Some(format!(
                "{} {} {}",
                values.get(PropertyId::FlexGrow).to_css_string(),
                values.get(PropertyId::FlexShrink).to_css_string(),
                computed_flex_basis_css(values.get(PropertyId::FlexBasis)),
            ));
        }
        if shorthand == ShorthandId::FlexFlow {
            let direction = values.get(PropertyId::FlexDirection).to_css_string();
            let wrap = values.get(PropertyId::FlexWrap).to_css_string();
            return Some(match (direction.as_str(), wrap.as_str()) {
                ("row", "nowrap") => direction,
                ("row", _) => wrap,
                (_, "nowrap") => direction,
                _ => format!("{direction} {wrap}"),
            });
        }
        if let Some(grid) = livery::values::computed_grid_shorthand(values, shorthand) {
            return Some(grid);
        }
        if !matches!(
            shorthand,
            ShorthandId::BorderColor | ShorthandId::BorderStyle | ShorthandId::BorderWidth
        ) {
            return None;
        }
        let sides = shorthand
            .metadata()
            .longhands
            .iter()
            .map(|&property| {
                computed_value_css(resolve_property_used_colors(
                    values.get(property),
                    self.used_color_context_for(values),
                ))
            })
            .collect::<Vec<_>>();
        (sides.len() == 4).then(|| serialize_four_sides(&sides))
    }

    pub(crate) fn get_mut(&mut self, id: Id) -> Option<&mut ComputedValues> {
        self.invalidate_used_colors();
        self.values.get_mut(&id)
    }

    pub(crate) fn resolve_relative_lengths(
        &mut self,
        id: Id,
        environment: livery::values::RelativeLengthEnvironment,
    ) -> bool {
        self.invalidate_used_colors();
        self.values
            .get_mut(&id)
            .is_some_and(|computed| resolve_relative_lengths(computed, environment))
    }

    pub(crate) fn resolve_ch_lengths(
        &mut self,
        text: &mut crate::TextSystem,
        viewport: ViewportSizes,
    ) {
        self.invalidate_used_colors();
        let generated = self.generated.values_mut().map(|(style, _)| style);
        for computed in self.values.values_mut().chain(generated) {
            batch_patch::resolve_ch(computed, text, viewport);
        }
    }

    pub fn inline_diagnostics(&self, id: Id) -> &[DeclarationError] {
        self.inline_diagnostics.get(&id).map_or(&[], Vec::as_slice)
    }

    pub fn presentational_hint_diagnostics(&self, id: Id) -> &[PresentationalHintDiagnostic] {
        self.presentational_hint_diagnostics
            .get(&id)
            .map_or(&[], Vec::as_slice)
    }

    pub fn legacy_descendant_alignment(&self, id: Id) -> Option<LegacyDescendantAlignment> {
        self.legacy_descendant_alignment.get(&id).copied()
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub(crate) fn uses_counters(&self) -> bool {
        self.values
            .values()
            .any(|style| style.display == livery::values::Display::ListItem)
            || self
                .generated
                .values()
                .any(|(style, _)| style.content.has_counters())
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub(crate) fn remove(&mut self, id: Id)
    where
        Id: Copy,
    {
        self.invalidate_used_colors();
        use buckram::PseudoElement::{After, Before, Marker};
        for pseudo in [Before, After, Marker] {
            self.generated.remove(&(id, pseudo));
        }
        self.markers.remove(&id);
        self.first_letter.remove(&id);
        self.values.remove(&id);
        self.custom.remove(&id);
        self.inline_diagnostics.remove(&id);
        self.presentational_hint_diagnostics.remove(&id);
        self.legacy_descendant_alignment.remove(&id);
        self.explicit_inheritance.remove(&id);
        self.place_marks.remove(&id);
    }

    pub(crate) fn insert_element(
        &mut self,
        id: Id,
        computed: ComputedValues,
        custom: CustomProperties,
    ) where
        Id: Copy,
    {
        self.invalidate_used_colors();
        self.values.insert(id, computed);
        self.custom.insert(id, custom);
    }

    pub(crate) fn retain(&mut self, mut keep_id: impl FnMut(Id) -> bool)
    where
        Id: Copy,
    {
        let used_colors = &mut self.used_colors;
        let mut keep = |id| {
            let retained = keep_id(id);
            if !retained {
                used_colors.take();
            }
            retained
        };
        self.values.retain(|id, _| keep(*id));
        self.generated.retain(|(id, _), _| keep(*id));
        self.markers.retain(|id, _| keep(*id));
        self.first_letter.retain(|id, _| keep(*id));
        self.custom.retain(|id, _| keep(*id));
        self.inline_diagnostics.retain(|id, _| keep(*id));
        self.presentational_hint_diagnostics
            .retain(|id, _| keep(*id));
        self.legacy_descendant_alignment.retain(|id, _| keep(*id));
        self.explicit_inheritance.retain(|id| keep(*id));
        self.place_marks.retain(|id, _| keep(*id));
    }

    fn with_color_context(color_context: ColorComputeContext) -> Self {
        Self {
            color_context,
            ..Self::default()
        }
    }

    pub(crate) fn initial_style(&self) -> ComputedValues {
        let mut values = ComputedValues::default();
        let context = self.used_color_context_for(&values);
        values.resolve_used_colors_in_place(context);
        values
    }

    fn used_color_context_for(&self, values: &ComputedValues) -> UsedColorContext {
        let scheme = values.color_scheme.used_scheme(
            self.color_context.preferred_scheme(),
            self.color_context.normal_scheme(),
        );
        let palette = self.color_context.palette();
        let inherited_foreground = palette.get(scheme, SystemColor::CanvasText);
        let foreground = values.color.resolve_used(UsedColorContext::with_palette(
            inherited_foreground,
            palette,
            scheme,
        ));
        UsedColorContext::with_palette(foreground, palette, scheme)
    }
}

fn resolve_property_used_colors(value: PropertyValue, context: UsedColorContext) -> PropertyValue {
    match value {
        PropertyValue::Color(color) => {
            PropertyValue::Color(ComputedColor::Absolute(color.resolve_used(context)))
        },
        PropertyValue::AutoColor(color) => PropertyValue::AutoColor(
            color.map(|color| ComputedColor::Absolute(color.resolve_used(context))),
        ),
        PropertyValue::BackgroundImage(BackgroundImage::LinearGradient { from, to }) => {
            PropertyValue::BackgroundImage(BackgroundImage::LinearGradient {
                from: ComputedColor::Absolute(from.resolve_used(context)),
                to: ComputedColor::Absolute(to.resolve_used(context)),
            })
        },
        PropertyValue::BoxShadow(BoxShadow::Value(mut shadow)) => {
            shadow.color = ComputedColor::Absolute(shadow.color.resolve_used(context));
            PropertyValue::BoxShadow(BoxShadow::Value(shadow))
        },
        value => value,
    }
}

pub fn resolve_styles<D>(
    dom: &D,
    style_set: &StyleSet,
    device: &Device,
    states: &InteractionStates<D::NodeId>,
) -> StylePlane<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let hints = PresentationalHints::from_html_dom(dom);
    resolve_styles_with_presentational_hints(dom, style_set, device, states, &hints)
}

pub fn resolve_styles_with_presentational_hints<D, P>(
    dom: &D,
    style_set: &StyleSet,
    device: &Device,
    states: &InteractionStates<D::NodeId>,
    hints: &P,
) -> StylePlane<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let selector_tree = SelectorTree::new(dom, states);
    let scopes = tree_scopes(dom, style_set);
    let mut plane = page::prepare(&selector_tree, style_set, device, hints, None, &scopes);
    resolve_subtree_with_containers(
        &selector_tree,
        style_set,
        device,
        dom.document(),
        None,
        None,
        TreeCounts::Deferred,
        &mut plane,
        hints,
        None,
        &scopes,
    );
    resolve_counters(dom, style_set.counter_styles(), &mut plane);
    plane
}

pub(crate) fn resolve_styles_with_containers<D>(
    dom: &D,
    style_set: &StyleSet,
    device: &Device,
    states: &InteractionStates<D::NodeId>,
    containers: &HashMap<D::NodeId, Vec<ContainerSnapshot>>,
) -> StylePlane<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let hints = PresentationalHints::from_html_dom(dom);
    resolve_styles_with_containers_and_presentational_hints(
        dom, style_set, device, states, &hints, containers,
    )
}

pub(crate) fn resolve_styles_with_containers_and_presentational_hints<D, P>(
    dom: &D,
    style_set: &StyleSet,
    device: &Device,
    states: &InteractionStates<D::NodeId>,
    hints: &P,
    containers: &HashMap<D::NodeId, Vec<ContainerSnapshot>>,
) -> StylePlane<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let selector_tree = SelectorTree::new(dom, states);
    let scopes = tree_scopes(dom, style_set);
    let mut plane = page::prepare(
        &selector_tree,
        style_set,
        device,
        hints,
        Some(containers),
        &scopes,
    );
    resolve_subtree_with_containers(
        &selector_tree,
        style_set,
        device,
        dom.document(),
        None,
        None,
        TreeCounts::Deferred,
        &mut plane,
        hints,
        Some(containers),
        &scopes,
    );
    resolve_counters(dom, style_set.counter_styles(), &mut plane);
    plane
}

#[allow(clippy::too_many_arguments)]
pub(crate) struct TreeScopes<Id> {
    rule: Vec<Option<(u64, Id)>>,
}

impl<Id: Copy> TreeScopes<Id> {
    fn empty() -> Self {
        Self { rule: Vec::new() }
    }

    fn scope_of(&self, rule_index: usize) -> Option<(u64, Id)> {
        self.rule.get(rule_index).copied().flatten()
    }

    fn is_empty(&self) -> bool {
        self.rule.is_empty()
    }
}

pub(crate) fn tree_scopes<D>(dom: &D, style_set: &StyleSet) -> TreeScopes<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !dom.has_shadow_trees() {
        return TreeScopes::empty();
    }
    let mut owner_scope: HashMap<u64, (u64, D::NodeId)> = HashMap::new();
    for root in dom.shadow_roots() {
        let Some(host) = dom.shadow_host(root) else {
            continue;
        };
        let key = (dom.opaque_id(root), host);
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            owner_scope.insert(dom.opaque_id(id), key);
            pending.extend(dom.dom_children(id));
        }
    }
    let sheets = style_set.author_sheets();
    let rule = style_set
        .rule_sheets()
        .iter()
        .map(|sheet| {
            let owner = sheets.get((*sheet)?)?.owner_node()?;
            owner_scope.get(&owner).copied()
        })
        .collect();
    TreeScopes { rule }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_subtree<D>(
    selector_tree: &SelectorTree<'_, D>,
    style_set: &StyleSet,
    device: &Device,
    id: D::NodeId,
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    context: &SubtreeStyleContext<D::NodeId>,
    plane: &mut StylePlane<D::NodeId>,
) -> usize
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    resolve_subtree_with_containers(
        selector_tree,
        style_set,
        device,
        id,
        parent,
        parent_custom,
        context
            .counts
            .get(&id)
            .copied()
            .unwrap_or(TreeCounts::Deferred),
        plane,
        &context.hints,
        None,
        &context.scopes,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_root_element<D>(
    selector_tree: &SelectorTree<'_, D>,
    style_set: &StyleSet,
    device: &Device,
    id: D::NodeId,
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    context: &SubtreeStyleContext<D::NodeId>,
    plane: &mut StylePlane<D::NodeId>,
) -> (ComputedValues, CustomProperties)
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    plane.invalidate_used_colors();
    resolve_element(
        selector_tree,
        style_set,
        device,
        id,
        parent,
        parent_custom,
        context
            .counts
            .get(&id)
            .copied()
            .unwrap_or(TreeCounts::Deferred),
        plane,
        &context.hints,
        None,
        &context.scopes,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_root_children<D>(
    selector_tree: &SelectorTree<'_, D>,
    style_set: &StyleSet,
    device: &Device,
    id: D::NodeId,
    computed: &ComputedValues,
    custom: &CustomProperties,
    context: &SubtreeStyleContext<D::NodeId>,
    plane: &mut StylePlane<D::NodeId>,
) -> usize
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    resolve_children(
        selector_tree,
        style_set,
        device,
        id,
        Some(computed),
        Some(custom),
        plane,
        &context.hints,
        None,
        &context.scopes,
    )
}

pub(crate) fn children_inherit_explicitly<D>(
    dom: &D,
    plane: &StylePlane<D::NodeId>,
    id: D::NodeId,
) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    cascade_children(dom, id).into_iter().any(|(child, _)| {
        if dom.kind(child) == NodeKind::Element {
            plane.explicit_inheritance.contains(&child)
        } else {
            crate::with_recursion_stack(|| children_inherit_explicitly(dom, plane, child))
        }
    })
}

fn cascade_children<D>(dom: &D, id: D::NodeId) -> Vec<(D::NodeId, TreeCounts)>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !dom.has_shadow_trees() {
        return child_tree_counts(dom, id);
    }
    let flat: Vec<D::NodeId> = dom.flat_children(id).collect();
    let mut by_parent: HashMap<D::NodeId, Vec<(D::NodeId, TreeCounts)>> = HashMap::new();
    flat.into_iter()
        .map(|child| {
            let counts = match dom.parent(child) {
                Some(parent) => by_parent
                    .entry(parent)
                    .or_insert_with(|| child_tree_counts(dom, parent))
                    .iter()
                    .find_map(|(candidate, counts)| (*candidate == child).then_some(*counts))
                    .unwrap_or(TreeCounts::Deferred),
                None => TreeCounts::Deferred,
            };
            (child, counts)
        })
        .collect()
}

fn child_tree_counts<D>(dom: &D, id: D::NodeId) -> Vec<(D::NodeId, TreeCounts)>
where
    D: LayoutDom,
    D::NodeId: Copy,
{
    let children: Vec<D::NodeId> = dom.dom_children(id).collect();
    let count = children
        .iter()
        .filter(|child| dom.kind(**child) == NodeKind::Element)
        .count() as u32;
    let mut index = 0;
    children
        .into_iter()
        .map(|child| {
            if dom.kind(child) == NodeKind::Element {
                index += 1;
                (child, TreeCounts::new(index, count))
            } else {
                (child, TreeCounts::Deferred)
            }
        })
        .collect()
}

pub(crate) struct SubtreeStyleContext<Id: Eq + Hash> {
    hints: PresentationalHints<Id>,
    scopes: TreeScopes<Id>,
    counts: HashMap<Id, TreeCounts>,
}

impl<Id: Copy + Eq + Hash> SubtreeStyleContext<Id> {
    pub(crate) fn new<D: LayoutDom<NodeId = Id>>(
        dom: &D,
        style_set: &StyleSet,
        roots: &[Id],
    ) -> Self {
        let mut parents = HashSet::new();
        let mut counts = HashMap::new();
        for root in roots {
            if let Some(parent) = dom.parent(*root)
                && parents.insert(parent)
            {
                counts.extend(child_tree_counts(dom, parent));
            }
        }
        Self {
            hints: PresentationalHints::from_html_dom(dom),
            scopes: tree_scopes(dom, style_set),
            counts,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_subtree_with_containers<D, P>(
    selector_tree: &SelectorTree<'_, D>,
    style_set: &StyleSet,
    device: &Device,
    id: D::NodeId,
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    tree_counts: TreeCounts,
    plane: &mut StylePlane<D::NodeId>,
    hints: &P,
    containers: Option<&HashMap<D::NodeId, Vec<ContainerSnapshot>>>,
    scopes: &TreeScopes<D::NodeId>,
) -> usize
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    crate::with_recursion_stack(move || {
        plane.invalidate_used_colors();
        resolve_subtree_on_this_stack(
            selector_tree,
            style_set,
            device,
            id,
            parent,
            parent_custom,
            tree_counts,
            plane,
            hints,
            containers,
            scopes,
        )
    })
}

fn element_local_name<D>(dom: &D, id: D::NodeId) -> Option<std::borrow::Cow<'_, str>>
where
    D: LayoutDom,
{
    let local = dom.element_name(id)?.local.as_str();
    if local.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Some(std::borrow::Cow::Owned(local.to_ascii_lowercase()))
    } else {
        Some(std::borrow::Cow::Borrowed(local))
    }
}

fn generated_content_attribute<D: LayoutDom>(dom: &D, id: D::NodeId, name: &str) -> Option<String> {
    let name = if dom
        .element_name(id)
        .is_some_and(|element| element.ns.as_str() == "http://www.w3.org/1999/xhtml")
    {
        name.to_ascii_lowercase()
    } else {
        name.to_owned()
    };
    dom.attribute(id, &Namespace::default(), &LocalName::from(name))
        .map(str::to_owned)
}

#[allow(clippy::too_many_arguments)]
fn resolve_subtree_on_this_stack<D, P>(
    selector_tree: &SelectorTree<'_, D>,
    style_set: &StyleSet,
    device: &Device,
    id: D::NodeId,
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    tree_counts: TreeCounts,
    plane: &mut StylePlane<D::NodeId>,
    hints: &P,
    containers: Option<&HashMap<D::NodeId, Vec<ContainerSnapshot>>>,
    scopes: &TreeScopes<D::NodeId>,
) -> usize
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    if selector_tree.dom().kind(id) == NodeKind::Element {
        let (computed, custom) = resolve_element(
            selector_tree,
            style_set,
            device,
            id,
            parent,
            parent_custom,
            tree_counts,
            plane,
            hints,
            containers,
            scopes,
        );
        let resolved = 1 + resolve_children(
            selector_tree,
            style_set,
            device,
            id,
            Some(&computed),
            Some(&custom),
            plane,
            hints,
            containers,
            scopes,
        );
        plane.values.insert(id, computed);
        plane.custom.insert(id, custom);
        resolved
    } else {
        resolve_children(
            selector_tree,
            style_set,
            device,
            id,
            parent,
            parent_custom,
            plane,
            hints,
            containers,
            scopes,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_children<D, P>(
    selector_tree: &SelectorTree<'_, D>,
    style_set: &StyleSet,
    device: &Device,
    id: D::NodeId,
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    plane: &mut StylePlane<D::NodeId>,
    hints: &P,
    containers: Option<&HashMap<D::NodeId, Vec<ContainerSnapshot>>>,
    scopes: &TreeScopes<D::NodeId>,
) -> usize
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let mut resolved = 0;
    for (child, child_counts) in cascade_children(selector_tree.dom(), id) {
        resolved += resolve_subtree_with_containers(
            selector_tree,
            style_set,
            device,
            child,
            parent,
            parent_custom,
            child_counts,
            plane,
            hints,
            containers,
            scopes,
        );
    }
    resolved
}

#[allow(clippy::too_many_arguments)]
fn resolve_element<D, P>(
    selector_tree: &SelectorTree<'_, D>,
    style_set: &StyleSet,
    device: &Device,
    id: D::NodeId,
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    tree_counts: TreeCounts,
    plane: &mut StylePlane<D::NodeId>,
    hints: &P,
    containers: Option<&HashMap<D::NodeId, Vec<ContainerSnapshot>>>,
    scopes: &TreeScopes<D::NodeId>,
) -> (ComputedValues, CustomProperties)
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    if let Some(alignment) = hints.descendant_alignment_for(id) {
        plane.legacy_descendant_alignment.insert(id, alignment);
    } else {
        plane.legacy_descendant_alignment.remove(&id);
    }
    let element = selector_tree.element(id).expect("element kind has adapter");
    let candidates = containers
        .and_then(|map| map.get(&id))
        .map_or(&[][..], Vec::as_slice);
    let page::Matches {
        matched,
        matched_custom,
        rule_candidates,
    } = page::collect(
        selector_tree,
        style_set,
        device,
        id,
        plane,
        hints,
        containers,
        scopes,
    );
    if let Some(page) = &mut plane.page {
        page.observe(id, &matched);
    }
    plane.set_place_mark(id, style_set.place_mark(&element, &rule_candidates));
    let explained = plane
        .explanation_probe
        .as_ref()
        .filter(|probe| probe.node == id)
        .map(|_| matched.clone());
    let (mut computed, custom, mut explicit_inheritance) = cascade_reporting_logical_properties(
        parent,
        parent_custom,
        matched,
        matched_custom,
        plane.color_context,
    );
    if let Some((probe, declarations)) = plane.explanation_probe.as_mut().zip(explained) {
        probe.record(declarations, &computed, &custom, parent.is_some());
    }
    resolve_viewport_units(&mut computed, device, tree_counts);
    resolve_font_metrics(&mut computed, parent);
    if !crate::TABLE_LAYOUT {
        flatten_table_display(&mut computed);
    }
    use livery::selector::GeneratedPseudo::{After, Before, FirstLetter};
    let mut pseudos = [
        (
            Before,
            Some(buckram::PseudoElement::Before),
            Vec::new(),
            Vec::new(),
        ),
        (
            After,
            Some(buckram::PseudoElement::After),
            Vec::new(),
            Vec::new(),
        ),
        (FirstLetter, None, Vec::new(), Vec::new()),
    ];
    let element_scope = selector_tree
        .dom()
        .containing_shadow_root(id)
        .map(|root| selector_tree.dom().opaque_id(root));
    for &position in &rule_candidates {
        let rule = &style_set.rules[position as usize];
        if !rule.has_generated_pseudo() {
            continue;
        }
        let scope = scopes.scope_of(position as usize);
        let same_scope =
            rule.origin() == Origin::UserAgent || scope.map(|(root, _)| root) == element_scope;
        let host = scope.and_then(|(_, host)| selector_tree.element(host));
        for (selector_pseudo, _, pseudo_matched, pseudo_custom) in &mut pseudos {
            pseudo_matched.extend(with_source_url(
                rule.matched_declarations_scoped_for_pseudo(
                    &element,
                    device,
                    candidates,
                    same_scope,
                    host,
                    Some(*selector_pseudo),
                ),
                style_set,
                position as usize,
            ));
            pseudo_custom.extend(rule.matched_custom_declarations_scoped_for_pseudo(
                &element,
                device,
                candidates,
                same_scope,
                host,
                Some(*selector_pseudo),
            ));
        }
    }
    for (_, box_pseudo, mut pseudo_matched, pseudo_custom) in pseudos {
        let Some(box_pseudo) = box_pseudo else {
            plane.first_letter.remove(&id);
            pseudo_matched.retain(|matched| {
                let property = matched.declaration.property;
                property.metadata().name.starts_with("font-")
                    || matches!(
                        property,
                        PropertyId::Color
                            | PropertyId::LineHeight
                            | PropertyId::LetterSpacing
                            | PropertyId::WordSpacing
                            | PropertyId::Float
                    )
            });
            if !pseudo_matched.is_empty() {
                plane.first_letter.insert(
                    id,
                    FirstLetterCascade {
                        declarations: pseudo_matched,
                        custom: pseudo_custom,
                        device: *device,
                        tree_counts,
                    },
                );
            }
            continue;
        };
        plane.generated.remove(&(id, box_pseudo));
        if pseudo_matched.is_empty() && pseudo_custom.is_empty() {
            continue;
        }
        let (mut pseudo_style, _, pseudo_inheritance) = cascade_reporting_logical_properties(
            Some(&computed),
            Some(&custom),
            pseudo_matched,
            pseudo_custom,
            plane.color_context,
        );
        explicit_inheritance |= pseudo_inheritance;
        resolve_viewport_units(&mut pseudo_style, device, tree_counts);
        resolve_font_metrics(&mut pseudo_style, Some(&computed));
        let inline = pseudo_style.display == livery::values::Display::Inline
            && pseudo_style.position == Position::Static
            && pseudo_style.float == livery::values::Float::None;
        let positioned = matches!(pseudo_style.position, Position::Absolute | Position::Fixed)
            && matches!(
                pseudo_style.display,
                livery::values::Display::Inline | livery::values::Display::Block
            )
            && pseudo_style.content.single_image().is_none();
        if computed.display != livery::values::Display::None
            && (inline || positioned)
            && let Some(text) = pseudo_style
                .content
                .resolve(|name| generated_content_attribute(selector_tree.dom(), id, name))
        {
            plane
                .generated
                .insert((id, box_pseudo), (pseudo_style, text));
        }
    }
    if explicit_inheritance {
        plane.explicit_inheritance.insert(id);
    } else {
        plane.explicit_inheritance.remove(&id);
    }
    (computed, custom)
}

fn cascade_reporting_logical_properties(
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    matched: Vec<MatchedDeclaration>,
    matched_custom: Vec<MatchedCustomDeclaration>,
    color_context: ColorComputeContext,
) -> (ComputedValues, CustomProperties, bool) {
    let (logical, _, logical_inheritance) = cascade_reporting_explicit_inheritance(
        parent,
        parent_custom,
        matched.clone(),
        matched_custom.clone(),
        color_context,
        |url, base| resolve_url(base, url),
    );
    let logical_values = PropertyId::ALL
        .iter()
        .copied()
        .filter(|property| property.is_logical())
        .map(|property| (property, logical.get(property)))
        .collect::<Vec<_>>();
    let mapped = matched.into_iter().map(|mut declaration| {
        let property = declaration
            .declaration
            .property
            .to_physical(logical.writing_mode, logical.direction);
        if property != declaration.declaration.property {
            declaration.declaration.property = property;
        }
        declaration
    });
    let (mut computed, custom, mapped_inheritance) = cascade_reporting_explicit_inheritance(
        parent,
        parent_custom,
        mapped,
        matched_custom,
        color_context,
        |url, base| resolve_url(base, url),
    );
    for (property, value) in logical_values {
        computed
            .set(property, value)
            .expect("generated logical property read and write types agree");
    }
    (computed, custom, logical_inheritance || mapped_inheritance)
}

#[cfg(test)]
fn cascade_with_logical_properties(
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    matched: Vec<MatchedDeclaration>,
    matched_custom: Vec<MatchedCustomDeclaration>,
    color_context: ColorComputeContext,
) -> (ComputedValues, CustomProperties) {
    let (computed, custom, _) = cascade_reporting_logical_properties(
        parent,
        parent_custom,
        matched,
        matched_custom,
        color_context,
    );
    (computed, custom)
}

fn flatten_table_display(computed: &mut ComputedValues) {
    use livery::values::Display;
    computed.display = match computed.display {
        Display::Table
        | Display::TableRowGroup
        | Display::TableHeaderGroup
        | Display::TableFooterGroup
        | Display::TableRow
        | Display::TableCell
        | Display::TableCaption => Display::Block,
        Display::InlineTable => Display::InlineBlock,
        Display::TableColumn | Display::TableColumnGroup => Display::None,
        other => other,
    };
}

fn resolve_viewport_units(computed: &mut ComputedValues, device: &Device, tree_counts: TreeCounts) {
    let environment = livery::values::RelativeLengthEnvironment::viewport(device.viewport_sizes)
        .with_vertical_writing(computed.writing_mode.is_vertical())
        .with_tree_counts(tree_counts);
    let _ = resolve_relative_lengths(computed, environment);
}

fn resolve_relative_lengths(
    computed: &mut ComputedValues,
    environment: livery::values::RelativeLengthEnvironment,
) -> bool {
    computed.resolve_relative_lengths_in_place(environment)
}

fn resolve_font_metrics(computed: &mut ComputedValues, parent: Option<&ComputedValues>) {
    let parent_size = parent.map_or(16.0, |style| match style.font_size {
        FontSize::Value(LengthPercentage::Length(Length {
            value,
            unit: LengthUnit::Px,
        })) => value,
        _ => 16.0,
    });
    let font_size = match computed.font_size.absolute_px() {
        Some(value) => value,
        None => match computed.font_size {
            FontSize::Value(value) => resolve_length_percentage(value, parent_size, parent_size),
            _ => unreachable!("absolute font sizes returned a px value"),
        },
    }
    .max(0.0);
    computed.font_size = FontSize::Value(LengthPercentage::Length(Length::px(font_size)));
    if let ColumnWidth::Length(length) = computed.column_width {
        let resolved = length.resolve_font_relative(font_size, 16.0);
        computed.column_width = ColumnWidth::Length(match resolved {
            LengthPercentage::Zero => LengthPercentage::Length(Length::ZERO),
            LengthPercentage::Length(length) if length.value < 0.0 => {
                LengthPercentage::Length(Length::ZERO)
            },
            resolved => resolved,
        });
    }
    computed.transform.resolve_lengths(font_size, 16.0);
    computed.outline_width = BorderWidth::Length(Length::px(whole_line_width(
        crate::layout::border_width_px(BorderStyle::Solid, computed.outline_width, font_size),
    )));
    if let OutlineOffset::Length(length) = computed.outline_offset {
        computed.outline_offset =
            OutlineOffset::Length(Length::px(length.unit.to_px(length.value, font_size, 16.0)));
    }

    if let LineHeight::Value(value) = computed.line_height {
        computed.line_height = LineHeight::Value(LengthPercentage::Length(Length::px(
            resolve_length_percentage(value, font_size, font_size).max(0.0),
        )));
    }
    for spacing in [&mut computed.letter_spacing, &mut computed.word_spacing] {
        if let livery::values::Spacing::Length(value) = *spacing {
            *spacing =
                livery::values::Spacing::Length(value.resolve_font_relative(font_size, 16.0));
        }
    }
    computed.flex_basis = computed
        .flex_basis
        .resolve_font_relative(font_size, 16.0)
        .computed_value();
    for template in [
        &mut computed.grid_template_rows,
        &mut computed.grid_template_columns,
    ] {
        *template = template.resolve_font_relative(font_size, 16.0);
    }
    for tracks in [
        &mut computed.grid_auto_rows,
        &mut computed.grid_auto_columns,
    ] {
        *tracks = tracks.resolve_font_relative(font_size, 16.0);
    }
}

/// A line is a whole number of pixels wide, and at least one if it is there at all.
pub(crate) fn whole_line_width(width: f32) -> f32 {
    if width > 0.0 {
        width.floor().max(1.0)
    } else {
        0.0
    }
}

fn resolve_length_percentage(value: LengthPercentage, em: f32, percentage_basis: f32) -> f32 {
    match value {
        LengthPercentage::Zero => 0.0,
        LengthPercentage::Length(length) => length.unit.to_px(length.value, em, 16.0),
        LengthPercentage::Percentage(value) => percentage_basis * value,
        LengthPercentage::Calc(calc) => {
            percentage_basis * calc.percentage + calc.px + calc.em * em + calc.rem * 16.0
        },
        LengthPercentage::Math(math) => {
            LengthPercentage::Math(math).to_px(em, 16.0, percentage_basis)
        },
    }
}

fn definite_transform_reference_box(values: &ComputedValues, em: f32) -> Option<(f32, f32)> {
    if !box_is_unadorned(values) {
        return None;
    }
    Some((
        definite_size(values.width, em)?,
        definite_size(values.height, em)?,
    ))
}

fn box_is_unadorned(values: &ComputedValues) -> bool {
    ![
        values.padding_top,
        values.padding_right,
        values.padding_bottom,
        values.padding_left,
    ]
    .into_iter()
    .any(|padding| padding != Padding::ZERO)
        && ![
            values.border_top_style,
            values.border_right_style,
            values.border_bottom_style,
            values.border_left_style,
        ]
        .into_iter()
        .any(|style| style != BorderStyle::None)
}

pub(super) fn used_px(value: f32) -> String {
    let value = (value * 10_000.0).round() / 10_000.0;
    if value == 0.0 {
        "0px".to_string()
    } else {
        Length::px(value).to_string()
    }
}

fn computed_value_css(value: PropertyValue) -> String {
    match value {
        PropertyValue::BorderWidth(BorderWidth::Length(Length {
            value,
            unit: LengthUnit::Px,
        }))
        | PropertyValue::OutlineOffset(OutlineOffset::Length(Length {
            value,
            unit: LengthUnit::Px,
        })) => used_px(value),
        value => value.to_css_string(),
    }
}

fn computed_flex_basis_css(value: PropertyValue) -> String {
    match value {
        PropertyValue::FlexBasis(FlexBasis::Value(LengthPercentage::Zero)) => "0px".to_owned(),
        PropertyValue::FlexBasis(FlexBasis::Value(LengthPercentage::Length(Length {
            value,
            unit: LengthUnit::Px,
        }))) => used_px(value),
        value => computed_value_css(value),
    }
}

fn serialize_four_sides(sides: &[String]) -> String {
    debug_assert_eq!(sides.len(), 4);
    let count = if sides[1] == sides[3] {
        if sides[0] == sides[2] {
            if sides[0] == sides[1] { 1 } else { 2 }
        } else {
            3
        }
    } else {
        4
    };
    sides[..count].join(" ")
}

fn used_margin(margin: Margin, values: &ComputedValues, context: &UsedValueContext) -> Option<f32> {
    let Margin::Value(value) = margin else {
        return None;
    };
    let basis = if value.has_percentage() {
        context.containing_inline_size?
    } else {
        0.0
    };
    let em = match values.font_size {
        FontSize::Value(LengthPercentage::Length(Length {
            value,
            unit: LengthUnit::Px,
        })) => value,
        _ => 16.0,
    };
    Some(value.to_px(em, 16.0, basis))
}

fn definite_size(size: Size, em: f32) -> Option<f32> {
    let Size::Value(value) = size else {
        return None;
    };
    (!value.has_percentage()).then(|| value.to_px(em, 16.0, 0.0))
}

#[cfg(test)]
mod tests {
    use livery::values::BorderWidth;

    use super::*;

    fn matched(css: &str, source_order: u64) -> MatchedDeclaration {
        let mut block = parse_declaration_block(css);
        assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
        assert_eq!(block.declarations.len(), 1, "{css}");
        MatchedDeclaration {
            declaration: block.declarations.remove(0),
            origin: Origin::Author,
            layer: CascadeLayer::Unlayered,
            specificity: Specificity::INLINE,
            source_order,
            source_url: None,
            occurrence: None,
        }
    }

    #[test]
    fn logical_properties_map_to_the_winning_physical_axis_and_side() {
        let (horizontal, _) = cascade_with_logical_properties(
            None,
            None,
            vec![matched("inline-size: 25px", 0), matched("width: 50px", 1)],
            vec![],
            ColorComputeContext::default(),
        );
        assert_eq!(horizontal.inline_size, "25px".parse().unwrap());
        assert_eq!(horizontal.width, "50px".parse().unwrap());

        let (vertical, _) = cascade_with_logical_properties(
            None,
            None,
            vec![
                matched("writing-mode: vertical-rl", 0),
                matched("height: 50px", 1),
                matched("inline-size: 25px", 2),
            ],
            vec![],
            ColorComputeContext::default(),
        );
        assert_eq!(vertical.inline_size, "25px".parse().unwrap());
        assert_eq!(vertical.height, "25px".parse().unwrap());

        let (ltr, _) = cascade_with_logical_properties(
            None,
            None,
            vec![
                matched("margin-left: 11px", 0),
                matched("margin-inline-start: 17px", 1),
            ],
            vec![],
            ColorComputeContext::default(),
        );
        assert_eq!(ltr.margin_left, "17px".parse().unwrap());

        let (rtl, _) = cascade_with_logical_properties(
            None,
            None,
            vec![
                matched("direction: rtl", 0),
                matched("margin-inline-start: 17px", 1),
                matched("margin-right: 11px", 2),
            ],
            vec![],
            ColorComputeContext::default(),
        );
        assert_eq!(rtl.margin_right, "11px".parse().unwrap());

        let (vertical_rtl, _) = cascade_with_logical_properties(
            None,
            None,
            vec![
                matched("writing-mode: vertical-rl", 0),
                matched("direction: rtl", 1),
                matched("margin-inline-start: 23px", 2),
            ],
            vec![],
            ColorComputeContext::default(),
        );
        assert_eq!(vertical_rtl.margin_bottom, "23px".parse().unwrap());

        let (logical_borders, _) = cascade_with_logical_properties(
            None,
            None,
            vec![
                matched("writing-mode: vertical-rl", 0),
                matched("border-block-start-style: solid", 1),
                matched("border-inline-start-width: 7px", 2),
                matched("border-inline-end-color: red", 3),
            ],
            vec![],
            ColorComputeContext::default(),
        );
        assert_eq!(logical_borders.border_right_style, BorderStyle::Solid);
        assert_eq!(
            logical_borders.border_top_width,
            BorderWidth::Length(Length::px(7.0))
        );
        assert_eq!(
            logical_borders.border_bottom_color.to_srgb8(),
            Some((255, 0, 0, 255))
        );
    }

    #[test]
    fn flattened_font_faces_keep_sheet_relative_sources_while_cssom_stays_authored() {
        fn linked_sheet(
            sheet_id: u64,
            source_url: &str,
            family: &str,
            document_order: u64,
        ) -> ResolvedStylesheet {
            ResolvedStylesheet {
                sheet_id,
                owner: StylesheetOwner::Linked,
                owner_node: Some(sheet_id),
                source_url: Some(source_url.to_owned()),
                requested_url: Some(source_url.to_owned()),
                content_type: Some("text/css".to_owned()),
                media: None,
                imports: Vec::new(),
                import_parent: None,
                text: format!("@font-face {{ font-family: {family}; src: url(\"font.ttf\"); }}"),
                document_order,
            }
        }

        let styles = StyleSet::cambium_resources(&[
            linked_sheet(1, "https://example.test/first/site.css", "First", 0),
            linked_sheet(2, "https://example.test/second/site.css", "Second", 1),
        ]);

        assert_eq!(
            styles
                .font_faces()
                .iter()
                .map(|face| face.sources()[0].as_ref())
                .collect::<Vec<_>>(),
            [
                "https://example.test/first/font.ttf",
                "https://example.test/second/font.ttf",
            ]
        );
        for sheet in 0..2 {
            let rule = styles
                .cssom_rule(sheet, &[0])
                .expect("retained author @font-face CSSOM rule");
            assert!(
                rule.css_text.contains("url(\"font.ttf\")"),
                "CSSOM keeps the authored source spelling: {}",
                rule.css_text
            );
            assert!(
                !rule.css_text.contains("https://example.test/"),
                "flattened resource remapping cannot rewrite CSSOM: {}",
                rule.css_text
            );
        }
    }
}
