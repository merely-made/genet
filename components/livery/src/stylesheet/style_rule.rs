use std::{error::Error, fmt, sync::Arc};

use super::container::{ContainerQuery, ContainerSnapshot};
use crate::cascade::{
    CascadeLayer, DeclarationBlock, MatchedCustomDeclaration, MatchedDeclaration, Origin,
    Specificity, parse_declaration_block,
};
use crate::css_comments::CommentMap;
use crate::media::{Device, MediaParseError, MediaQueryList};
use crate::selector::{
    Element, RelationalDependency, SelectorList, SelectorParseError, StateDependency,
};
use crate::values::MissingLengths;

#[derive(Debug)]
pub enum StyleRuleError {
    Selector(SelectorParseError),
    Media(MediaParseError),
}

impl fmt::Display for StyleRuleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Selector(error) => write!(formatter, "selector: {error}"),
            Self::Media(error) => write!(formatter, "media query: {error}"),
        }
    }
}

impl Error for StyleRuleError {}

#[derive(Clone, Debug, PartialEq)]
pub struct StyleRule {
    selectors: SelectorList,
    declarations: DeclarationBlock,
    authored_ranges: bool,
    selector_text: String,
    declaration_text: String,
    conditions: Arc<[RuleCondition]>,
    origin: Origin,
    layer: CascadeLayer,
    source_order: u64,
    tree_counting: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum RuleCondition {
    Media(MediaQueryList),
    Container(ContainerQuery),
}

impl RuleCondition {
    fn matches(&self, device: &Device, containers: &[ContainerSnapshot]) -> bool {
        match self {
            Self::Media(media) => media.matches(device),
            Self::Container(query) => query.matches(containers, device),
        }
    }
}

fn declares_tree_counting(declarations: &str) -> bool {
    let lowered = declarations.to_ascii_lowercase();
    lowered.contains("sibling-index(") || lowered.contains("sibling-count(")
}

impl StyleRule {
    pub fn parse(
        selectors: &str,
        declarations: &str,
        media: Option<&str>,
        origin: Origin,
        layer: CascadeLayer,
        source_order: u64,
    ) -> Result<Self, StyleRuleError> {
        let conditions = media
            .map(str::parse)
            .transpose()
            .map_err(StyleRuleError::Media)?
            .map(RuleCondition::Media);
        let selectors_parsed = SelectorList::parse(selectors).map_err(StyleRuleError::Selector)?;
        let mut rule = Self::with_selectors(
            selectors_parsed,
            selectors.trim().to_owned(),
            declarations,
            origin,
        );
        rule.conditions = conditions.into_iter().collect();
        rule.layer = layer;
        rule.source_order = source_order;
        Ok(rule)
    }

    pub(super) fn with_selectors(
        selectors: SelectorList,
        selector_text: String,
        declarations: &str,
        origin: Origin,
    ) -> Self {
        Self {
            selectors,
            declarations: parse_declaration_block(declarations),
            authored_ranges: false,
            selector_text,
            declaration_text: declarations.trim().to_owned(),
            tree_counting: declares_tree_counting(declarations),
            conditions: Arc::new([]),
            origin,
            layer: CascadeLayer::Unlayered,
            source_order: 0,
        }
    }

    pub(super) fn indexed(&self, conditions: Arc<[RuleCondition]>, source_order: u64) -> Self {
        let mut rule = self.clone();
        rule.conditions = conditions;
        rule.source_order = source_order;
        rule
    }

    pub(super) fn set_source_order(&mut self, source_order: u64) {
        self.source_order = source_order;
    }

    pub(super) fn selectors(&self) -> &SelectorList {
        &self.selectors
    }

    pub(super) fn set_selectors(&mut self, selectors: SelectorList, selector_text: String) {
        self.selectors = selectors;
        self.selector_text = selector_text;
    }

