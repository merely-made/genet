// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Stage a scroll batch's entering boxes in the retained tree. Leaving
//! out-of-flow rows stay attached until admission and formatting succeed.
//! Kept elements keep their boxes because the style patch admits only paint
//! and inset changes on them, which box generation does not read.

use buckram::{ChildSpliceRefusal, CssBoxTree, PseudoElement};

use super::scroll_batch::{ScrollBatch, phase};
use super::scroll_batch_admit::box_subtree;
use super::scroll_batch_delta::BoxInsertion;
use super::*;

/// Why a batch's box tree was regenerated rather than spliced.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BoxSpliceRefusal {
    /// The parent has no principal box in the kept tree.
    ParentBox,
    /// A leaving root's boxes are not one subtree directly under the parent.
    LeavingRoot,
    /// An entering root is not an element child generating one input.
    EnteringRoot,
    /// A box under the parent is not the parent's own child or pseudo.
    ForeignChild,
    Buckram(ChildSpliceRefusal),
}

/// A regenerated candidate or the original tree with provisional entries.
#[must_use = "finish the box stage to commit it or restore the retained tree"]
pub(super) struct ScrollBoxes<Id> {
    pub(super) boxes: GeneratedBoxTree<Id>,
    splice: Option<StagedSplice>,
    #[cfg(debug_assertions)]
    regenerated: Option<GeneratedBoxTree<Id>>,
}

struct StagedSplice {
    inserted: Vec<BoxId>,
    leaving: Vec<BoxId>,
    before: BoxWork,
}

#[derive(Default)]
struct BoxWork {
    copied: usize,
    slots: usize,
}

impl BoxWork {
    fn snapshot<Id: Copy + Eq + Hash>(boxes: &CssBoxTree<Id>) -> Self {
        Self {
            copied: boxes.copied_boxes(),
            slots: boxes.slot_writes(),
        }
    }

    fn record<Id: Copy + Eq + Hash>(self, boxes: &CssBoxTree<Id>, work: &mut BorrowedLayoutWork) {
        let after = Self::snapshot(boxes);
        work.copied_boxes += after.copied - self.copied;
        work.rewritten_slots += after.slots - self.slots;
    }
}

impl<Id: Copy + Eq + Hash> ScrollBoxes<Id> {
    pub(super) fn leaving_staged(&self) -> bool {
        self.splice.is_some()
    }

    /// Keep the candidate on acceptance or restore the original on refusal.
    pub(super) fn finish(
        mut self,
        accepted: bool,
        layout: &mut LiveryLayout<Id>,
        work: &mut BorrowedLayoutWork,
    ) -> Option<GeneratedBoxTree<Id>> {
        if let Some(splice) = self.splice {
            if accepted {
                phase!("box splice", remove_roots(&mut self.boxes, splice.leaving));
            } else {
                phase!("box splice", remove_roots(&mut self.boxes, splice.inserted));
            }
            splice.before.record(&self.boxes, work);
            if !accepted {
                layout.buckram.replace_box_tree(self.boxes.into_tree());
                return None;
            }
            #[cfg(debug_assertions)]
            assert!(
                same_box_tree(&self.boxes, &self.regenerated.unwrap()),
                "a spliced box tree equals its regeneration"
            );
        }
        accepted.then_some(self.boxes)
    }
}

impl<Id: Copy + Eq + Hash> LiveryLayout<Id> {
    pub(super) fn stage_scroll_boxes<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        styles: &StylePlane<Id>,
        batch: &ScrollBatch<Id>,
        parent: Id,
        work: &mut BorrowedLayoutWork,
        entries: Option<&mut Vec<BoxInsertion<Id>>>,
    ) -> ScrollBoxes<Id> {
        let before = BoxWork::snapshot(self.buckram.boxes());
        let mut boxes = GeneratedBoxTree::from_tree(self.buckram.take_box_tree());
        // An inserted or removed `body` can move the principal writing mode.
        boxes
            .tree_mut()
            .set_initial_flow(crate::principal_flow::principal_flow(dom, styles));
        #[cfg(debug_assertions)]
        let regenerated = {
            let mut regenerated = GeneratedBoxTree::from_dom(dom, styles);
            regenerated.reconcile_identifiers(&boxes);
            regenerated
        };
        let mut inserted = Vec::with_capacity(batch.inserted.len());
        let leaving = phase!(
            "box splice",
            stage_box_splice(
                dom,
                styles,
                batch,
                parent,
                boxes.tree_mut(),
                &mut inserted,
                entries
            )
        );
        match leaving {
            Ok(leaving) => {
                note_box_splice(Ok(()));
                ScrollBoxes {
                    boxes,
                    splice: Some(StagedSplice {
                        inserted,
                        leaving,
                        before,
                    }),
                    #[cfg(debug_assertions)]
                    regenerated: Some(regenerated),
                }
            },
            Err(reason) => {
                work.splice_refusal = Some(reason);
                note_box_splice(Err(reason));
                phase!("box splice", remove_roots(&mut boxes, inserted));
                before.record(&boxes, work);
                self.buckram.replace_box_tree(boxes.into_tree());
                let mut boxes = phase!("box tree", GeneratedBoxTree::from_dom(dom, styles));
                phase!(
                    "box reconcile",
                    boxes.reconcile_identifiers(self.buckram.boxes())
                );
                BoxWork::default().record(&boxes, work);
                ScrollBoxes {
                    boxes,
                    splice: None,
                    #[cfg(debug_assertions)]
                    regenerated: None,
                }
            },
        }
    }
}

