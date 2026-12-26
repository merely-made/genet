use std::borrow::Cow;
use std::{error::Error, fmt};

use super::{ContainerCondition, CssRule, Keyframe, LayerName};
use crate::cascade::parse_declaration_block;
use crate::values::AnimationName;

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

/// A rule as scripts see it. Every answer is made when it is asked for.
#[derive(Clone, Copy, Debug)]
pub enum CssomRule<'a> {
    Rule(&'a CssRule),
    Keyframe(&'a Keyframe),
}

impl<'a> CssomRule<'a> {
    pub fn kind(self) -> CssomRuleKind {
        match self {
            Self::Rule(CssRule::Style(_)) => CssomRuleKind::Style,
            Self::Rule(CssRule::NestedDeclarations(_)) => CssomRuleKind::NestedDeclarations,
            Self::Rule(CssRule::Import(_)) => CssomRuleKind::Import,
            Self::Rule(CssRule::FontFace(_)) => CssomRuleKind::FontFace,
            Self::Rule(CssRule::Media(_)) => CssomRuleKind::Media,
            Self::Rule(CssRule::Container(_)) => CssomRuleKind::Container,
            Self::Rule(CssRule::Supports(_)) => CssomRuleKind::Supports,
            Self::Rule(CssRule::LayerBlock(_)) => CssomRuleKind::LayerBlock,
            Self::Rule(CssRule::LayerStatement(_)) => CssomRuleKind::LayerStatement,
            Self::Rule(CssRule::Keyframes(_)) => CssomRuleKind::Keyframes,
            Self::Rule(CssRule::CounterStyle(_)) => CssomRuleKind::CounterStyle,
            Self::Rule(CssRule::Namespace(_)) => CssomRuleKind::Namespace,
            Self::Keyframe(_) => CssomRuleKind::Keyframe,
        }
    }

    /// The text of the rule with every declaration that was read, one by one.
    pub fn css_text(self) -> String {
        self.css_text_with(&read_declarations)
    }

    /// The text of the rule. `declarations` makes the text of a block out of its source.
    pub fn css_text_with(self, declarations: &dyn Fn(&str) -> String) -> String {
        let writer = Writer { declarations };
        match self {
            Self::Rule(rule) => writer.rule(rule),
            Self::Keyframe(frame) => writer.keyframe(frame),
        }
    }

    pub fn selector_text(self) -> Option<&'a str> {
        match self {
            Self::Rule(CssRule::Style(block)) => Some(block.rule.selector_text()),
            _ => None,
        }
    }

    /// The source of a rule's declarations, or the descriptors of `@font-face`.
    pub fn style_text(self) -> Option<Cow<'a, str>> {
        match self {
            Self::Rule(CssRule::Style(block)) => Some(block.rule.declaration_text().into()),
            Self::Rule(CssRule::NestedDeclarations(rule)) => Some(rule.declaration_text().into()),
            Self::Rule(CssRule::FontFace(rule)) => Some(rule.descriptor_text().into()),
            Self::Keyframe(frame) => Some(frame.declaration_text().into()),
            Self::Rule(_) => None,
        }
    }

    /// The address that an import names, or the one that a namespace is known by.
    pub fn url(self) -> Option<&'a str> {
        match self {
            Self::Rule(CssRule::Import(rule)) => Some(rule.url()),
            Self::Rule(CssRule::Namespace(rule)) => Some(rule.url()),
            _ => None,
        }
    }

    /// The layer that an import puts its sheet in. A nameless one has an empty name.
    pub fn import_layer(self) -> Option<String> {
        match self {
            Self::Rule(CssRule::Import(rule)) => {
                let name = rule.layer()?.name().map(LayerName::to_string);
                Some(name.unwrap_or_default())
            },
            _ => None,
        }
    }

    /// What stands in the `supports()` of an import.
    pub fn supports_text(self) -> Option<&'a str> {
        match self {
            Self::Rule(CssRule::Import(rule)) => rule.supports_text(),
            _ => None,
        }
    }

    /// The condition of a group, or the media queries of an import.
    pub fn condition_text(self) -> Option<String> {
        match self {
            Self::Rule(CssRule::Media(rule)) => Some(rule.query().to_string()),
            Self::Rule(CssRule::Container(rule)) => Some(rule.query().to_string()),
            Self::Rule(CssRule::Supports(rule)) => Some(rule.condition().css_text().to_owned()),
            Self::Rule(CssRule::Import(rule)) => Some(rule.media().to_string()),
            _ => None,
        }
    }

    /// The name of keyframes, of a counter style or of a layer, or the prefix of a namespace. A
    /// nameless layer and the default namespace have an empty one.
    pub fn name(self) -> Option<String> {
        match self {
            Self::Rule(CssRule::Keyframes(rule)) => Some(rule.name().to_owned()),
            Self::Rule(CssRule::CounterStyle(rule)) => Some(rule.name().as_str().to_owned()),
            Self::Rule(CssRule::LayerBlock(rule)) => {
                Some(rule.name().map(LayerName::to_string).unwrap_or_default())
            },
            Self::Rule(CssRule::Namespace(rule)) => {
                Some(rule.prefix().unwrap_or_default().to_owned())
            },
            _ => None,
        }
    }

    /// The layers that `@layer` names in a statement.
    pub fn layer_names(self) -> Vec<String> {
        match self {
            Self::Rule(CssRule::LayerStatement(rule)) => {
                rule.names().iter().map(LayerName::to_string).collect()
            },
            _ => Vec::new(),
        }
    }

    /// The conditions of `@container`, each of which has a name, a query or both.
    pub fn container_conditions(self) -> &'a [ContainerCondition] {
        match self {
            Self::Rule(CssRule::Container(rule)) => rule.query().conditions(),
            _ => &[],
        }
    }

    pub fn key_text(self) -> Option<String> {
        match self {
            Self::Keyframe(frame) => Some(frame.key_text()),
            Self::Rule(_) => None,
        }
    }

    /// The value of a descriptor of `@counter-style`.
    pub fn counter_descriptor(self, name: &str) -> Option<&'a str> {
        match self {
            Self::Rule(CssRule::CounterStyle(rule)) => rule.descriptor(name),
            _ => None,
        }
    }

    /// The place of the last keyframe that has the offsets of a selector.
    pub fn find_keyframe(self, selector: &str) -> Option<usize> {
        match self {
            Self::Rule(CssRule::Keyframes(rule)) => rule.find(selector),
            _ => None,
        }
    }

    pub fn child_count(self) -> usize {
        match self {
            Self::Rule(CssRule::Keyframes(rule)) => rule.frames().len(),
            Self::Rule(rule) => rule.children().len(),
            Self::Keyframe(_) => 0,
        }
    }

    pub fn child(self, index: usize) -> Option<Self> {
        match self {
            Self::Rule(CssRule::Keyframes(rule)) => rule.frames().get(index).map(Self::Keyframe),
            Self::Rule(rule) => rule.children().get(index).map(Self::Rule),
            Self::Keyframe(_) => None,
        }
    }

    pub fn at(self, path: &[usize]) -> Option<Self> {
        path.iter().try_fold(self, |rule, index| rule.child(*index))
    }
}

