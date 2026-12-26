mod pseudo_class;

use std::fmt;

pub use cadency::{
    AttrOperation, CaseSensitivity, Element, GeneratedPseudo, NamespaceConstraint, Namespaces,
};

pub use pseudo_class::{PseudoClass, StatePseudoClass};

use crate::cascade::Specificity;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectorParseError(String);

impl fmt::Display for SelectorParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SelectorParseError {}

pub use cadency::{Reach as SelectorReach, StateReach};

pub type RelationalDependency = cadency::RelationalDependency<PseudoClass>;
pub type StateDependency = cadency::StateDependency<PseudoClass>;

#[derive(Clone, Debug, PartialEq)]
pub struct SelectorList {
    selectors: cadency::SelectorList<PseudoClass>,
    reach: Vec<SelectorReach>,
    sibling_dependency: bool,
    structural_dependency: bool,
    generated_dependency: bool,
}

impl SelectorList {
    pub fn parse(source: &str) -> Result<Self, SelectorParseError> {
        cadency::SelectorList::parse(source)
            .map(Self::new)
            .map_err(|error| SelectorParseError(error.to_string()))
    }

    pub fn parse_nested(source: &str, parent: &Self) -> Result<(Self, String), SelectorParseError> {
        Self::parse_in(source, Some(parent), &Namespaces::default())
    }

    pub(crate) fn supports(source: &str) -> bool {
        cadency::SelectorList::<PseudoClass>::supports(source)
    }

    /// Parses the selectors of a rule in a style sheet that declares namespaces, and says how
    /// they read inside the rule around it.
    pub fn parse_in(
        source: &str,
        parent: Option<&Self>,
        namespaces: &Namespaces,
    ) -> Result<(Self, String), SelectorParseError> {
        match parent {
            Some(parent) => {
                cadency::SelectorList::parse_nested_in(source, &parent.selectors, namespaces)
            },
            None => cadency::SelectorList::parse_in(source, namespaces)
                .map(|selectors| (selectors, source.to_owned())),
        }
        .map(|(selectors, text)| (Self::new(selectors), text))
        .map_err(|error| SelectorParseError(error.to_string()))
    }

    fn new(selectors: cadency::SelectorList<PseudoClass>) -> Self {
        let each = selectors.selectors();
        let sibling_dependency = each.iter().any(cadency::Selector::depends_on_siblings);
        Self {
            reach: each.iter().map(cadency::Selector::reach).collect(),
            sibling_dependency,
            generated_dependency: each
                .iter()
                .any(|selector| selector.generated_pseudo().is_some()),
            structural_dependency: sibling_dependency
                || each.iter().any(cadency::Selector::depends_on_structure),
            selectors,
        }
    }

    pub fn relational_dependencies(&self) -> Vec<RelationalDependency> {
        self.selectors.relational_dependencies()
    }

    /// What the selectors ask about the states that a host says.
    pub fn state_dependencies(&self) -> Vec<StateDependency> {
        self.selectors
            .state_dependencies(|pseudo| matches!(pseudo, PseudoClass::State(_)))
    }

    pub fn has_sibling_dependency(&self) -> bool {
        self.sibling_dependency
    }

    pub fn has_structural_dependency(&self) -> bool {
        self.structural_dependency
    }

    pub(crate) fn place_reaches_descendants(&self) -> bool {
        self.selectors
            .selectors()
            .iter()
            .any(cadency::Selector::place_reaches_descendants)
    }

    pub(crate) fn depends_on_text_content(&self) -> bool {
        self.selectors
            .selectors()
            .iter()
            .any(cadency::Selector::depends_on_text_content)
    }

    pub(crate) fn tests_attribute(&self, name: &str) -> bool {
        self.selectors
            .selectors()
            .iter()
            .any(|selector| selector.tests_attribute(name))
    }

    pub fn has_generated_pseudo(&self) -> bool {
        self.generated_dependency
    }

    pub fn matching_specificity<E>(&self, element: &E) -> Option<Specificity>
    where
        E: Element<PseudoClass = PseudoClass>,
    {
        self.matching_specificity_scoped(element, true, None)
    }

    pub fn matching_specificity_scoped<E>(
        &self,
        element: &E,
        same_scope: bool,
        shadow_host: Option<E>,
    ) -> Option<Specificity>
    where
        E: Element<PseudoClass = PseudoClass>,
    {
        self.matching_specificity_for_pseudo(element, same_scope, shadow_host, None)
    }

    pub fn matching_specificity_for_pseudo<E>(
        &self,
        element: &E,
        same_scope: bool,
        shadow_host: Option<E>,
        pseudo: Option<GeneratedPseudo>,
    ) -> Option<Specificity>
    where
        E: Element<PseudoClass = PseudoClass>,
    {
        self.selectors
            .selectors()
            .iter()
            .zip(&self.reach)
            .filter(|(_, reach)| same_scope || **reach != SelectorReach::Inner)
            .filter(|(selector, _)| {
                selector.matches_generated(element, shadow_host.as_ref(), pseudo)
            })
            .map(|(selector, _)| Specificity(selector.specificity()))
            .max()
    }

    pub fn crosses_tree_scope(&self) -> bool {
        self.reach
            .iter()
            .any(|reach| *reach != SelectorReach::Inner)
    }

    pub fn rightmost_keys(&self) -> Vec<SelectorKey> {
        self.selectors
            .selectors()
            .iter()
            .map(|selector| match selector.subject_key() {
                cadency::Key::Id(id) => SelectorKey::Id(id.into()),
                cadency::Key::Class(class) => SelectorKey::Class(class.into()),
                cadency::Key::LocalName(name) => SelectorKey::LocalName(name.into()),
                cadency::Key::Universal => SelectorKey::Universal,
            })
            .collect()
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SelectorKey {
    Id(Box<str>),
    Class(Box<str>),
    LocalName(Box<str>),
    Universal,
}
