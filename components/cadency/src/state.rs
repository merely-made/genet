use std::collections::HashMap;

use crate::ast::{Combinator, Selector, Simple};
use crate::matching::matches_static;
use crate::relational::is_static;
use crate::{Element, PseudoClass, SelectorList};

/// Whose match an element's state can decide. Each also stands for the ones before it.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum StateReach {
    /// Its own.
    Element,
    Descendants,
    /// Its siblings' and their descendants'.
    Siblings,
}

/// A selector's question about a state, `:has()` aside.
#[derive(Clone, Debug, PartialEq)]
pub struct StateDependency<P> {
    anchor: Vec<Simple<P>>,
    state: P,
    reach: StateReach,
}

impl<P: PseudoClass> StateDependency<P> {
    /// Whether the selector may be asking `element`.
    pub fn may_ask<E: Element<PseudoClass = P>>(&self, element: &E) -> bool {
        let matches = |simple| matches_static(simple, element);
        self.anchor.iter().all(matches)
    }

    pub fn state(&self) -> &P {
        &self.state
    }

    pub fn reach(&self) -> StateReach {
        self.reach
    }
}

impl<P: PseudoClass> SelectorList<P> {
    /// The questions about the states that `wanted` names.
    pub fn state_dependencies(&self, wanted: impl Fn(&P) -> bool) -> Vec<StateDependency<P>> {
        let mut search = Search {
            wanted,
            nested: HashMap::new(),
            found: Vec::new(),
        };
        for selector in self.selectors() {
            search.selector(selector, &[], StateReach::Element);
        }
        search.found
    }
}

struct Search<P, F> {
    wanted: F,
    nested: HashMap<*const Selector<P>, (bool, StateReach)>,
    found: Vec<StateDependency<P>>,
}

impl<P: PseudoClass, F: Fn(&P) -> bool> Search<P, F> {
    fn selector(&mut self, selector: &Selector<P>, outer: &[Simple<P>], outer_reach: StateReach) {
        for (index, compound) in selector.compounds.iter().enumerate() {
            let next = index
                .checked_sub(1)
                .map(|index| selector.combinators[index]);
            let reach = match next {
                None => outer_reach,
                Some(Combinator::NextSibling | Combinator::LaterSibling) => StateReach::Siblings,
                Some(_) => StateReach::Descendants,
            };
            self.compound(compound, if index == 0 { outer } else { &[] }, reach);
        }
    }

    fn compound(&mut self, compound: &[Simple<P>], outer: &[Simple<P>], reach: StateReach) {
        let own = compound.iter().filter(|simple| is_static(simple));
        let anchor: Vec<_> = outer.iter().chain(own).cloned().collect();
        for simple in compound {
            let (anchor, reach) = match simple {
                Simple::State(state) if (self.wanted)(state) => {
                    self.found.push(StateDependency {
                        anchor: anchor.clone(),
                        state: state.clone(),
                        reach,
                    });
                    continue;
                },
                Simple::Has(_) => continue,
                Simple::Not(_) | Simple::Is(_) | Simple::Where(_) => (&anchor[..], reach),
                Simple::Nesting(Some(parents)) => {
                    let Some(asked) = self.nesting(parents.as_ptr(), anchor.is_empty(), reach)
                    else {
                        continue;
                    };
                    (if asked.0 { &[][..] } else { &anchor[..] }, asked.1)
                },
                Simple::Nth(_) => (&[][..], reach.max(StateReach::Siblings)),
                _ => (&[][..], reach),
            };
            for inner in simple.arguments() {
                self.selector(inner, anchor, reach);
            }
        }
    }

    /// Parents that several nested rules share are searched again only for a wider question.
    fn nesting(
        &mut self,
        parents: *const Selector<P>,
        any_anchor: bool,
        reach: StateReach,
    ) -> Option<(bool, StateReach)> {
        let asked = match self.nested.get(&parents) {
            None => (any_anchor, reach),
            Some((true, before)) if *before >= reach => return None,
            Some((_, before)) => (true, reach.max(*before)),
        };
        self.nested.insert(parents, asked);
        Some(asked)
    }
}
