use layout_dom_api::DomMutation;

use super::replay_damage::{Damage, boxes_below, boxes_reached_by, damage};
use super::retained_session::text_sources_in_flat_tree_order;
use super::scroll_batch::{ScrollBatch, phase};
use super::scroll_batch_boxes::splice_boxes;
use super::scroll_batch_delta::ReplacedSubtree;
use super::scroll_batch_shape::scroll_batch_shape;
use super::*;

/// Passes tried before giving up: each miss lays out one more level for real.
const MAX_PASSES: usize = 4;

/// One box laid out by itself, ready to take its place.
#[derive(Clone)]
pub(in crate::layout) struct AloneCommit<Id> {
    root: BoxId,
    /// The box's fragment in the page and in `local`.
    fragments: [FragmentId; 2],
    local: FragmentTree,
    text: TextFrame<Id>,
    replay: ReplayPlane,
    region: HashSet<BoxId>,
    region_nodes: HashSet<Id>,
    moved: HashMap<Id, (f32, f32)>,
    order: Option<Vec<Id>>,
}

impl<Id: Copy + Eq + Hash> LiveryLayout<Id> {
    /// Lays out the boxes a change reaches and reuses the rest. `false` leaves
    /// the layout and the styles as they were.
    #[expect(
        clippy::too_many_arguments,
        reason = "borrowed layout and its caller-owned inputs"
    )]
    pub(in crate::layout) fn relayout_changed<D: LayoutDom<NodeId = Id>>(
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
        if self.replay.is_empty() || self.text_frame.is_none() {
            return Ok(false);
        }
        let damage = damage(dom, mutations);
        let batch = damage
            .structural
            .then(|| scroll_batch_shape(dom, self, mutations))
            .flatten();
        let Some((mut patch, restyled_boxes)) = phase!(
            "style patch",
            previous_styles.changed_patch(cascade, restyled, damage.structural, text, viewport)
        ) else {
            return Ok(false);
        };
        work.restyled_nodes = patch.len();
        let mut committed = delta
            .as_ref()
            .map(|_| ScrollBatchDelta::of_styles(self, patch.clone()));
        previous_styles.swap_patch(&mut patch);
        taffy_style::reset_calc_scratch();
        let result = self.lay_out_changed(
            dom,
            previous_styles,
            &damage,
            batch.as_ref(),
            &restyled_boxes,
            text,
            images,
            work,
            &mut committed,
        );
        if !matches!(result, Ok(true)) {
            previous_styles.swap_patch(&mut patch);
        } else if let Some(out) = delta {
            *out = committed;
        }
        result
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "borrowed layout, its damage and the layout inputs"
    )]
    fn lay_out_changed<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        styles: &StylePlane<Id>,
        damage: &Damage<Id>,
        batch: Option<&ScrollBatch<Id>>,
        restyled: &HashSet<Id>,
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
        work: &mut BorrowedLayoutWork,
        delta: &mut Option<ScrollBatchDelta<Id>>,
    ) -> Result<bool, LayoutError> {
        let reuse_boxes = !damage.structural
            && restyled.is_empty()
            && damage
                .nodes
                .iter()
                .all(|node| self.keeps_its_boxes(dom, *node));
        if reuse_boxes && damage.nodes.is_empty() {
            work.document_scroll_extent_unchanged = true;
            return Ok(true);
        }
        if reuse_boxes && self.lay_out_alone(dom, styles, damage, text, images, work, delta)? {
            return Ok(true);
        }
        // An older copy of the page is cheaper to replace than to bring up to date.
        *delta = None;
        let mut laid_out = HashSet::new();
        // Only the new nodes' styles may shape boxes, or the old boxes would not do.
        let batch = batch.filter(|batch| restyled.is_subset(&batch.entered));
        let spliced = batch.and_then(|batch| self.spliced_boxes(dom, styles, batch, work));
        let boxes = if reuse_boxes {
            GeneratedBoxTree::from_tree(self.buckram.take_box_tree())
        } else if let Some((boxes, inserted)) = spliced {
            for root in inserted {
                laid_out.extend(super::scroll_batch_admit::box_subtree(&boxes, root));
            }
            boxes
        } else {
            let mut boxes = phase!("box tree", GeneratedBoxTree::from_dom(dom, styles));
            phase!(
                "box identity",
                boxes.reconcile_identifiers(self.buckram.boxes())
            );
            let previous = self.buckram.boxes();
            for (id, css_box) in boxes.iter() {
                if !previous.contains_box(id) || previous[id] != *css_box {
                    lay_out_with_ancestors(&boxes, id, &mut laid_out);
                }
            }
            boxes
        };
        for node in &damage.nodes {
            for id in boxes_reached_by(dom, &boxes, *node) {
                lay_out_with_ancestors(&boxes, id, &mut laid_out);
            }
        }
        for node in restyled {
            let own = boxes.boxes_for_node(*node);
            for id in own {
                lay_out_with_ancestors(&boxes, *id, &mut laid_out);
                lay_out_children(&boxes, *id, &mut laid_out);
            }
            if own.is_empty() {
                for id in boxes_reached_by(dom, &boxes, *node) {
                    lay_out_with_ancestors(&boxes, id, &mut laid_out);
                }
                for id in boxes_below(dom, &boxes, *node) {
                    lay_out_with_ancestors(&boxes, id, &mut laid_out);
                }
            }
        }
        let pass = self.pass_over(dom, styles, &boxes, laid_out, None, text, images);
        let Some((pass, region)) = (match pass {
            Ok(pass) => pass,
            Err(error) => {
                if reuse_boxes {
                    self.buckram.replace_box_tree(boxes.into_tree());
                }
                return Err(error);
            },
        }) else {
            if reuse_boxes {
                self.buckram.replace_box_tree(boxes.into_tree());
            }
            return Ok(false);
        };
        work.formatted_fragments = region.len();
        work.reused_text_boxes = reuse_boxes;
        phase!(
            "commit",
            self.commit_pass(dom, styles, boxes, pass, &region, damage.structural, text)
        );
        Ok(true)
    }

    /// The box tree with the batch's children in place, and the new ones' boxes.
    fn spliced_boxes<D: LayoutDom<NodeId = Id>>(
        &self,
        dom: &D,
        styles: &StylePlane<Id>,
        batch: &ScrollBatch<Id>,
        work: &mut BorrowedLayoutWork,
    ) -> Option<(GeneratedBoxTree<Id>, Vec<BoxId>)> {
        let mut boxes = phase!(
            "box copy",
            GeneratedBoxTree::from_tree(self.buckram.boxes().clone())
        );
        let spliced = phase!("box splice", splice_boxes(dom, styles, batch, &mut boxes));
        work.splice_refusal = spliced.as_ref().err().copied();
        Some((boxes, spliced.ok()?))
    }

    /// Lays out only the smallest boxes that hold the change. `false` when one of
    /// them no longer fits where it was.
    #[expect(
        clippy::too_many_arguments,
        reason = "borrowed layout, its damage and the layout inputs"
    )]
    fn lay_out_alone<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        styles: &StylePlane<Id>,
        damage: &Damage<Id>,
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
        work: &mut BorrowedLayoutWork,
        delta: &mut Option<ScrollBatchDelta<Id>>,
    ) -> Result<bool, LayoutError> {
        let mut roots: Vec<(Alone, HashSet<BoxId>)> = Vec::new();
        for node in &damage.nodes {
            for id in boxes_reached_by(dom, self.boxes(), *node) {
                let Some((alone, path)) = self.smallest_alone(id) else {
                    return Ok(false);
                };
                match roots.iter_mut().find(|(known, _)| known.root == alone.root) {
                    Some((_, laid_out)) => laid_out.extend(path),
                    None => roots.push((alone, path)),
                }
            }
        }
        let nested = |root: BoxId| {
            std::iter::successors(self.boxes()[root].parent(), |id| self.boxes()[*id].parent())
                .any(|above| roots.iter().any(|(alone, _)| alone.root == above))
        };
        if roots.is_empty() || roots.iter().any(|(alone, _)| nested(alone.root)) {
            return Ok(false);
        }
        let boxes = GeneratedBoxTree::from_tree(self.buckram.take_box_tree());
        let passes = roots
            .into_iter()
            .map(|(alone, laid_out)| {
                let pass =
                    self.pass_over(dom, styles, &boxes, laid_out, Some(&alone), text, images)?;
                Ok(pass
                    .filter(|(pass, _)| self.replay.fits(&pass.replay, alone.root))
                    .map(|(pass, region)| (alone.root, pass, region)))
            })
            .collect::<Result<Option<Vec<_>>, LayoutError>>();
        self.buckram.replace_box_tree(boxes.into_tree());
        let Some(passes) = passes? else {
            return Ok(false);
        };
        let replaceable = passes.iter().all(|(root, pass, _)| {
            [self.fragments(), &pass.fragments].into_iter().all(|tree| {
                matches!(tree.fragment_ids_for_box(*root), [id] if tree.is_self_contained_subtree(*id))
            })
        });
        if !replaceable {
            return Ok(false);
        }
        work.reused_text_boxes = true;
        for (root, pass, region) in passes {
            work.formatted_fragments += region.len();
            let commit = self.alone_commit(dom, styles, root, pass, region, text);
            if let Some(delta) = delta {
                delta.subtrees.push(ReplacedSubtree::Alone(commit.clone()));
            }
            phase!("commit", self.apply_alone(commit));
        }
        Ok(true)
    }

    /// The nearest box around `id` that can be laid out by itself, and the boxes
    /// from there down to `id`.
    fn smallest_alone(&self, id: BoxId) -> Option<(Alone, HashSet<BoxId>)> {
        let boxes = self.boxes();
        let mut path = HashSet::new();
        let mut current = Some(id);
        while let Some(id) = current {
            path.insert(id);
            let css_box = &boxes[id];
            let in_place = matches!(css_box.origin, BoxOrigin::Element(_))
                && css_box.parent().is_some()
                && !matches!(
                    css_box.positioning,
                    PositioningScheme::Absolute | PositioningScheme::Fixed
                )
                && self.fragments().fragment_ids_for_box(id).len() == 1;
            if in_place && let Some(alone) = self.replay.alone(id) {
                let mut above = std::iter::successors(Some(id), |id| boxes[*id].parent());
                return above
                    .all(|id| boxes[id].display.internal_table.is_none())
                    .then_some((alone, path));
            }
            current = css_box.parent();
        }
        None
    }

    fn alone_commit<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        styles: &StylePlane<Id>,
        root: BoxId,
        mut pass: InlinePass<Id>,
        region: HashSet<BoxId>,
        text: &mut TextSystem,
    ) -> AloneCommit<Id> {
        let (&[old], &[new]) = (
            self.fragments().fragment_ids_for_box(root),
            pass.fragments.fragment_ids_for_box(root),
        ) else {
            unreachable!("both layouts hold one fragment for the box");
        };
        let origin = |tree: &FragmentTree, id| {
            tree.get(id)
                .map(TreeFragment::physical_rect)
                .map_or((0.0, 0.0), |r| (r.x, r.y))
        };
        let (was, is) = (origin(self.fragments(), old), origin(&pass.fragments, new));
        let offset = (was.0 - is.0, was.1 - is.1);
        pass.fragments.translate_subtree(
            new,
            PhysicalOffset {
                x: offset.0,
                y: offset.1,
            },
        );
        pass.fragments.flush_overflow();
        if let Some(node) = self.boxes().origin_node(root) {
            pass.text_frame.translate_subtree(dom, node, offset);
        }
        let moved = self.moved_text(self.boxes(), &pass);
        let region_nodes = nodes_of(self.boxes(), &region);
        let mut local = Self::new(
            self.viewport,
            LayoutResult::new(self.buckram.take_box_tree(), pass.fragments),
            Some(pass.text_frame),
            self.block_algorithms,
            TablePaintPlane::default(),
            TableShadowLedger::default(),
        );
        local.prepare_atomic_inline_text(dom, styles, text, Some(&region_nodes));
        self.buckram.replace_box_tree(local.buckram.take_box_tree());
        let text = local.text_frame.take().unwrap_or_default();
        let same_sources = self
            .text_frame
            .as_ref()
            .is_some_and(|frame| frame.same_source_membership(&text, &region_nodes));
        AloneCommit {
            root,
            fragments: [old, new],
            text,
            order: (!same_sources).then(|| text_sources_in_flat_tree_order(dom)),
            local: local.buckram.fragments().clone(),
            replay: pass.replay,
            region,
            region_nodes,
            moved,
        }
    }

    pub(in crate::layout) fn apply_alone(&mut self, commit: AloneCommit<Id>) {
        let [old, new] = commit.fragments;
        let replaced = phase!(
            "  fragments",
            self.buckram
                .fragments_mut()
                .replace_subtree(old, &commit.local, new)
        );
        assert!(replaced.is_some(), "a box laid out alone replaces itself");
        self.replay
            .adopt_alone(commit.replay, &commit.region, commit.root);
        let mut frame = self.text_frame.take().unwrap_or_default();
        phase!(
            "  text",
            frame.replace_and_move(&commit.region_nodes, &commit.moved, &commit.text)
        );
        if let Some(order) = &commit.order {
            frame.set_source_order(order);
        }
        self.text_frame = Some(frame);
    }

    /// The nodes of reused subtrees that ended up elsewhere, and how far away.
    fn moved_text(
        &self,
        boxes: &buckram::CssBoxTree<Id>,
        pass: &InlinePass<Id>,
    ) -> HashMap<Id, (f32, f32)> {
        let mut moved = HashMap::new();
        for reused in &pass.reused {
            let offset = reused.moved(&pass.fragments);
            if offset.x == 0.0 && offset.y == 0.0 {
                continue;
            }
            let mut pending = vec![reused.box_id];
            while let Some(id) = pending.pop() {
                if let Some(node) = boxes.origin_node(id) {
                    moved.insert(node, (offset.x, offset.y));
                }
                pending.extend_from_slice(boxes[id].children());
            }
        }
        moved
    }

    fn keeps_its_boxes<D: LayoutDom<NodeId = Id>>(&self, dom: &D, node: Id) -> bool {
        if dom.kind(node) != NodeKind::Text {
            return dom.form_control_state(node).is_none();
        }
        let boxes = self.buckram.boxes();
        let [id] = boxes.boxes_for_node(node) else {
            return false;
        };
        boxes[*id].origin == BoxOrigin::Text(node)
            && dom.text(node).is_some_and(|value| {
                crate::box_tree::css_whitespace_only(value) == boxes[*id].text_is_whitespace_only
            })
    }

    fn pass_over<D: LayoutDom<NodeId = Id>>(
        &self,
        dom: &D,
        styles: &StylePlane<Id>,
        boxes: &GeneratedBoxTree<Id>,
        mut laid_out: HashSet<BoxId>,
        alone: Option<&Alone>,
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
    ) -> Result<Option<(InlinePass<Id>, HashSet<BoxId>)>, LayoutError> {
        if self
            .table_paint
            .tables
            .keys()
            .any(|grid| !boxes.contains_box(*grid))
        {
            return Ok(None);
        }
        for _ in 0..MAX_PASSES {
            let reuse = phase!(
                "region",
                Reuse::new(
                    self.buckram.fragments(),
                    &self.replay,
                    &laid_out,
                    alone,
                    boxes
                )
            );
            if reuse
                .region()
                .iter()
                .any(|id| boxes[*id].display.internal_table.is_some())
            {
                return Ok(None);
            }
            let atomic = phase!(
                "atomics",
                layout_atomic_subtrees(
                    dom,
                    styles,
                    boxes,
                    self.viewport.0,
                    self.viewport.1,
                    &AtomicPass::Contribution,
                    text,
                    images,
                    Some(reuse.region()),
                )
            )?;
            let pass = phase!(
                "pass",
                format_inline_groups(
                    dom,
                    styles,
                    boxes,
                    self.viewport,
                    text,
                    &atomic,
                    images,
                    Some(&reuse),
                )
            )?;
            if let Some(pass) = pass {
                let bases =
                    basis_sensitive_roots(styles, boxes, &pass.fragments, &atomic, self.viewport);
                let (_, region) = reuse.finish();
                return Ok(bases.is_empty().then_some((pass, region)));
            }
            let (missed, _) = reuse.finish();
            if missed
                .iter()
                .any(|id| alone.is_some_and(|alone| alone.root == *id))
            {
                return Ok(None);
            }
            let known = laid_out.len();
            for id in missed {
                lay_out_with_ancestors(boxes, id, &mut laid_out);
            }
            if laid_out.len() == known {
                return Ok(None);
            }
        }
        Ok(None)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one finished pass and its inputs"
    )]
    fn commit_pass<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        styles: &StylePlane<Id>,
        boxes: GeneratedBoxTree<Id>,
        pass: InlinePass<Id>,
        region: &HashSet<BoxId>,
        structural: bool,
        text: &mut TextSystem,
    ) {
        let moved = self.moved_text(&boxes, &pass);
        let region_nodes = nodes_of(&boxes, region);
        let mut replaced = region_nodes.clone();
        if let Some(frame) = &self.text_frame {
            let gone = frame
                .sources()
                .filter(|node| boxes.boxes_for_node(*node).is_empty());
            replaced.extend(gone);
        }
        let mut replay = std::mem::take(&mut self.replay);
        phase!("  adopt", replay.adopt(pass.replay, region, &boxes));
        let mut next = Self::new(
            self.viewport,
            LayoutResult::new(boxes.into_tree(), pass.fragments),
            Some(pass.text_frame),
            self.block_algorithms,
            std::mem::take(&mut self.table_paint),
            std::mem::take(&mut self.table_shadow),
        );
        next.prepare_atomic_inline_text(dom, styles, text, Some(&region_nodes));
        let fresh = next.text_frame.take().unwrap_or_default();
        let mut frame = self.text_frame.take().unwrap_or_default();
        let same_sources = phase!("  text", frame.replace_and_move(&replaced, &moved, &fresh));
        if structural || !same_sources {
            phase!(
                "  text order",
                frame.set_source_order(&text_sources_in_flat_tree_order(dom))
            );
        }
        next.text_frame = Some(frame);
        next.replay = replay;
        *self = next;
    }
}

fn nodes_of<Id: Copy + Eq + Hash>(
    boxes: &buckram::CssBoxTree<Id>,
    ids: &HashSet<BoxId>,
) -> HashSet<Id> {
    ids.iter().filter_map(|id| boxes.origin_node(*id)).collect()
}

fn lay_out_with_ancestors<Id: Copy + Eq + Hash>(
    boxes: &GeneratedBoxTree<Id>,
    id: BoxId,
    laid_out: &mut HashSet<BoxId>,
) {
    let mut current = Some(id);
    while let Some(id) = current {
        if !laid_out.insert(id) {
            return;
        }
        current = boxes[id].parent();
    }
}

/// A box's own style also shapes the boxes its children are built as.
fn lay_out_children<Id: Copy + Eq + Hash>(
    boxes: &GeneratedBoxTree<Id>,
    id: BoxId,
    laid_out: &mut HashSet<BoxId>,
) {
    for child in boxes[id].children() {
        laid_out.insert(*child);
        if !matches!(boxes[*child].origin, BoxOrigin::Element(_)) {
            lay_out_children(boxes, *child, laid_out);
        }
    }
}
