use std::{cell::RefCell, sync::Arc};

use buckram::{IdMap, NodeReplay, NodeRounding};

use super::*;

/// What the build pass was told about a box, beyond its own style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::layout) struct BuiltFrom {
    pub(in crate::layout) containing_size: (Option<f32>, Option<f32>),
    pub(in crate::layout) containing_flow: buckram::FlowAxes,
    pub(in crate::layout) parent_font_size: f32,
}

#[derive(Clone, Debug)]
struct BoxReplay {
    node: Option<Arc<NodeReplay>>,
    built_from: BuiltFrom,
    rounding: Option<NodeRounding>,
    placed: Placed,
    positioned: PositionedReplay,
}

/// The box this one was placed from, and the unrounded steps between the two.
#[derive(Clone, Debug, Default)]
struct Placed {
    from: Option<BoxId>,
    steps: Vec<[f32; 2]>,
}

/// One box laid out by itself, in the place and under the questions it had.
#[derive(Clone, Debug)]
pub(in crate::layout) struct Alone {
    pub(in crate::layout) root: BoxId,
    pub(in crate::layout) node: Arc<NodeReplay>,
    pub(in crate::layout) built_from: BuiltFrom,
    pub(in crate::layout) at: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::layout) struct PositionedReplay {
    pub(in crate::layout) intrinsic: Option<IntrinsicSizes>,
    pub(in crate::layout) inline_size: Option<f32>,
    pub(in crate::layout) settled: SettledBox,
}

/// The answers of the last layout, by box.
#[derive(Clone, Debug, Default)]
pub(in crate::layout) struct ReplayPlane {
    boxes: IdMap<BoxId, BoxReplay>,
}

impl ReplayPlane {
    pub(in crate::layout) fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    pub(in crate::layout) fn remap(&mut self, id_of: impl Fn(BoxId) -> BoxId) {
        self.boxes = std::mem::take(&mut self.boxes)
            .into_iter()
            .map(|(id, replay)| (id_of(id), replay))
            .collect();
    }

    pub(in crate::layout) fn forget_missing<Id>(&mut self, boxes: &buckram::CssBoxTree<Id>)
    where
        Id: Copy + Eq + Hash,
    {
        self.boxes.retain(|id, _| boxes.contains_box(*id));
    }

    /// Forgets boxes whose content was replaced, and everything they sit in.
    pub(in crate::layout) fn forget<Id>(&mut self, boxes: &buckram::CssBoxTree<Id>, root: BoxId)
    where
        Id: Copy + Eq + Hash,
    {
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            self.boxes.remove(&id);
            pending.extend_from_slice(boxes[id].children());
        }
        let mut parent = boxes[root].parent();
        while let Some(id) = parent {
            if let Some(replay) = self.boxes.get_mut(&id) {
                replay.node = None;
            }
            parent = boxes[id].parent();
        }
    }

    /// The box, if it can be laid out without anything around it.
    pub(in crate::layout) fn alone(&self, root: BoxId) -> Option<Alone> {
        let replay = self.boxes.get(&root)?;
        if replay.rounding?.is_exact() {
            return None;
        }
        Some(Alone {
            root,
            node: replay.node.clone()?,
            built_from: replay.built_from,
            at: self.place(root)?,
        })
    }

    /// Adds up the unrounded steps from the page to a box, in layout's own order.
    fn place(&self, id: BoxId) -> Option<[f32; 2]> {
        let mut chain = Vec::new();
        let mut current = Some(id);
        while let Some(id) = current {
            let placed = &self.boxes.get(&id)?.placed;
            chain.push(&placed.steps);
            current = placed.from;
        }
        let steps = chain.into_iter().rev().flatten();
        Some(steps.fold([0.0; 2], |at, step| [at[0] + step[0], at[1] + step[1]]))
    }

    /// Whether everything around `root` stays as it is with the answers in `fresh`.
    pub(in crate::layout) fn fits(&self, fresh: &Self, root: BoxId) -> bool {
        let node = |plane: &Self| plane.boxes.get(&root)?.node.clone();
        node(self)
            .zip(node(fresh))
            .is_some_and(|(old, new)| new.answers_like(&old))
            && self.rebased_ancestors(fresh, root).is_some()
    }

    /// The boxes `root` was placed from, where they are now, with its new edges.
    fn rebased_ancestors(&self, fresh: &Self, root: BoxId) -> Option<Vec<(BoxId, NodeRounding)>> {
        let edges = fresh.boxes.get(&root)?.rounding?;
        let mut rebased = Vec::new();
        let mut current = self.boxes.get(&root)?.placed.from;
        while let Some(id) = current {
            let replay = self.boxes.get(&id)?;
            let mut rounding = replay.rounding?.moved_to(self.place(id)?)?;
            rounding.include(&edges);
            rebased.push((id, rounding));
            current = replay.placed.from;
        }
        Some(rebased)
    }

    /// Takes over one box laid out by itself, which `fits`.
    pub(in crate::layout) fn adopt_alone(
        &mut self,
        mut fresh: Self,
        region: &HashSet<BoxId>,
        root: BoxId,
    ) {
        for (id, rounding) in self.rebased_ancestors(&fresh, root).unwrap_or_default() {
            if let Some(replay) = self.boxes.get_mut(&id) {
                replay.rounding = Some(rounding);
            }
        }
        if let (Some(old), Some(new)) = (self.boxes.get_mut(&root), fresh.boxes.get_mut(&root)) {
            new.placed = std::mem::take(&mut old.placed);
        }
        for id in region {
            self.boxes.remove(id);
        }
        self.boxes.extend(fresh.boxes);
    }

    /// Takes over the boxes a pass laid out, keeping the ones it reused.
    pub(in crate::layout) fn adopt<Id>(
        &mut self,
        fresh: Self,
        region: &HashSet<BoxId>,
        boxes: &buckram::CssBoxTree<Id>,
    ) where
        Id: Copy + Eq + Hash,
    {
        self.boxes
            .retain(|id, _| boxes.contains_box(*id) && !region.contains(id));
        self.boxes.extend(fresh.boxes);
    }
}