fn remove_roots<Id: Copy + Eq + Hash>(boxes: &mut GeneratedBoxTree<Id>, roots: Vec<BoxId>) {
    for root in roots {
        assert!(boxes.tree_mut().remove_subtree(root), "staged root is live");
    }
}

fn stage_box_splice<Id: Copy + Eq + Hash, D: LayoutDom<NodeId = Id>>(
    dom: &D,
    styles: &StylePlane<Id>,
    batch: &ScrollBatch<Id>,
    parent: Id,
    tree: &mut CssBoxTree<Id>,
    inserted: &mut Vec<BoxId>,
    mut entries: Option<&mut Vec<BoxInsertion<Id>>>,
) -> Result<Vec<BoxId>, BoxSpliceRefusal> {
    let parent_box = tree
        .principal_box(parent)
        .ok_or(BoxSpliceRefusal::ParentBox)?;
    let mut leaving = Vec::with_capacity(batch.removed.len());
    for root in &batch.removed {
        let root_box = tree
            .principal_box(*root)
            .filter(|root_box| tree[*root_box].parent() == Some(parent_box))
            .ok_or(BoxSpliceRefusal::LeavingRoot)?;
        let subtree = box_subtree(tree, root_box);
        if !tree
            .boxes_for_node(*root)
            .iter()
            .all(|id| subtree.contains(id))
        {
            return Err(BoxSpliceRefusal::LeavingRoot);
        }
        leaving.push(root_box);
    }
    let leaving_set = leaving.iter().copied().collect();
    let order: HashMap<_, _> = dom
        .flat_children(parent)
        .enumerate()
        .map(|(index, child)| (child, index))
        .collect();
    // Entering first allocates ids above the leaving ids, as reconciliation does.
    for root in &batch.inserted {
        let position = order
            .get(root)
            .copied()
            .filter(|_| dom.kind(*root) == NodeKind::Element)
            .ok_or(BoxSpliceRefusal::EnteringRoot)?;
        let index = insertion_index(tree, parent_box, parent, &order, &leaving_set, position)?;
        let input = GeneratedBoxTree::child_input(dom, styles, *root, parent)
            .ok_or(BoxSpliceRefusal::EnteringRoot)?;
        let copy = entries.as_ref().map(|_| input.clone());
        let id = tree
            .insert_generated_child(parent_box, index, input)
            .map_err(BoxSpliceRefusal::Buckram)?;
        inserted.push(id);
        if let (Some(entries), Some(input)) = (entries.as_deref_mut(), copy) {
            entries.push(BoxInsertion {
                parent: parent_box,
                index,
                input,
                id,
            });
        }
    }
    Ok(leaving)
}

/// Where a root at DOM `position` among `parent`'s children goes among its
/// parent box's children: after `::before` and every earlier kept child.
fn insertion_index<Id: Copy + Eq + Hash>(
    tree: &CssBoxTree<Id>,
    parent_box: BoxId,
    parent: Id,
    order: &HashMap<Id, usize>,
    leaving: &HashSet<BoxId>,
    position: usize,
) -> Result<usize, BoxSpliceRefusal> {
    let mut index = 0;
    for (slot, child) in tree[parent_box].children().iter().enumerate() {
        if leaving.contains(child) {
            continue;
        }
        let precedes = match tree[*child].origin {
            BoxOrigin::Pseudo { owner, pseudo } if owner == parent => {
                pseudo == PseudoElement::Before
            },
            BoxOrigin::Element(node) => {
                *order.get(&node).ok_or(BoxSpliceRefusal::ForeignChild)? < position
            },
            _ => return Err(BoxSpliceRefusal::ForeignChild),
        };
        if precedes {
            index = slot + 1;
        }
    }
    Ok(index)
}

/// Equal boxes under equal ids in equal iteration order, with equal
/// provenance.
#[cfg(any(debug_assertions, test))]
pub(crate) fn same_box_tree<Id: Copy + Eq + Hash>(
    left: &CssBoxTree<Id>,
    right: &CssBoxTree<Id>,
) -> bool {
    left.roots() == right.roots()
        && left.iter().eq(right.iter())
        && left
            .iter()
            .filter_map(|(_, css_box)| css_box.origin.node())
            .all(|node| {
                left.principal_box(node) == right.principal_box(node)
                    && left.boxes_for_node(node) == right.boxes_for_node(node)
            })
}

#[cfg(test)]
thread_local! {
    static OUTCOMES: std::cell::RefCell<Vec<Result<(), BoxSpliceRefusal>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Count one batch's box-tree outcome, for tests.
pub(in crate::layout) fn note_box_splice(_outcome: Result<(), BoxSpliceRefusal>) {
    #[cfg(test)]
    OUTCOMES.with(|outcomes| outcomes.borrow_mut().push(_outcome));
}

/// The box-tree outcomes since the last call: `Ok` spliced, `Err` why not.
#[cfg(test)]
pub(crate) fn take_box_splices() -> Vec<Result<(), BoxSpliceRefusal>> {
    OUTCOMES.with(|outcomes| std::mem::take(&mut *outcomes.borrow_mut()))
}
