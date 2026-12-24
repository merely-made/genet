use layout_dom_api::DomMutation;

use super::query::Reposition;
use super::scroll_batch_admit::{PreviousStructure, definite_px_size};
use super::scroll_batch_delta::{BoxInsertion, CommittedRoot, RootPlacement};
use super::scroll_batch_format::format_positioned_root;
use super::scroll_batch_shape::scroll_batch_shape;
use super::*;

macro_rules! phase {
    ($name:literal, $body:expr) => {{
        #[cfg(test)]
        let started = std::time::Instant::now();
        let value = $body;
        #[cfg(test)]
        $crate::layout::scroll_batch::record_phase($name, started.elapsed());
        value
    }};
}

pub(super) use phase;

pub(in crate::layout) struct ScrollBatch<Id> {
    pub(in crate::layout) parent: Option<Id>,
    pub(in crate::layout) inserted: Vec<Id>,
    pub(in crate::layout) removed: Vec<Id>,
    pub(in crate::layout) entered: HashSet<Id>,
    pub(in crate::layout) left: HashSet<Id>,
}

struct EnteringRoot<Id> {
    node: Id,
    root_box: BoxId,
    local: FragmentTree,
    local_root: FragmentId,
    frame: TextFrame<Id>,
    static_position: StaticPosition,
}

struct BatchPlan<Id> {
    boxes: Option<GeneratedBoxTree<Id>>,
    fragments: FragmentPlan<Id>,
}

struct FragmentPlan<Id> {
    removed: Vec<FragmentId>,
    reposition: Option<Reposition<Id>>,
    entering: Vec<EnteringRoot<Id>>,
}

