use super::pending::resolve_pending;
use super::{CascadeLayer, DeclaredValue, MatchedDeclaration, Priority, RolledBack};
use crate::{PropertyId, custom::CustomProperties};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeclarationOccurrence {
    Sheet { sheet_id: u64, occurrence: usize },
    Inline { node: u64, occurrence: usize },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CascadeLoss {
    Importance,
    Origin,
    /// The rule belongs to a shadow tree inside of the winner's tree, or outside of it with
    /// `!important`.
    Tree,
    StyleAttribute,
    Layer,
    Specificity,
    SourceOrder,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CandidateExplanation {
    pub matched: MatchedDeclaration,
    pub lost_by: Option<CascadeLoss>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueSource {
    Declaration,
    Inheritance,
    Initial,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CascadeExplanation {
    pub candidates: Vec<CandidateExplanation>,
    pub source: ValueSource,
    /// What the winner stands for, when it is written with `var()` or hands over to the
    /// declarations behind it with `revert`, `revert-layer` or `revert-rule`.
    pub substituted: Option<DeclaredValue>,
}

pub fn explain_cascade(
    property: PropertyId,
    declarations: &[MatchedDeclaration],
    custom: &CustomProperties,
    has_parent: bool,
) -> CascadeExplanation {
    let mut applicable: Vec<_> = declarations
        .iter()
        .rev()
        .filter(|matched| matched.declaration.property == property)
        .collect();
    applicable.sort_by_key(|matched| std::cmp::Reverse(Priority::new(matched)));
    let winner = applicable.first().copied();
    let mut rolled_back = RolledBack::default();
    let mut left = applicable.iter().copied();
    let settled = loop {
        let Some(matched) = left.find(|matched| !rolled_back.holds(&Priority::new(matched))) else {
            break None;
        };
        let value = match &matched.declaration.value {
            DeclaredValue::Pending(pending) => resolve_pending(pending, property, custom),
            value => value.clone(),
        };
        match value {
            DeclaredValue::Revert(how) => rolled_back.take_out(&Priority::new(matched), how),
            value => break Some(value),
        }
    };
    let value = winner.map(|_| settled.unwrap_or(DeclaredValue::Unset));
    let source = match &value {
        Some(DeclaredValue::Value(_)) => ValueSource::Declaration,
        Some(DeclaredValue::Inherit) if has_parent => ValueSource::Inheritance,
        None | Some(DeclaredValue::Unset) if has_parent && property.metadata().inherited => {
            ValueSource::Inheritance
        },
        _ => ValueSource::Initial,
    };
    let candidates = applicable
        .into_iter()
        .enumerate()
        .map(|(position, matched)| CandidateExplanation {
            matched: matched.clone(),
            lost_by: if position == 0 {
                None
            } else {
                winner.map(|winner| loss_reason(winner, matched))
            },
        })
        .collect();
    let hands_over = winner.is_some_and(|winner| {
        matches!(
            winner.declaration.value,
            DeclaredValue::Pending(_) | DeclaredValue::Revert(_)
        )
    });
    CascadeExplanation {
        candidates,
        source,
        substituted: value.filter(|_| hands_over),
    }
}

fn loss_reason(winner: &MatchedDeclaration, loser: &MatchedDeclaration) -> CascadeLoss {
    let winning = Priority::new(winner);
    let losing = Priority::new(loser);
    if winning.origin_order() != losing.origin_order() {
        if winner.declaration.important == loser.declaration.important {
            CascadeLoss::Origin
        } else {
            CascadeLoss::Importance
        }
    } else if winning.tree != losing.tree {
        CascadeLoss::Tree
    } else if winning.layer != losing.layer {
        if winning.layer == CascadeLayer::Attached {
            CascadeLoss::StyleAttribute
        } else {
            CascadeLoss::Layer
        }
    } else if winning.specificity != losing.specificity {
        CascadeLoss::Specificity
    } else {
        CascadeLoss::SourceOrder
    }
}
