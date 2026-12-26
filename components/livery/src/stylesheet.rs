use crate::ComputedValues;
use crate::cascade::{Origin, cascade_with_custom};
use crate::css_source::{BlockItem, BlockScope, RuleRanges, block_items};
use crate::custom::CustomProperties;
use crate::media::{Device, MediaQueryList};
use crate::selector::{Element, SelectorList};
use crate::values::CounterStyleRule;

mod conditional;
mod conditions;
mod container;
mod cssom;
mod font_face;
mod import;
mod keyframes;
mod layers;
mod namespace;
mod parse;
mod request_options;
mod rules;
mod style_rule;

pub use conditional::Conditional;
use conditions::RuleCondition;
pub use conditions::Conditions;
pub use container::{ContainerCondition, ContainerQuery, ContainerSnapshot};
pub use cssom::{CssomRule, CssomRuleKind, RuleMutationError};
pub(crate) use font_face::{is_font_format, is_font_technology};
pub use font_face::{
    FaceMetrics, FaceSource, FaceSourceHints, FaceStyle, FaceTraits, FontDisplay, FontFaceRule,
};
pub use import::{ImportLayer, ImportRule, leading_imports};
pub use keyframes::{Keyframe, Keyframes};
pub use layers::{DeclaredLayer, LayerName, LayerTree};
pub use namespace::NamespaceRule;
use namespace::{declared, only_imports_and_namespaces};
use parse::{Context, Head, RuleParser, rebind};
pub use rules::{
    ContainerRule, CssRule, LayerBlockRule, LayerStatementRule, MediaRule, StyleBlock,
    SupportsRule,
};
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
pub struct Stylesheet {
    items: Vec<CssRule>,
    origin: Origin,
    source_order_offset: u64,
    generation: u64,
    document_media: Vec<MediaQueryList>,
    rules: Vec<StyleRule>,
    layers: Vec<DeclaredLayer>,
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
            layers: Vec::new(),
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

    /// The media queries around the sheet, the outermost first.
    pub fn document_media(&self) -> &[MediaQueryList] {
        &self.document_media
    }

    pub fn set_document_media(&mut self, mut media: Vec<MediaQueryList>) {
        media.retain(|media| !media.queries().is_empty());
        if self.document_media != media {
            self.document_media = media;
            self.reindex();
        }
    }