impl CssRule {
    pub fn cssom_rule(&self) -> CssomRule<'_> {
        CssomRule::Rule(self)
    }
}

struct Writer<'a> {
    declarations: &'a dyn Fn(&str) -> String,
}

impl Writer<'_> {
    fn rule(&self, rule: &CssRule) -> String {
        match rule {
            CssRule::Style(block) => {
                let selectors = block.rule.selector_text();
                let declarations = (self.declarations)(block.rule.declaration_text());
                let children = self.lines(&block.children);
                if children.is_empty() {
                    return with_declarations(selectors, &declarations);
                }
                let own = if declarations.is_empty() { "" } else { "\n  " };
                format!("{selectors} {{{own}{declarations}{children}\n}}")
            },
            CssRule::NestedDeclarations(rule) => (self.declarations)(rule.declaration_text()),
            CssRule::Import(rule) => rule.to_string(),
            CssRule::Namespace(rule) => rule.to_string(),
            CssRule::FontFace(rule) => with_declarations("@font-face", &rule.descriptor_text()),
            CssRule::Media(rule) => self.group(&format!("@media {}", rule.query()), rule.children()),
            CssRule::Container(rule) => {
                self.group(&format!("@container {}", rule.query()), rule.children())
            },
            CssRule::Supports(rule) => {
                let condition = rule.condition().css_text();
                self.group(&format!("@supports {condition}"), rule.children())
            },
            CssRule::LayerBlock(rule) => {
                let named = |name| format!("@layer {name}");
                let prelude = rule.name().map_or_else(|| "@layer".to_owned(), named);
                self.group(&prelude, rule.children())
            },
            CssRule::LayerStatement(rule) => {
                let names = rule.names().iter().map(LayerName::to_string);
                format!("@layer {};", names.collect::<Vec<_>>().join(", "))
            },
            CssRule::Keyframes(rule) => {
                let name = AnimationName::Name(rule.name().into());
                let frames = rule.frames().iter();
                let frames = frames.map(|frame| format!("\n  {}", self.keyframe(frame)));
                format!("@keyframes {name} {{ {}\n}}", frames.collect::<String>())
            },
            CssRule::CounterStyle(rule) => {
                let prelude = format!("@counter-style {}", rule.name());
                with_declarations(&prelude, &rule.descriptor_text())
            },
        }
    }

    fn keyframe(&self, frame: &Keyframe) -> String {
        let declarations = (self.declarations)(frame.declaration_text());
        with_declarations(&frame.key_text(), &declarations)
    }

    fn group(&self, prelude: &str, children: &[CssRule]) -> String {
        format!("{prelude} {{{}\n}}", self.lines(children))
    }

    fn lines(&self, children: &[CssRule]) -> String {
        let texts = children.iter().map(|child| self.rule(child));
        let texts = texts.filter(|text| !text.is_empty());
        texts.map(|text| format!("\n  {text}")).collect()
    }
}

