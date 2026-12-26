use std::sync::Arc;

use crate::ComputedValues;
use crate::cascade::{Origin, cascade_with_custom};
use crate::css_source::{BlockItem, BlockScope, RuleRanges, block_items};
use crate::custom::CustomProperties;
use crate::media::{Device, MediaQueryList};
use crate::selector::{Element, Namespaces, SelectorList};
use crate::supports::SupportsCondition;
use crate::values::CounterStyleRule;

mod conditional;
mod container;
mod cssom;
mod font_face;
mod keyframes;
mod namespace;
mod parse;
mod style_rule;

pub use conditional::Conditional;
pub use container::{ContainerCondition, ContainerQuery, ContainerSnapshot};
pub use cssom::{CssomRule, CssomRuleKind, RuleMutationError};
pub(crate) use font_face::{is_font_format, is_font_technology};
pub use font_face::{
    FaceMetrics, FaceSource, FaceSourceHints, FaceStyle, FaceTraits, FontDisplay, FontFaceRule,
};
pub use keyframes::{Keyframe, Keyframes};
pub use namespace::NamespaceRule;
use namespace::{declared, only_namespaces};
use parse::{Context, RuleParser, rebind};
use style_rule::RuleCondition;
pub use style_rule::{StyleRule, StyleRuleError};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StylesheetDiagnostic {
    pub prelude: String,
    pub message: String,
}

