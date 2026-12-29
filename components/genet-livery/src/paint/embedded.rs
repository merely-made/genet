use super::*;

impl LiveryPaintList {
    pub fn root_canvas_color(&self) -> Option<ColorF> {
        self.root_canvas.map(|(_, color)| color)
    }

    pub fn fill_canvas(&mut self, base: ColorF) {
        let painted = self.has_canvas_color.then(|| match self.commands.first() {
            Some(PaintCmd::DrawRect(canvas)) => canvas.color,
            _ => unreachable!("the canvas colour is the first command"),
        });
        let color = painted.map_or(base, |color| over(color, base));
        if painted == Some(color) || color.a <= 0.0 {
            return;
        }
        let canvas = LayoutRect::new(
            LayoutPoint::new(0.0, 0.0),
            LayoutPoint::new(
                self.viewport.width.max(0) as f32,
                self.viewport.height.max(0) as f32,
            ),
        );
        let command = PaintCmd::DrawRect(RectItem {
            placement: CommonPlacement::new(canvas),
            color,
        });
        if painted.is_some() {
            self.commands.edit()[0] = command;
            return;
        }
        self.commands.edit().insert(0, command);
        self.shift_slots_after(0, 1, None);
        if let Some(slot) = &mut self.nested_scroll_slot {
            slot.shift_for_canvas();
        }
        self.has_canvas_color = true;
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

fn over(top: ColorF, below: ColorF) -> ColorF {
    let below_alpha = below.a * (1.0 - top.a);
    let alpha = top.a + below_alpha;
    if alpha <= 0.0 || below_alpha <= 0.0 {
        return top;
    }
    let mix =
        |top_part: f32, below_part: f32| (top_part * top.a + below_part * below_alpha) / alpha;
    ColorF::new(
        mix(top.r, below.r),
        mix(top.g, below.g),
        mix(top.b, below.b),
        alpha,
    )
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
    if crate::box_tree::skips_contents(style, true) {
        return;
    }
    let (x, y, width, height) = list.pixels().content_box(style, fragment);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let Some((preferred_scheme, normal_scheme)) = styles.frame_schemes(id) else {
        return;
    };
    let content_rect = LayoutRect::new(
        LayoutPoint::new(x, y),
        LayoutPoint::new(x + width, y + height),
    );
    list.inside_corners(style, fragment, content_rect, |list| {
        let command_index = list.commands.len();
        let order = list.next_slot_order;
        list.frame_slots.push(FrameSlot {
            owner_node: dom.opaque_id(id),
            preferred_scheme,
            normal_scheme,
            content_rect,
            command_index,
            order,
        });
        list.next_slot_order += 1;
    });
}