    pub fn parse_with_offset(input: &str, origin: Origin, source_order: u64) -> Self {
        let source = crate::css_comments::strip_comments(input);
        let mut parser = RuleParser {
            source: Some(&source),
            ..RuleParser::new(origin)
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
        let head = if only_imports_and_namespaces(&self.items) {
            Head::Namespaces
        } else {
            Head::Over
        };
        let (rules, parent) = self.group_mut(group).ok_or(RuleMutationError::IndexSize)?;
        if index > rules.len() {
            return Err(RuleMutationError::IndexSize);
        }
        let mut parser = RuleParser {
            namespaces,
            head,
            ..RuleParser::new(origin)
        };
        let context = Context {
            parent: parent.as_ref(),
            depth: group.len(),
        };
        let clean = crate::css_comments::without_comments(rule);
        let rule = parser.single_rule(&clean, context)?;
        rules.insert(index, rule);
        if group.is_empty() && !Head::admits(rules) {
            rules.remove(index);
            return Err(RuleMutationError::Hierarchy);
        }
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
        if matches!(rules[index], CssRule::Namespace(_)) && !only_imports_and_namespaces(rules) {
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
        let query = match self.rule_mut(path) {
            Some((CssRule::Media(rule), _)) => &mut rule.query,
            Some((CssRule::Import(rule), _)) => &mut rule.media,
            _ => return false,
        };
        *query = MediaQueryList::parse(&crate::css_comments::without_comments(text));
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
        self.layers.clear();
        self.font_faces.clear();
        self.keyframes.clear();
        self.counter_styles.clear();
        let items = std::mem::take(&mut self.items);
        let conditions: Conditions = self
            .document_media
            .iter()
            .cloned()
            .map(RuleCondition::Media)
            .collect();
        for (item, rule) in items.iter().enumerate() {
            let place = Place {
                item,
                conditions: conditions.clone(),
                layer: None,
            };
            self.index_rules(std::slice::from_ref(rule), &place);
        }
        self.items = items;
        self.number_layers();
    }

    fn index_rules(&mut self, rules: &[CssRule], place: &Place) {
        for rule in rules {
            match rule {
                CssRule::Style(block) => {
                    self.index_rule(&block.rule, place);
                    self.index_rules(&block.children, place);
                },
                CssRule::NestedDeclarations(rule) => self.index_rule(rule, place),
                CssRule::Import(rule) => {
                    if let Some(layer) = rule.layer().filter(|_| rule.is_supported()) {
                        let place = place.under(RuleCondition::Media(rule.media().clone()));
                        self.declare_layer(layer.name().cloned(), &place);
                    }
                },
                CssRule::Media(rule) => {
                    let inner = place.under(RuleCondition::Media(rule.query.clone()));
                    self.index_rules(&rule.children, &inner);
                },
                CssRule::Container(rule) => {
                    let inner = place.under(RuleCondition::Container(rule.query.clone()));
                    self.index_rules(&rule.children, &inner);
                },
                CssRule::Supports(rule) => {
                    if rule.condition.holds() {
                        self.index_rules(&rule.children, place);
                    }
                },
                CssRule::LayerBlock(rule) => {
                    let inner = Place {
                        layer: Some(self.declare_layer(rule.name.clone(), place)),
                        ..place.clone()
                    };
                    self.index_rules(&rule.children, &inner);
                },
                CssRule::LayerStatement(rule) => {
                    for name in &rule.names {
                        self.declare_layer(Some(name.clone()), place);
                    }
                },
                CssRule::FontFace(rule) => {
                    if rule.is_usable() {
                        self.font_faces.push(place.of(rule));
                    }
                },
                CssRule::Keyframes(rule) => self.keyframes.push(place.of(rule)),
                CssRule::CounterStyle(rule) => self.counter_styles.push(place.of(rule)),
                CssRule::Namespace(_) => {},
            }
        }
    }

    fn index_rule(&mut self, rule: &StyleRule, place: &Place) {
        let source_order = self
            .source_order_offset
            .saturating_add(self.rules.len() as u64);
        self.rules
            .push(rule.indexed(place.conditions.clone(), place.layer, source_order));
    }

    fn declare_layer(&mut self, name: Option<LayerName>, place: &Place) -> usize {
        self.layers.push(DeclaredLayer {
            item: place.item,
            outer: place.layer,
            name,
            conditions: place.conditions.clone(),
        });
        self.layers.len() - 1
    }

    /// Gives the rules the order of the layers of this sheet alone.
    fn number_layers(&mut self) {
        if self.layers.is_empty() {
            return;
        }
        let mut tree = LayerTree::default();
        let mut places = Vec::with_capacity(self.layers.len());
        for layer in &self.layers {
            let outer = layer.outer.map_or(LayerTree::OUTSIDE, |outer| places[outer]);
            places.push(tree.declare(outer, layer.name.as_ref()));
        }
        let order = tree.order();
        for rule in &mut self.rules {
            if let Some(layer) = rule.declared_layer() {
                rule.set_layer(order[places[layer]]);
            }
        }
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

    /// The import rules with their places among the items.
    pub fn imports(&self) -> impl Iterator<Item = (usize, &ImportRule)> {
        self.items.iter().enumerate().filter_map(|(item, rule)| {
            let CssRule::Import(import) = rule else {
                return None;
            };
            Some((item, import))
        })
    }

    pub fn diagnostics(&self) -> &[StylesheetDiagnostic] {
        &self.diagnostics
    }

    /// The cascade layers in the order in which the sheet names them.
    pub fn layers(&self) -> &[DeclaredLayer] {
        &self.layers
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

/// Where a rule stands in its sheet.
#[derive(Clone)]
struct Place {
    item: usize,
    conditions: Conditions,
    layer: Option<usize>,
}

impl Place {
    fn under(&self, condition: RuleCondition) -> Self {
        Self {
            conditions: self.conditions.and(condition),
            ..self.clone()
        }
    }

    fn of<T: Clone>(&self, rule: &T) -> Conditional<T> {
        Conditional::new(rule.clone(), self.conditions.clone(), self.layer)
    }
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
