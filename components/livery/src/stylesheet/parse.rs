use super::{
    ContainerRule, CssRule, MediaRule, RuleMutationError, StyleBlock, StyleRule,
    StylesheetDiagnostic,
    container::parse_container_query,
    font_face::parse_font_face,
    keyframes::{keyframes_name, parse_keyframes},
};
use crate::cascade::Origin;
use crate::css_comments::CommentMap;
use crate::css_source::{BlockItem, BlockScope, MAX_RULE_DEPTH, block_items};
use crate::media::MediaQueryList;
use crate::selector::SelectorList;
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
            BlockScope::Sheet
        }
    }
}

pub(super) struct RuleParser<'a> {
    pub origin: Origin,
    pub source: Option<&'a CommentMap>,
    pub diagnostics: Vec<StylesheetDiagnostic>,
}

enum AtRule<'a> {
    Media(&'a str),
    Container(&'a str),
    FontFace,
    Keyframes(&'a str),
    CounterStyle(&'a str),
    Unsupported,
}

impl<'a> AtRule<'a> {
    fn classify(prelude: &'a str) -> Self {
        if let Some(condition) = media_condition(prelude) {
            Self::Media(condition)
        } else if let Some(condition) = container_prelude(prelude) {
            Self::Container(condition)
        } else if prelude.eq_ignore_ascii_case("@font-face") {
            Self::FontFace
        } else if let Some(name) = keyframes_name(prelude) {
            Self::Keyframes(name)
        } else if let Some(name) = counter_style_name(prelude) {
            Self::CounterStyle(name)
        } else {
            Self::Unsupported
        }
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
        let sheet_only = match item {
            BlockItem::Statement(source) => is_import_statement(source),
            BlockItem::Rule { prelude, .. } => {
                prelude.starts_with('@')
                    && matches!(
                        AtRule::classify(prelude),
                        AtRule::FontFace | AtRule::Keyframes(_) | AtRule::CounterStyle(_)
                    )
            },
            _ => false,
        };
        if context.depth > 0 && sheet_only {
            return Err(RuleMutationError::Hierarchy);
        }
        self.rule(item, context).ok_or_else(|| {
            RuleMutationError::Syntax(self.diagnostics.first().map_or_else(
                || "expected a rule".to_owned(),
                |diagnostic| diagnostic.message.clone(),
            ))
        })
    }

    fn rule(&mut self, item: BlockItem<'_>, context: Context<'_>) -> Option<CssRule> {
        match item {
            BlockItem::Declarations(source) => self.nested_declarations(source, context),
            BlockItem::Statement(source) => {
                if context.depth > 0 || !is_charset_statement(source) {
                    return self.report(source, "unsupported at-rule");
                }
                None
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
            AtRule::Media("") => self.report(prelude, "empty media query"),
            AtRule::Media(condition) => {
                let query = match condition.parse::<MediaQueryList>() {
                    Ok(query) => Some(query),
                    Err(error) => {
                        self.report(prelude, format!("media query: {error}"))
                    },
                };
                Some(CssRule::Media(MediaRule {
                    condition: condition.to_owned(),
                    query,
                    children: self.rules(body, inner.scope(), inner),
                }))
            },
            AtRule::Container(condition) => match parse_container_query(condition) {
                Ok(query) => Some(CssRule::Container(ContainerRule {
                    query,
                    children: self.rules(body, inner.scope(), inner),
                })),
                Err(message) => self.report(prelude, message),
            },
            AtRule::FontFace | AtRule::Keyframes(_) | AtRule::CounterStyle(_)
                if context.depth > 0 =>
            {
                self.report(prelude, "at-rule is only supported at the top level")
            },
            AtRule::FontFace => match parse_font_face(body) {
                Ok(font_face) => Some(CssRule::FontFace(font_face)),
                Err(message) => self.report(prelude, message),
            },
            AtRule::Keyframes(name) => {
                parse_keyframes(name, body, &mut self.diagnostics).map(CssRule::Keyframes)
            },
            AtRule::CounterStyle(name) => match CounterStyleRule::parse(name, body) {
                Some(rule) => Some(CssRule::CounterStyle(rule)),
                None => self.report(prelude, "invalid counter style name"),
            },
            AtRule::Unsupported => self.report(prelude, "unsupported at-rule"),
        }
    }

    fn style_rule(&mut self, prelude: &str, body: &str, context: Context<'_>) -> Option<CssRule> {
        let parsed = match context.parent {
            Some(parent) => SelectorList::parse_nested(prelude, parent),
            None => SelectorList::parse(prelude).map(|selectors| (selectors, prelude.to_owned())),
        };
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

pub(super) fn rebind(children: &mut [CssRule], parent: &SelectorList) {
    for child in children {
        match child {
            CssRule::Style(block) => {
                if let Ok((selectors, text)) =
                    SelectorList::parse_nested(block.rule.selector_text(), parent)
                {
                    block.rule.set_selectors(selectors, text);
                }
                rebind(&mut block.children, block.rule.selectors());
            },
            CssRule::NestedDeclarations(rule) => {
                rule.set_selectors(parent.clone(), String::new());
            },
            CssRule::Media(rule) => rebind(&mut rule.children, parent),
            CssRule::Container(rule) => rebind(&mut rule.children, parent),
            CssRule::FontFace(_) | CssRule::Keyframes(_) | CssRule::CounterStyle(_) => {},
        }
    }
}

fn is_import_statement(source: &str) -> bool {
    source
        .get(..7)
        .is_some_and(|keyword| keyword.eq_ignore_ascii_case("@import"))
        && !source[7..].trim().is_empty()
}

fn is_charset_statement(statement: &str) -> bool {
    statement
        .get(..8)
        .is_some_and(|keyword| keyword.eq_ignore_ascii_case("@charset"))
}

fn media_condition(prelude: &str) -> Option<&str> {
    prelude
        .get(..6)
        .filter(|prefix| prefix.eq_ignore_ascii_case("@media"))
        .and_then(|_| prelude.get(6..))
        .filter(|rest| {
            rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with('(')
        })
        .map(str::trim)
}

fn counter_style_name(prelude: &str) -> Option<&str> {
    prelude
        .get(..14)
        .filter(|prefix| prefix.eq_ignore_ascii_case("@counter-style"))
        .and_then(|_| prelude.get(14..))
        .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        .map(str::trim)
}

fn container_prelude(prelude: &str) -> Option<&str> {
    prelude
        .get(..10)
        .filter(|prefix| prefix.eq_ignore_ascii_case("@container"))
        .and_then(|_| prelude.get(10..))
        .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        .map(str::trim)
}
