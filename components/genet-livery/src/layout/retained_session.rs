// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;
use layout_dom_api::DomMutation;

/// Work performed by one borrowed relayout attempt, including work before a refusal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BorrowedLayoutWork {
    pub route: BorrowedLayoutRoute,
    /// The text edit formatted against the identical retained box tree.
    pub reused_text_boxes: bool,
    /// All selected text sources kept their membership and DOM order.
    pub reused_text_source_order: bool,
    /// A size- and position-stable clipping root isolated the text edit
    /// from document scroll extent on both axes.
    pub document_scroll_extent_unchanged: bool,
    /// Only the certified root can splice its previously recorded paint interval.
    pub text_paint_edit: Option<crate::RetainedTextPaintEdit>,
    /// Root subtrees in a recognized scroll batch.
    pub entering_roots: usize,
    pub leaving_roots: usize,
    /// Leaving and entering box identities checked during structural admission.
    pub identity_box_visits: usize,
    /// Existing CSS boxes copied while constructing the scroll-batch box tree.
    pub copied_boxes: usize,
    /// BoxId-to-slot entries written or removed while preparing or rolling back that tree.
    pub rewritten_slots: usize,
    /// CSS boxes screened for positioned placement in attempted entering subtrees.
    pub positioned_box_visits: usize,
    /// Fragment nodes emitted by local formatters, including promoted attempts.
    pub formatted_fragments: usize,
    /// Reason box generation fell back to regenerating the tree during a scroll batch.
    pub splice_refusal: Option<BoxSpliceRefusal>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorrowedLayoutRoute {
    #[default]
    NotAttempted,
    ContainerQueries,
    ViewportChanged,
    StyleChanged,
    TextRootRefused,
    ScrollBatchRefused,
    TextRoot,
    ScrollBatch,
}

impl<Id: Copy + Eq + Hash> LiveryLayout<Id> {
    /// Update retained fragments using a borrowed live DOM and its current
    /// cascade. The caller owns the DOM, styles, resources, and scroll state.
    /// Call with the complete batch since this layout and the same device,
    /// text and image resources. A refusal leaves the published layout intact.
    ///
    /// `previous_styles` is the resolved plane the published layout was made
    /// from. A scroll batch (see `scroll_batch`) patches it in place into the
    /// plane resolved from `cascade`, which the caller keeps for the next
    /// batch. `restyled` is `IncrementalStyle::restyled_elements` from the
    /// update that produced `cascade`; without it no scroll batch is admitted.
    /// The text route ignores it.
    #[expect(
        clippy::too_many_arguments,
        reason = "borrowed layout and its caller-owned inputs"
    )]
    pub fn relayout_borrowed_dom<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        style_set: &StyleSet,
        cascade: &StylePlane<Id>,
        previous_styles: &mut StylePlane<Id>,
        restyled: Option<&HashSet<Id>>,
        viewport: ViewportSizes,
        mutations: &[DomMutation<Id>],
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
    ) -> Result<bool, LayoutError> {
        self.relayout_borrowed_dom_profiled(
            dom,
            style_set,
            cascade,
            previous_styles,
            restyled,
            viewport,
            mutations,
            text,
            images,
            &mut BorrowedLayoutWork::default(),
        )
    }

    /// As [`Self::relayout_borrowed_dom`], recording the work of this call only.
    #[expect(
        clippy::too_many_arguments,
        reason = "borrowed layout and its caller-owned inputs"
    )]
    pub fn relayout_borrowed_dom_profiled<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        style_set: &StyleSet,
        cascade: &StylePlane<Id>,
        previous_styles: &mut StylePlane<Id>,
        restyled: Option<&HashSet<Id>>,
        viewport: ViewportSizes,
        mutations: &[DomMutation<Id>],
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
        work: &mut BorrowedLayoutWork,
    ) -> Result<bool, LayoutError> {
        self.relayout_borrowed_dom_profiled_with_delta(
            dom,
            style_set,
            cascade,
            previous_styles,
            restyled,
            viewport,
            mutations,
            text,
            images,
            work,
            None,
        )
    }

    /// Optionally record the admitted scroll splice for a second copy of the
    /// immediately preceding planes. Other routes leave the output empty.
    #[expect(
        clippy::too_many_arguments,
        reason = "borrowed layout and its caller-owned inputs"
    )]
    pub fn relayout_borrowed_dom_profiled_with_delta<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        style_set: &StyleSet,
        cascade: &StylePlane<Id>,
        previous_styles: &mut StylePlane<Id>,
        restyled: Option<&HashSet<Id>>,
        viewport: ViewportSizes,
        mutations: &[DomMutation<Id>],
        text: &mut TextSystem,
        images: &dyn crate::ImageSourceLookup,
        work: &mut BorrowedLayoutWork,
        mut delta: Option<&mut Option<ScrollBatchDelta<Id>>>,
    ) -> Result<bool, LayoutError> {
        if let Some(out) = delta.as_deref_mut() {
            *out = None;
        }
        *work = BorrowedLayoutWork::default();
        if style_set.has_container_queries() {
            work.route = BorrowedLayoutRoute::ContainerQueries;
            return Ok(false);
        }
        if self.viewport != (viewport.dynamic.width, viewport.dynamic.height) {
            work.route = BorrowedLayoutRoute::ViewportChanged;
            return Ok(false);
        }
        let Some(owner) = text_mutation_owner(dom, mutations) else {
            work.route = BorrowedLayoutRoute::ScrollBatchRefused;
            let retained = self.relayout_scroll_batch(
                dom,
                cascade,
                previous_styles,
                restyled,
                viewport,
                mutations,
                text,
                images,
                work,
                delta,
            )?;
            if retained {
                work.route = BorrowedLayoutRoute::ScrollBatch;
            }
            return Ok(retained);
        };
        // The complete cascade includes selectors, generated content and
        // inheritance outside the edited subtree. Keep the published plane
        // only if those results and the resolved lengths agree.
        if cascade != &*previous_styles {
            let mut resolved = cascade.clone();
            resolved.resolve_ch_lengths(text, viewport);
            if resolved != *previous_styles {
                work.route = BorrowedLayoutRoute::StyleChanged;
                return Ok(false);
            }
        }
        taffy_style::reset_calc_scratch();
        let root = formatting_damage_root(dom, self, owner);
        work.route = BorrowedLayoutRoute::TextRootRefused;
        let retained = reformat_retained_root(
            dom,
            previous_styles,
            previous_styles,
            self,
            root,
            text,
            images,
            Some(mutations),
            work,
        )?;
        if retained {
            work.route = BorrowedLayoutRoute::TextRoot;
            self.borrowed_revision = scroll_batch_delta::next_revision();
            if let Some(edit) = &mut work.text_paint_edit {
                edit.next_revision = self.borrowed_revision;
            }
        }
        Ok(retained)
    }
}

