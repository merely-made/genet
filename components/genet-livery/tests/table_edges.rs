// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! A separated table's own border and padding sit between its border box
//! and its first column, on the inline axis as on the block axis (CSS 2.1
//! section 17.4: the cells lie inside the table box's content edge).

#![cfg(not(feature = "without-table-layout"))]

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

type NodeId = <StaticDocument as LayoutDom>::NodeId;

fn find(dom: &StaticDocument, node: NodeId, id: &str) -> Option<NodeId> {
    if dom.kind(node) == NodeKind::Element
        && dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(id)
    {
        return Some(node);
    }
    dom.dom_children(node)
        .find_map(|child| find(dom, child, id))
}

/// Border-box rects of the table and its one cell.
fn rects(table: &str) -> ([f32; 4], [f32; 4]) {
    let document = StaticDocument::parse(
        "<html><body><table id=t><tr><td id=c></td></tr></table></body></html>",
    );
    let t = find(&document, document.document(), "t").unwrap();
    let c = find(&document, document.document(), "c").unwrap();
    let css = format!(
        "body {{ margin: 0; }} table {{ border-spacing: 0; {table} }} \
         td {{ padding: 0; width: 20px; height: 20px; }}"
    );
    let styles = StyleSet::cambium(&[css.as_str()]);
    let mut retained = LiveryDocument::new(document, styles, Device::screen(400.0, 300.0));
    retained.frame(400, 300).expect("a document with a table");
    (
        retained.fragment_rect(t).expect("table"),
        retained.fragment_rect(c).expect("cell"),
    )
}

#[test]
fn cells_start_inside_the_tables_border_and_padding() {
    let (table, cell) = rects("padding: 10px; border: 2px solid;");
    assert_eq!(table, [0.0, 0.0, 44.0, 44.0], "{table:?}");
    assert_eq!(cell, [12.0, 12.0, 20.0, 20.0], "{cell:?}");
}

#[test]
fn spacing_follows_the_tables_padding() {
    let (_, cell) = rects("padding: 5px 7px; border-spacing: 3px;");
    assert_eq!((cell[0], cell[1]), (10.0, 8.0), "{cell:?}");
}

#[test]
fn absolute_table_offsets_its_cells_by_its_padding() {
    let (table, cell) = rects("position: absolute; left: 0; top: 0; width: 100px; padding: 10px;");
    assert_eq!(table[2], 100.0, "{table:?}");
    assert_eq!((cell[0], cell[2]), (10.0, 80.0), "{cell:?}");
}
