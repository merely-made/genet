use cssparser::Parser;

use super::{CssRule, CssomRule, CssomRuleKind};
use crate::selector::Namespaces;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamespaceRule {
    prefix: Option<String>,
    url: String,
}

impl NamespaceRule {
    /// Reads what follows `@namespace`.
    pub(super) fn parse(source: &str) -> Option<Self> {
        let mut input = Parser::new(source);
        let prefix = input
            .try_parse(|input| input.expect_ident().map(|prefix| prefix.to_string()))
            .ok();
        let url = input.expect_url_or_string().ok()?.to_string();
        input.is_exhausted().then_some(Self { prefix, url })
    }

    pub fn prefix(&self) -> Option<&str> {
        self.prefix.as_deref()
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub(super) fn declare(&self, namespaces: &mut Namespaces) {
        namespaces.declare(self.prefix(), &self.url);
    }

    pub(super) fn cssom_rule(&self) -> CssomRule {
        let mut text = String::from("@namespace ");
        if let Some(prefix) = &self.prefix {
            let _ = cssparser::serialize_identifier(prefix, &mut text);
            text.push(' ');
        }
        text.push_str("url(");
        let _ = cssparser::serialize_string(&self.url, &mut text);
        text.push_str(");");
        CssomRule {
            name: Some(self.prefix.clone().unwrap_or_default()),
            condition_text: Some(self.url.clone()),
            ..CssomRule::new(CssomRuleKind::Namespace, text, Vec::new())
        }
    }
}

pub(super) fn declared(rules: &[CssRule]) -> Namespaces {
    let mut namespaces = Namespaces::default();
    for rule in rules {
        if let CssRule::Namespace(rule) = rule {
            rule.declare(&mut namespaces);
        }
    }
    namespaces
}

/// Whether the namespaces of a sheet may still change.
pub(super) fn only_imports_and_namespaces(rules: &[CssRule]) -> bool {
    rules
        .iter()
        .all(|rule| matches!(rule, CssRule::Import(_) | CssRule::Namespace(_)))
}
