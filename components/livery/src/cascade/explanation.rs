// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::{DeclaredValue, MatchedDeclaration, Priority, resolve_pending};
use crate::{PropertyId, custom::CustomProperties};

/// A position in the current authored source of a sheet or inline attribute.
/// The occurrence is the original-byte start of the declaration name within
/// that source, shared by every longhand a shorthand supplies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeclarationOccurrence {
    Sheet { sheet_id: u64, occurrence: usize },
    Inline { node: u64, occurrence: usize },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CascadeLoss {
    Importance,
    Origin,
    Layer,
    Specificity,
    SourceOrder,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CandidateExplanation {
    pub matched: MatchedDeclaration,
    /// Only the winner has no loss reason.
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
    /// Strongest candidate first, with the same last-equal-wins rule used by
    /// the working cascade. Empty for an inherited or initial-only property.
    pub candidates: Vec<CandidateExplanation>,
    /// Where the value ultimately comes from, which can differ from the
    /// winning authored occurrence (for `inherit`, `unset`, or `var()`).
    pub source: ValueSource,
    /// Winning specified value after `var()` substitution, if requested.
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
    let substituted = winner.and_then(|matched| match &matched.declaration.value {
        DeclaredValue::Pending(pending) => Some(resolve_pending(pending, property, custom)),
        _ => None,
    });
    let value = substituted
        .as_ref()
        .or_else(|| winner.map(|matched| &matched.declaration.value));
    let source = match value {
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
    CascadeExplanation {
        candidates,
        source,
        substituted,
    }
}

fn loss_reason(winner: &MatchedDeclaration, loser: &MatchedDeclaration) -> CascadeLoss {
    let winning = Priority::new(winner);
    let losing = Priority::new(loser);
    if winning.cascade_level != losing.cascade_level {
        if winner.declaration.important == loser.declaration.important {
            CascadeLoss::Origin
        } else {
            CascadeLoss::Importance
        }
    } else if winning.layer != losing.layer {
        CascadeLoss::Layer
    } else if winning.specificity != losing.specificity {
        CascadeLoss::Specificity
    } else {
        CascadeLoss::SourceOrder
    }
}
