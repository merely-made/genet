use std::{
    hash::Hash,
    ops::Deref,
};

use crate::id_hash::{IdMap, IdSet};
use crate::{
    BoxId, BreakToken, ContainingBlock, CssBoxTree, FlowAxes, Fragmentainer, FragmentainerId,
    FragmentainerKind, FragmentationContext, FragmentationContextId, LogicalRect, PhysicalOffset,
    PhysicalRect, PhysicalSides, PhysicalSize,
};

mod splice;
mod retained_geometry;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FragmentId(u32);

impl FragmentId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaticPositionSource {
    InitialContainingBlock,
    Fragment(FragmentId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticPosition {
    pub box_id: BoxId,
    pub source: StaticPositionSource,
    pub containing_block: ContainingBlock,
    pub logical_rect: LogicalRect,
    pub containing_block_area: Option<LogicalRect>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Baselines {
    pub first: Option<f32>,
    pub last: Option<f32>,
}

impl Baselines {
    pub fn new(first: Option<f32>, last: Option<f32>) -> Option<Self> {
        [first, last]
            .into_iter()
            .flatten()
            .all(f32::is_finite)
            .then_some(Self { first, last })
    }

    pub fn synthesized_from_block_end(block_size: f32) -> Self {
        Self::new(Some(block_size.max(0.0)), Some(block_size.max(0.0)))
            .expect("a finite non-negative block size has a valid synthesized baseline")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fragment {
    id: FragmentId,
    box_id: BoxId,
    parent: Option<FragmentId>,
    containing_fragment: Option<FragmentId>,
    fragmentation_context: FragmentationContextId,
    fragmentainer: Option<FragmentainerId>,
    owned_fragmentation_context: Option<FragmentationContextId>,
    is_column_container: bool,
    sliced_block_edges: [bool; 2],
    pub logical_rect: LogicalRect,
    pub continuation: Option<BreakToken>,
    pub baselines: Baselines,
    own_overflow: LogicalRect,
    pub overflow: LogicalRect,
    flow: FlowAxes,
    physical_rect: PhysicalRect,
    used_margins: Option<PhysicalSides<f32>>,
    used_padding: Option<PhysicalSides<f32>>,
}

impl Fragment {
    pub fn from_horizontal_physical(box_id: BoxId, rect: PhysicalRect) -> Self {
        let logical_rect = LogicalRect::from_horizontal_physical(rect);
        Self {
            id: FragmentId(u32::MAX),
            box_id,
            parent: None,
            containing_fragment: None,
            fragmentation_context: FragmentationContextId::INITIAL,
            fragmentainer: None,
            owned_fragmentation_context: None,
            is_column_container: false,
            sliced_block_edges: [false; 2],
            logical_rect,
            continuation: None,
            baselines: Baselines::default(),
            own_overflow: logical_rect,
            overflow: logical_rect,
            flow: FlowAxes::HORIZONTAL_LTR,
            physical_rect: rect,
            used_margins: None,
            used_padding: None,
        }
    }

    pub fn from_logical(
        box_id: BoxId,
        logical_rect: LogicalRect,
        containing_block: PhysicalSize,
        flow: FlowAxes,
    ) -> Self {
        Self {
            id: FragmentId(u32::MAX),
            box_id,
            parent: None,
            containing_fragment: None,
            fragmentation_context: FragmentationContextId::INITIAL,
            fragmentainer: None,
            owned_fragmentation_context: None,
            is_column_container: false,
            sliced_block_edges: [false; 2],
            logical_rect,
            continuation: None,
            baselines: Baselines::default(),
            own_overflow: logical_rect,
            overflow: logical_rect,
            flow,
            physical_rect: flow.physical_rect(logical_rect, containing_block),
            used_margins: None,
            used_padding: None,
        }
    }

    pub fn from_physical(box_id: BoxId, physical_rect: PhysicalRect, flow: FlowAxes) -> Self {
        if flow.is_horizontal() {
            return Self::from_horizontal_physical(box_id, physical_rect);
        }
        let size = flow.logical_size(PhysicalSize {
            width: physical_rect.width,
            height: physical_rect.height,
        });
        let logical_rect = LogicalRect {
            inline_start: 0.0,
            block_start: 0.0,
            inline_size: size.inline,
            block_size: size.block,
        };
        Self {
            id: FragmentId(u32::MAX),
            box_id,
            parent: None,
            containing_fragment: None,
            fragmentation_context: FragmentationContextId::INITIAL,
            fragmentainer: None,
            owned_fragmentation_context: None,
            is_column_container: false,
            sliced_block_edges: [false; 2],
            logical_rect,
            continuation: None,
            baselines: Baselines::default(),
            own_overflow: logical_rect,
            overflow: logical_rect,
            flow,
            physical_rect,
            used_margins: None,
            used_padding: None,
        }
    }

    pub fn id(&self) -> FragmentId {
        self.id
    }

    pub fn box_id(&self) -> BoxId {
        self.box_id
    }

    pub fn parent(&self) -> Option<FragmentId> {
        self.parent
    }

    pub fn containing_fragment(&self) -> Option<FragmentId> {
        self.containing_fragment
    }

    pub fn fragmentation_context(&self) -> FragmentationContextId {
        self.fragmentation_context
    }

    pub fn fragmentainer(&self) -> Option<FragmentainerId> {
        self.fragmentainer
    }

    pub fn owned_fragmentation_context(&self) -> Option<FragmentationContextId> {
        self.owned_fragmentation_context
    }

    pub fn flow(&self) -> FlowAxes {
        self.flow
    }

    pub fn with_sliced_block_edges(mut self, block_start: bool, block_end: bool) -> Self {
        self.sliced_block_edges = [block_start, block_end];
        self
    }

    pub fn decoration_edges(&self) -> [bool; 4] {
        let [start, end] = self.sliced_block_edges;
        let sides = self.flow.physical_sides(crate::LogicalSides {
            block_start: !start,
            block_end: !end,
            inline_start: true,
            inline_end: true,
        });
        [sides.top, sides.right, sides.bottom, sides.left]
    }

    fn physical_overflow(&self) -> PhysicalRect {
        let mut rect = self.flow.physical_rect(
            LogicalRect {
                inline_start: self.overflow.inline_start - self.logical_rect.inline_start,
                block_start: self.overflow.block_start - self.logical_rect.block_start,
                ..self.overflow
            },
            self.physical_size(),
        );
        rect.x += self.physical_rect.x;
        rect.y += self.physical_rect.y;
        rect
    }

    fn physical_size(&self) -> PhysicalSize {
        PhysicalSize {
            width: self.physical_rect.width,
            height: self.physical_rect.height,
        }
    }

    fn logical_is_physical(&self) -> bool {
        self.flow == FlowAxes::HORIZONTAL_LTR
            && self.logical_rect.inline_start == self.physical_rect.x
            && self.logical_rect.block_start == self.physical_rect.y
    }

    fn overflow_seen_from(&self, ancestor: &Self) -> LogicalRect {
        if self.logical_is_physical() && ancestor.logical_is_physical() {
            return self.overflow;
        }
        let mut rect = self.physical_overflow();
        rect.x -= ancestor.physical_rect.x;
        rect.y -= ancestor.physical_rect.y;
        let mut rect = ancestor.flow.logical_rect(rect, ancestor.physical_size());
        rect.inline_start += ancestor.logical_rect.inline_start;
        rect.block_start += ancestor.logical_rect.block_start;
        rect
    }

    fn translate(&mut self, offset: PhysicalOffset) {
        if self.logical_is_physical() {
            for rect in [
                &mut self.logical_rect,
                &mut self.own_overflow,
                &mut self.overflow,
            ] {
                rect.inline_start += offset.x;
                rect.block_start += offset.y;
            }
        }
        self.physical_rect.x += offset.x;
        self.physical_rect.y += offset.y;
    }

    pub fn physical_rect(&self) -> PhysicalRect {
        self.physical_rect
    }

}

impl Deref for Fragment {
    type Target = PhysicalRect;

    fn deref(&self) -> &Self::Target {
        &self.physical_rect
    }
}

#[derive(Clone, Debug)]
pub struct FragmentTree {
    roots: Vec<FragmentId>,
    fragments: Vec<Fragment>,
    ids: Vec<FragmentId>,
    slots: IdMap<FragmentId, usize>,
    children: IdMap<FragmentId, Vec<FragmentId>>,
    overflow_dirty: bool,
    next_id: u32,
    by_box: IdMap<BoxId, Vec<FragmentId>>,
    static_positions: IdMap<BoxId, StaticPosition>,
    grid_geometry: crate::grid_geometry::GridGeometryTable,
    fragmentation_contexts: IdMap<FragmentationContextId, FragmentationContext>,
    fragmentainers: IdMap<FragmentainerId, Fragmentainer>,
    next_context_id: u32,
    next_fragmentainer_id: u32,
}

impl Default for FragmentTree {
    fn default() -> Self {
        let mut fragmentation_contexts = IdMap::default();
        fragmentation_contexts.insert(
            FragmentationContextId::INITIAL,
            FragmentationContext {
                id: FragmentationContextId::INITIAL,
                parent: None,
                flow: FlowAxes::HORIZONTAL_LTR,
                fragmentainers: Vec::new(),
            },
        );
        Self {
            roots: Vec::new(),
            fragments: Vec::new(),
            ids: Vec::new(),
            slots: IdMap::default(),
            children: IdMap::default(),
            overflow_dirty: false,
            next_id: 0,
            by_box: IdMap::default(),
            static_positions: IdMap::default(),
            grid_geometry: Default::default(),
            fragmentation_contexts,
            fragmentainers: IdMap::default(),
            next_context_id: 1,
            next_fragmentainer_id: 0,
        }
    }
}

impl FragmentTree {
    pub fn create_fragmentation_context(
        &mut self,
        parent: Option<FragmentationContextId>,
        flow: FlowAxes,
    ) -> FragmentationContextId {
        if let Some(parent) = parent {
            assert!(
                self.fragmentation_contexts.contains_key(&parent),
                "a fragmentation context parent must be registered"
            );
        }
        let id = FragmentationContextId::from_index(self.next_context_id.max(1));
        self.next_context_id = (id.index() as u32)
            .checked_add(1)
            .expect("a fragment tree exceeded u32::MAX fragmentation contexts");
        let previous = self.fragmentation_contexts.insert(
            id,
            FragmentationContext {
                id,
                parent,
                flow,
                fragmentainers: Vec::new(),
            },
        );
        assert!(
            previous.is_none(),
            "a fragmentation context id cannot repeat"
        );
        id
    }

    pub fn fragmentation_context(
        &self,
        id: FragmentationContextId,
    ) -> Option<&FragmentationContext> {
        self.fragmentation_contexts.get(&id)
    }

    pub fn create_owned_fragmentation_context(
        &mut self,
        owner: FragmentId,
        flow: FlowAxes,
    ) -> FragmentationContextId {
        let slot = self.slots[&owner];
        let parent = self.fragments[slot].fragmentation_context;
        let context = self.create_fragmentation_context(Some(parent), flow);
        self.fragments[slot].owned_fragmentation_context = Some(context);
        context
    }

    pub fn create_fragmentainer(
        &mut self,
        context: FragmentationContextId,
        logical_rect: LogicalRect,
        kind: FragmentainerKind,
    ) -> FragmentainerId {
        let (flow, parent_context, sequence) = {
            let context_record = self
                .fragmentation_contexts
                .get(&context)
                .expect("a fragmentainer belongs to a live context");
            (
                context_record.flow(),
                context_record.parent(),
                context_record.fragmentainers().len(),
            )
        };
        assert!(
            logical_rect.inline_start.is_finite()
                && logical_rect.block_start.is_finite()
                && logical_rect.inline_size.is_finite()
                && logical_rect.inline_size >= 0.0
                && logical_rect.block_size.is_finite()
                && logical_rect.block_size >= 0.0,
            "a fragmentainer must have a finite non-negative logical size"
        );
        let id = FragmentainerId::from_index(self.next_fragmentainer_id);
        self.next_fragmentainer_id = self
            .next_fragmentainer_id
            .checked_add(1)
            .expect("a fragment tree exceeded u32::MAX fragmentainers");
        let record = Fragmentainer {
            id,
            context,
            parent_context,
            sequence,
            kind,
            flow,
            logical_rect,
        };
        self.fragmentainers.insert(id, record);
        self.fragmentation_contexts
            .get_mut(&context)
            .expect("the context remains live while adding a fragmentainer")
            .fragmentainers
            .push(id);
        id
    }

    pub fn fragmentainer(&self, id: FragmentainerId) -> Option<&Fragmentainer> {
        self.fragmentainers.get(&id)
    }

    pub fn roots(&self) -> &[FragmentId] {
        &self.roots
    }

    pub fn get(&self, id: FragmentId) -> Option<&Fragment> {
        self.slots
            .get(&id)
            .and_then(|slot| self.fragments.get(*slot))
    }

    pub fn set_continuation(&mut self, id: FragmentId, token: BreakToken) {
        let slot = self.slots[&id];
        self.fragments[slot].continuation = Some(token);
    }

    pub fn fragments_for_box(&self, box_id: BoxId) -> impl Iterator<Item = &Fragment> {
        self.by_box
            .get(&box_id)
            .into_iter()
            .flatten()
            .filter_map(|id| self.get(*id))
    }

    pub fn box_ids(&self) -> impl Iterator<Item = BoxId> + '_ {
        self.by_box.keys().copied()
    }

    pub fn fragment_ids_for_box(&self, box_id: BoxId) -> &[FragmentId] {
        self.by_box.get(&box_id).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn static_position_for_box(&self, box_id: BoxId) -> Option<&StaticPosition> {
        self.static_positions.get(&box_id)
    }

    pub fn grid_geometry_for_box(&self, box_id: BoxId) -> Option<&crate::GridGeometry> {
        self.grid_geometry.get(box_id)
    }

    pub fn record_grid_geometry(&mut self, box_id: BoxId, geometry: crate::GridGeometry) {
        self.grid_geometry.insert(box_id, geometry);
    }

    pub fn record_static_position(&mut self, position: StaticPosition) {
        match self.static_positions.entry(position.box_id) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(position);
            },
            std::collections::hash_map::Entry::Occupied(entry) => {
                assert_eq!(
                    entry.get(),
                    &position,
                    "an unfragmented box produced two static-position records"
                );
            },
        }
    }

    pub fn reconcile_static_position(&mut self, position: StaticPosition) {
        let entry = self
            .static_positions
            .get_mut(&position.box_id)
            .expect("static-position reconciliation requires an existing record");
        *entry = position;
    }

    pub fn len(&self) -> usize {
        self.fragments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fragments.is_empty()
    }

    pub fn push(
        &mut self,
        mut fragment: Fragment,
        parent: Option<FragmentId>,
        containing_fragment: Option<FragmentId>,
    ) -> FragmentId {
        let id = self.allocate_fragment_id();
        fragment.id = id;
        fragment.parent = parent;
        fragment.containing_fragment = containing_fragment;
        let box_id = fragment.box_id;
        self.fragments.push(fragment);
        self.ids.push(id);
        let previous = self.slots.insert(id, self.fragments.len() - 1);
        assert!(previous.is_none(), "a fragment id cannot occupy two slots");
        if !self
            .fragments
            .last()
            .expect("pushed fragment")
            .is_column_container
        {
            self.by_box.entry(box_id).or_default().push(id);
        }
        match parent {
            Some(parent) => {
                self.children.entry(parent).or_default().push(id);
                self.overflow_dirty = true;
            },
            None => self.roots.push(id),
        }
        id
    }

    pub fn push_in_fragmentainer(
        &mut self,
        mut fragment: Fragment,
        parent: Option<FragmentId>,
        containing_fragment: Option<FragmentId>,
        fragmentainer: FragmentainerId,
    ) -> FragmentId {
        let record = self
            .fragmentainers
            .get(&fragmentainer)
            .expect("a fragment must name a live fragmentainer")
            .clone();
        fragment.fragmentation_context = record.context();
        fragment.fragmentainer = Some(fragmentainer);
        self.push(fragment, parent, containing_fragment)
    }

    pub fn push_column_container(
        &mut self,
        mut fragment: Fragment,
        parent: FragmentId,
        column: FragmentainerId,
    ) -> FragmentId {
        fragment.is_column_container = true;
        self.push_in_fragmentainer(fragment, Some(parent), Some(parent), column)
    }

    fn allocate_fragment_id(&mut self) -> FragmentId {
        let id = FragmentId(self.next_id);
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("a fragment tree exceeded u32::MAX fragments");
        id
    }

    pub(crate) fn recompute_overflow(&mut self) {
        self.overflow_dirty = false;
        for fragment in &mut self.fragments {
            fragment.overflow = fragment.own_overflow;
        }
        for child in self.ids.clone().into_iter().rev() {
            let Some(parent) = self.get(child).and_then(Fragment::parent) else {
                continue;
            };
            let parent_slot = self.slots[&parent];
            let child_overflow = self
                .get(child)
                .expect("a live fragment has overflow")
                .overflow_seen_from(&self.fragments[parent_slot]);
            let parent_fragment = &mut self.fragments[parent_slot];
            parent_fragment.overflow =
                union_logical_rects(parent_fragment.overflow, child_overflow);
        }
    }

    pub fn flush_overflow(&mut self) {
        if self.overflow_dirty {
            self.recompute_overflow();
        }
    }

    pub fn overflow_is_stale(&self) -> bool {
        self.overflow_dirty
    }

    pub fn set_containing_fragment(
        &mut self,
        id: FragmentId,
        containing_fragment: Option<FragmentId>,
    ) {
        if let Some(slot) = self.slots.get(&id).copied()
            && let Some(fragment) = self.fragments.get_mut(slot)
        {
            fragment.containing_fragment = containing_fragment;
        }
    }

    pub fn reconcile_parent(&mut self, id: FragmentId, parent: Option<FragmentId>) {
        if let Some(parent) = parent {
            assert!(
                self.get(parent).is_some(),
                "a reconciled parent must be live"
            );
        }
        let Some(slot) = self.slots.get(&id).copied() else {
            return;
        };
        let previous = self.fragments[slot].parent;
        self.fragments[slot].parent = parent;
        if previous != parent {
            self.detach_child(previous, id);
            self.attach_child(parent, id);
        }
        self.overflow_dirty = true;
    }

    fn detach_child(&mut self, parent: Option<FragmentId>, id: FragmentId) {
        match parent {
            Some(parent) => {
                if let Some(children) = self.children.get_mut(&parent) {
                    children.retain(|child| *child != id);
                    if children.is_empty() {
                        self.children.remove(&parent);
                    }
                }
            },
            None => self.roots.retain(|root| *root != id),
        }
    }

    fn attach_child(&mut self, parent: Option<FragmentId>, id: FragmentId) {
        let slot = self.slots[&id];
        let slots = &self.slots;
        let Some(parent) = parent else {
            let at = self.roots.partition_point(|root| slots[root] < slot);
            self.roots.insert(at, id);
            return;
        };
        let children = self.children.entry(parent).or_default();
        let at = children.partition_point(|child| slots[child] < slot);
        children.insert(at, id);
    }

    pub fn set_overflow(&mut self, id: FragmentId, overflow: LogicalRect) {
        let Some(slot) = self.slots.get(&id).copied() else {
            return;
        };
        let Some(fragment) = self.fragments.get_mut(slot) else {
            return;
        };
        fragment.own_overflow = overflow;
        self.overflow_dirty = true;
    }

    pub fn translate_subtree(&mut self, root: FragmentId, offset: PhysicalOffset) {
        if self.get(root).is_none() || (offset.x == 0.0 && offset.y == 0.0) {
            return;
        }

        for id in self.descendants_of(root) {
            self.fragments[self.slots[&id]].translate(offset);
        }

        self.overflow_dirty = true;
    }

    fn descendants_of(&self, root: FragmentId) -> Vec<FragmentId> {
        let mut collected = Vec::new();
        if !self.slots.contains_key(&root) {
            return collected;
        }
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            collected.push(id);
            if let Some(children) = self.children.get(&id) {
                stack.extend(children.iter().copied());
            }
        }
        collected
    }

    pub fn has_children(&self, id: FragmentId) -> bool {
        self.children.contains_key(&id)
    }

    pub fn resize_leaf(&mut self, id: FragmentId, size: PhysicalSize) -> bool {
        let Some(slot) = self.slots.get(&id).copied() else {
            return false;
        };
        if self.has_children(id) {
            return false;
        }
        let fragment = &mut self.fragments[slot];
        let logical_size = fragment.flow.logical_size(size);
        fragment.logical_rect.inline_size = logical_size.inline;
        fragment.logical_rect.block_size = logical_size.block;
        fragment.own_overflow.inline_size = logical_size.inline;
        fragment.own_overflow.block_size = logical_size.block;
        fragment.overflow.inline_size = logical_size.inline;
        fragment.overflow.block_size = logical_size.block;
        fragment.physical_rect.width = size.width;
        fragment.physical_rect.height = size.height;
        self.overflow_dirty = true;
        true
    }

    pub fn replace_subtree(
        &mut self,
        root: FragmentId,
        replacement: &Self,
        replacement_root: FragmentId,
    ) -> Option<FragmentId> {
        let previous_root = self.get(root)?.clone();
        let replacement_root_fragment = replacement.get(replacement_root)?;
        if replacement_root_fragment.box_id != previous_root.box_id {
            return None;
        }
        let retired = self.subtree_ids(root);
        let retired_set = retired.iter().copied().collect::<IdSet<_>>();
        let retired_boxes = retired
            .iter()
            .map(|id| {
                self.get(*id)
                    .expect("a live retired fragment has a box")
                    .box_id
            })
            .collect::<IdSet<_>>();
        let incoming = replacement.subtree_ids(replacement_root);
        let fragmented = |fragment: &Fragment| {
            fragment.fragmentainer().is_some() || fragment.owned_fragmentation_context().is_some()
        };
        if retired.iter().any(|id| self.get(*id).is_some_and(fragmented))
            || incoming.iter().any(|id| replacement.get(*id).is_some_and(fragmented))
        {
            return None;
        }
        let incoming_set = incoming.iter().copied().collect::<IdSet<_>>();
        let replacement_boxes = incoming
            .iter()
            .map(|id| {
                replacement
                    .get(*id)
                    .expect("a live replacement fragment has a box")
                    .box_id
            })
            .collect::<IdSet<_>>();

        if retired_boxes.iter().any(|box_id| {
            self.by_box
                .get(box_id)
                .is_some_and(|ids| ids.iter().any(|id| !retired_set.contains(id)))
        }) || replacement_boxes.iter().any(|box_id| {
            replacement
                .by_box
                .get(box_id)
                .is_some_and(|ids| ids.iter().any(|id| !incoming_set.contains(id)))
        }) {
            return None;
        }

        for source in &incoming {
            let fragment = replacement.get(*source)?;
            if *source != replacement_root
                && (fragment.parent.is_none()
                    || fragment
                        .parent
                        .is_some_and(|parent| !incoming_set.contains(&parent))
                    || fragment
                        .containing_fragment
                        .is_some_and(|containing| !incoming_set.contains(&containing)))
            {
                return None;
            }
        }
        if self.static_positions.values().any(|position| {
            !retired_boxes.contains(&position.box_id)
                && matches!(position.source, StaticPositionSource::Fragment(source) if retired_set.contains(&source))
        }) {
            return None;
        }
        if replacement.static_positions.values().any(|position| {
            replacement_boxes.contains(&position.box_id)
                && matches!(position.source, StaticPositionSource::Fragment(source) if !incoming_set.contains(&source))
        }) {
            return None;
        }
        if replacement.static_positions.values().any(|position| {
            !replacement_boxes.contains(&position.box_id)
                && matches!(position.source, StaticPositionSource::Fragment(source) if incoming_set.contains(&source))
        }) {
            return None;
        }

        let mut identifiers = IdMap::default();
        identifiers.insert(replacement_root, root);
        for source in incoming
            .iter()
            .copied()
            .filter(|id| *id != replacement_root)
        {
            identifiers.insert(source, self.allocate_fragment_id());
        }

        let mut imported = IdMap::default();
        for source in &incoming {
            let mut fragment = replacement
                .get(*source)
                .expect("a checked replacement source stays live")
                .clone();
            fragment.id = identifiers[source];
            if *source == replacement_root {
                fragment.parent = previous_root.parent;
                fragment.containing_fragment = previous_root.containing_fragment;
            } else {
                fragment.parent = fragment.parent.map(|parent| identifiers[&parent]);
                fragment.containing_fragment = fragment
                    .containing_fragment
                    .map(|containing| identifiers[&containing]);
            }
            imported.insert(fragment.id, fragment);
        }

        let first = retired.iter().map(|id| self.slots[id]).min();
        let root_slot = self.slots[&root];
        let kept_before = self.ids[..root_slot]
            .iter()
            .filter(|id| !retired_set.contains(id))
            .count();
        self.fragments
            .retain(|fragment| !retired_set.contains(&fragment.id));
        self.ids.retain(|id| !retired_set.contains(id));
        for id in &retired {
            self.slots.remove(id);
            self.children.remove(id);
        }
        for box_id in &retired_boxes {
            self.by_box.remove(box_id);
        }
        let incoming_ids = incoming.iter().map(|id| identifiers[id]).collect::<Vec<_>>();
        for id in &incoming_ids {
            let fragment = &imported[id];
            if !fragment.is_column_container {
                self.by_box.entry(fragment.box_id).or_default().push(*id);
            }
            if *id != root {
                let parent = fragment.parent.expect("a checked descendant has a parent");
                self.children.entry(parent).or_default().push(*id);
            }
        }
        let entering = incoming_ids
            .iter()
            .map(|id| imported.remove(id).expect("each fragment imports once"));
        let entering = entering.collect::<Vec<_>>();
        self.fragments.splice(kept_before..kept_before, entering);
        self.ids.splice(kept_before..kept_before, incoming_ids);
        self.reslot_from(first.unwrap_or(0));

        self.grid_geometry.replace(
            &retired_boxes,
            &replacement_boxes,
            &replacement.grid_geometry,
        );
        let root_position = self.static_positions.get(&previous_root.box_id).copied();
        self.static_positions.retain(|box_id, position| {
            !replacement_boxes.contains(box_id)
                && !matches!(position.source, StaticPositionSource::Fragment(source) if retired_set.contains(&source))
        });
        for position in replacement.static_positions.values() {
            if !replacement_boxes.contains(&position.box_id) {
                continue;
            }
            let mut position = *position;
            if let StaticPositionSource::Fragment(source) = position.source {
                position.source = StaticPositionSource::Fragment(identifiers[&source]);
            }
            self.static_positions.insert(position.box_id, position);
        }
        if let Some(position) = root_position {
            self.static_positions.insert(position.box_id, position);
        }
        self.overflow_dirty = true;
        #[cfg(any(debug_assertions, test))]
        self.assert_invariants();
        Some(root)
    }

    pub fn reconcile_identifiers(&mut self, previous: &Self, box_ids: &IdMap<BoxId, BoxId>) {
        self.remap_box_identifiers(box_ids);

        let mut mapping = IdMap::default();
        let mut consumed = IdSet::default();
        for current in self.roots.clone() {
            let candidate = previous.roots.iter().copied().find(|candidate| {
                !consumed.contains(candidate)
                    && same_fragment_context(
                        self.get(current).expect("a root fragment is live"),
                        previous
                            .get(*candidate)
                            .expect("a retained root fragment is live"),
                    )
            });
            if let Some(candidate) = candidate {
                self.match_retained_subtree(
                    previous,
                    current,
                    candidate,
                    &mut mapping,
                    &mut consumed,
                );
            }
        }

        let mut next = previous.ids.iter().map(|id| id.0).max().map_or(0, |id| {
            id.checked_add(1)
                .expect("a fragment tree exceeded u32::MAX fragments")
        });
        for current in self.ids.clone() {
            mapping.entry(current).or_insert_with(|| {
                let allocated = FragmentId(next);
                next = next
                    .checked_add(1)
                    .expect("a fragment tree exceeded u32::MAX fragments");
                allocated
            });
        }
        self.remap_fragment_identifiers(&mapping);
        #[cfg(any(debug_assertions, test))]
        self.assert_invariants();
    }

    fn match_retained_subtree(
        &self,
        previous: &Self,
        current: FragmentId,
        prior: FragmentId,
        mapping: &mut IdMap<FragmentId, FragmentId>,
        consumed: &mut IdSet<FragmentId>,
    ) {
        let current_fragment = self.get(current).expect("a retained candidate is live");
        let previous_fragment = previous.get(prior).expect("a retained source is live");
        if !same_fragment_context(current_fragment, previous_fragment) {
            return;
        }
        mapping.insert(current, prior);
        consumed.insert(prior);

        let current_children = self.structural_children(current);
        let previous_children = previous.structural_children(prior);
        let mut free = 0;
        for current_child in current_children {
            while previous_children
                .get(free)
                .is_some_and(|child| consumed.contains(child))
            {
                free += 1;
            }
            let candidate = previous_children[free..].iter().copied().find(|candidate| {
                !consumed.contains(candidate)
                    && same_fragment_context(
                        self.get(current_child).expect("a child fragment is live"),
                        previous
                            .get(*candidate)
                            .expect("a retained child fragment is live"),
                    )
            });
            if let Some(candidate) = candidate {
                self.match_retained_subtree(previous, current_child, candidate, mapping, consumed);
            }
        }
    }

    fn structural_children(&self, parent: FragmentId) -> Vec<FragmentId> {
        self.children.get(&parent).cloned().unwrap_or_default()
    }

    fn subtree_ids(&self, root: FragmentId) -> Vec<FragmentId> {
        let mut ids = self.descendants_of(root);
        ids.sort_by_key(|id| self.slots[id]);
        ids
    }

    fn rebuild_indices(&mut self) {
        self.slots.clear();
        self.by_box.clear();
        self.roots.clear();
        self.children.clear();
        for (slot, fragment) in self.fragments.iter().enumerate() {
            let id = fragment.id;
            assert_eq!(self.ids[slot], id);
            assert!(
                self.slots.insert(id, slot).is_none(),
                "a fragment id cannot occupy two slots"
            );
            if !fragment.is_column_container {
                self.by_box.entry(fragment.box_id).or_default().push(id);
            }
            match fragment.parent {
                Some(parent) => self.children.entry(parent).or_default().push(id),
                None => self.roots.push(id),
            }
        }
    }

    fn remap_box_identifiers(&mut self, box_ids: &IdMap<BoxId, BoxId>) {
        self.grid_geometry.renumber(box_ids);
        for fragment in &mut self.fragments {
            fragment.box_id = box_ids[&fragment.box_id];
        }
        self.by_box.clear();
        for (slot, id) in self.ids.iter().copied().enumerate() {
            let fragment = &self.fragments[slot];
            if !fragment.is_column_container {
                self.by_box.entry(fragment.box_id).or_default().push(id);
            }
        }
        let positions = std::mem::take(&mut self.static_positions);
        self.static_positions = positions
            .into_values()
            .map(|mut position| {
                position.box_id = box_ids[&position.box_id];
                (position.box_id, position)
            })
            .collect();
    }

    fn remap_fragment_identifiers(&mut self, mapping: &IdMap<FragmentId, FragmentId>) {
        for fragment in &mut self.fragments {
            fragment.id = mapping[&fragment.id];
            fragment.parent = fragment.parent.map(|id| mapping[&id]);
            fragment.containing_fragment = fragment.containing_fragment.map(|id| mapping[&id]);
        }
        self.ids = self.ids.iter().map(|id| mapping[id]).collect();
        self.slots = self
            .ids
            .iter()
            .copied()
            .enumerate()
            .map(|(slot, id)| (id, slot))
            .collect();
        self.roots = self.roots.iter().map(|id| mapping[id]).collect();
        self.children = std::mem::take(&mut self.children)
            .into_iter()
            .map(|(parent, children)| {
                (
                    mapping[&parent],
                    children.iter().map(|id| mapping[id]).collect(),
                )
            })
            .collect();
        for ids in self.by_box.values_mut() {
            for id in ids {
                *id = mapping[id];
            }
        }
        for position in self.static_positions.values_mut() {
            if let StaticPositionSource::Fragment(source) = position.source {
                position.source = StaticPositionSource::Fragment(mapping[&source]);
            }
        }
        self.next_id = self.ids.iter().map(|id| id.0).max().map_or(0, |id| {
            id.checked_add(1)
                .expect("a fragment tree exceeded u32::MAX fragments")
        });
    }

    #[cfg(any(debug_assertions, test))]
    fn assert_invariants(&self) {
        assert_eq!(self.fragments.len(), self.ids.len());
        assert_eq!(self.fragments.len(), self.slots.len());
        for (slot, id) in self.ids.iter().copied().enumerate() {
            assert_eq!(self.slots.get(&id), Some(&slot));
            assert_eq!(self.fragments[slot].id(), id);
        }
        for root in &self.roots {
            assert!(self.slots.contains_key(root));
            assert_eq!(self.get(*root).and_then(Fragment::parent), None);
        }
        for (parent, children) in &self.children {
            assert!(self.slots.contains_key(parent));
            assert!(!children.is_empty(), "an empty child list must be absent");
            for child in children {
                assert_eq!(
                    self.get(*child).and_then(Fragment::parent),
                    Some(*parent),
                    "the child index must not name a fragment it does not parent"
                );
            }
        }
        for id in self.ids.iter().copied() {
            let fragment = self.get(id).expect("a live fragment has storage");
            if let Some(parent) = fragment.parent() {
                assert!(self.slots.contains_key(&parent));
                assert!(
                    self.children
                        .get(&parent)
                        .is_some_and(|children| children.contains(&id)),
                    "the child index must carry every structural child"
                );
            } else {
                assert!(self.roots.contains(&id), "a parentless fragment is a root");
            }
            if let Some(containing) = fragment.containing_fragment() {
                assert!(self.slots.contains_key(&containing));
            }
            assert!(
                fragment.is_column_container
                    || self
                        .by_box
                        .get(&fragment.box_id())
                        .is_some_and(|ids| ids.contains(&id))
            );
            if let Some(fragmentainer) = fragment.fragmentainer() {
                let record = self
                    .fragmentainers
                    .get(&fragmentainer)
                    .expect("a fragmentainer link must name a live record");
                assert_eq!(fragment.fragmentation_context(), record.context());
                assert!(
                    self.fragmentation_contexts
                        .get(&record.context())
                        .is_some_and(|context| context.fragmentainers.contains(&fragmentainer))
                );
            }
        }
        for (id, context) in &self.fragmentation_contexts {
            assert_eq!(*id, context.id());
            if let Some(parent) = context.parent() {
                assert!(self.fragmentation_contexts.contains_key(&parent));
            }
            for (sequence, fragmentainer) in context.fragmentainers().iter().copied().enumerate() {
                let record = self
                    .fragmentainers
                    .get(&fragmentainer)
                    .expect("a context must own live fragmentainers");
                assert_eq!(record.context(), *id);
                assert_eq!(record.sequence(), sequence);
            }
        }
        for (id, fragmentainer) in &self.fragmentainers {
            assert_eq!(*id, fragmentainer.id());
            assert!(
                self.fragmentation_contexts
                    .contains_key(&fragmentainer.context())
            );
            assert_eq!(
                self.fragmentation_contexts[&fragmentainer.context()].flow(),
                fragmentainer.flow()
            );
        }
        for (box_id, ids) in &self.by_box {
            let mut seen = IdSet::default();
            for id in ids {
                assert!(seen.insert(*id));
                assert_eq!(self.get(*id).map(Fragment::box_id), Some(*box_id));
            }
        }
        for position in self.static_positions.values() {
            assert!(self.by_box.contains_key(&position.box_id));
            if let StaticPositionSource::Fragment(source) = position.source {
                assert!(self.slots.contains_key(&source));
            }
        }
    }
}

fn same_fragment_context(current: &Fragment, previous: &Fragment) -> bool {
    current.box_id == previous.box_id
        && current.is_column_container == previous.is_column_container
        && current.flow == previous.flow
        && current.fragmentation_context == previous.fragmentation_context
        && current.fragmentainer == previous.fragmentainer
}

fn union_logical_rects(one: LogicalRect, other: LogicalRect) -> LogicalRect {
    let inline_start = one.inline_start.min(other.inline_start);
    let block_start = one.block_start.min(other.block_start);
    let inline_end =
        (one.inline_start + one.inline_size).max(other.inline_start + other.inline_size);
    let block_end = (one.block_start + one.block_size).max(other.block_start + other.block_size);
    LogicalRect {
        inline_start,
        block_start,
        inline_size: inline_end - inline_start,
        block_size: block_end - block_start,
    }
}

#[derive(Clone, Debug)]
pub struct LayoutResult<Id> {
    boxes: CssBoxTree<Id>,
    fragments: FragmentTree,
}

#[derive(Clone, Debug)]
pub struct LayoutIdentityMap {
    box_ids: IdMap<BoxId, BoxId>,
}

impl LayoutIdentityMap {
    pub fn box_id(&self, id: BoxId) -> BoxId {
        self.box_ids[&id]
    }
}

impl<Id> LayoutResult<Id>
where
    Id: Copy + Eq + Hash,
{
    pub fn new(boxes: CssBoxTree<Id>, fragments: FragmentTree) -> Self {
        Self { boxes, fragments }
    }

    pub fn boxes(&self) -> &CssBoxTree<Id> {
        &self.boxes
    }

    pub fn take_box_tree(&mut self) -> CssBoxTree<Id> {
        std::mem::take(&mut self.boxes)
    }

    pub fn fragments(&self) -> &FragmentTree {
        &self.fragments
    }

    pub fn fragments_mut(&mut self) -> &mut FragmentTree {
        &mut self.fragments
    }

    pub fn replace_box_tree(&mut self, boxes: CssBoxTree<Id>) {
        self.boxes = boxes;
    }

    pub fn reconcile_identifiers(&mut self, previous: &Self) -> LayoutIdentityMap {
        let box_ids = self.boxes.reconcile_identifiers(&previous.boxes);
        self.fragments
            .reconcile_identifiers(&previous.fragments, &box_ids);
        LayoutIdentityMap { box_ids }
    }

    pub fn fragment_ids_for_node(&self, node: Id) -> Vec<FragmentId> {
        self.boxes
            .boxes_for_node(node)
            .iter()
            .flat_map(|box_id| self.fragments.fragment_ids_for_box(*box_id))
            .copied()
            .collect()
    }

    pub fn fragments_for_node(&self, node: Id) -> impl Iterator<Item = &Fragment> {
        self.boxes
            .boxes_for_node(node)
            .iter()
            .flat_map(|box_id| self.fragments.fragments_for_box(*box_id))
    }

    pub fn get(&self, node: Id) -> Option<&Fragment> {
        self.fragments_for_node(node).next()
    }

    pub fn principal_fragment(&self, node: Id) -> Option<&Fragment> {
        self.boxes
            .principal_box(node)
            .and_then(|principal| self.fragments.fragments_for_box(principal).next())
            .or_else(|| self.get(node))
    }

    pub fn len(&self) -> usize {
        self.fragments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fragments.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BoxOrigin, ContainingBlock, CssBox, Direction, DisplayRole, PositioningScheme, WritingMode,
    };

    fn push_block_box(
        boxes: &mut CssBoxTree<u8>,
        node: u8,
        parent: Option<BoxId>,
        containing_block: ContainingBlock,
    ) -> BoxId {
        boxes.push(
            CssBox::new(
                BoxOrigin::Element(node),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                containing_block,
            ),
            parent,
            true,
        )
    }

    #[test]
    fn one_box_owns_many_tree_fragments() {
        let mut boxes = CssBoxTree::default();
        let box_id = boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::INLINE_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let mut fragments = FragmentTree::default();
        let first = fragments.push(
            Fragment::from_horizontal_physical(
                box_id,
                PhysicalRect {
                    width: 20.0,
                    height: 10.0,
                    ..PhysicalRect::default()
                },
            ),
            None,
            None,
        );
        let second = fragments.push(
            Fragment::from_horizontal_physical(
                box_id,
                PhysicalRect {
                    x: 20.0,
                    width: 30.0,
                    height: 10.0,
                    ..PhysicalRect::default()
                },
            ),
            None,
            None,
        );
        let layout = LayoutResult::new(boxes, fragments);

        assert_eq!(layout.fragment_ids_for_node(1), vec![first, second]);
        assert_eq!(layout.fragments_for_node(1).count(), 2);
        assert_eq!(layout.get(1).map(Fragment::id), Some(first));
    }

    #[test]
    fn fragment_tree_records_parent_and_containing_fragment() {
        let mut boxes = CssBoxTree::default();
        let parent_box = boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let child_box = boxes.push(
            CssBox::new(
                BoxOrigin::Element(2u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Box(parent_box),
            ),
            Some(parent_box),
            true,
        );
        let mut fragments = FragmentTree::default();
        let parent = fragments.push(
            Fragment::from_horizontal_physical(parent_box, PhysicalRect::default()),
            None,
            None,
        );
        let child = fragments.push(
            Fragment::from_horizontal_physical(child_box, PhysicalRect::default()),
            Some(parent),
            Some(parent),
        );

        assert_eq!(
            fragments.get(child).and_then(Fragment::parent),
            Some(parent)
        );
        assert_eq!(
            fragments.get(child).and_then(Fragment::containing_fragment),
            Some(parent)
        );
        assert_eq!(fragments.roots(), &[parent]);
    }

    #[test]
    fn retained_relayout_keeps_fragment_ids_after_an_inserted_sibling() {
        let mut previous_boxes = CssBoxTree::default();
        let previous_root = previous_boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let previous_child = previous_boxes.push(
            CssBox::new(
                BoxOrigin::Element(2u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            Some(previous_root),
            true,
        );
        let mut previous = FragmentTree::default();
        let previous_root_fragment = previous.push(
            Fragment::from_horizontal_physical(previous_root, PhysicalRect::default()),
            None,
            None,
        );
        let previous_child_fragment = previous.push(
            Fragment::from_horizontal_physical(previous_child, PhysicalRect::default()),
            Some(previous_root_fragment),
            Some(previous_root_fragment),
        );

        let mut next_boxes = CssBoxTree::default();
        let inserted_box = next_boxes.push(
            CssBox::new(
                BoxOrigin::Element(3u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let next_root = next_boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let next_child = next_boxes.push(
            CssBox::new(
                BoxOrigin::Element(2u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            Some(next_root),
            true,
        );
        let box_ids = next_boxes.reconcile_identifiers(&previous_boxes);

        let mut next = FragmentTree::default();
        let inserted_fragment = next.push(
            Fragment::from_horizontal_physical(inserted_box, PhysicalRect::default()),
            None,
            None,
        );
        let next_root_fragment = next.push(
            Fragment::from_horizontal_physical(next_root, PhysicalRect::default()),
            None,
            None,
        );
        let next_child_fragment = next.push(
            Fragment::from_horizontal_physical(next_child, PhysicalRect::default()),
            Some(next_root_fragment),
            Some(next_root_fragment),
        );

        next.reconcile_identifiers(&previous, &box_ids);

        let inserted = next
            .fragment_ids_for_box(box_ids[&inserted_box])
            .first()
            .copied()
            .expect("inserted fragment");
        assert_ne!(inserted, previous_root_fragment);
        assert_ne!(inserted, previous_child_fragment);
        assert_eq!(
            next.fragment_ids_for_box(previous_root),
            &[previous_root_fragment],
        );
        assert_eq!(
            next.fragment_ids_for_box(previous_child),
            &[previous_child_fragment],
        );
        assert_eq!(
            next.get(previous_child_fragment).and_then(Fragment::parent),
            Some(previous_root_fragment),
        );
        assert_eq!(next.roots(), &[inserted, previous_root_fragment]);
        assert_eq!(
            inserted_fragment.index(),
            0,
            "the test starts dense before reconciliation"
        );
        assert_eq!(
            next_child_fragment.index(),
            2,
            "the test starts dense before reconciliation"
        );
    }

    #[test]
    fn replacing_a_subtree_preserves_outside_identity_and_rebuilds_indices() {
        let mut boxes = CssBoxTree::default();
        let outer_box = push_block_box(&mut boxes, 1, None, ContainingBlock::Initial);
        let root_box = push_block_box(
            &mut boxes,
            2,
            Some(outer_box),
            ContainingBlock::Box(outer_box),
        );
        let child_box = push_block_box(
            &mut boxes,
            3,
            Some(root_box),
            ContainingBlock::Box(root_box),
        );
        let sibling_box = push_block_box(
            &mut boxes,
            4,
            Some(outer_box),
            ContainingBlock::Box(outer_box),
        );

        let mut tree = FragmentTree::default();
        let outer = tree.push(
            Fragment::from_horizontal_physical(
                outer_box,
                PhysicalRect {
                    width: 100.0,
                    height: 20.0,
                    ..PhysicalRect::default()
                },
            ),
            None,
            None,
        );
        let root = tree.push(
            Fragment::from_horizontal_physical(
                root_box,
                PhysicalRect {
                    width: 100.0,
                    height: 30.0,
                    ..PhysicalRect::default()
                },
            ),
            Some(outer),
            Some(outer),
        );
        let old_child = tree.push(
            Fragment::from_horizontal_physical(
                child_box,
                PhysicalRect {
                    width: 100.0,
                    height: 40.0,
                    ..PhysicalRect::default()
                },
            ),
            Some(root),
            Some(root),
        );
        let sibling = tree.push(
            Fragment::from_horizontal_physical(
                sibling_box,
                PhysicalRect {
                    y: 30.0,
                    width: 100.0,
                    height: 10.0,
                    ..PhysicalRect::default()
                },
            ),
            Some(outer),
            Some(outer),
        );
        tree.set_overflow(
            old_child,
            LogicalRect {
                inline_start: 0.0,
                block_start: 0.0,
                inline_size: 100.0,
                block_size: 200.0,
            },
        );
        tree.record_static_position(StaticPosition {
            box_id: child_box,
            source: StaticPositionSource::Fragment(old_child),
            containing_block: ContainingBlock::Box(root_box),
            logical_rect: LogicalRect::default(),
            containing_block_area: None,
        });
        tree.flush_overflow();
        assert_eq!(
            tree.get(outer).map(|fragment| fragment.overflow.block_size),
            Some(200.0)
        );

        let mut replacement = FragmentTree::default();
        let replacement_root = replacement.push(
            Fragment::from_horizontal_physical(
                root_box,
                PhysicalRect {
                    x: 5.0,
                    y: 7.0,
                    width: 90.0,
                    height: 30.0,
                },
            ),
            None,
            None,
        );
        let replacement_child = replacement.push(
            Fragment::from_horizontal_physical(
                child_box,
                PhysicalRect {
                    x: 5.0,
                    y: 7.0,
                    width: 90.0,
                    height: 40.0,
                },
            ),
            Some(replacement_root),
            Some(replacement_root),
        );
        replacement.record_static_position(StaticPosition {
            box_id: child_box,
            source: StaticPositionSource::Fragment(replacement_child),
            containing_block: ContainingBlock::Box(root_box),
            logical_rect: LogicalRect {
                inline_start: 4.0,
                block_start: 6.0,
                inline_size: 0.0,
                block_size: 0.0,
            },
            containing_block_area: None,
        });

        assert_eq!(
            tree.replace_subtree(root, &replacement, replacement_root),
            Some(root)
        );
        let new_child = tree.fragment_ids_for_box(child_box)[0];

        assert_ne!(new_child, old_child);
        assert!(tree.get(old_child).is_none());
        assert_eq!(tree.len(), 4);
        assert_eq!(tree.roots(), &[outer]);
        assert_eq!(tree.ids, vec![outer, root, new_child, sibling]);
        assert_eq!(tree.fragment_ids_for_box(root_box), &[root]);
        assert_eq!(tree.fragment_ids_for_box(child_box), &[new_child]);
        assert_eq!(tree.fragment_ids_for_box(sibling_box), &[sibling]);
        assert_eq!(tree.get(root).and_then(Fragment::parent), Some(outer));
        assert_eq!(
            tree.get(root).and_then(Fragment::containing_fragment),
            Some(outer)
        );
        assert_eq!(tree.get(new_child).and_then(Fragment::parent), Some(root));
        assert_eq!(
            tree.get(root).map(Fragment::physical_rect),
            Some(PhysicalRect {
                x: 5.0,
                y: 7.0,
                width: 90.0,
                height: 30.0,
            })
        );
        tree.flush_overflow();
        assert_eq!(
            tree.get(outer).map(|fragment| fragment.overflow.block_size),
            Some(47.0)
        );
        assert_eq!(
            tree.static_position_for_box(child_box),
            Some(&StaticPosition {
                box_id: child_box,
                source: StaticPositionSource::Fragment(new_child),
                containing_block: ContainingBlock::Box(root_box),
                logical_rect: LogicalRect {
                    inline_start: 4.0,
                    block_start: 6.0,
                    inline_size: 0.0,
                    block_size: 0.0,
                },
                containing_block_area: None,
            })
        );
    }

    #[test]
    fn replacing_a_subtree_rejects_a_cross_root_static_position_source() {
        let mut boxes = CssBoxTree::default();
        let root_box = push_block_box(&mut boxes, 1, None, ContainingBlock::Initial);
        let child_box = push_block_box(
            &mut boxes,
            2,
            Some(root_box),
            ContainingBlock::Box(root_box),
        );
        let external_box = push_block_box(&mut boxes, 3, None, ContainingBlock::Initial);

        let mut tree = FragmentTree::default();
        let root = tree.push(
            Fragment::from_horizontal_physical(
                root_box,
                PhysicalRect {
                    width: 20.0,
                    height: 10.0,
                    ..PhysicalRect::default()
                },
            ),
            None,
            None,
        );

        let mut replacement = FragmentTree::default();
        let replacement_root = replacement.push(
            Fragment::from_horizontal_physical(root_box, PhysicalRect::default()),
            None,
            None,
        );
        replacement.push(
            Fragment::from_horizontal_physical(child_box, PhysicalRect::default()),
            Some(replacement_root),
            Some(replacement_root),
        );
        let external = replacement.push(
            Fragment::from_horizontal_physical(external_box, PhysicalRect::default()),
            None,
            None,
        );
        replacement.record_static_position(StaticPosition {
            box_id: child_box,
            source: StaticPositionSource::Fragment(external),
            containing_block: ContainingBlock::Box(root_box),
            logical_rect: LogicalRect::default(),
            containing_block_area: None,
        });

        assert_eq!(
            tree.replace_subtree(root, &replacement, replacement_root),
            None
        );
        assert_eq!(tree.len(), 1);
        assert_eq!(
            tree.get(root).map(Fragment::physical_rect),
            Some(PhysicalRect {
                width: 20.0,
                height: 10.0,
                ..PhysicalRect::default()
            })
        );
    }

    #[test]
    fn replacing_a_subtree_rejects_an_outgoing_static_position_dependency() {
        let mut boxes = CssBoxTree::default();
        let root_box = push_block_box(&mut boxes, 1, None, ContainingBlock::Initial);
        let external_box = push_block_box(&mut boxes, 2, None, ContainingBlock::Initial);

        let mut tree = FragmentTree::default();
        let root = tree.push(
            Fragment::from_horizontal_physical(root_box, PhysicalRect::default()),
            None,
            None,
        );
        let external = tree.push(
            Fragment::from_horizontal_physical(external_box, PhysicalRect::default()),
            None,
            None,
        );

        let mut replacement = FragmentTree::default();
        let replacement_root = replacement.push(
            Fragment::from_horizontal_physical(root_box, PhysicalRect::default()),
            None,
            None,
        );
        replacement.record_static_position(StaticPosition {
            box_id: external_box,
            source: StaticPositionSource::Fragment(replacement_root),
            containing_block: ContainingBlock::Initial,
            logical_rect: LogicalRect::default(),
            containing_block_area: None,
        });

        assert_eq!(
            tree.replace_subtree(root, &replacement, replacement_root),
            None
        );
        assert_eq!(tree.roots(), &[root, external]);
        assert_eq!(tree.len(), 2);
    }

    #[test]
    fn translating_a_subtree_keeps_identities_and_moves_descendants() {
        let mut boxes = CssBoxTree::default();
        let parent_box = boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Relative,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let child_box = boxes.push(
            CssBox::new(
                BoxOrigin::Element(2u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Box(parent_box),
            ),
            Some(parent_box),
            true,
        );
        let mut fragments = FragmentTree::default();
        let parent = fragments.push(
            Fragment::from_horizontal_physical(
                parent_box,
                PhysicalRect {
                    x: 10.0,
                    y: 20.0,
                    width: 30.0,
                    height: 40.0,
                },
            ),
            None,
            None,
        );
        let child = fragments.push(
            Fragment::from_horizontal_physical(
                child_box,
                PhysicalRect {
                    x: 15.0,
                    y: 25.0,
                    width: 10.0,
                    height: 12.0,
                },
            ),
            Some(parent),
            Some(parent),
        );

        fragments.translate_subtree(parent, PhysicalOffset { x: 7.0, y: -4.0 });

        assert_eq!(fragments.fragment_ids_for_box(parent_box), &[parent]);
        assert_eq!(fragments.fragment_ids_for_box(child_box), &[child]);
        assert_eq!(
            fragments.get(parent).map(Fragment::physical_rect),
            Some(PhysicalRect {
                x: 17.0,
                y: 16.0,
                width: 30.0,
                height: 40.0,
            })
        );
        assert_eq!(
            fragments.get(child).map(Fragment::physical_rect),
            Some(PhysicalRect {
                x: 22.0,
                y: 21.0,
                width: 10.0,
                height: 12.0,
            })
        );
    }

    #[test]
    fn static_position_keeps_its_source_separate_from_its_containing_block() {
        let mut boxes = CssBoxTree::default();
        let source_box = boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let containing_box = boxes.push(
            CssBox::new(
                BoxOrigin::Element(2u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Relative,
                false,
                None,
                ContainingBlock::Box(source_box),
            ),
            Some(source_box),
            true,
        );
        let positioned_box = boxes.push(
            CssBox::new(
                BoxOrigin::Element(3u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Absolute,
                false,
                None,
                ContainingBlock::Box(containing_box),
            ),
            Some(source_box),
            true,
        );
        let mut fragments = FragmentTree::default();
        let source_fragment = fragments.push(
            Fragment::from_horizontal_physical(source_box, PhysicalRect::default()),
            None,
            None,
        );
        fragments.record_static_position(StaticPosition {
            box_id: positioned_box,
            source: StaticPositionSource::Fragment(source_fragment),
            containing_block: ContainingBlock::Box(containing_box),
            logical_rect: LogicalRect {
                inline_start: 12.0,
                block_start: 8.0,
                inline_size: 0.0,
                block_size: 0.0,
            },
            containing_block_area: None,
        });

        assert_eq!(
            fragments.static_position_for_box(positioned_box),
            Some(&StaticPosition {
                box_id: positioned_box,
                source: StaticPositionSource::Fragment(source_fragment),
                containing_block: ContainingBlock::Box(containing_box),
                logical_rect: LogicalRect {
                    inline_start: 12.0,
                    block_start: 8.0,
                    inline_size: 0.0,
                    block_size: 0.0,
                },
                containing_block_area: None,
            })
        );
    }

    #[test]
    fn logical_fragment_geometry_derives_physical_geometry_at_the_edge() {
        let mut boxes = CssBoxTree::default();
        let flow = FlowAxes::new(crate::WritingMode::VerticalRl, crate::Direction::Ltr);
        let box_id = boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::BLOCK_FLOW,
                flow,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let logical = LogicalRect {
            inline_start: 20.0,
            block_start: 30.0,
            inline_size: 40.0,
            block_size: 70.0,
        };
        let fragment = Fragment::from_logical(
            box_id,
            logical,
            PhysicalSize {
                width: 300.0,
                height: 200.0,
            },
            flow,
        );

        assert_eq!(fragment.logical_rect, logical);
        assert_eq!(fragment.flow(), flow);
        assert_eq!(
            fragment.physical_rect(),
            PhysicalRect {
                x: 200.0,
                y: 20.0,
                width: 70.0,
                height: 40.0,
            }
        );
    }

    #[test]
    fn resize_leaf_keeps_its_origin_and_updates_both_geometry_views() {
        let mut boxes = CssBoxTree::default();
        let box_id = boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Absolute,
                true,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let mut fragments = FragmentTree::default();
        let leaf = fragments.push(
            Fragment::from_horizontal_physical(
                box_id,
                PhysicalRect {
                    x: 10.0,
                    y: 20.0,
                    width: 30.0,
                    height: 40.0,
                },
            ),
            None,
            None,
        );

        assert!(fragments.resize_leaf(
            leaf,
            PhysicalSize {
                width: 80.0,
                height: 25.0,
            },
        ));
        let fragment = fragments.get(leaf).expect("resized leaf");
        assert_eq!(
            fragment.physical_rect(),
            PhysicalRect {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 25.0,
            }
        );
        assert_eq!(fragment.logical_rect.inline_size, 80.0);
        assert_eq!(fragment.logical_rect.block_size, 25.0);
    }

    #[test]
    fn baselines_accept_negative_offsets_and_reject_non_finite_ones() {
        assert!(Baselines::new(Some(-15.0), Some(-15.0)).is_some());
        assert!(Baselines::new(Some(-15.0), Some(20.0)).is_some());
        assert!(Baselines::new(Some(f32::NAN), None).is_none());
        assert!(Baselines::new(None, Some(f32::INFINITY)).is_none());
    }

    #[test]
    fn fragment_baselines_are_logical_outputs_not_physical_coordinates() {
        let mut boxes = CssBoxTree::default();
        let box_id = boxes.push(
            CssBox::new(
                BoxOrigin::Element(1u8),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            None,
            true,
        );
        let baselines = Baselines::new(Some(6.0), Some(18.0)).expect("valid baselines");
        let fragment = Fragment::from_horizontal_physical(
            box_id,
            PhysicalRect {
                x: 40.0,
                y: 90.0,
                width: 120.0,
                height: 30.0,
            },
        )
        .with_baselines(baselines);

        assert_eq!(fragment.baselines, baselines);
        assert_eq!(fragment.physical_rect().y, 90.0);
        assert_ne!(fragment.baselines.first, Some(fragment.physical_rect().y));
        assert_ne!(
            fragment.baselines.last,
            Some(fragment.physical_rect().height)
        );
    }

    fn nested_tree() -> (FragmentTree, [FragmentId; 5]) {
        let mut boxes = CssBoxTree::default();
        let root_box = push_block_box(&mut boxes, 1, None, ContainingBlock::Initial);
        let mut fragments = FragmentTree::default();
        let push = |fragments: &mut FragmentTree, rect: PhysicalRect, parent| {
            fragments.push(
                Fragment::from_horizontal_physical(root_box, rect),
                parent,
                None,
            )
        };
        let root = push(
            &mut fragments,
            PhysicalRect { x: 0.0, y: 0.0, width: 200.0, height: 200.0 },
            None,
        );
        let branch = push(
            &mut fragments,
            PhysicalRect { x: 10.0, y: 10.0, width: 50.0, height: 50.0 },
            Some(root),
        );
        let leaf = push(
            &mut fragments,
            PhysicalRect { x: 20.0, y: 20.0, width: 10.0, height: 10.0 },
            Some(branch),
        );
        let deep = push(
            &mut fragments,
            PhysicalRect { x: 22.0, y: 22.0, width: 4.0, height: 4.0 },
            Some(leaf),
        );
        let sibling = push(
            &mut fragments,
            PhysicalRect { x: 100.0, y: 100.0, width: 30.0, height: 30.0 },
            Some(root),
        );
        fragments.recompute_overflow();
        (fragments, [root, branch, leaf, deep, sibling])
    }

    fn origins(fragments: &FragmentTree, ids: &[FragmentId]) -> Vec<(f32, f32)> {
        ids.iter()
            .map(|id| {
                let rect = fragments.get(*id).expect("a live fragment").physical_rect();
                (rect.x, rect.y)
            })
            .collect()
    }

    #[test]
    fn translate_subtree_moves_the_subtree_and_nothing_else() {
        let (mut fragments, [root, branch, leaf, deep, sibling]) = nested_tree();

        fragments.translate_subtree(branch, PhysicalOffset { x: 5.0, y: 7.0 });
        fragments.flush_overflow();

        assert_eq!(
            origins(&fragments, &[root, branch, leaf, deep, sibling]),
            vec![
                (0.0, 0.0),
                (15.0, 17.0),
                (25.0, 27.0),
                (27.0, 29.0),
                (100.0, 100.0),
            ]
        );
        fragments.translate_subtree(leaf, PhysicalOffset { x: 1.0, y: 0.0 });
        fragments.flush_overflow();
        assert_eq!(
            origins(&fragments, &[branch, leaf, deep]),
            vec![(15.0, 17.0), (26.0, 27.0), (28.0, 29.0)]
        );
    }

    #[test]
    fn translate_subtree_propagates_overflow_to_ancestors() {
        let (mut fragments, [root, branch, ..]) = nested_tree();

        fragments.translate_subtree(branch, PhysicalOffset { x: 0.0, y: 400.0 });
        assert!(
            fragments.overflow_is_stale(),
            "the rebuild is deferred, not skipped"
        );
        fragments.flush_overflow();
        assert!(!fragments.overflow_is_stale());

        let root_overflow = fragments.get(root).expect("a live root").overflow;
        assert!(root_overflow.block_size >= 460.0, "{root_overflow:?}");
    }

    #[test]
    fn overflow_crosses_writing_modes() {
        let size = PhysicalSize { width: 100.0, height: 100.0 };
        let vertical = FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr);
        let across = |inline_start, block_start, inline_size, block_size| LogicalRect {
            inline_start,
            block_start,
            inline_size,
            block_size,
        };
        let mut boxes = CssBoxTree::default();
        let box_ids =
            [1, 2, 3].map(|id| push_block_box(&mut boxes, id, None, ContainingBlock::Initial));
        let mut tree = FragmentTree::default();
        let page = tree.push(
            Fragment::from_horizontal_physical(
                box_ids[0],
                PhysicalRect { x: 0.0, y: 0.0, width: 100.0, height: 100.0 },
            ),
            None,
            None,
        );
        let turned = tree.push(
            Fragment::from_logical(box_ids[1], across(10.0, 20.0, 30.0, 40.0), size, vertical),
            Some(page),
            Some(page),
        );
        let line = tree.push(
            Fragment::from_logical(box_ids[2], across(0.0, 0.0, 200.0, 5.0), size, vertical),
            Some(turned),
            Some(turned),
        );
        tree.translate_subtree(line, PhysicalOffset { x: -20.0, y: 10.0 });
        tree.flush_overflow();

        assert_eq!(
            tree.get(turned).unwrap().physical_rect(),
            PhysicalRect { x: 40.0, y: 10.0, width: 40.0, height: 30.0 }
        );
        assert_eq!(tree.get(turned).unwrap().overflow, across(10.0, 20.0, 200.0, 40.0));
        assert_eq!(tree.get(page).unwrap().overflow, across(0.0, 0.0, 100.0, 210.0));
    }

    #[test]
    fn deferred_overflow_equals_the_per_mutation_recompute() {
        let (mut deferred, ids) = nested_tree();
        let (mut eager, eager_ids) = nested_tree();
        let [_root, branch, leaf, deep, sibling] = ids;
        let [_e_root, e_branch, e_leaf, e_deep, e_sibling] = eager_ids;

        let steps: [(FragmentId, FragmentId); 4] = [
            (branch, e_branch),
            (leaf, e_leaf),
            (deep, e_deep),
            (sibling, e_sibling),
        ];
        for (index, (target, eager_target)) in steps.into_iter().enumerate() {
            let offset = PhysicalOffset {
                x: index as f32 * 3.0 + 1.0,
                y: index as f32 * -2.0 - 1.0,
            };
            deferred.translate_subtree(target, offset);
            eager.translate_subtree(eager_target, offset);
            eager.recompute_overflow();
        }
        deferred.resize_leaf(deep, PhysicalSize { width: 1.0, height: 1.0 });
        eager.resize_leaf(e_deep, PhysicalSize { width: 1.0, height: 1.0 });
        eager.recompute_overflow();
        let wide = LogicalRect {
            inline_start: 0.0,
            block_start: 0.0,
            inline_size: 400.0,
            block_size: 400.0,
        };
        deferred.set_overflow(sibling, wide);
        eager.set_overflow(e_sibling, wide);
        eager.recompute_overflow();

        deferred.flush_overflow();
        assert!(!deferred.overflow_is_stale());
        for (deferred_id, eager_id) in ids.into_iter().zip(eager_ids) {
            assert_eq!(
                deferred.get(deferred_id).expect("live").overflow,
                eager.get(eager_id).expect("live").overflow,
                "overflow disagreed for {deferred_id:?}"
            );
            assert_eq!(
                deferred.get(deferred_id).expect("live").physical_rect(),
                eager.get(eager_id).expect("live").physical_rect()
            );
        }
    }

    #[test]
    fn resize_leaf_accepts_only_a_childless_fragment() {
        let (mut fragments, [root, branch, leaf, deep, _sibling]) = nested_tree();
        let size = PhysicalSize { width: 9.0, height: 9.0 };

        assert!(!fragments.resize_leaf(root, size));
        assert!(!fragments.resize_leaf(branch, size));
        assert!(!fragments.resize_leaf(leaf, size));
        assert!(fragments.resize_leaf(deep, size));

        let rect = fragments.get(deep).expect("a live leaf").physical_rect();
        assert_eq!((rect.width, rect.height), (9.0, 9.0));
        assert_eq!((rect.x, rect.y), (22.0, 22.0));
    }

    #[test]
    fn reconcile_parent_moves_the_fragment_between_child_lists() {
        let (mut fragments, [root, branch, leaf, deep, sibling]) = nested_tree();
        let size = PhysicalSize { width: 2.0, height: 2.0 };

        fragments.reconcile_parent(deep, Some(sibling));

        assert!(fragments.resize_leaf(leaf, size), "leaf lost its only child");
        assert!(!fragments.resize_leaf(sibling, size), "sibling gained one");
        assert_eq!(fragments.structural_children(sibling), vec![deep]);
        assert!(fragments.structural_children(leaf).is_empty());
        assert_eq!(fragments.structural_children(root), vec![branch, sibling]);

        fragments.reconcile_parent(branch, None);
        assert_eq!(fragments.roots, vec![root, branch]);
        fragments.flush_overflow();
    }
}