    pub(super) fn set_declarations(&mut self, declarations: &str) {
        self.declarations = parse_declaration_block(declarations);
        self.authored_ranges = false;
        self.declaration_text = declarations.trim().to_owned();
        self.tree_counting = declares_tree_counting(declarations);
    }

    pub fn declaration_block(&self) -> &DeclarationBlock {
        &self.declarations
    }

    pub fn selector_text(&self) -> &str {
        &self.selector_text
    }

    pub fn declaration_text(&self) -> &str {
        &self.declaration_text
    }

    pub fn authored_occurrence(&self, index: usize) -> Option<usize> {
        self.authored_ranges.then_some(())?;
        let occurrence = *self.declarations.declaration_occurrences.get(index)?;
        Some(self.declarations.authored.get(occurrence)?.ranges.name.start)
    }

    pub(super) fn project_source(&mut self, body: &str, source: Option<&CommentMap>) {
        if let Some(source) = source {
            self.authored_ranges = true;
            let base = body.as_ptr().addr() - source.clean.as_ptr().addr();
            for declaration in &mut self.declarations.authored {
                declaration.ranges.project_in_sheet(source, base);
            }
        }
    }

    pub fn relational_dependencies(&self) -> Vec<RelationalDependency> {
        self.selectors.relational_dependencies()
    }

    pub fn state_dependencies(&self) -> Vec<StateDependency> {
        self.selectors.state_dependencies()
    }

    pub fn has_sibling_dependency(&self) -> bool {
        self.selectors.has_sibling_dependency()
    }

    pub fn has_structural_dependency(&self) -> bool {
        self.selectors.has_structural_dependency() || self.tree_counting
    }

    /// Whether the place of an ancestor among its siblings can decide a match.
    pub fn place_reaches_descendants(&self) -> bool {
        self.selectors.place_reaches_descendants()
    }

    /// Whether the declarations read `sibling-index()` or `sibling-count()`.
    pub fn counts_siblings(&self) -> bool {
        self.tree_counting
    }

    /// The specificity the selectors match with, conditions aside.
    pub fn selector_specificity<E>(
        &self,
        element: &E,
        pseudo: Option<crate::selector::GeneratedPseudo>,
    ) -> Option<Specificity>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        self.selectors
            .matching_specificity_for_pseudo(element, true, None, pseudo)
    }

    pub fn depends_on_text_content(&self) -> bool {
        self.selectors.depends_on_text_content()
    }

    pub fn tests_attribute(&self, name: &str) -> bool {
        self.selectors.tests_attribute(name)
    }

    pub fn has_container_query(&self) -> bool {
        self.conditions
            .iter()
            .any(|condition| matches!(condition, RuleCondition::Container(_)))
    }

    pub fn container_query_lengths(&self) -> MissingLengths {
        self.conditions
            .iter()
            .filter_map(|condition| match condition {
                RuleCondition::Container(query) => Some(query.relative_lengths()),
                RuleCondition::Media(_) => None,
            })
            .fold(MissingLengths::default(), MissingLengths::union)
    }

    pub fn source_order(&self) -> u64 {
        self.source_order
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    pub fn crosses_tree_scope(&self) -> bool {
        self.selectors.crosses_tree_scope()
    }

    pub fn selector_keys(&self) -> Vec<crate::selector::SelectorKey> {
        self.selectors.rightmost_keys()
    }

    pub fn has_generated_pseudo(&self) -> bool {
        self.selectors.has_generated_pseudo()
    }

    pub fn matched_declarations<E>(&self, element: &E, device: &Device) -> Vec<MatchedDeclaration>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        self.matched_declarations_with_containers(element, device, &[])
    }