impl StylesheetDiagnostic {
    fn new(prelude: &str, message: impl Into<String>) -> Self {
        Self {
            prelude: prelude.to_owned(),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CssRule {
    Style(StyleBlock),
    NestedDeclarations(StyleRule),
    FontFace(FontFaceRule),
    Media(MediaRule),
    Container(ContainerRule),
    Supports(SupportsRule),
    Keyframes(Keyframes),
    CounterStyle(CounterStyleRule),
    Namespace(NamespaceRule),
}

impl CssRule {
    pub fn children(&self) -> &[CssRule] {
        match self {
            Self::Style(block) => &block.children,
            Self::Media(rule) => &rule.children,
            Self::Container(rule) => &rule.children,
            Self::Supports(rule) => &rule.children,
            Self::NestedDeclarations(_)
            | Self::FontFace(_)
            | Self::Keyframes(_)
            | Self::CounterStyle(_)
            | Self::Namespace(_) => &[],
        }
    }

    fn children_mut(&mut self) -> Option<&mut Vec<CssRule>> {
        match self {
            Self::Style(block) => Some(&mut block.children),
            Self::Media(rule) => Some(&mut rule.children),
            Self::Container(rule) => Some(&mut rule.children),
            Self::Supports(rule) => Some(&mut rule.children),
            Self::NestedDeclarations(_)
            | Self::FontFace(_)
            | Self::Keyframes(_)
            | Self::CounterStyle(_)
            | Self::Namespace(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StyleBlock {
    rule: StyleRule,
    children: Vec<CssRule>,
}

impl StyleBlock {
    pub fn rule(&self) -> &StyleRule {
        &self.rule
    }

    pub fn children(&self) -> &[CssRule] {
        &self.children
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaRule {
    query: MediaQueryList,
    children: Vec<CssRule>,
}

impl MediaRule {
    pub fn query(&self) -> &MediaQueryList {
        &self.query
    }

    pub fn children(&self) -> &[CssRule] {
        &self.children
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContainerRule {
    query: ContainerQuery,
    children: Vec<CssRule>,
}

impl ContainerRule {
    pub fn query(&self) -> &ContainerQuery {
        &self.query
    }

    pub fn children(&self) -> &[CssRule] {
        &self.children
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SupportsRule {
    condition: SupportsCondition,
    children: Vec<CssRule>,
}

impl SupportsRule {
    pub fn condition(&self) -> &SupportsCondition {
        &self.condition
    }

    pub fn children(&self) -> &[CssRule] {
        &self.children
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stylesheet {
    items: Vec<CssRule>,
    origin: Origin,
    source_order_offset: u64,
    generation: u64,
    document_media: Vec<MediaQueryList>,
    rules: Vec<StyleRule>,
    font_faces: Vec<Conditional<FontFaceRule>>,
    keyframes: Vec<Conditional<Keyframes>>,
    counter_styles: Vec<Conditional<CounterStyleRule>>,
    diagnostics: Vec<StylesheetDiagnostic>,
    source_ranges: Vec<RuleRanges>,
}

impl Default for Stylesheet {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            origin: Origin::Author,
            source_order_offset: 0,
            generation: 0,
            document_media: Vec::new(),
            rules: Vec::new(),
            font_faces: Vec::new(),
            keyframes: Vec::new(),
            counter_styles: Vec::new(),
            diagnostics: Vec::new(),
            source_ranges: Vec::new(),
        }
    }
}

impl Stylesheet {
    pub fn parse(input: &str, origin: Origin) -> Self {
        Self::parse_with_offset(input, origin, 0)
    }

    pub fn with_document_media(mut self, media: Option<&str>) -> Self {
        let Some(media) = media.filter(|media| !media.trim().is_empty()) else {
            return self;
        };
        let query = MediaQueryList::parse(media);
        if query.is_malformed() {
            self.diagnostics.push(StylesheetDiagnostic::new(
                media,
                "malformed media query in a stylesheet link",
            ));
        }
        self.set_document_media(vec![query]);
        self
    }

    pub fn set_document_media(&mut self, media: Vec<MediaQueryList>) {
        if self.document_media != media {
            self.document_media = media;
            self.reindex();
        }
    }

    pub fn parse_with_offset(input: &str, origin: Origin, source_order: u64) -> Self {
        let source = crate::css_comments::strip_comments(input);
        let mut parser = RuleParser {
            origin,
            source: Some(&source),
            namespaces: Namespaces::default(),
            at_head: true,
            diagnostics: Vec::new(),
        };
        let items = parser.rules(&source.clean, BlockScope::Sheet, Context::SHEET);
        let mut sheet = Self {
            items,
            origin,
            source_order_offset: source_order,
            diagnostics: parser.diagnostics,
            source_ranges: crate::css_source::sheet_ranges(input, &source),
            ..Self::default()
        };
        sheet.reindex();
        sheet
    }

    pub fn items(&self) -> &[CssRule] {
        &self.items
    }

    pub fn source_ranges(&self) -> &[RuleRanges] {
        &self.source_ranges
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn insert_rule(&mut self, rule: &str, index: usize) -> Result<usize, RuleMutationError> {
        self.insert_rule_in(&[], rule, index)
    }

    pub fn delete_rule(&mut self, index: usize) -> Result<(), RuleMutationError> {
        self.delete_rule_in(&[], index)
    }

    pub fn insert_rule_in(
        &mut self,
        group: &[usize],
        rule: &str,
        index: usize,
    ) -> Result<usize, RuleMutationError> {
        let origin = self.origin;
        let namespaces = declared(&self.items);
        let at_head = only_namespaces(&self.items);
        let (rules, parent) = self.group_mut(group).ok_or(RuleMutationError::IndexSize)?;
        if index > rules.len() {
            return Err(RuleMutationError::IndexSize);
        }
        let mut parser = RuleParser {
            origin,
            source: None,
            namespaces,
            at_head,
            diagnostics: Vec::new(),
        };
        let context = Context {
            parent: parent.as_ref(),
            depth: group.len(),
        };
        let clean = crate::css_comments::without_comments(rule);
        let rule = parser.single_rule(&clean, context)?;
        let comes_first = matches!(rules.get(index), Some(CssRule::Namespace(_)));
        if comes_first && !matches!(rule, CssRule::Namespace(_)) {
            return Err(RuleMutationError::Hierarchy);
        }
        rules.insert(index, rule);
        self.reindex();
        Ok(index)
    }

    pub fn delete_rule_in(
        &mut self,
        group: &[usize],
        index: usize,
    ) -> Result<(), RuleMutationError> {
        let (rules, _) = self.group_mut(group).ok_or(RuleMutationError::IndexSize)?;
        if index >= rules.len() {
            return Err(RuleMutationError::IndexSize);
        }
        if matches!(rules[index], CssRule::Namespace(_)) && !only_namespaces(rules) {
            return Err(RuleMutationError::InvalidState);
        }
        rules.remove(index);
        self.reindex();
        Ok(())
    }

    pub fn set_selector_text(&mut self, path: &[usize], text: &str) -> bool {
        let namespaces = declared(&self.items);
        let Some((CssRule::Style(block), parent)) = self.rule_mut(path) else {
            return false;
        };
        let clean = crate::css_comments::without_comments(text);
        let clean = clean.trim();
        let parsed = SelectorList::parse_in(clean, parent.as_ref(), &namespaces);
        let Ok((selectors, text)) = parsed else {
            return false;
        };
        block.rule.set_selectors(selectors, text);
        rebind(&mut block.children, block.rule.selectors(), &namespaces);
        self.reindex();
        true
    }

    pub fn set_declaration_text(&mut self, path: &[usize], text: &str) -> bool {
        let Some((rule, _)) = self.rule_mut(path) else {
            return false;
        };
        let clean = crate::css_comments::without_comments(text);
        let rule = match rule {
            CssRule::Style(StyleBlock { rule, .. }) | CssRule::NestedDeclarations(rule) => rule,
            CssRule::FontFace(rule) => {
                *rule = FontFaceRule::parse(&clean);
                self.reindex();
                return true;
            },
            _ => return false,
        };
        let declarations = block_items(&clean, BlockScope::Nested)
            .into_iter()
            .filter_map(|item| match item {
                BlockItem::Declarations(source) => Some(source),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("; ");
        rule.set_declarations(&declarations);
        self.reindex();
        true
    }

    pub fn set_media_text(&mut self, path: &[usize], text: &str) -> bool {
        let Some((CssRule::Media(rule), _)) = self.rule_mut(path) else {
            return false;
        };
        rule.query = MediaQueryList::parse(&crate::css_comments::without_comments(text));
        self.reindex();
        true
    }

    fn rule_mut(&mut self, path: &[usize]) -> Option<(&mut CssRule, Option<SelectorList>)> {
        let (index, group) = path.split_last()?;
        let (rules, parent) = self.group_mut(group)?;
        Some((rules.get_mut(*index)?, parent))
    }

    fn group_mut(&mut self, path: &[usize]) -> Option<(&mut Vec<CssRule>, Option<SelectorList>)> {
        let mut rules = &mut self.items;
        let mut parent = None;
        for index in path {
            let rule = rules.get_mut(*index)?;
            if let CssRule::Style(block) = &*rule {
                parent = Some(block.rule.selectors().clone());
            }
            rules = rule.children_mut()?;
        }
        Some((rules, parent))
    }

    fn reindex(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.rules.clear();
        self.font_faces.clear();
        self.keyframes.clear();
        self.counter_styles.clear();
        let items = std::mem::take(&mut self.items);
        let conditions = self
            .document_media
            .iter()
            .cloned()
            .map(RuleCondition::Media)
            .collect();
        self.index_rules(&items, &conditions);
        self.items = items;
    }

    fn index_rules(&mut self, rules: &[CssRule], conditions: &Arc<[RuleCondition]>) {
        for rule in rules {
            match rule {
                CssRule::Style(block) => {
                    self.index_rule(&block.rule, conditions);
                    self.index_rules(&block.children, conditions);
                },
                CssRule::NestedDeclarations(rule) => self.index_rule(rule, conditions),
                CssRule::Media(rule) => {
                    let query = rule.query.clone();
                    let conditions = with_condition(conditions, RuleCondition::Media(query));
                    self.index_rules(&rule.children, &conditions);
                },
                CssRule::Container(rule) => {
                    let conditions =
                        with_condition(conditions, RuleCondition::Container(rule.query.clone()));
                    self.index_rules(&rule.children, &conditions);
                },
                CssRule::Supports(rule) => {
                    if rule.condition.holds() {
                        self.index_rules(&rule.children, conditions);
                    }
                },
                CssRule::FontFace(rule) => {
                    if rule.is_usable() {
                        self.font_faces.push(Conditional::new(rule, conditions));
                    }
                },
                CssRule::Keyframes(rule) => self.keyframes.push(Conditional::new(rule, conditions)),
                CssRule::CounterStyle(rule) => {
                    self.counter_styles.push(Conditional::new(rule, conditions));
                },
                CssRule::Namespace(_) => {},
            }
        }
    }

    fn index_rule(&mut self, rule: &StyleRule, conditions: &Arc<[RuleCondition]>) {
        let source_order = self
            .source_order_offset
            .saturating_add(self.rules.len() as u64);
        self.rules.push(rule.indexed(conditions.clone(), source_order));
    }

    pub fn reindexed_rules(&self, offset: u64) -> Vec<StyleRule> {
        self.rules
            .iter()
            .enumerate()
            .map(|(index, rule)| {
                let mut rule = rule.clone();
                rule.set_source_order(offset.saturating_add(index as u64));
                rule
            })
            .collect()
    }

    pub fn rules(&self) -> &[StyleRule] {
        &self.rules
    }

    pub fn diagnostics(&self) -> &[StylesheetDiagnostic] {
        &self.diagnostics
    }

    pub fn font_faces(&self) -> &[Conditional<FontFaceRule>] {
        &self.font_faces
    }

    pub fn keyframes(&self) -> &[Conditional<Keyframes>] {
        &self.keyframes
    }

    pub fn counter_styles(&self) -> &[Conditional<CounterStyleRule>] {
        &self.counter_styles
    }

    pub fn into_rules(self) -> Vec<StyleRule> {
        self.rules
    }
}

fn with_condition(
    conditions: &Arc<[RuleCondition]>,
    condition: RuleCondition,
) -> Arc<[RuleCondition]> {
    conditions
        .iter()
        .cloned()
        .chain(std::iter::once(condition))
        .collect()
}

pub fn cascade_rules<E>(
    parent: Option<&ComputedValues>,
    element: &E,
    device: &Device,
    rules: &[StyleRule],
) -> ComputedValues
where
    E: Element<PseudoClass = crate::selector::PseudoClass>,
{
    cascade_rules_with_custom(parent, None, element, device, rules).0
}

pub fn cascade_rules_with_custom<E>(
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    element: &E,
    device: &Device,
    rules: &[StyleRule],
) -> (ComputedValues, CustomProperties)
where
    E: Element<PseudoClass = crate::selector::PseudoClass>,
{
    cascade_with_custom(
        parent,
        parent_custom,
        rules
            .iter()
            .flat_map(|rule| rule.matched_declarations(element, device)),
        rules
            .iter()
            .flat_map(|rule| rule.matched_custom_declarations(element, device)),
    )
}
