use super::{
    ContainerRule, CssRule, LayerBlockRule, LayerName, LayerStatementRule, MediaRule,
    RuleMutationError, StyleBlock, StyleRule, StylesheetDiagnostic, SupportsRule,
    container::ContainerQuery,
    font_face::FontFaceRule,
    keyframes::{keyframes_name, parse_keyframes},
    namespace::NamespaceRule,
};
use crate::at_rule::AtRuleName;
use crate::cascade::Origin;
use crate::css_comments::CommentMap;
use crate::css_source::{BlockItem, BlockScope, MAX_RULE_DEPTH, block_items};
use crate::media::MediaQueryList;
use crate::selector::{Namespaces, SelectorList};
use crate::supports::SupportsCondition;
use crate::values::CounterStyleRule;

#[derive(Clone, Copy)]
pub(super) struct Context<'a> {
    pub parent: Option<&'a SelectorList>,
    pub depth: usize,
}

impl Context<'_> {
    pub(super) const SHEET: Self = Self {
        parent: None,
        depth: 0,
    };

    fn scope(&self) -> BlockScope {
        if self.parent.is_some() {
            BlockScope::Nested
        } else {
            BlockScope::Group
        }
    }
}

/// What came before a rule of a sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Head {
    /// Nothing, or statements that only name layers.
    Layers,
    Namespaces,
    Over,
}

impl Head {
    fn after(self, rule: &CssRule) -> Self {
        match (self, rule) {
            (Self::Layers, CssRule::LayerStatement(_)) => Self::Layers,
            (Self::Layers | Self::Namespaces, CssRule::Namespace(_)) => Self::Namespaces,
            _ => Self::Over,
        }
    }

    /// Whether the rules of a sheet may stand in this order.
    pub(super) fn admits(rules: &[CssRule]) -> bool {
        let mut head = Self::Layers;
        rules.iter().all(|rule| {
            let is_late = head == Self::Over && matches!(rule, CssRule::Namespace(_));
            head = head.after(rule);
            !is_late
        })
    }
}

pub(super) struct RuleParser<'a> {
    pub origin: Origin,
    pub source: Option<&'a CommentMap>,
    pub namespaces: Namespaces,
    pub head: Head,
    pub diagnostics: Vec<StylesheetDiagnostic>,
}

