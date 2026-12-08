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

const HTML_NAMESPACE: &str = "http://www.w3.org/1999/xhtml";

/// The first HTML `body` element child of an HTML `html` root.
pub(crate) fn html_body<D: LayoutDom>(dom: &D, root: D::NodeId) -> Option<D::NodeId> {
    let is_named = |id: D::NodeId, name: &str| {
        dom.element_name(id)
            .is_some_and(|qual| qual.ns.as_str() == HTML_NAMESPACE && qual.local.as_str() == name)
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

/// CSS Overflow 3 section 3.3: the root's `overflow`, or the HTML body's
/// when the root's is `visible`, applies to the viewport, and the element it
/// came from takes a used value of `visible`.
pub(crate) fn propagate_viewport_overflow<D>(dom: &D, styles: &mut StylePlane<D::NodeId>)
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    use livery::values::Overflow;
    let visible = |style: &livery::ComputedValues| {
        style.overflow_x == Overflow::Visible && style.overflow_y == Overflow::Visible
    };
    let Some(root) = document_element(dom) else {
        return;
    };
    let Some(root_style) = styles.get(root) else {
        return;
    };
    let source = if !visible(root_style) {
        Some(root)
    } else {
        html_body(dom, root).filter(|body| {
            !root_style.contain.is_active()
                && styles
                    .get(*body)
                    .is_some_and(|body| !body.contain.is_active() && !visible(body))
        })
    };
    if let Some(style) = source.and_then(|source| styles.get_mut(source)) {
        style.overflow_x = Overflow::Visible;
        style.overflow_y = Overflow::Visible;
    }
}

#[cfg(test)]
mod tests {
    use buckram::{Direction, WritingMode};
    use genet_static_dom::StaticDocument;

    use super::*;
    use crate::{Device, InteractionStates, StyleSet, resolve_styles};

    fn flow_of(html: &str, css: &str) -> FlowAxes {
        let dom = StaticDocument::parse(html);
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[css]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        principal_flow(&dom, &styles)
    }

    const PAGE: &str = "<html><body><p>text</p></body></html>";

    #[test]
    fn body_writing_mode_and_direction_win_over_the_root() {
        assert_eq!(
            flow_of(
                PAGE,
                "html { writing-mode: vertical-lr; } body { writing-mode: vertical-rl; direction: rtl; }"
            ),
            FlowAxes::new(WritingMode::VerticalRl, Direction::Rtl)
        );
        assert_eq!(
            flow_of(
                PAGE,
                "html { writing-mode: vertical-lr; } body { writing-mode: horizontal-tb; }"
            ),
            FlowAxes::HORIZONTAL_LTR
        );
    }

    #[test]
    fn root_writing_mode_reaches_the_body_by_inheritance() {
        assert_eq!(
            flow_of(PAGE, "html { writing-mode: sideways-lr; }"),
            FlowAxes::new(WritingMode::SidewaysLr, Direction::Ltr)
        );
    }

    #[test]
    fn containment_on_html_or_body_stops_body_propagation() {
        for contained in ["html", "body"] {
            let css = format!(
                "html {{ writing-mode: vertical-lr; }} body {{ writing-mode: vertical-rl; }}                  {contained} {{ contain: layout; }}"
            );
            assert_eq!(
                flow_of(PAGE, &css),
                FlowAxes::new(WritingMode::VerticalLr, Direction::Ltr),
                "contain on {contained}"
            );
        }
    }

    #[test]
    fn default_is_horizontal_ltr() {
        assert_eq!(flow_of(PAGE, ""), FlowAxes::HORIZONTAL_LTR);
    }
}