/// The previous layout as one incremental pass sees it.
pub(in crate::layout) struct Reuse<'a> {
    fragments: &'a FragmentTree,
    plane: &'a ReplayPlane,
    /// Boxes that must be laid out: the damaged ones and everything above them.
    laid_out: &'a HashSet<BoxId>,
    alone: Option<&'a Alone>,
    /// Every box this pass lays out, damaged or not.
    region: HashSet<BoxId>,
    missed: RefCell<Vec<BoxId>>,
}

/// A reused subtree: its box, where it is now, and where it was.
#[derive(Clone, Copy, Debug)]
pub(in crate::layout) struct Reused {
    pub(in crate::layout) box_id: BoxId,
    root: FragmentId,
    previous: PhysicalRect,
}

impl<'a> Reuse<'a> {
    pub(in crate::layout) fn new<Id>(
        fragments: &'a FragmentTree,
        plane: &'a ReplayPlane,
        laid_out: &'a HashSet<BoxId>,
        alone: Option<&'a Alone>,
        boxes: &buckram::CssBoxTree<Id>,
    ) -> Self
    where
        Id: Copy + Eq + Hash,
    {
        let mut region = HashSet::new();
        let roots = alone.map_or(boxes.roots(), |a| std::slice::from_ref(&a.root));
        let mut pending = roots.iter().map(|id| (*id, false)).collect::<Vec<_>>();
        while let Some((id, in_table)) = pending.pop() {
            let part = boxes[id].display.internal_table;
            let reused = !in_table
                && !laid_out.contains(&id)
                && (matches!(boxes[id].origin, BoxOrigin::Element(_))
                    || part == Some(InternalTableRole::Wrapper))
                && plane
                    .boxes
                    .get(&id)
                    .is_some_and(|replay| replay.node.is_some() && replay.rounding.is_some())
                && fragments.fragment_ids_for_box(id).len() == 1;
            if !reused {
                region.insert(id);
                pending.extend(
                    boxes[id]
                        .children()
                        .iter()
                        .map(|id| (*id, in_table || part.is_some())),
                );
            }
        }
        Self {
            fragments,
            plane,
            laid_out,
            alone,
            region,
            missed: RefCell::default(),
        }
    }

    pub(in crate::layout) fn stand_in(
        &self,
        box_id: BoxId,
        built_from: BuiltFrom,
    ) -> Option<(Arc<NodeReplay>, NodeRounding)> {
        if self.laid_out.contains(&box_id) {
            return None;
        }
        if self.region.contains(&box_id) {
            return None;
        }
        let replay = self.plane.boxes.get(&box_id)?;
        if replay.built_from != built_from {
            self.missed.borrow_mut().push(box_id);
            return None;
        }
        replay.node.clone().zip(replay.rounding)
    }

    pub(in crate::layout) fn alone(&self) -> Option<&Alone> {
        self.alone
    }

    pub(in crate::layout) fn region(&self) -> &HashSet<BoxId> {
        &self.region
    }

    /// The boxes that could not be reused, and the ones this pass laid out.
    pub(in crate::layout) fn finish(self) -> (Vec<BoxId>, HashSet<BoxId>) {
        (self.missed.into_inner(), self.region)
    }

    pub(in crate::layout) fn has_missed(&self) -> bool {
        !self.missed.borrow().is_empty()
    }

    pub(in crate::layout) fn note_unanswered(
        &self,
        tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
        final_pass: bool,
    ) {
        self.missed.borrow_mut().extend(
            tree.unanswered_stand_ins(final_pass)
                .into_iter()
                .flat_map(|node| tree.source(node).iter().copied()),
        );
    }

