// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_livery::{Device, InteractionStates, StyleSet, explain_element_cascade, resolve_styles};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use livery::PropertyId;
use livery::cascade::{CascadeExplanation, CascadeLoss, DeclarationOccurrence, ValueSource};

fn target(dom: &ScriptedDom, at: NodeId) -> Option<NodeId> {
    if dom
        .attribute(at, &Namespace::default(), &LocalName::from("id"))
        .as_deref()
        == Some("target")
    {
        return Some(at);
    }
    dom.dom_children(at).find_map(|child| target(dom, child))
}

fn explain(dom: &ScriptedDom, styles: &StyleSet, property: PropertyId) -> CascadeExplanation {
    explain_element_cascade(
        dom,
        styles,
        &Device::screen(600., 400.),
        &InteractionStates::default(),
        None,
        target(dom, dom.document()).unwrap(),
        property,
    )
    .unwrap()
}

#[test]
fn compares_origin_importance_specificity_and_order_without_changing_values() {
    let dom = ScriptedDom::from_serialized_document(r#"<p id="target">test</p>"#);
    let base = "p { color: black }";
    let sheet =
        "p { color: red } p { color: blue } #target { color: green } #target { color: purple }";
    let styles = StyleSet::parse(base, &[sheet]);
    let explanation = explain(&dom, &styles, PropertyId::Color);
    let reasons: Vec<_> = explanation
        .candidates
        .iter()
        .map(|candidate| candidate.lost_by)
        .collect();
    assert_eq!(
        reasons,
        [
            None,
            Some(CascadeLoss::SourceOrder),
            Some(CascadeLoss::Specificity),
            Some(CascadeLoss::Specificity),
            Some(CascadeLoss::Origin)
        ]
    );
    let winner = &explanation.candidates[0].matched;
    assert_eq!(
        winner.occurrence,
        Some(DeclarationOccurrence::Sheet {
            sheet_id: 0,
            occurrence: sheet.rfind("color").unwrap(),
        })
    );
    let node = target(&dom, dom.document()).unwrap();
    let frame = resolve_styles(
        &dom,
        &styles,
        &Device::screen(600., 400.),
        &InteractionStates::default(),
    );
    assert_eq!(
        frame.computed_style(node, "color").as_deref(),
        Some("rgb(128, 0, 128)")
    );

    let important = StyleSet::parse(
        base,
        &["#target { color: green } p { color: red !important }"],
    );
    assert_eq!(
        explain(&dom, &important, PropertyId::Color).candidates[1].lost_by,
        Some(CascadeLoss::Importance)
    );
}

#[test]
fn shares_one_inline_shorthand_occurrence_across_var_expansion_and_keeps_inheritance() {
    let dom = ScriptedDom::from_serialized_document(
        r#"
        <main style="color: teal"><p id="target" style="--gap: 4px; margin: var(--gap)">text</p></main>
    "#,
    );
    let styles = StyleSet::parse("", &["p { margin: 2px }"]);
    let node = target(&dom, dom.document()).unwrap();
    for property in [PropertyId::MarginTop, PropertyId::MarginLeft] {
        let result = explain(&dom, &styles, property);
        assert_eq!(result.source, ValueSource::Declaration);
        assert_eq!(
            result.candidates[0].matched.occurrence,
            Some(DeclarationOccurrence::Inline {
                node: dom.opaque_id(node),
                occurrence: 12,
            })
        );
        assert_eq!(result.candidates[1].lost_by, Some(CascadeLoss::Specificity));
        assert!(result.substituted.is_some());
    }
    let inherited = explain(&dom, &styles, PropertyId::Color);
    assert!(inherited.candidates.is_empty());
    assert_eq!(inherited.source, ValueSource::Inheritance);
}