    pub fn matched_declarations_with_containers<E>(
        &self,
        element: &E,
        device: &Device,
        containers: &[ContainerSnapshot],
    ) -> Vec<MatchedDeclaration>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        self.matched_declarations_scoped(element, device, containers, true, None)
    }

    pub fn matched_declarations_scoped<E>(
        &self,
        element: &E,
        device: &Device,
        containers: &[ContainerSnapshot],
        same_scope: bool,
        shadow_host: Option<E>,
    ) -> Vec<MatchedDeclaration>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        self.matched_declarations_scoped_for_pseudo(
            element,
            device,
            containers,
            same_scope,
            shadow_host,
            None,
        )
    }

    pub fn matched_declarations_scoped_for_pseudo<E>(
        &self,
        element: &E,
        device: &Device,
        containers: &[ContainerSnapshot],
        same_scope: bool,
        shadow_host: Option<E>,
        pseudo: Option<crate::selector::GeneratedPseudo>,
    ) -> Vec<MatchedDeclaration>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        if self.declarations.declarations.is_empty() {
            return Vec::new();
        }
        let Some(specificity) =
            self.matching_specificity(element, device, containers, same_scope, shadow_host, pseudo)
        else {
            return Vec::new();
        };
        self.declarations
            .declarations
            .iter()
            .enumerate()
            .map(|(index, declaration)| MatchedDeclaration {
                declaration: declaration.clone(),
                origin: self.origin,
                layer: self.layer,
                specificity,
                source_order: self
                    .source_order
                    .saturating_mul(65_536)
                    .saturating_add(index as u64),
                source_url: None,
                occurrence: None,
            })
            .collect()
    }

    pub fn matched_custom_declarations<E>(
        &self,
        element: &E,
        device: &Device,
    ) -> Vec<MatchedCustomDeclaration>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        self.matched_custom_declarations_with_containers(element, device, &[])
    }

    pub fn matched_custom_declarations_with_containers<E>(
        &self,
        element: &E,
        device: &Device,
        containers: &[ContainerSnapshot],
    ) -> Vec<MatchedCustomDeclaration>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        self.matched_custom_declarations_scoped(element, device, containers, true, None)
    }

    pub fn matched_custom_declarations_scoped<E>(
        &self,
        element: &E,
        device: &Device,
        containers: &[ContainerSnapshot],
        same_scope: bool,
        shadow_host: Option<E>,
    ) -> Vec<MatchedCustomDeclaration>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        self.matched_custom_declarations_scoped_for_pseudo(
            element,
            device,
            containers,
            same_scope,
            shadow_host,
            None,
        )
    }

    pub fn matched_custom_declarations_scoped_for_pseudo<E>(
        &self,
        element: &E,
        device: &Device,
        containers: &[ContainerSnapshot],
        same_scope: bool,
        shadow_host: Option<E>,
        pseudo: Option<crate::selector::GeneratedPseudo>,
    ) -> Vec<MatchedCustomDeclaration>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        if self.declarations.custom.is_empty() {
            return Vec::new();
        }
        let Some(specificity) =
            self.matching_specificity(element, device, containers, same_scope, shadow_host, pseudo)
        else {
            return Vec::new();
        };
        self.declarations
            .custom
            .iter()
            .enumerate()
            .map(|(index, declaration)| MatchedCustomDeclaration {
                declaration: declaration.clone(),
                origin: self.origin,
                layer: self.layer,
                specificity,
                source_order: self
                    .source_order
                    .saturating_mul(65_536)
                    .saturating_add(index as u64),
            })
            .collect()
    }

    fn matching_specificity<E>(
        &self,
        element: &E,
        device: &Device,
        containers: &[ContainerSnapshot],
        same_scope: bool,
        shadow_host: Option<E>,
        pseudo: Option<crate::selector::GeneratedPseudo>,
    ) -> Option<Specificity>
    where
        E: Element<PseudoClass = crate::selector::PseudoClass>,
    {
        self.conditions
            .iter()
            .all(|condition| condition.matches(device, containers))
            .then(|| {
                self.selectors.matching_specificity_for_pseudo(
                    element,
                    same_scope,
                    shadow_host,
                    pseudo,
                )
            })
            .flatten()
    }
}
