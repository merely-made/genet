use super::*;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ChildSpliceRefusal {
    Parent,
    Index,
    /// A sibling is inline or anonymous, so the new child could be wrapped with it.
    InlineSibling,
    /// The parent's first in-flow block changes how it formats its content.
    FirstInFlowBlock,
    NotOneBlock,
    AncestorContext,
    NodeHasBoxes,
}

impl<Id> CssBoxTree<Id>
where
    Id: Copy + Eq + Hash,
{
    pub fn remove_subtree(&mut self, root: BoxId) -> bool {
        if !self.contains_box(root) {
            return false;
        }
        match self[root].parent {
            Some(parent) => self[parent].children.retain(|child| *child != root),
            None => self.roots.retain(|id| *id != root),
        }
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            pending.extend_from_slice(&self[id].children);
            if let Some(node) = self[id].origin.node() {
                if let Some(ids) = self.boxes_by_node.get_mut(&node) {
                    ids.retain(|other| *other != id);
                    if ids.is_empty() {
                        self.boxes_by_node.remove(&node);
                    }
                }
                if self.principal_boxes.get(&node) == Some(&id) {
                    self.principal_boxes.remove(&node);
                }
            }
            self.remove_slot(id);
        }
        if self.highest_id.is_some_and(|id| !self.contains_box(id)) {
            self.highest_id = self.ids.iter().copied().max();
        }
        #[cfg(any(debug_assertions, test))]
        self.assert_invariants();
        true
    }

    fn remove_slot(&mut self, id: BoxId) {
        let slot = self.slots.remove(&id).expect("removing a live CSS box");
        self.slot_writes = self.slot_writes.saturating_add(1);
        self.ids.swap_remove(slot);
        self.boxes.swap_remove(slot);
        self.order.swap_remove(slot);
        if let Some(&moved) = self.ids.get(slot) {
            *self.slots.get_mut(&moved).expect("moved box is indexed") = slot;
            self.slot_writes = self.slot_writes.saturating_add(1);
        }
    }

    pub fn insert_generated_child(
        &mut self,
        parent: BoxId,
        index: usize,
        input: BoxTreeInput<Id>,
    ) -> Result<BoxId, ChildSpliceRefusal> {
        let Some(parent_box) = self.contains_box(parent).then(|| &self[parent]) else {
            return Err(ChildSpliceRefusal::Parent);
        };
        if !parent_box.holds_plain_children() {
            return Err(ChildSpliceRefusal::Parent);
        }
        let items = parent_box.children_are_items();
        let formats_blocks = parent_box.formatting_context == Some(FormattingContextKind::Block);
        if index > parent_box.children.len() {
            return Err(ChildSpliceRefusal::Index);
        }
        if !parent_box
            .children
            .iter()
            .all(|child| self[*child].is_plain_child())
        {
            return Err(ChildSpliceRefusal::InlineSibling);
        }
        self.check_ancestor_context(parent)?;
        let mut protos = normalize_input(input, items, FloatContextProvenance::Block);
        let proto = match protos.pop() {
            Some(proto)
                if protos.is_empty()
                    && matches!(proto.origin, BoxOrigin::Element(_))
                    && (is_out_of_flow(proto.positioning)
                        || proto.is_in_flow_block() && proto.display.internal_table.is_none()) =>
            {
                proto
            },
            _ => return Err(ChildSpliceRefusal::NotOneBlock),
        };
        if proto.is_in_flow_block() && !items && !formats_blocks {
            return Err(ChildSpliceRefusal::FirstInFlowBlock);
        }
        if self.proto_has_boxes(&proto) {
            return Err(ChildSpliceRefusal::NodeHasBoxes);
        }
        let containing_blocks = self.containing_blocks_for_children(parent);
        let mut next = Some(self.next_fresh_id());
        let predecessor = match index.checked_sub(1) {
            Some(previous) => self.last_slot_under(self[parent].children[previous]),
            None => self.slots[&parent],
        };
        let appended = self.boxes.len();
        let id = materialize(self, proto, Some(parent), containing_blocks, &mut next);
        let children = &mut self[parent].children;
        let last = children.pop();
        debug_assert_eq!(last, Some(id));
        children.insert(index, id);
        self.order.move_suffix_after(appended, predecessor);
        #[cfg(any(debug_assertions, test))]
        self.assert_invariants();
        Ok(id)
    }

    /// Whether `parent` keeps the boxes it has when `leaving`, some of its children, go.
    pub fn outlives_children(&self, parent: BoxId, leaving: &IdSet<BoxId>) -> bool {
        let parent_box = &self[parent];
        let in_flow = |id: &&BoxId| {
            let child = &self[**id];
            child.positioning.is_in_flow() && child.float == FloatSide::None
        };
        let mut children = parent_box.children.iter();
        parent_box.holds_plain_children()
            && children.clone().all(|child| self[*child].is_plain_child())
            && (parent_box.children_are_items()
                || !children
                    .clone()
                    .filter(in_flow)
                    .any(|id| leaving.contains(id))
                || children.any(|id| in_flow(&id) && !leaving.contains(id)))
    }

    fn check_ancestor_context(&self, parent: BoxId) -> Result<(), ChildSpliceRefusal> {
        let mut current = parent;
        loop {
            let css_box = &self[current];
            if css_box.display.outside == Some(DisplayOutside::Inline)
                && css_box.positioning.is_in_flow()
                && css_box.float == FloatSide::None
            {
                return Err(ChildSpliceRefusal::AncestorContext);
            }
            let Some(up) = css_box.parent else {
                return Ok(());
            };
            let up_box = &self[up];
            if parent_accepts_table_parts(up_box.display)
                || up_box.display.internal_table.is_some()
                || up_box
                    .children
                    .iter()
                    .any(|child| self[*child].display.internal_table.is_some())
            {
                return Err(ChildSpliceRefusal::AncestorContext);
            }
            current = up;
        }
    }

    fn last_slot_under(&self, root: BoxId) -> usize {
        let mut last = root;
        while let Some(child) = self[last].children.last() {
            last = *child;
        }
        self.slots[&last]
    }

    fn proto_has_boxes(&self, proto: &ProtoBox<Id>) -> bool {
        proto
            .origin
            .node()
            .is_some_and(|node| self.boxes_by_node.contains_key(&node))
            || proto
                .children
                .iter()
                .any(|child| self.proto_has_boxes(child))
    }

    fn containing_blocks_for_children(&self, parent: BoxId) -> ContainingBlockState {
        let mut state = ContainingBlockState::INITIAL;
        let mut current = Some(parent);
        while let Some(id) = current {
            let css_box = &self[id];
            let non_atomic_inline = css_box.display.outside == Some(DisplayOutside::Inline)
                && css_box.display.inside == Some(DisplayInside::Flow)
                && css_box.display.internal_table.is_none()
                && !css_box.replaced;
            if state.normal_flow.is_none() && !non_atomic_inline {
                state.normal_flow = Some(id);
            }
            let establishment = css_box.containing_block_establishment;
            if state.absolute.is_none() && establishment.absolute {
                state.absolute = Some(id);
            }
            if state.fixed.is_none() && establishment.fixed {
                state.fixed = Some(id);
            }
            if is_out_of_flow(css_box.positioning)
                && css_box.containing_block == ContainingBlock::Initial
            {
                break;
            }
            current = css_box.parent;
        }
        state
    }
}

