use super::{
    ContainerQuery, FontFaceRule, ImportRule, Keyframes, LayerName, NamespaceRule, StyleRule,
};
use crate::media::MediaQueryList;
use crate::supports::SupportsCondition;
use crate::values::CounterStyleRule;

#[derive(Clone, Debug, PartialEq)]
pub enum CssRule {
    Style(StyleBlock),
    NestedDeclarations(StyleRule),
    Import(ImportRule),
    FontFace(FontFaceRule),
    Media(MediaRule),
    Container(ContainerRule),
    Supports(SupportsRule),
    LayerBlock(LayerBlockRule),
    LayerStatement(LayerStatementRule),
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
            Self::LayerBlock(rule) => &rule.children,
            Self::NestedDeclarations(_)
            | Self::Import(_)
            | Self::FontFace(_)
            | Self::LayerStatement(_)
            | Self::Keyframes(_)
            | Self::CounterStyle(_)
            | Self::Namespace(_) => &[],
        }
    }

    pub(super) fn children_mut(&mut self) -> Option<&mut Vec<CssRule>> {
        match self {
            Self::Style(block) => Some(&mut block.children),
            Self::Media(rule) => Some(&mut rule.children),
            Self::Container(rule) => Some(&mut rule.children),
            Self::Supports(rule) => Some(&mut rule.children),
            Self::LayerBlock(rule) => Some(&mut rule.children),
            Self::NestedDeclarations(_)
            | Self::Import(_)
            | Self::FontFace(_)
            | Self::LayerStatement(_)
            | Self::Keyframes(_)
            | Self::CounterStyle(_)
            | Self::Namespace(_) => None,
        }
    }

    /// A copy of a group that holds the given rule alone.
    pub(super) fn with_only(&self, rule: CssRule) -> CssRule {
        let children = vec![rule];
        match self {
            Self::Style(block) => Self::Style(StyleBlock {
                rule: block.rule.clone(),
                children,
            }),
            Self::Media(rule) => Self::Media(MediaRule {
                query: rule.query.clone(),
                children,
            }),
            Self::Container(rule) => Self::Container(ContainerRule {
                query: rule.query.clone(),
                children,
            }),
            Self::Supports(rule) => Self::Supports(SupportsRule {
                condition: rule.condition.clone(),
                children,
            }),
            Self::LayerBlock(rule) => Self::LayerBlock(LayerBlockRule {
                name: rule.name.clone(),
                children,
            }),
            Self::NestedDeclarations(_)
            | Self::Import(_)
            | Self::FontFace(_)
            | Self::LayerStatement(_)
            | Self::Keyframes(_)
            | Self::CounterStyle(_)
            | Self::Namespace(_) => self.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StyleBlock {
    pub(super) rule: StyleRule,
    pub(super) children: Vec<CssRule>,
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
    pub(super) query: MediaQueryList,
    pub(super) children: Vec<CssRule>,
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
    pub(super) query: ContainerQuery,
    pub(super) children: Vec<CssRule>,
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
    pub(super) condition: SupportsCondition,
    pub(super) children: Vec<CssRule>,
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
pub struct LayerBlockRule {
    pub(super) name: Option<LayerName>,
    pub(super) children: Vec<CssRule>,
}

impl LayerBlockRule {
    pub fn name(&self) -> Option<&LayerName> {
        self.name.as_ref()
    }

    pub fn children(&self) -> &[CssRule] {
        &self.children
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerStatementRule {
    pub(super) names: Vec<LayerName>,
}

impl LayerStatementRule {
    pub fn names(&self) -> &[LayerName] {
        &self.names
    }
}
