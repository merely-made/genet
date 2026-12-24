use super::scroll_batch::ScrollBatch;
use super::*;

pub(in crate::layout) struct AdmittedRoots {
    pub(in crate::layout) inserted: Vec<BoxId>,
    pub(in crate::layout) removed: Vec<FragmentId>,
}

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

pub(in crate::layout) fn definite_px_size(style: &ComputedValues) -> bool {
    [style.width, style.height]
        .iter()
        .all(|size| matches!(size, CssSize::Value(value) if !value.has_percentage()))
}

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