fn text_mutation_owner<D: LayoutDom>(
    dom: &D,
    mutations: &[DomMutation<D::NodeId>],
) -> Option<D::NodeId>
where
    D::NodeId: Copy + Eq + Hash,
{
    let mut owner = None;
    let mut text = false;
    for mutation in mutations {
        let node = match mutation {
            DomMutation::CharacterDataChanged { node }
                if dom.is_live(*node)
                    && dom.kind(*node) == NodeKind::Text
                    && dom.assigned_slot(*node).is_none() =>
            {
                text = true;
                dom.parent(*node)?
            },
            DomMutation::AttributeChanged { node, name, .. }
                if name.ns == Namespace::from("") && name.local == LocalName::from("title") =>
            {
                *node
            },
            _ => return None,
        };
        if owner.is_some_and(|owner| owner != node) {
            return None;
        }
        owner = Some(node);
    }
    let owner = owner.filter(|owner| text && dom.is_live(*owner))?;
    let mut ancestor = owner;
    loop {
        // Do not infer a composed-tree formatting root through slotting.
        if dom.assigned_slot(ancestor).is_some() || dom.shadow_root(ancestor).is_some() {
            return None;
        }
        if ancestor == dom.document() {
            break;
        }
        ancestor = dom.parent(ancestor)?;
    }
    Some(owner)
}

pub(crate) fn formatting_damage_root<D>(
    dom: &D,
    previous: &LiveryLayout<D::NodeId>,
    node: D::NodeId,
) -> D::NodeId
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let boxes = previous.boxes();
    let mut candidate = Some(node);
    while let Some(current) = candidate {
        if boxes
            .boxes_for_node(current)
            .iter()
            .any(|id| boxes[*id].formatting_context.is_some())
        {
            return current;
        }
        candidate = dom.parent(current);
    }
    dom.document()
}

