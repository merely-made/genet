use std::{error::Error, fmt};

use super::{CssRule, LayerName, StyleRule};
use crate::cascade::DeclarationBlock;
use crate::media::MediaQueryList;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CssomRuleKind {
    Style,
    NestedDeclarations,
    Import,
    FontFace,
    Media,
    Container,
    Supports,
    LayerBlock,
    LayerStatement,
    Keyframes,
    Keyframe,
    CounterStyle,
    Namespace,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CssomRule {
    pub kind: CssomRuleKind,
    pub css_text: String,
    pub selector_text: Option<String>,
    pub style_text: Option<String>,
    pub condition_text: Option<String>,
    pub name: Option<String>,
    pub conditions: Vec<(String, String)>,
    pub layer_names: Vec<String>,
    pub key_text: Option<String>,
    pub children: Vec<CssomRule>,
}

impl CssomRule {
    pub(super) fn new(kind: CssomRuleKind, css_text: String, children: Vec<Self>) -> Self {
        Self {
            kind,
            css_text,
            selector_text: None,
            style_text: None,
            condition_text: None,
            name: None,
            conditions: Vec::new(),
            layer_names: Vec::new(),
            key_text: None,
            children,
        }
    }

    pub fn import(href: &str, request_options: &str, media: Option<&str>) -> Self {
        let escaped_href = href.replace('"', "\\\"");
        let media = media
            .filter(|media| !media.trim().is_empty())
            .map(|media| MediaQueryList::parse(media).to_string());
        let suffix = media
            .as_ref()
            .map_or_else(String::new, |media| format!(" {media}"));
        let options = match request_options {
            "" => String::new(),
            options => format!(" {options}"),
        };
        Self {
            condition_text: media,
            ..Self::new(
                CssomRuleKind::Import,
                format!("@import url(\"{escaped_href}\"{options}){suffix};"),
                Vec::new(),
            )
        }
    }
}

impl CssRule {
    pub fn cssom_rule(&self) -> CssomRule {
        match self {
            Self::Style(block) => {
                let children = cssom_rules(&block.children);
                let declarations = serialize_declarations(block.rule.declaration_block());
                let selectors = block.rule.selector_text();
                let mut lines = group_lines(&children);
                let css_text = if lines.is_empty() {
                    let separator = if declarations.is_empty() { "" } else { " " };
                    format!("{selectors} {{{separator}{declarations} }}")
                } else {
                    if !declarations.is_empty() {
                        lines = format!("\n  {declarations}{lines}");
                    }
                    format!("{selectors} {{{lines}\n}}")
                };
                CssomRule {
                    selector_text: Some(selectors.to_owned()),
                    style_text: Some(block.rule.declaration_text().to_owned()),
                    ..CssomRule::new(CssomRuleKind::Style, css_text, children)
                }
            },
            Self::NestedDeclarations(rule) => nested_declarations(rule),
            Self::FontFace(rule) => rule.cssom_rule(),
            Self::Namespace(rule) => rule.cssom_rule(),
            Self::Media(rule) => {
                let children = cssom_rules(rule.children());
                let condition = rule.query().to_string();
                let css_text = format!("@media {condition} {{{}\n}}", group_lines(&children));
                CssomRule {
                    condition_text: Some(condition),
                    ..CssomRule::new(CssomRuleKind::Media, css_text, children)
                }
            },
            Self::Container(rule) => {
                let query = rule.query();
                let children = cssom_rules(rule.children());
                let css_text = format!("@container {query} {{{}\n}}", group_lines(&children));
                let conditions = query
                    .conditions()
                    .iter()
                    .map(|condition| {
                        let name = condition.name().unwrap_or_default();
                        (name.to_owned(), condition.query_text())
                    })
                    .collect();
                CssomRule {
                    condition_text: Some(query.to_string()),
                    conditions,
                    ..CssomRule::new(CssomRuleKind::Container, css_text, children)
                }
            },
            Self::Supports(rule) => {
                let condition = rule.condition().css_text();
                let children = cssom_rules(rule.children());
                let css_text =
                    format!("@supports {condition} {{{}\n}}", group_lines(&children));
                CssomRule {
                    condition_text: Some(condition.to_owned()),
                    ..CssomRule::new(CssomRuleKind::Supports, css_text, children)
                }
            },
            Self::LayerBlock(rule) => {
                let name = rule.name().map(LayerName::to_string).unwrap_or_default();
                let children = cssom_rules(rule.children());
                let separator = if name.is_empty() { "" } else { " " };
                let css_text = format!("@layer {name}{separator}{{{}\n}}", group_lines(&children));
                CssomRule {
                    name: Some(name),
                    ..CssomRule::new(CssomRuleKind::LayerBlock, css_text, children)
                }
            },
            Self::LayerStatement(rule) => {
                let names = rule.names().iter().map(LayerName::to_string);
                let names = names.collect::<Vec<_>>();
                CssomRule {
                    layer_names: names.clone(),
                    ..CssomRule::new(
                        CssomRuleKind::LayerStatement,
                        format!("@layer {};", names.join(", ")),
                        Vec::new(),
                    )
                }
            },
            Self::Keyframes(rule) => rule.cssom_rule(),
            Self::CounterStyle(rule) => {
                let descriptors = rule.descriptor_text();
                let separator = if descriptors.is_empty() { "" } else { " " };
                CssomRule {
                    name: Some(rule.name().as_str().to_owned()),
                    style_text: Some(descriptors.clone()),
                    ..CssomRule::new(
                        CssomRuleKind::CounterStyle,
                        format!(
                            "@counter-style {} {{ {descriptors}{separator}}}",
                            rule.name()
                        ),
                        Vec::new(),
                    )
                }
            },
        }
    }

    pub fn cssom_rule_at(&self, path: &[usize]) -> Option<CssomRule> {
        let Some((first, rest)) = path.split_first() else {
            return Some(self.cssom_rule());
        };
        match self {
            Self::Keyframes(_) if rest.is_empty() => {
                self.cssom_rule().children.into_iter().nth(*first)
            },
            _ => self.children().get(*first)?.cssom_rule_at(rest),
        }
    }
}

fn nested_declarations(rule: &StyleRule) -> CssomRule {
    CssomRule {
        style_text: Some(rule.declaration_text().to_owned()),
        ..CssomRule::new(
            CssomRuleKind::NestedDeclarations,
            serialize_declarations(rule.declaration_block()),
            Vec::new(),
        )
    }
}

fn cssom_rules(rules: &[CssRule]) -> Vec<CssomRule> {
    rules.iter().map(CssRule::cssom_rule).collect()
}

fn group_lines(children: &[CssomRule]) -> String {
    children
        .iter()
        .filter(|child| !child.css_text.is_empty())
        .map(|child| format!("\n  {}", child.css_text))
        .collect()
}

pub(super) fn serialize_declarations(block: &DeclarationBlock) -> String {
    let accepted = |occurrence: &usize| {
        block.declaration_occurrences.contains(occurrence)
            || block.custom_occurrences.contains(occurrence)
    };
    let parsed = (0..block.authored.len())
        .filter(accepted)
        .map(|occurrence| &block.authored[occurrence].parsed)
        .collect::<Vec<_>>();
    parsed
        .iter()
        .enumerate()
        .filter(|(index, declaration)| {
            !parsed[index + 1..].iter().any(|later| {
                later.name == declaration.name && later.important >= declaration.important
            })
        })
        .map(|(_, declaration)| {
            let value = crate::canonicalize_specified_value(&declaration.name, &declaration.value)
                .unwrap_or_else(|| declaration.value.clone());
            let priority = if declaration.important {
                " !important"
            } else {
                ""
            };
            format!("{}: {value}{priority};", declaration.name)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RuleMutationError {
    IndexSize,
    Syntax(String),
    Hierarchy,
    InvalidState,
}

impl fmt::Display for RuleMutationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IndexSize => formatter.write_str("rule index out of range"),
            Self::Syntax(message) => write!(formatter, "invalid rule: {message}"),
            Self::Hierarchy => formatter.write_str("rule is not allowed at this position"),
            Self::InvalidState => {
                formatter.write_str("namespaces can only change while the sheet has no other rules")
            },
        }
    }
}

impl Error for RuleMutationError {}
