mod ast;
mod attr;
mod matching;
mod namespaces;
mod parse;
mod relational;
mod state;

use std::fmt;

pub use ast::{Combinator, GeneratedPseudo, Key, Nth, Reach, Selector, SelectorList, Simple};
pub use attr::{AttrOperation, AttrOperator, Attribute, CaseSensitivity, NamespaceConstraint};
pub use namespaces::Namespaces;
pub use parse::{ParseError, ParseErrorKind};
pub use relational::RelationalDependency;
pub use state::{StateDependency, StateReach};

pub trait PseudoClass: Clone + fmt::Debug + PartialEq {
    fn parse(name: &str) -> Option<Self>;

    /// Reads `:name(arguments)`. Whatever is left of the arguments makes the selector invalid.
    fn parse_functional(_name: &str, _arguments: &mut cssparser::Parser<'_>) -> Option<Self> {
        None
    }
}

impl PseudoClass for std::convert::Infallible {
    fn parse(_name: &str) -> Option<Self> {
        None
    }
}

pub trait Element: Sized + Clone {
    type PseudoClass: PseudoClass;

    fn is_same(&self, other: &Self) -> bool;
    fn parent_element(&self) -> Option<Self>;
    fn prev_sibling_element(&self) -> Option<Self>;
    fn next_sibling_element(&self) -> Option<Self>;
    fn first_child_element(&self) -> Option<Self>;
    fn is_root(&self) -> bool;
    fn is_empty(&self) -> bool;

    fn is_html_element_in_html_document(&self) -> bool;
    fn has_local_name(&self, name: &str) -> bool;
    fn has_namespace(&self, url: &str) -> bool;
    fn is_same_type(&self, other: &Self) -> bool;
    fn has_id(&self, id: &str, case_sensitivity: CaseSensitivity) -> bool;
    fn has_class(&self, class: &str, case_sensitivity: CaseSensitivity) -> bool;
    fn attr_matches(
        &self,
        namespace: &NamespaceConstraint<'_>,
        local_name: &str,
        operation: &AttrOperation<'_>,
    ) -> bool;
    fn matches_pseudo_class(&self, pseudo_class: &Self::PseudoClass) -> bool;

    /// The one-based place among siblings, if it is known without counting.
    fn sibling_index(&self, _of_type: bool, _from_end: bool) -> Option<i32> {
        None
    }

    fn parent_node_is_shadow_root(&self) -> bool {
        false
    }
    fn containing_shadow_host(&self) -> Option<Self> {
        None
    }
    fn first_shadow_child_element(&self) -> Option<Self> {
        None
    }
    fn assigned_slot(&self) -> Option<Self> {
        None
    }
    fn is_slot(&self) -> bool {
        false
    }
    fn is_part(&self, _name: &str) -> bool {
        false
    }
    fn imported_part(&self, _outer_name: &str) -> Option<String> {
        None
    }
}