#[expect(
    clippy::too_many_arguments,
    reason = "caller owns the formatting inputs and receipt"
)]
pub(crate) fn reformat_retained_root<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    previous_styles: &StylePlane<D::NodeId>,
    previous: &mut LiveryLayout<D::NodeId>,
    root: D::NodeId,
    text: &mut TextSystem,
    images: &dyn crate::ImageSourceLookup,
    text_mutations: Option<&[DomMutation<D::NodeId>]>,
    work: &mut BorrowedLayoutWork,
) -> Result<bool, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut root = retained_table_owner(previous.boxes(), root).unwrap_or(root);
    // Text content enters box generation only through its CSS whitespace
    // class. The borrowed text route already checked unchanged styles and
    // membership. A missing or ambiguous old text box needs full generation.
    let reuse_boxes = text_mutations.is_some_and(|mutations| {
        mutations.iter().all(|mutation| {
            let DomMutation::CharacterDataChanged { node } = mutation else {
                return true;
            };
            let [id] = previous.boxes().boxes_for_node(*node) else {
                return false;
            };
            let old = &previous.boxes()[*id];
            old.origin == BoxOrigin::Text(*node)
                && dom.text(*node).is_some_and(|value| {
                    crate::box_tree::css_whitespace_only(value) == old.text_is_whitespace_only
                })
        })
    });
    let mut boxes =
        reuse_boxes.then(|| GeneratedBoxTree::from_tree(previous.buckram.take_box_tree()));
    // Promotions share the candidate. The formatter moves it into its
    // result only upon success, so both exits can return the original tree.
    let staged = loop {
        match layout_retained_formatting_root(
            dom,
            styles,
            previous_styles,
            previous,
            &mut boxes,
            reuse_boxes,
            root,
            text,
            images,
            &mut work.formatted_fragments,
        ) {
            Ok(RetainedRootFormatting::Formatted(local)) => break Ok(Some(local)),
            Ok(RetainedRootFormatting::PromoteParent) => {
                let Some(parent) = dom.parent(root) else {
                    break Ok(None);
                };
                root = parent;
            },
            Ok(RetainedRootFormatting::Unsupported) => break Ok(None),
            Err(error) => break Err(error),
        }
    };
    // On refusal or error the candidate still owns the original boxes.
    if reuse_boxes && let Some(boxes) = boxes {
        previous.buckram.replace_box_tree(boxes.into_tree());
    }
    let Some(mut local) = staged? else {
        return Ok(false);
    };
    if reuse_boxes {
        previous
            .buckram
            .replace_box_tree(local.buckram.take_box_tree());
    } else {
        local.reconcile_identifiers(previous);
    }
    let mut replaced = previous.generated_subtree_nodes(root);
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        replaced.insert(node);
        pending.extend(dom.flat_children(node));
    }
    let stable_order = text_mutations.is_some()
        && previous
            .text_frame
            .as_ref()
            .zip(local.text_frame.as_ref())
            .is_some_and(|(old, new)| old.same_source_membership(new, &replaced));
    let order = (!stable_order).then(|| text_sources_in_flat_tree_order(dom));
    let stable_extent =
        reuse_boxes && clipped_root_extent_unchanged(styles, previous, &local, root);
    let retained = previous.replace_reconciled_local_formatting_subtree_from(
        &mut local,
        root,
        &replaced,
        order.as_deref(),
        reuse_boxes,
    );
    if retained {
        work.reused_text_boxes = reuse_boxes;
        work.reused_text_source_order = stable_order;
        work.document_scroll_extent_unchanged = stable_extent;
        if stable_extent && stable_order {
            work.text_paint_edit = Some(crate::RetainedTextPaintEdit {
                owner: dom.opaque_id(root),
                previous_revision: previous.paint_revision(),
                next_revision: 0,
            });
        }
    }
    Ok(retained)
}

/// The document's extent includes the root border box; its line bounds and
/// descendants stop contributing only when both axes clip. Only the one
/// unchanged owner fragment can vouch for all rectangles attributed to it.
fn clipped_root_extent_unchanged<Id: Copy + Eq + Hash>(
    styles: &StylePlane<Id>,
    previous: &LiveryLayout<Id>,
    local: &LiveryLayout<Id>,
    node: Id,
) -> bool {
    let [root] = previous.boxes().boxes_for_node(node) else {
        return false;
    };
    if previous.boxes()[*root].origin != BoxOrigin::Element(node)
        || !styles.get(node).is_some_and(|s| {
            s.overflow_x != CssOverflow::Visible && s.overflow_y != CssOverflow::Visible
        })
    {
        return false;
    }
    let ([old], [new]) = (
        previous.fragments().fragment_ids_for_box(*root),
        local.fragments().fragment_ids_for_box(*root),
    ) else {
        return false;
    };
    previous
        .fragments()
        .get(*old)
        .zip(local.fragments().get(*new))
        .is_some_and(|(old, new)| old.physical_rect() == new.physical_rect())
}

pub(in crate::layout) fn text_sources_in_flat_tree_order<D: LayoutDom>(dom: &D) -> Vec<D::NodeId> {
    fn visit<D: LayoutDom>(dom: &D, node: D::NodeId, sources: &mut Vec<D::NodeId>) {
        // Native controls retain text under the element's own ID.
        if dom.kind(node) == NodeKind::Text || dom.form_control_state(node).is_some() {
            sources.push(node);
        }
        // Follow the same shadow and slot distribution that produced the text fragments.
        for child in dom.flat_children(node) {
            visit(dom, child, sources);
        }
    }
    let mut sources = Vec::new();
    visit(dom, dom.document(), &mut sources);
    sources
}
