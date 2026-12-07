// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The structural admission of a scroll batch: which parent, which entering
//! and leaving roots, and what may sit inside an entering root.

use super::scroll_batch::ScrollBatch;
use super::*;

/// Entering and leaving roots resolved to the boxes and fragments they own.
pub(in crate::layout) struct AdmittedRoots {
    /// Principal boxes of the entering roots, in batch order.
    pub(in crate::layout) inserted: Vec<BoxId>,
    /// Retained fragments of the leaving roots.
    pub(in crate::layout) removed: Vec<FragmentId>,
}

/// Facts about the published tree needed after its storage is moved into the splice.
pub(in crate::layout) struct PreviousStructure {
    parent: BoxId,
    highest: BoxId,
    box_count: usize,
    leaving: Vec<BoxId>,
    fragments: Vec<FragmentId>,
    initial_flow: FlowAxes,
}

impl<Id: Copy + Eq + Hash> LiveryLayout<Id> {
    pub(in crate::layout) fn previous_structure(
        &self,
        styles: &StylePlane<Id>,
        batch: &ScrollBatch<Id>,
        parent: Id,
    ) -> Option<PreviousStructure> {
        let previous = self.buckram.boxes();
        let parent_box = previous.principal_box(parent)?;
        let fragments = self.buckram.fragments();
        if !admits_parent(&previous[parent_box], styles.get(parent)?)
            || fragments.fragment_ids_for_box(parent_box).len() != 1
        {
            return None;
        }
        let mut leaving = Vec::new();
        let mut removed = Vec::new();
        for root in &batch.removed {
            let root_box = previous.principal_box(*root)?;
            if previous[root_box].parent() != Some(parent_box)
                || previous[root_box].positioning != PositioningScheme::Absolute
            {
                return None;
            }
            let [fragment] = *fragments.fragment_ids_for_box(root_box) else {
                return None;
            };
            removed.push(fragment);
            leaving.extend(box_subtree(previous, root_box));
        }
        Some(PreviousStructure {
            parent: parent_box,
            highest: previous.highest_id()?,
            box_count: previous.len(),
            leaving,
            fragments: removed,
            initial_flow: previous.initial_flow(),
        })
    }
}

impl PreviousStructure {
    /// A staged splice keeps the leaving absolute siblings attached until local
    /// formatting succeeds. A regenerated candidate already excludes them.
    pub(in crate::layout) fn admit<D: LayoutDom>(
        self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        boxes: &GeneratedBoxTree<D::NodeId>,
        batch: &ScrollBatch<D::NodeId>,
        leaving_staged: bool,
        identity_box_visits: &mut usize,
    ) -> Option<AdmittedRoots>
    where
        D::NodeId: Copy + Eq + Hash,
    {
        let parent_box = self.parent;
        // An inserted or removed `body` can move the principal writing mode,
        // which reformats from the root rather than splicing.
        if crate::principal_flow::principal_flow(dom, styles) != self.initial_flow {
            return None;
        }
        if boxes.principal_box(batch.parent?) != Some(parent_box)
            || !boxes[parent_box]
                .children()
                .iter()
                .all(|child| boxes[*child].positioning == PositioningScheme::Absolute)
        {
            return None;
        }
        for id in &self.leaving {
            *identity_box_visits += 1;
            if boxes.contains_box(*id) != leaving_staged {
                return None;
            }
        }
        let mut inserted = Vec::new();
        let mut inserted_boxes = 0;
        for root in &batch.inserted {
            let root_box = boxes.principal_box(*root)?;
            if boxes[root_box].parent() != Some(parent_box)
                || boxes[root_box].positioning != PositioningScheme::Absolute
                || boxes[root_box].flow != FlowAxes::HORIZONTAL_LTR
                || !definite_px_size(styles.get(*root)?)
            {
                return None;
            }
            for id in box_subtree(boxes, root_box) {
                *identity_box_visits += 1;
                if id <= self.highest || !admits_inserted_box(dom, styles, &boxes[id]) {
                    return None;
                }
                inserted_boxes += 1;
            }
            inserted.push(root_box);
        }
        // Both splice and reconciliation allocate fresh IDs above the old maximum.
        // The distinct entering subtrees must fill that entire range. With every
        // leaving box accounted for, the size check covers every kept ID.
        let fresh_range = boxes
            .highest_id()?
            .index()
            .saturating_sub(self.highest.index());
        let removed_boxes = if leaving_staged {
            0
        } else {
            self.leaving.len()
        };
        (inserted_boxes == fresh_range
            && boxes.len() + removed_boxes == self.box_count + inserted_boxes)
            .then_some(AdmittedRoots {
                inserted,
                removed: self.fragments,
            })
    }
}