fn with_declarations(prelude: &str, declarations: &str) -> String {
    let separator = if declarations.is_empty() { "" } else { " " };
    format!("{prelude} {{ {declarations}{separator}}}")
}

/// The declarations of a source text that are valid, without those that a later one replaces.
fn read_declarations(source: &str) -> String {
    let block = parse_declaration_block(source);
    let accepted = |occurrence: &usize| {
        block.declaration_occurrences.contains(occurrence)
            || block.custom_occurrences.contains(occurrence)
    };
    let parsed = (0..block.authored.len())
        .filter(accepted)
        .map(|occurrence| {
            let declaration = &block.authored[occurrence].parsed;
            let mut aliases = crate::PROPERTY_ALIASES.iter();
            let standard = aliases.find(|(alias, _)| *alias == declaration.name);
            (standard.map_or(declaration.name.as_str(), |(_, name)| name), declaration)
        })
        .collect::<Vec<_>>();
    parsed
        .iter()
        .enumerate()
        .filter(|(index, (name, declaration))| {
            !parsed[index + 1..].iter().any(|(later_name, later)| {
                later_name == name && later.important >= declaration.important
            })
        })
        .map(|(_, (name, declaration))| {
            let value = crate::canonicalize_specified_value(name, &declaration.value)
                .unwrap_or_else(|| declaration.value.clone());
            let priority = if declaration.important {
                " !important"
            } else {
                ""
            };
            format!("{name}: {value}{priority};")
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
