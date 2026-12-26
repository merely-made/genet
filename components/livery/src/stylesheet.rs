use crate::ComputedValues;
use crate::cascade::{Origin, cascade_with_custom};
use crate::css_source::{BlockScope, RuleRanges};
use crate::custom::CustomProperties;
use crate::media::{Device, MediaQueryList};
use crate::selector::Element;
use crate::values::CounterStyleRule;

mod conditional;
mod conditions;
mod container;
mod cssom;
mod edit;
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
pub use edit::RuleEdit;
pub(crate) use font_face::{is_font_format, is_font_technology};
pub use font_face::{
    FaceMetrics, FaceSource, FaceSourceHints, FaceStyle, FaceTraits, FontDisplay, FontFaceRule,
};
pub use import::{ImportLayer, ImportRule, leading_imports};
pub use keyframes::{Keyframe, Keyframes};
pub use layers::{DeclaredLayer, LayerName, LayerTree};
pub use namespace::NamespaceRule;
use parse::{Context, RuleParser};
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
    /// How many imports the sheet has had, those included that were inserted.
    imports_so_far: usize,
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
            imports_so_far: 0,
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
            imports_so_far: parser.imports,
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
