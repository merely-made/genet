use std::sync::atomic::{AtomicU64, Ordering};

use super::query::Reposition;
use super::replay_session::AloneCommit;
use super::scroll_batch::{ScrollBatch, collect_subtree};
use super::*;
use crate::style::StylePatch;

pub(super) fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(super) struct BoxInsertion<Id> {
    pub parent: BoxId,
    pub index: usize,
    pub input: buckram::BoxTreeInput<Id>,
    pub id: BoxId,
}

pub(super) struct CommittedRoot<Id> {
    pub node: Id,
    pub local: FragmentTree,
    pub local_root: FragmentId,
    pub frame: TextFrame<Id>,
    pub parent_fragment: FragmentId,
    pub after: Option<FragmentId>,
    pub inserted: FragmentId,
    pub static_position: StaticPosition,
    pub placement: RootPlacement,
}

pub(super) struct RootPlacement {
    pub size: PhysicalSize,
    pub offset: PhysicalOffset,
    pub containing: Option<FragmentId>,
}

impl RootPlacement {
    pub(super) fn apply(&self, fragments: &mut FragmentTree, id: FragmentId) {
        fragments.resize_leaf(id, self.size);
        fragments.translate_subtree(id, self.offset);
        fragments.set_containing_fragment(id, self.containing);
    }
}

/// A subtree one layout replaced, ready to be replaced again in an older copy.
pub(super) enum ReplacedSubtree<Id> {
    Alone(AloneCommit<Id>),
    TextRoot {
        node: Id,
        local: Box<LiveryLayout<Id>>,
        replaced: HashSet<Id>,
        order: Option<Vec<Id>>,
    },
}

pub struct ScrollBatchDelta<Id> {
    previous_revision: u64,
    pub(super) next_revision: u64,
    patch: StylePatch<Id>,
    pub(super) boxes: Vec<BoxInsertion<Id>>,
    leaving_boxes: Vec<BoxId>,
    left: HashSet<Id>,
    pub(super) removed: Vec<FragmentId>,
    pub(super) reposition: Option<Reposition<Id>>,
    pub(super) entering: Vec<CommittedRoot<Id>>,
    /// Boxes whose recorded answers no longer hold.
    pub(super) forgotten: Vec<BoxId>,
    pub(super) subtrees: Vec<ReplacedSubtree<Id>>,
}

impl<Id: Copy + Eq + Hash> ScrollBatchDelta<Id> {
    pub(super) fn new(
        layout: &LiveryLayout<Id>,
        patch: StylePatch<Id>,
        batch: &ScrollBatch<Id>,
    ) -> Self {
        Self {
            leaving_boxes: batch
                .removed
                .iter()
                .filter_map(|node| layout.boxes().principal_box(*node))
                .collect(),
            left: batch.left.clone(),
            ..Self::of_styles(layout, patch)
        }
    }

    pub(super) fn of_styles(layout: &LiveryLayout<Id>, patch: StylePatch<Id>) -> Self {
        Self {
            previous_revision: layout.borrowed_revision,
            next_revision: 0,
            patch,
            boxes: Vec::new(),
            leaving_boxes: Vec::new(),
            left: HashSet::new(),
            removed: Vec::new(),
            reposition: None,
            entering: Vec::new(),
            forgotten: Vec::new(),
            subtrees: Vec::new(),
        }
    }

    pub fn apply<D: LayoutDom<NodeId = Id>>(
        mut self,
        dom: &D,
        mut styles: StylePlane<Id>,
        mut layout: LiveryLayout<Id>,
    ) -> Option<(StylePlane<Id>, LiveryLayout<Id>)> {
        if layout.borrowed_revision != self.previous_revision {
            return None;
        }
        styles.swap_patch(&mut self.patch);
        let structural = !self.entering.is_empty() || !self.removed.is_empty();
        if structural {
            let mut boxes = layout.buckram.take_box_tree();
            for entry in self.boxes {
                if boxes
                    .insert_generated_child(entry.parent, entry.index, entry.input)
                    .ok()?
                    != entry.id
                {
                    return None;
                }
            }
            for id in self.leaving_boxes {
                if !boxes.remove_subtree(id) {
                    return None;
                }
            }
            layout.buckram.replace_box_tree(boxes);
        }
        for root in self.removed {
            if !layout.buckram.fragments_mut().remove_subtree(root) {
                return None;
            }
        }
        if let Some(plan) = self.reposition {
            layout.apply_reposition(dom, &plan);
        }
        if structural {
            let frame = layout.text_frame.get_or_insert_with(TextFrame::default);
            if self.entering.is_empty() {
                frame.splice_subtree_from(None, &self.left, dom);
            }
            for root in self.entering {
                let fragments = layout.buckram.fragments_mut();
                let id = fragments.insert_subtree(
                    Some(root.parent_fragment),
                    root.after,
                    Some(root.parent_fragment),
                    &root.local,
                    root.local_root,
                )?;
                if id != root.inserted {
                    return None;
                }
                fragments.reconcile_static_position(root.static_position);
                root.placement.apply(fragments, id);
                collect_subtree(dom, root.node, &mut self.left);
                frame.splice_subtree_from(Some((&root.frame, root.node)), &self.left, dom);
                self.left.clear();
            }
        }
        layout.buckram.fragments_mut().flush_overflow();
        for id in self.forgotten {
            layout.replay.forget(layout.buckram.boxes(), id);
        }
        if structural {
            layout.replay.forget_missing(layout.buckram.boxes());
        }
        for subtree in self.subtrees {
            match subtree {
                ReplacedSubtree::Alone(commit) => layout.apply_alone(commit),
                ReplacedSubtree::TextRoot {
                    node,
                    mut local,
                    replaced,
                    order,
                } => {
                    if !layout.replace_reconciled_local_formatting_subtree_from(
                        &mut local,
                        node,
                        &replaced,
                        order.as_deref(),
                        true,
                    ) {
                        return None;
                    }
                },
            }
        }
        layout.borrowed_revision = self.next_revision;
        Some((styles, layout))
    }
}