/// The parent keeps its size whatever its absolute children do, and its
/// content box is exact: a block container in horizontal flow with no
/// percentage padding.
fn admits_parent<Id>(css_box: &buckram::CssBox<Id>, style: &ComputedValues) -> bool {
    css_box.display.outside == Some(DisplayOutside::Block)
        && matches!(
            css_box.display.inside,
            Some(DisplayInside::Flow | DisplayInside::FlowRoot)
        )
        && css_box.display.internal_table.is_none()
        && matches!(
            css_box.formatting_context,
            Some(FormattingContextKind::Block | FormattingContextKind::Inline)
        )
        && css_box.flow == FlowAxes::HORIZONTAL_LTR
        && [
            style.padding_top.0,
            style.padding_right.0,
            style.padding_bottom.0,
            style.padding_left.0,
        ]
        .iter()
        .all(|padding| !padding.has_percentage())
}

/// Condition 4: what the local formatter reproduces exactly. Fixed, relative
/// and sticky boxes, floats, table parts, atomic inlines, replaced elements,
/// form controls, generated content, and positioned boxes sized by content
/// stay with complete layout.
fn admits_inserted_box<D: LayoutDom>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    css_box: &buckram::CssBox<D::NodeId>,
) -> bool
where
    D::NodeId: Copy + Eq + Hash,
{
    let node = match css_box.origin {
        BoxOrigin::Element(node) => Some(node),
        BoxOrigin::Text(_) | BoxOrigin::Anonymous { .. } => None,
        BoxOrigin::Pseudo { .. } => return false,
    };
    let positioned_sized = css_box.positioning != PositioningScheme::Absolute
        || node.and_then(|node| styles.get(node)).is_some_and(|style| {
            matches!(style.width, CssSize::Value(_)) && matches!(style.height, CssSize::Value(_))
        });
    matches!(
        css_box.positioning,
        PositioningScheme::Static | PositioningScheme::Absolute
    ) && positioned_sized
        && css_box.float == FloatSide::None
        && css_box.display.internal_table.is_none()
        && !css_box.replaced
        && !generated_image::is_generated_image(css_box)
        && (css_box.display.outside != Some(DisplayOutside::Inline)
            || css_box.display.inside == Some(DisplayInside::Flow))
        && node.is_none_or(|node| {
            dom.form_control_state(node).is_none()
                && dom.shadow_root(node).is_none()
                && dom.assigned_slot(node).is_none()
        })
}

/// A definite pixel width and height: the box's border box is known before
/// its containing block is.
pub(in crate::layout) fn definite_px_size(style: &ComputedValues) -> bool {
    [style.width, style.height]
        .iter()
        .all(|size| matches!(size, CssSize::Value(value) if !value.has_percentage()))
}

/// `root` and every generated descendant.
pub(in crate::layout) fn box_subtree<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    root: BoxId,
) -> Vec<BoxId> {
    let mut collected = vec![root];
    let mut index = 0;
    while let Some(box_id) = collected.get(index).copied() {
        collected.extend_from_slice(boxes[box_id].children());
        index += 1;
    }
    collected
}