impl<Id> CssBox<Id> {
    fn holds_plain_children(&self) -> bool {
        self.display.generation == BoxGeneration::Normal
            && self.display.outside == Some(DisplayOutside::Block)
            && matches!(
                self.display.inside,
                Some(
                    DisplayInside::Flow
                        | DisplayInside::FlowRoot
                        | DisplayInside::Flex
                        | DisplayInside::Grid
                )
            )
            && self.display.internal_table.is_none()
            && !self.display.list_item
            && !self.replaced
    }

    fn children_are_items(&self) -> bool {
        matches!(
            self.display.inside,
            Some(DisplayInside::Flex | DisplayInside::Grid)
        )
    }

    /// A child that no wrapper box holds and that needs none.
    fn is_plain_child(&self) -> bool {
        is_out_of_flow(self.positioning)
            || matches!(
                self.origin,
                BoxOrigin::Element(_) | BoxOrigin::Pseudo { .. }
            ) && self.display.internal_table.is_none()
                && (self.float != FloatSide::None
                    || self.display.outside == Some(DisplayOutside::Block))
    }
}

fn is_out_of_flow(positioning: PositioningScheme) -> bool {
    matches!(
        positioning,
        PositioningScheme::Absolute | PositioningScheme::Fixed
    )
}

#[cfg(test)]
mod tests;