enum AtRule<'a> {
    Media(&'a str),
    Container(&'a str),
    Supports(&'a str),
    Layer(&'a str),
    FontFace,
    Keyframes(Box<str>),
    CounterStyle(&'a str),
    Unsupported,
}

impl<'a> AtRule<'a> {
    fn classify(prelude: &'a str) -> Self {
        let (Some(name), rest) = AtRuleName::split(prelude) else {
            return Self::Unsupported;
        };
        match name {
            AtRuleName::Media => Self::Media(rest),
            AtRuleName::Container => Self::Container(rest),
            AtRuleName::Supports => Self::Supports(rest),
            AtRuleName::Layer => Self::Layer(rest),
            AtRuleName::FontFace if rest.is_empty() => Self::FontFace,
            AtRuleName::Keyframes => {
                keyframes_name(rest).map_or(Self::Unsupported, Self::Keyframes)
            },
            AtRuleName::CounterStyle => Self::CounterStyle(rest),
            _ => Self::Unsupported,
        }
    }
}

impl AtRule<'_> {
    fn defines_a_name(&self) -> bool {
        matches!(
            self,
            Self::FontFace | Self::Keyframes(_) | Self::CounterStyle(_)
        )
    }
}

impl RuleParser<'_> {
    pub(super) fn rules(
        &mut self,
        input: &str,
        scope: BlockScope,
        context: Context<'_>,
    ) -> Vec<CssRule> {
        block_items(input, scope)
            .into_iter()
            .filter_map(|item| self.rule(item, context))
            .collect()
    }

    pub(super) fn single_rule(
        &mut self,
        input: &str,
        context: Context<'_>,
    ) -> Result<CssRule, RuleMutationError> {
        let items = block_items(input, context.scope());
        let [item] = items[..] else {
            return Err(RuleMutationError::Syntax(
                "expected exactly one rule".to_owned(),
            ));
        };
        let namespace = match item {
            BlockItem::Statement(source) => match AtRuleName::split(source) {
                (Some(AtRuleName::Namespace), rest) => Some(rest),
                _ => None,
            },
            _ => None,
        };
        let misplaced = match item {
            _ if namespace.is_some() => context.depth > 0,
            BlockItem::Statement(source) => context.depth > 0 && is_import_statement(source),
            BlockItem::Rule { prelude, .. } => {
                context.parent.is_some()
                    && prelude.starts_with('@')
                    && AtRule::classify(prelude).defines_a_name()
            },
            _ => false,
        };
        if misplaced {
            return Err(RuleMutationError::Hierarchy);
        }
        if namespace.and_then(NamespaceRule::parse).is_some() && self.head == Head::Over {
            return Err(RuleMutationError::InvalidState);
        }
        self.rule(item, context).ok_or_else(|| {
            RuleMutationError::Syntax(self.diagnostics.first().map_or_else(
                || "expected a rule".to_owned(),
                |diagnostic| diagnostic.message.clone(),
            ))
        })
    }

    fn rule(&mut self, item: BlockItem<'_>, context: Context<'_>) -> Option<CssRule> {
        let rule = self.any_rule(item, context)?;
        if context.depth == 0 {
            self.head = self.head.after(&rule);
        }
        Some(rule)
    }

    fn any_rule(&mut self, item: BlockItem<'_>, context: Context<'_>) -> Option<CssRule> {
        match item {
            BlockItem::Declarations(source) => self.nested_declarations(source, context),
            BlockItem::Statement(source) => match AtRuleName::split(source) {
                (Some(AtRuleName::Charset), _) if context.depth == 0 => None,
                (Some(AtRuleName::Layer), names) if context.parent.is_none() => {
                    match LayerName::parse_list(names) {
                        Some(names) => Some(CssRule::LayerStatement(LayerStatementRule { names })),
                        None => self.report(source, "malformed layer names"),
                    }
                },
                (Some(AtRuleName::Namespace), rest)
                    if context.depth == 0 && self.head != Head::Over =>
                {
                    let Some(rule) = NamespaceRule::parse(rest) else {
                        return self.report(source, "malformed namespace");
                    };
                    rule.declare(&mut self.namespaces);
                    Some(CssRule::Namespace(rule))
                },
                _ => self.report(source, "unsupported at-rule"),
            },
            BlockItem::Stray(source) => self.report(source, "expected a rule block"),
            BlockItem::Rule { prelude, .. } if context.depth >= MAX_RULE_DEPTH => {
                self.report(prelude, "rules are nested too deeply")
            },
            BlockItem::Rule { prelude, body } if prelude.starts_with('@') => {
                self.at_rule(prelude, body, context)
            },
            BlockItem::Rule { prelude, body } => self.style_rule(prelude, body, context),
        }
    }

    fn at_rule(&mut self, prelude: &str, body: &str, context: Context<'_>) -> Option<CssRule> {
        let inner = Context {
            depth: context.depth + 1,
            ..context
        };
        match AtRule::classify(prelude) {
            rule if context.parent.is_some() && rule.defines_a_name() => {
                self.report(prelude, "at-rule is not allowed inside a style rule")
            },
            AtRule::Media(condition) => {
                let query = MediaQueryList::parse(condition);
                if query.is_malformed() {
                    self.report::<CssRule>(prelude, "malformed media query");
                }
                Some(CssRule::Media(MediaRule {
                    query,
                    children: self.rules(body, inner.scope(), inner),
                }))
            },
            AtRule::Container(condition) => match ContainerQuery::parse(condition) {
                Some(query) => Some(CssRule::Container(ContainerRule {
                    query,
                    children: self.rules(body, inner.scope(), inner),
                })),
                None => self.report(prelude, "malformed container query"),
            },
            AtRule::Supports(condition) => match condition.parse::<SupportsCondition>() {
                Ok(condition) => Some(CssRule::Supports(SupportsRule {
                    condition,
                    children: self.rules(body, inner.scope(), inner),
                })),
                Err(error) => self.report(prelude, error.to_string()),
            },
            AtRule::Layer(name) => {
                let name = match name {
                    "" => None,
                    name => match LayerName::parse(name) {
                        Some(name) => Some(name),
                        None => return self.report(prelude, "malformed layer name"),
                    },
                };
                Some(CssRule::LayerBlock(LayerBlockRule {
                    name,
                    children: self.rules(body, inner.scope(), inner),
                }))
            },
            AtRule::FontFace => Some(CssRule::FontFace(FontFaceRule::parse(body))),
            AtRule::Keyframes(name) => {
                parse_keyframes(&name, body, &mut self.diagnostics).map(CssRule::Keyframes)
            },
            AtRule::CounterStyle(name) => match CounterStyleRule::parse(name, body) {
                Some(rule) => Some(CssRule::CounterStyle(rule)),
                None => self.report(prelude, "invalid counter style name"),
            },
            AtRule::Unsupported => self.report(prelude, "unsupported at-rule"),
        }
    }

    fn style_rule(&mut self, prelude: &str, body: &str, context: Context<'_>) -> Option<CssRule> {
        let parsed = SelectorList::parse_in(prelude, context.parent, &self.namespaces);
        let (selectors, selector_text) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => return self.report(prelude, format!("selector: {error}")),
        };
        let mut items = block_items(body, BlockScope::Nested);
        let declarations = match items.first() {
            Some(BlockItem::Declarations(source)) => {
                let source = *source;
                items.remove(0);
                source
            },
            _ => &body[..0],
        };
        let mut rule =
            StyleRule::with_selectors(selectors, selector_text, declarations, self.origin);
        rule.project_source(declarations, self.source);
        let inner = Context {
            parent: Some(rule.selectors()),
            depth: context.depth + 1,
        };
        let children = items
            .into_iter()
            .filter_map(|item| self.rule(item, inner))
            .collect();
        Some(CssRule::Style(StyleBlock { rule, children }))
    }

    fn nested_declarations(&mut self, source: &str, context: Context<'_>) -> Option<CssRule> {
        let Some(parent) = context.parent else {
            return self.report(source, "declarations outside a style rule");
        };
        let mut rule =
            StyleRule::with_selectors(parent.clone(), String::new(), source, self.origin);
        let block = rule.declaration_block();
        if block.declarations.is_empty() && block.custom.is_empty() {
            return self.report(source, "no valid declarations");
        }
        rule.project_source(source, self.source);
        Some(CssRule::NestedDeclarations(rule))
    }

    fn report<T>(&mut self, prelude: &str, message: impl Into<String>) -> Option<T> {
        self.diagnostics
            .push(StylesheetDiagnostic::new(prelude, message));
        None
    }
}

pub(super) fn rebind(children: &mut [CssRule], parent: &SelectorList, namespaces: &Namespaces) {
    for child in children {
        match child {
            CssRule::Style(block) => {
                let text = block.rule.selector_text();
                if let Ok((selectors, text)) =
                    SelectorList::parse_in(text, Some(parent), namespaces)
                {
                    block.rule.set_selectors(selectors, text);
                }
                rebind(&mut block.children, block.rule.selectors(), namespaces);
            },
            CssRule::NestedDeclarations(rule) => {
                rule.set_selectors(parent.clone(), String::new());
            },
            CssRule::Media(rule) => rebind(&mut rule.children, parent, namespaces),
            CssRule::Container(rule) => rebind(&mut rule.children, parent, namespaces),
            CssRule::Supports(rule) => rebind(&mut rule.children, parent, namespaces),
            CssRule::LayerBlock(rule) => rebind(&mut rule.children, parent, namespaces),
            CssRule::FontFace(_)
            | CssRule::LayerStatement(_)
            | CssRule::Keyframes(_)
            | CssRule::CounterStyle(_)
            | CssRule::Namespace(_) => {},
        }
    }
}

fn is_import_statement(source: &str) -> bool {
    matches!(AtRuleName::split(source), (Some(AtRuleName::Import), rest) if !rest.is_empty())
}
