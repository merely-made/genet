use std::hash::{DefaultHasher, Hasher};

use livery::selector::GeneratedPseudo;

use super::*;

/// The rules whose match can change when an element's siblings do.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PositionalRules {
    rules: Vec<bool>,
    any: bool,
    siblings: bool,
    /// Some rule looks at the place of an ancestor.
    reaches_descendants: bool,
    /// Some rule's values count siblings.
    counts: bool,
}

impl PositionalRules {
    pub(super) fn of(rules: &[StyleRule]) -> Self {
        let positional = rules
            .iter()
            .map(StyleRule::has_structural_dependency)
            .collect::<Vec<_>>();
        Self {
            any: positional.contains(&true),
            rules: positional,
            siblings: rules.iter().any(StyleRule::has_sibling_dependency),
            reaches_descendants: rules.iter().any(StyleRule::place_reaches_descendants),
            counts: rules.iter().any(StyleRule::counts_siblings),
        }
    }
}

impl StyleSet {
    pub(crate) fn has_sibling_dependencies(&self) -> bool {
        self.positional.siblings
    }

    pub(crate) fn has_structural_dependencies(&self) -> bool {
        self.positional.any
    }

    pub(crate) fn place_reaches_descendants(&self) -> bool {
        self.positional.reaches_descendants
    }

    pub(crate) fn counts_siblings(&self) -> bool {
        self.positional.counts
    }

    /// Stands for the positional rules `element` matches; zero when there are none.
    pub(super) fn place_mark<D: LayoutDom>(
        &self,
        element: &crate::ElementRef<'_, '_, D>,
        candidates: &[u32],
    ) -> u64 {
        if !self.positional.any {
            return 0;
        }
        let mut hasher = DefaultHasher::new();
        let mut matched = false;
        for &position in candidates {
            if !self.positional.rules[position as usize] {
                continue;
            }
            let rule = &self.rules[position as usize];
            let pseudos: &[Option<GeneratedPseudo>] = if rule.has_generated_pseudo() {
                &[
                    None,
                    Some(GeneratedPseudo::Before),
                    Some(GeneratedPseudo::After),
                    Some(GeneratedPseudo::FirstLetter),
                    Some(GeneratedPseudo::Backdrop),
                ]
            } else {
                &[None]
            };
            for (slot, pseudo) in pseudos.iter().enumerate() {
                if let Some(specificity) = rule.selector_specificity(element, *pseudo) {
                    matched = true;
                    hasher.write_u32(position);
                    hasher.write_usize(slot);
                    hasher.write_u32(specificity.0);
                }
            }
        }
        if matched { hasher.finish().max(1) } else { 0 }
    }
}

impl<Id: Copy + Eq + Hash> StylePlane<Id> {
    pub(super) fn set_place_mark(&mut self, id: Id, mark: u64) {
        if mark == 0 {
            self.place_marks.remove(&id);
        } else {
            self.place_marks.insert(id, mark);
        }
    }

    /// Whether `id` now matches other positional rules than when it was styled.
    pub(crate) fn place_changed<D: LayoutDom<NodeId = Id>>(
        &self,
        tree: &SelectorTree<'_, D>,
        style_set: &StyleSet,
        id: Id,
        candidates: &mut Vec<u32>,
    ) -> bool {
        let Some(element) = tree.element(id) else {
            return false;
        };
        let attribute = |name| {
            tree.dom()
                .attribute(id, &Namespace::from(""), &LocalName::from(name))
        };
        style_set.index.candidates(
            element_local_name(tree.dom(), id).as_deref(),
            attribute("id"),
            attribute("class"),
            candidates,
        );
        style_set.place_mark(&element, candidates)
            != self.place_marks.get(&id).copied().unwrap_or(0)
            || attribute("style").is_some_and(|style| {
                let style = style.to_ascii_lowercase();
                style.contains("sibling-index(") || style.contains("sibling-count(")
            })
    }
}
