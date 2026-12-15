// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use livery::cascade::{CascadeExplanation, DeclarationOccurrence, explain_cascade};

use super::*;

impl StyleSet {
    fn source_url_for_rule(&self, position: usize) -> Option<&str> {
        let sheet = self.rule_sheets.get(position).copied().flatten()?;
        let author = self.authors.get(sheet)?;
        author.source_url().or(self.document_base_url.as_deref())
    }
}

pub(super) fn with_source_url(
    mut declarations: Vec<MatchedDeclaration>,
    style_set: &StyleSet,
    index: usize,
) -> Vec<MatchedDeclaration> {
    let source_url = style_set.source_url_for_rule(index);
    let sheet = style_set.rule_sheets[index].map(|id| &style_set.authors[id]);
    for (expanded, declaration) in declarations.iter_mut().enumerate() {
        declaration.source_url = source_url.map(str::to_owned);
        if let Some(sheet) = sheet
            && let Some(occurrence) = style_set.rules[index].authored_occurrence(expanded)
        {
            declaration.occurrence = Some(DeclarationOccurrence::Sheet {
                sheet_id: sheet.sheet_id,
                occurrence,
            });
        }
    }
    declarations
}

#[derive(Clone, Debug)]
pub(super) struct ExplanationProbe<Id> {
    pub(super) node: Id,
    pub(super) property: PropertyId,
    explanation: Option<CascadeExplanation>,
}

impl<Id> ExplanationProbe<Id> {
    pub(super) fn record(
        &mut self,
        mut matched: Vec<MatchedDeclaration>,
        computed: &ComputedValues,
        custom: &CustomProperties,
        has_parent: bool,
    ) {
        if !self.property.is_logical() {
            for declaration in &mut matched {
                declaration.declaration.property = declaration
                    .declaration
                    .property
                    .to_physical(computed.writing_mode, computed.direction);
            }
        }
        self.explanation = Some(explain_cascade(self.property, &matched, custom, has_parent));
    }
}

/// Resolve one node's cascade explanation using the normal style pass. Pass
/// the completed layout's container snapshots to include container rules.
/// No explanation storage or additional matching is used in ordinary frames.
pub fn explain_element_cascade<D>(
    dom: &D,
    style_set: &StyleSet,
    device: &Device,
    states: &InteractionStates<D::NodeId>,
    containers: Option<&HashMap<D::NodeId, Vec<ContainerSnapshot>>>,
    node: D::NodeId,
    property: PropertyId,
) -> Option<CascadeExplanation>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !dom.is_live(node) || dom.kind(node) != NodeKind::Element {
        return None;
    }
    let hints = PresentationalHints::from_html_dom(dom);
    let selector_tree = SelectorTree::new(dom, states);
    let scopes = tree_scopes(dom, style_set);
    let mut plane = page::prepare(&selector_tree, style_set, device, &hints, containers, &scopes);
    plane.explanation_probe = Some(ExplanationProbe {
        node,
        property,
        explanation: None,
    });
    resolve_subtree_with_containers(
        &selector_tree,
        style_set,
        device,
        dom.document(),
        None,
        None,
        TreeCounts::Deferred,
        &mut plane,
        &hints,
        containers,
        &scopes,
    );
    plane.explanation_probe?.explanation
}
