// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The document element, its HTML `body`, and the principal writing mode.
//!
//! CSS Writing Modes 3 section 8: the principal writing mode comes from the
//! root element, or from the first `body` child of an HTML root. It sets the
//! initial containing block's flow. CSS Containment 2 stops the `body`
//! propagation when either element is contained.

use std::hash::Hash;

use buckram::FlowAxes;
use layout_dom_api::{LayoutDom, NodeKind};

use crate::StylePlane;

/// The single element child of the document, if there is exactly one.
pub(crate) fn document_element<D: LayoutDom>(dom: &D) -> Option<D::NodeId> {
    let mut elements = dom
        .dom_children(dom.document())
        .filter(|child| dom.kind(*child) == NodeKind::Element);
    let root = elements.next()?;
    elements.next().is_none().then_some(root)
}

/// The first `body` element child of an `html` root.
pub(crate) fn html_body<D: LayoutDom>(dom: &D, root: D::NodeId) -> Option<D::NodeId> {
    let is_named = |id: D::NodeId, name: &str| {
        dom.element_name(id)
            .is_some_and(|qual| qual.local.as_str().eq_ignore_ascii_case(name))
    };
    if !is_named(root, "html") {
        return None;
    }
    dom.dom_children(root)
        .find(|child| dom.kind(*child) == NodeKind::Element && is_named(*child, "body"))
}

/// The flow of the initial containing block.
pub(crate) fn principal_flow<D>(dom: &D, styles: &StylePlane<D::NodeId>) -> FlowAxes
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let Some(root) = document_element(dom) else {
        return FlowAxes::HORIZONTAL_LTR;
    };
    let Some(root_style) = styles.get(root) else {
        return FlowAxes::HORIZONTAL_LTR;
    };
    let body_style = html_body(dom, root)
        .and_then(|body| styles.get(body))
        .filter(|body| !root_style.contain.is_active() && !body.contain.is_active());
    crate::box_tree::flow_axes(body_style.unwrap_or(root_style))
}
