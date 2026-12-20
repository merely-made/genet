use std::hash::Hash;

use buckram::{BoxOrigin, BoxId, CssBox, CssBoxTree, PseudoElement};
use layout_dom_api::LayoutDom;
use livery::values::Visibility;

use crate::{LiveryLayout, StylePlane, paint::PaintBuilder};

pub(crate) fn is_generated_image<Id>(css_box: &CssBox<Id>) -> bool {
    css_box.replaced
        && matches!(
            css_box.origin,
            BoxOrigin::Pseudo { pseudo, .. } if pseudo != PseudoElement::Marker
        )
}

pub(crate) fn inline_node<Id: Copy + Eq + Hash>(
    boxes: &CssBoxTree<Id>,
    box_id: BoxId,
) -> Option<Id> {
    if is_generated_image(&boxes[box_id]) {
        None
    } else {
        boxes.origin_node(box_id)
    }
}

pub(crate) fn paint<D>(
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    owner: D::NodeId,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let boxes = fragments.boxes();
    for &box_id in boxes.boxes_for_node(owner) {
        let css_box = &boxes[box_id];
        let BoxOrigin::Pseudo { pseudo, .. } = css_box.origin else {
            continue;
        };
        if !is_generated_image(css_box)
            || styles
                .generated_style(owner, pseudo)
                .is_none_or(|style| style.visibility != Visibility::Visible)
        {
            continue;
        }
        let Some(source) = styles
            .generated_image(owner, pseudo)
            .and_then(|url| list.replaced_for(url))
        else {
            continue;
        };
        for &id in fragments.fragments().fragment_ids_for_box(box_id) {
            if let Some(fragment) = fragments.fragments().get(id) {
                let rect = fragment.physical_rect();
                if rect.width > 0.0 && rect.height > 0.0 {
                    list.push_replaced(&source, crate::paint::bounds(&rect));
                }
            }
        }
    }
}