impl<Id: Copy + Eq + Hash> LiveryLayout<Id> {
    #[expect(
        clippy::too_many_arguments,
        reason = "borrowed layout and its caller-owned inputs"
    )]
    pub(in crate::layout) fn relayout_scroll_batch<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        cascade: &StylePlane<Id>,
        previous_styles: &mut StylePlane<Id>,
        restyled: Option<&HashSet<Id>>,
        viewport: ViewportSizes,
        mutations: &[DomMutation<Id>],
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
        work: &mut BorrowedLayoutWork,
        delta: Option<&mut Option<ScrollBatchDelta<Id>>>,
    ) -> Result<bool, LayoutError> {
        let Some(restyled) = restyled else {
            return Ok(false);
        };
        let Some(batch) = phase!("shape", scroll_batch_shape(dom, self, mutations)) else {
            return Ok(false);
        };
        work.entering_roots = batch.inserted.len();
        work.leaving_roots = batch.removed.len();
        if !batch.removed.iter().all(|root| {
            previous_styles
                .get(*root)
                .is_some_and(|style| matches!(style.position, CssPosition::Absolute))
                && previous_styles.get(*root).is_some_and(definite_px_size)
        }) {
            return Ok(false);
        }
        if !batch.inserted.iter().all(|root| {
            cascade
                .get(*root)
                .is_some_and(|style| matches!(style.position, CssPosition::Absolute))
        }) {
            return Ok(false);
        }
        let Some(mut patch) = phase!(
            "style patch",
            previous_styles.scroll_batch_patch(
                cascade,
                restyled,
                &batch.entered,
                &batch.left,
                dom,
                text,
                viewport,
            )
        ) else {
            return Ok(false);
        };
        let mut committed = delta
            .as_ref()
            .map(|_| ScrollBatchDelta::new(self, patch.clone(), &batch));
        work.restyled_nodes = patch.len();
        phase!("style swap", previous_styles.swap_patch(&mut patch));
        let BatchPlan { boxes, fragments } = match self.plan_scroll_batch(
            dom,
            previous_styles,
            &batch,
            patch.moved,
            text,
            images,
            work,
            committed.as_mut().map(|d| &mut d.boxes),
        ) {
            Ok(Some(plan)) => plan,
            other => {
                previous_styles.swap_patch(&mut patch);
                return other.map(|_| false);
            },
        };
        if work.splice_refusal.is_some() {
            committed = None;
        }
        if let Some(delta) = &mut committed {
            delta.removed = fragments.removed.clone();
            delta.reposition = fragments.reposition;
        }
        let applied = self.apply_scroll_batch(
            dom,
            previous_styles,
            &batch,
            fragments,
            boxes.as_ref(),
            images,
            committed.as_mut(),
        );
        if let Some(boxes) = boxes {
            self.buckram.replace_box_tree(boxes.into_tree());
        }
        for node in batch.parent.into_iter().chain(patch.moved) {
            for id in self.buckram.boxes().boxes_for_node(node) {
                self.replay.forget(self.buckram.boxes(), *id);
                if let Some(delta) = &mut committed {
                    delta.forgotten.push(*id);
                }
            }
        }
        self.replay.forget_missing(self.buckram.boxes());
        applied?;
        self.borrowed_revision = super::scroll_batch_delta::next_revision();
        if let (Some(out), Some(mut commit)) = (delta, committed) {
            commit.next_revision = self.borrowed_revision;
            *out = Some(commit);
        }
        #[cfg(test)]
        note_scroll_batch();
        Ok(true)
    }

    #[expect(clippy::too_many_arguments, reason = "batch inputs and work receipt")]
    fn plan_scroll_batch<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        styles: &StylePlane<Id>,
        batch: &ScrollBatch<Id>,
        moved: Option<Id>,
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
        work: &mut BorrowedLayoutWork,
        entries: Option<&mut Vec<BoxInsertion<Id>>>,
    ) -> Result<Option<BatchPlan<Id>>, LayoutError> {
        let (width, height) = self.viewport;
        let reposition = match moved {
            None => None,
            Some(node) => match phase!(
                "reposition plan",
                self.plan_reposition(dom, styles, images, node, width, height)
            ) {
                Some(plan) => plan,
                None => return Ok(None),
            },
        };
        let Some(parent) = batch.parent else {
            return Ok(Some(BatchPlan {
                boxes: None,
                fragments: FragmentPlan {
                    removed: Vec::new(),
                    reposition,
                    entering: Vec::new(),
                },
            }));
        };
        let previous = self.previous_structure(styles, batch, parent);
        let candidate = self.stage_scroll_boxes(dom, styles, batch, parent, work, entries);
        let planned = self.prepare_scroll_roots(
            dom,
            styles,
            batch,
            &candidate.boxes,
            previous,
            candidate.leaving_staged(),
            reposition,
            text,
            images,
            work,
        );
        let boxes = candidate.finish(matches!(&planned, Ok(Some(_))), self, work);
        Ok(planned?.map(|fragments| BatchPlan { boxes, fragments }))
    }

    #[expect(clippy::too_many_arguments, reason = "batch inputs and staged storage")]
    fn prepare_scroll_roots<D: LayoutDom<NodeId = Id>>(
        &self,
        dom: &D,
        styles: &StylePlane<Id>,
        batch: &ScrollBatch<Id>,
        boxes: &GeneratedBoxTree<Id>,
        previous: Option<PreviousStructure>,
        leaving_staged: bool,
        reposition: Option<Reposition<Id>>,
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
        work: &mut BorrowedLayoutWork,
    ) -> Result<Option<FragmentPlan<Id>>, LayoutError> {
        let Some(roots) = phase!(
            "admit structure",
            previous.and_then(|old| old.admit(
                dom,
                styles,
                boxes,
                batch,
                leaving_staged,
                &mut work.identity_box_visits
            ))
        ) else {
            return Ok(None);
        };
        if !phase!(
            "removal check",
            roots
                .removed
                .iter()
                .all(|root| self.buckram.fragments().can_remove_subtree(*root))
        ) {
            return Ok(None);
        }
        taffy_style::reset_calc_scratch();
        let mut entering = Vec::new();
        for (node, root_box) in batch.inserted.iter().zip(&roots.inserted) {
            let Some(root) = self
                .prepare_entering_root(dom, styles, boxes, *node, *root_box, text, images, work)?
            else {
                return Ok(None);
            };
            entering.push(root);
        }
        Ok(Some(FragmentPlan {
            removed: roots.removed,
            reposition,
            entering,
        }))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one formatting pass borrows the batch's layout inputs"
    )]
    fn prepare_entering_root<D: LayoutDom<NodeId = Id>>(
        &self,
        dom: &D,
        styles: &StylePlane<Id>,
        boxes: &GeneratedBoxTree<Id>,
        node: Id,
        root_box: BoxId,
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
        work: &mut BorrowedLayoutWork,
    ) -> Result<Option<EnteringRoot<Id>>, LayoutError> {
        let fragments = self.buckram.fragments();
        let Some((parent_fragment, parent_style)) = self.entering_parent(styles, boxes, root_box)
        else {
            return Ok(None);
        };
        let (_, _, content_width, content_height) = content_box_rect(
            parent_style,
            fragments
                .get(parent_fragment)
                .expect("a checked parent fragment"),
        );
        let Some((local, frame, local_root)) = phase!(
            "format root",
            format_positioned_root(
                dom,
                styles,
                boxes,
                root_box,
                (content_width, content_height),
                self.viewport,
                text,
                images,
                work,
            )?
        ) else {
            return Ok(None);
        };
        let Some(static_position) = local.static_position_for_box(root_box).copied() else {
            return Ok(None);
        };
        let containing_laid_out = match boxes[root_box].containing_block {
            ContainingBlock::Initial => true,
            ContainingBlock::Box(containing) => {
                !fragments.fragment_ids_for_box(containing).is_empty()
            },
        };
        if !containing_laid_out || !local.is_self_contained_subtree(local_root) {
            return Ok(None);
        }
        Ok(Some(EnteringRoot {
            node,
            root_box,
            local,
            local_root,
            frame,
            static_position,
        }))
    }

    fn entering_parent<'a>(
        &self,
        styles: &'a StylePlane<Id>,
        boxes: &GeneratedBoxTree<Id>,
        root_box: BoxId,
    ) -> Option<(FragmentId, &'a ComputedValues)> {
        let parent_box = boxes[root_box].parent()?;
        let [parent_fragment] = *self.buckram.fragments().fragment_ids_for_box(parent_box) else {
            return None;
        };
        Some((parent_fragment, styles.get(boxes.origin_node(parent_box)?)?))
    }

    fn apply_scroll_batch<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        styles: &StylePlane<Id>,
        batch: &ScrollBatch<Id>,
        plan: FragmentPlan<Id>,
        boxes: Option<&GeneratedBoxTree<Id>>,
        images: &dyn crate::ImageSourceLookup,
        mut committed: Option<&mut ScrollBatchDelta<Id>>,
    ) -> Result<(), LayoutError> {
        for root in plan.removed {
            if !phase!(
                "remove_subtree",
                self.buckram.fragments_mut().remove_subtree(root)
            ) {
                return Err(checked_step_failed("removing a leaving root"));
            }
        }
        if let Some(reposition) = &plan.reposition {
            phase!("reposition", self.apply_reposition(dom, reposition));
        }
        if let Some(boxes) = boxes {
            let mut frame = self.text_frame.take().unwrap_or_default();
            let mut replaced = batch.left.clone();
            if plan.entering.is_empty() {
                phase!(
                    "text splice",
                    frame.splice_subtree_from(None, &replaced, dom)
                );
            }
            for root in plan.entering {
                let node = root.node;
                let local = self.insert_entering_root(dom, styles, boxes, root, images)?;
                collect_subtree(dom, node, &mut replaced);
                phase!(
                    "text splice",
                    frame.splice_subtree_from(Some((&local.frame, node)), &replaced, dom)
                );
                replaced.clear();
                if let Some(commit) = &mut committed {
                    commit.entering.push(local);
                }
            }
            self.text_frame = Some(frame);
        }
        phase!(
            "flush overflow",
            self.buckram.fragments_mut().flush_overflow()
        );
        Ok(())
    }

    fn insert_entering_root<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        styles: &StylePlane<Id>,
        boxes: &GeneratedBoxTree<Id>,
        root: EnteringRoot<Id>,
        images: &dyn crate::ImageSourceLookup,
    ) -> Result<CommittedRoot<Id>, LayoutError> {
        let EnteringRoot {
            node,
            root_box,
            mut local,
            local_root,
            mut frame,
            mut static_position,
        } = root;
        let (width, height) = self.viewport;
        let (parent_fragment, parent_style) = self
            .entering_parent(styles, boxes, root_box)
            .ok_or_else(|| checked_step_failed("finding the parent fragment"))?;
        let parent_rect = self
            .buckram
            .fragments()
            .get(parent_fragment)
            .expect("a found parent fragment");
        let (content_x, content_y, _, _) = content_box_rect(parent_style, parent_rect);
        let border_box = parent_rect.physical_rect();
        local.translate_subtree(
            local_root,
            PhysicalOffset {
                x: content_x,
                y: content_y,
            },
        );
        let parent_box = boxes[root_box].parent().expect("a found parent box");
        let after = boxes[parent_box]
            .children()
            .iter()
            .take_while(|sibling| **sibling != root_box)
            .filter_map(|sibling| {
                self.buckram
                    .fragments()
                    .fragment_ids_for_box(*sibling)
                    .iter()
                    .copied()
                    .find(|id| {
                        self.buckram
                            .fragments()
                            .get(*id)
                            .and_then(TreeFragment::parent)
                            == Some(parent_fragment)
                    })
            })
            .last();
        let fragments = self.buckram.fragments_mut();
        let inserted = phase!(
            "insert_subtree",
            fragments.insert_subtree(
                Some(parent_fragment),
                after,
                Some(parent_fragment),
                &local,
                local_root,
            )
        )
        .ok_or_else(|| checked_step_failed("inserting an entering root"))?;
        static_position.source = StaticPositionSource::Fragment(parent_fragment);
        static_position.logical_rect.inline_start += content_x - border_box.x;
        static_position.logical_rect.block_start += content_y - border_box.y;
        fragments.reconcile_static_position(static_position);
        let placement = phase!(
            "placement",
            positioned_placement_for_box(
                self.buckram.fragments(),
                boxes,
                styles,
                dom,
                images,
                width,
                height,
                root_box,
            )
        )
        .ok_or_else(|| checked_step_failed("placing an entering root"))?;
        let target = placement.target_rect();
        let offset = PhysicalOffset {
            x: placement.containing_rect.x + target.x - placement.current.x,
            y: placement.containing_rect.y + target.y - placement.current.y,
        };
        let placement = RootPlacement {
            size: PhysicalSize {
                width: target.width,
                height: target.height,
            },
            offset,
            containing: placement.containing_fragment,
        };
        placement.apply(self.buckram.fragments_mut(), inserted);
        phase!(
            "text translate",
            frame.translate_subtree(dom, node, (content_x + offset.x, content_y + offset.y))
        );
        Ok(CommittedRoot {
            node,
            local,
            local_root,
            frame,
            parent_fragment,
            after,
            inserted,
            static_position,
            placement,
        })
    }
}

fn checked_step_failed(step: &str) -> LayoutError {
    debug_assert!(false, "{step} was checked before the first change");
    LayoutError::retained_state(format!("scroll batch: {step} failed after its check"))
}

pub(super) fn collect_subtree<D: LayoutDom>(
    dom: &D,
    root: D::NodeId,
    nodes: &mut HashSet<D::NodeId>,
) where
    D::NodeId: Copy + Eq + Hash,
{
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        nodes.insert(node);
        pending.extend(dom.dom_children(node));
    }
}

#[cfg(test)]
thread_local! {
    static SCROLL_BATCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn scroll_batches() -> usize {
    SCROLL_BATCHES.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! {
    static PHASES: std::cell::RefCell<Vec<(&'static str, std::time::Duration)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(super) fn record_phase(name: &'static str, elapsed: std::time::Duration) {
    PHASES.with(|phases| phases.borrow_mut().push((name, elapsed)));
}

#[cfg(test)]
pub(crate) fn take_phases() -> Vec<(&'static str, std::time::Duration)> {
    PHASES.with(|phases| std::mem::take(&mut *phases.borrow_mut()))
}

#[cfg(test)]
fn note_scroll_batch() {
    SCROLL_BATCHES.with(|count| count.set(count.get() + 1));
}
