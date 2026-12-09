// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Carry each grid container's used track geometry from the algorithm tree
//! to the retained fragment tree, where resolved values read it.

use buckram::{AlgorithmNodeId, AlgorithmTree, BoxId, FragmentTree, GridGeometry};

use crate::layout::TextMeasure;

type Tree = AlgorithmTree<TextMeasure, Option<BoxId>>;

/// Record the geometry of `node` when it is a grid container with a box.
pub(super) fn record(tree: &Tree, node: AlgorithmNodeId, fragments: &mut FragmentTree) {
    if let Some(box_id) = *tree.source(node)
        && let Some(geometry) = tree.grid_geometry(node)
    {
        fragments.record_grid_geometry(box_id, geometry);
    }
}

/// The inline-run form: a node may stand for several boxes, and each of
/// them answers with the node's geometry.
pub(super) fn record_boxes<C>(
    tree: &AlgorithmTree<C, Vec<BoxId>>,
    node: AlgorithmNodeId,
    fragments: &mut FragmentTree,
) {
    if let Some(geometry) = tree.grid_geometry(node) {
        for box_id in tree.source(node) {
            fragments.record_grid_geometry(*box_id, geometry.clone());
        }
    }
}

/// Every grid container's geometry in the subtree at `root`, for an atomic
/// run whose fragments are merged into the fragment tree later.
pub(super) fn collect(tree: &Tree, root: AlgorithmNodeId) -> Vec<(BoxId, GridGeometry)> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if let Some(box_id) = *tree.source(node)
            && let Some(geometry) = tree.grid_geometry(node)
        {
            out.push((box_id, geometry));
        }
        stack.extend(tree.children(node).iter().copied());
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use genet_static_dom::StaticDocument;
    use layout_dom_api::LayoutDom;

    use crate::layout::{ViewportSizes, layout_with_text_system, tests::node_by_id};
    use crate::{Device, InteractionStates, StyleSet, TextSystem, resolve_styles};

    #[test]
    fn a_grid_container_keeps_its_used_tracks() {
        let dom = StaticDocument::parse("<div id=grid><div></div><div></div><div></div></div>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&["#grid { display: grid; width: 100px; \
                 grid-template-columns: [a] 10px 1fr [b]; grid-auto-rows: 5px; }"]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let (_, layout) = layout_with_text_system(
            &dom,
            &styles,
            320.0,
            240.0,
            ViewportSizes::uniform(320.0, 240.0),
            &mut TextSystem::new(),
            &HashMap::new(),
        )
        .expect("layout");
        let grid = node_by_id(&dom, dom.document(), "grid").expect("grid");
        let geometry = layout.grid_geometry(grid).expect("grid geometry");
        assert_eq!(
            crate::style::resolved_track_list(&geometry.columns),
            "[a] 10px 90px [b]"
        );
        assert_eq!(crate::style::resolved_track_list(&geometry.rows), "5px 5px");
    }

    #[test]
    fn an_empty_grid_still_lays_out_its_explicit_tracks() {
        let dom = StaticDocument::parse("<div id=grid></div>");
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[
                "#grid { display: inline-grid; grid-template-columns: 1px repeat(2, 2px);                  grid-template-rows: 3px; }",
            ]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let (_, layout) = layout_with_text_system(
            &dom,
            &styles,
            320.0,
            240.0,
            ViewportSizes::uniform(320.0, 240.0),
            &mut TextSystem::new(),
            &HashMap::new(),
        )
        .expect("layout");
        let grid = node_by_id(&dom, dom.document(), "grid").expect("grid");
        let geometry = layout.grid_geometry(grid).expect("grid geometry");
        assert_eq!(
            crate::style::resolved_track_list(&geometry.columns),
            "1px 2px 2px"
        );
        assert_eq!(crate::style::resolved_track_list(&geometry.rows), "3px");
        assert_eq!(layout.get(grid).expect("fragment").height, 3.0);
    }
}
