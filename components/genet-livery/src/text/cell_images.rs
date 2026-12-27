use buckram::{ContainingBlock, InternalTableRole};

use super::*;

pub(super) fn sticks_in_its_cell<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    boxes: &CssBoxTree<D::NodeId>,
    image: BoxId,
) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let is_image = match boxes[image].origin {
        BoxOrigin::Element(node) => dom
            .element_name(node)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("img")),
        _ => false,
    };
    is_image
        && dom.quirks_mode() == QuirksMode::Quirks
        && cell_around(boxes, image)
            .and_then(|cell| styles.get(cell))
            .is_some_and(|cell| cell.width == livery::values::Size::Auto)
}

fn cell_around<Id: Copy>(boxes: &CssBoxTree<Id>, image: BoxId) -> Option<Id> {
    let mut around = boxes[image].containing_block;
    while let ContainingBlock::Box(id) = around {
        let css_box = &boxes[id];
        match css_box.origin {
            BoxOrigin::Anonymous { .. } => around = css_box.containing_block,
            BoxOrigin::Element(node) => {
                let is_cell = css_box.display.internal_table == Some(InternalTableRole::Cell);
                return is_cell.then_some(node);
            },
            _ => return None,
        }
    }
    None
}