    /// Copies every reused subtree under the fragment its stand-in produced.
    pub(in crate::layout) fn graft(
        &self,
        tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
        roundings: &[Option<NodeRounding>],
        fragments: &mut FragmentTree,
    ) -> Vec<Reused> {
        let mut grafted = Vec::new();
        for node in tree.node_ids().filter(|node| tree.is_stand_in(*node)) {
            let [box_id] = *tree.source(node).as_slice() else {
                continue;
            };
            let (&[root], &[source_root]) = (
                fragments.fragment_ids_for_box(box_id),
                self.fragments.fragment_ids_for_box(box_id),
            ) else {
                self.missed.borrow_mut().push(box_id);
                continue;
            };
            let rect = |tree: &FragmentTree, id| tree.get(id).map(TreeFragment::physical_rect);
            let (Some(now), Some(previous)) =
                (rect(fragments, root), rect(self.fragments, source_root))
            else {
                self.missed.borrow_mut().push(box_id);
                continue;
            };
            let offset = PhysicalOffset {
                x: now.x - previous.x,
                y: now.y - previous.y,
            };
            if roundings[node.index()].is_some()
                && fragments.graft_children(root, self.fragments, source_root, offset)
            {
                grafted.push(Reused {
                    box_id,
                    root,
                    previous,
                });
            } else {
                self.missed.borrow_mut().push(box_id);
            }
        }
        grafted
    }

    pub(in crate::layout) fn positioned(&self, box_id: BoxId) -> Option<PositionedReplay> {
        Some(self.plane.boxes.get(&box_id)?.positioned)
    }

    /// Whether a reused positioned box would still be formatted at the size it has.
    pub(in crate::layout) fn note_resized(&self, placement: &PositionedPlacement) {
        let Some(replay) = self.plane.boxes.get(&placement.box_id) else {
            return;
        };
        let previous = self
            .fragments
            .fragments_for_box(placement.box_id)
            .next()
            .map(TreeFragment::physical_rect);
        let target = placement.target_rect();
        let same = previous.is_some_and(|previous| {
            (previous.width - target.width).abs() <= 0.01
                && (previous.height - target.height).abs() <= 0.01
        });
        if !same
            || replay.positioned.inline_size != placement.formatter_inline_size()
            || !replay.positioned.settled.keeps_basis(placement)
        {
            self.missed.borrow_mut().push(placement.box_id);
        }
    }
}

impl Reused {
    /// How far the subtree ended up from where the previous layout had it.
    pub(in crate::layout) fn moved(&self, fragments: &FragmentTree) -> PhysicalOffset {
        fragments
            .get(self.root)
            .map(TreeFragment::physical_rect)
            .map_or(PhysicalOffset { x: 0.0, y: 0.0 }, |now| PhysicalOffset {
                x: now.x - self.previous.x,
                y: now.y - self.previous.y,
            })
    }
}

/// Reads the answers out of a finished pass. Reused boxes keep the ones they had.
pub(in crate::layout) fn replay_plane<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    tree: &mut AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    (roundings, placed_from): (&[Option<NodeRounding>], &[Option<AlgorithmNodeId>]),
    built_from: &HashMap<BoxId, BuiltFrom>,
    positioned: &HashMap<BoxId, PositionedReplay>,
) -> ReplayPlane
where
    Id: Copy + Eq + Hash,
{
    let held_from_outside = boxes_placed_from_outside(boxes, built_from);
    let replays = tree.node_replays();
    let tree = &*tree;
    let placed = |node: AlgorithmNodeId| {
        let mut placed = Placed::default();
        let mut current = Some(node);
        while let Some(node) = current {
            let layout = tree.unrounded_layout(node);
            placed.steps.push([layout.x, layout.y]);
            current = placed_from[node.index()];
            let above = current.map(|above| tree.source(above).as_slice());
            if let Some([above]) = above
                && built_from.contains_key(above)
            {
                placed.from = Some(*above);
                break;
            }
        }
        placed.steps.reverse();
        placed
    };
    let mut recorded = IdMap::with_capacity_and_hasher(built_from.len(), Default::default());
    for (node, replay) in tree.node_ids().zip(replays) {
        let [box_id] = *tree.source(node).as_slice() else {
            continue;
        };
        let Some(built_from) = built_from.get(&box_id) else {
            continue;
        };
        recorded.insert(
            box_id,
            BoxReplay {
                node: replay.filter(|_| !held_from_outside.contains(&box_id)),
                built_from: *built_from,
                rounding: roundings[node.index()],
                placed: placed(node),
                positioned: positioned.get(&box_id).copied().unwrap_or_default(),
            },
        );
    }
    ReplayPlane { boxes: recorded }
}

/// Boxes holding a positioned descendant whose containing block lies above them.
fn boxes_placed_from_outside<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    built: &HashMap<BoxId, BuiltFrom>,
) -> HashSet<BoxId>
where
    Id: Copy + Eq + Hash,
{
    let mut held = HashSet::new();
    for id in built.keys() {
        if !matches!(
            boxes[*id].positioning,
            PositioningScheme::Absolute | PositioningScheme::Fixed
        ) {
            continue;
        }
        let mut parent = boxes[*id].parent();
        while let Some(above) = parent {
            if boxes[*id].containing_block == ContainingBlock::Box(above) {
                break;
            }
            held.insert(above);
            parent = boxes[above].parent();
        }
    }
    held
}
