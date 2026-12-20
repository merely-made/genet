use super::*;

impl LiveryPaintList {
    pub fn root_canvas_color(&self) -> Option<ColorF> {
        self.root_canvas.map(|(_, color)| color)
    }

    pub fn absorb_child_frame(&mut self, slot: &FrameSlot, child: &Self) -> Vec<PaintCmd> {
        let mut commands = self.absorb_frame_commands(child);
        if let Some((scheme, mut color)) = child.root_canvas
            && scheme != slot.preferred_scheme
        {
            color.a = 1.;
            let bounds = LayoutRect::new(
                LayoutPoint::new(0., 0.),
                LayoutPoint::new(slot.content_rect.width(), slot.content_rect.height()),
            );
            commands.insert(
                0,
                PaintCmd::DrawRect(RectItem {
                    placement: CommonPlacement::new(bounds),
                    color,
                }),
            );
        }
        commands
    }
}

pub(super) fn record_frame_slot<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if dom.kind(id) != NodeKind::Element
        || !dom
            .element_name(id)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("iframe"))
    {
        return;
    }
    let (Some(style), Some(fragment)) = (styles.get(id), fragments.get(id)) else {
        return;
    };
    let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let Some((preferred_scheme, normal_scheme)) = styles.frame_schemes(id) else {
        return;
    };
    let command_index = list.commands.len();
    let order = list.next_slot_order;
    list.frame_slots.push(FrameSlot {
        owner_node: dom.opaque_id(id),
        preferred_scheme,
        normal_scheme,
        content_rect: LayoutRect::new(
            LayoutPoint::new(x, y),
            LayoutPoint::new(x + width, y + height),
        ),
        command_index,
        order,
    });
    list.next_slot_order += 1;
}
