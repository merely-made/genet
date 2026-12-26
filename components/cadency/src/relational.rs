use std::collections::HashMap;

use crate::ast::{Combinator, Selector, Simple};
use crate::matching::matches_static;
use crate::{Element, PseudoClass, SelectorList};

#[derive(Clone, Debug, PartialEq)]
pub struct RelationalDependency<P> {
    anchor: Vec<Simple<P>>,
    argument: Selector<P>,
}

impl<P: PseudoClass> RelationalDependency<P> {
    pub fn may_anchor<E: Element<PseudoClass = P>>(&self, element: &E) -> bool {
        self.anchor.iter().all(|simple| matches_static(simple, element))
    }

    pub fn leads_to_siblings(&self) -> bool {
        self.argument.leads_to_siblings()
    }

    pub fn reads_attribute_change(
        &self,
        name: &str,
        old: Option<&str>,
        new: Option<&str>,
    ) -> bool {
        let has_class = |value: Option<&str>, class: &str, matches: fn(&str, &str) -> bool| {
            value.is_some_and(|value| {
                value
                    .split_ascii_whitespace()
                    .any(|candidate| matches(candidate, class))
            })
        };
        self.argument.any_simple(&|simple| match simple {
            Simple::Class(class) => {
                let changed =
                    |matches| has_class(old, class, matches) != has_class(new, class, matches);
                name == "class" && (changed(str::eq) || changed(str::eq_ignore_ascii_case))
            },
            Simple::Id(_) => name == "id",
            Simple::Attribute(attribute) => attribute.name_lower.eq_ignore_ascii_case(name),
            Simple::State(_) => !matches!(name, "class" | "id" | "style"),
            _ => false,
        })
    }

    pub fn reads_state(&self) -> bool {
        self.argument.any_simple(&|simple| matches!(simple, Simple::State(_)))
    }

    pub fn reads_text(&self) -> bool {
        self.argument.depends_on_text_content()
    }
}

impl<P> Selector<P> {
    pub(crate) fn leads_to_siblings(&self) -> bool {
        matches!(
            self.combinators.last(),
            Some(Combinator::NextSibling | Combinator::LaterSibling)
        )
    }
}

impl<P: PseudoClass> SelectorList<P> {
    pub fn relational_dependencies(&self) -> Vec<RelationalDependency<P>> {
        let mut found = Vec::new();
        let mut visited = HashMap::new();
        for selector in self.selectors() {
            collect(selector, &[], &mut visited, &mut found);
        }
        found
    }
}

fn collect<P: PseudoClass>(
    selector: &Selector<P>,
    outer: &[Simple<P>],
    visited: &mut HashMap<*const Selector<P>, bool>,
    found: &mut Vec<RelationalDependency<P>>,
) {
    for (index, compound) in selector.compounds.iter().enumerate() {
        let mut anchor: Vec<_> = if index == 0 { outer.to_vec() } else { Vec::new() };
        anchor.extend(compound.iter().filter(|simple| is_static(simple)).cloned());
        for simple in compound {
            if let Simple::Has(list) = simple {
                found.extend(list.iter().map(|argument| RelationalDependency {
                    anchor: anchor.clone(),
                    argument: argument.clone(),
                }));
            }
            let same_element = matches!(
                simple,
                Simple::Not(_) | Simple::Is(_) | Simple::Where(_) | Simple::Nesting(_)
            );
            let mut anchor: &[Simple<P>] = if same_element { &anchor } else { &[] };
            if let Simple::Nesting(Some(parents)) = simple {
                match visited.get_mut(&parents.as_ptr()) {
                    None => {
                        visited.insert(parents.as_ptr(), anchor.is_empty());
                    },
                    Some(true) => continue,
                    Some(any_anchor) => {
                        *any_anchor = true;
                        anchor = &[];
                    },
                }
            }
            for inner in simple.arguments() {
                collect(inner, anchor, visited, found);
            }
        }
    }
}

pub(crate) fn is_static<P>(simple: &Simple<P>) -> bool {
    match simple {
        Simple::LocalName { .. }
        | Simple::Namespace(_)
        | Simple::Root
        | Simple::Id(_)
        | Simple::Class(_)
        | Simple::Attribute(_) => true,
        Simple::Is(list) | Simple::Where(list) => list
            .iter()
            .all(|s| s.combinators.is_empty() && s.compounds[0].iter().all(is_static)),
        _ => false,
    }
}
