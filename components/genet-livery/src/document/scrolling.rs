use super::*;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn scroll(&self) -> (f32, f32) {
        self.scroll
    }

    pub fn scroll_by(&mut self, dx: f32, dy: f32) -> bool {
        let before = self.scroll;
        self.scroll.0 += dx;
        self.scroll.1 += dy;
        self.clamp_scroll();
        let changed = before != self.scroll;
        if changed && self.has_sticky_positioning() {
            self.cached = None;
        }
        changed
    }

    pub fn scroll_at(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        let Some(layout) = self.layout.as_ref() else {
            return self.scroll_by(dx, dy);
        };
        let active = self.sticky_layout(layout);
        let node = hit_test_with_scroll(
            &self.dom,
            &layout.styles,
            &active,
            &self.nested_scroll,
            x + self.scroll.0,
            y + self.scroll.1,
        );
        let step = node.and_then(|node| {
            std::iter::once(node)
                .chain(crate::scroll_geometry::carriers(&layout.fragments, node))
                .find_map(|id| Some((id, self.scroll_step(layout, id, dx, dy)?)))
        });
        let Some((scrolled, next)) = step else {
            return self.scroll_by(dx, dy);
        };
        self.nested_scroll.insert(scrolled, next);
        self.nested_scroll_changed(scrolled);
        true
    }

    /// Scrolls whatever holds `node`, and then the page, no further than it takes to show it.
    pub fn scroll_accessible_node_into_view(&mut self, node: D::NodeId) -> bool {
        let reveal = self.layout.as_ref().and_then(|layout| {
            crate::reveal(
                &self.dom,
                &layout.styles,
                &layout.fragments,
                &self.nested_scroll,
                node,
                self.scroll,
                (layout.viewport.0 as f32, layout.viewport.1 as f32),
            )
        });
        let Some(reveal) = reveal else {
            return false;
        };
        let changed = reveal.nested.last().map(|&(id, _)| id);
        if reveal.nested.len() > 1 {
            self.retained_nested_paint = None;
        }
        self.nested_scroll.extend(reveal.nested);
        if let Some(id) = changed {
            self.nested_scroll_changed(id);
        }
        self.scroll_by(reveal.page.0, reveal.page.1) || changed.is_some()
    }

    pub fn accessible_pointer_target(&self, node: D::NodeId) -> Option<(f32, f32)> {
        let layout = self.layout.as_ref()?;
        let active = self.sticky_layout(layout);
        let target = active.get(node)?;
        let target_scroll = self.ancestor_scroll(node);
        let mut visible = [
            target.x - self.scroll.0 - target_scroll.0,
            target.y - self.scroll.1 - target_scroll.1,
            target.x + target.width - self.scroll.0 - target_scroll.0,
            target.y + target.height - self.scroll.1 - target_scroll.1,
        ];
        visible = intersect_viewport_rect(
            visible,
            [0.0, 0.0, layout.viewport.0 as f32, layout.viewport.1 as f32],
        )?;

        for ancestor in crate::scroll_geometry::carriers(&layout.fragments, node) {
            if let Some(style) = layout.styles.get(ancestor)
                && self.clips_content(style)
            {
                let clip = active.get(ancestor)?;
                let clip_scroll = self.ancestor_scroll(ancestor);
                visible = intersect_viewport_rect(
                    visible,
                    [
                        clip.x - self.scroll.0 - clip_scroll.0,
                        clip.y - self.scroll.1 - clip_scroll.1,
                        clip.x + clip.width - self.scroll.0 - clip_scroll.0,
                        clip.y + clip.height - self.scroll.1 - clip_scroll.1,
                    ],
                )?;
            }
        }

        let point = (
            (visible[0] + visible[2]) * 0.5,
            (visible[1] + visible[3]) * 0.5,
        );
        let hit = self.hit_test(point.0, point.1)?;
        self.node_contains(hit, node).then_some(point)
    }

    pub fn scroll_to(&mut self, y: f32) {
        let before = self.scroll;
        self.scroll.1 = y;
        self.clamp_scroll();
        if self.scroll != before && self.has_sticky_positioning() {
            self.cached = None;
        }
    }

    pub fn scroll_line(&mut self, direction: i8) -> bool {
        self.scroll_by(0.0, 40.0 * f32::from(direction))
    }

    pub fn scroll_page(&mut self, direction: i8) -> bool {
        let amount = self.viewport.1 as f32 * 0.9;
        self.scroll_by(0.0, amount * f32::from(direction))
    }

    pub fn content_height(&self, fallback: u32) -> u32 {
        self.layout
            .as_ref()
            .map_or(fallback, |layout| layout.content_height.ceil() as u32)
    }

    pub fn element_scroll(&self) -> &HashMap<D::NodeId, (f32, f32)> {
        &self.nested_scroll
    }

    pub(in crate::document) fn clamp_scroll(&mut self) {
        let Some(layout) = self.layout.as_ref().or(self.identity_source.as_ref()) else {
            self.scroll = (0.0, 0.0);
            return;
        };
        let (scroll_x, scroll_y) = self.scrollable_axes(layout);
        let max_x = if scroll_x {
            (layout.content_width - layout.viewport.0 as f32).max(0.0)
        } else {
            0.0
        };
        let max_y = if scroll_y {
            (layout.content_height - layout.viewport.1 as f32).max(0.0)
        } else {
            0.0
        };
        self.scroll.0 = self.scroll.0.clamp(0.0, max_x);
        self.scroll.1 = self.scroll.1.clamp(0.0, max_y);
        let scroll = self.scroll;
        if let Some(layout) = self.layout.as_mut() {
            layout.fragments.set_page_scroll(scroll);
        }
    }

    pub(in crate::document) fn clamp_nested_scroll(&mut self) {
        let Some(layout) = self.layout.as_ref() else {
            self.nested_scroll.clear();
            return;
        };
        let keys = self.nested_scroll.keys().copied().collect::<Vec<_>>();
        for node in keys {
            let Some(style) = layout.styles.get(node) else {
                self.nested_scroll.remove(&node);
                continue;
            };
            if !crate::is_scroll_container(style) {
                self.nested_scroll.remove(&node);
                continue;
            }
            let range = self.scroll_extent(layout, node);
            if let Some(offset) = self.nested_scroll.get_mut(&node) {
                *offset = crate::clamp_element_scroll_offset(
                    style,
                    &layout.fragments,
                    node,
                    *offset,
                    range,
                );
            }
        }
    }

    pub(in crate::document) fn scroll_step(
        &self,
        layout: &LayoutState<D::NodeId>,
        node: D::NodeId,
        dx: f32,
        dy: f32,
    ) -> Option<(f32, f32)> {
        let style = layout.styles.get(node)?;
        if !self.is_scroll_container(style) {
            return None;
        }
        let range = self.scroll_extent(layout, node);
        let current = self.nested_scroll.get(&node).copied().unwrap_or((0.0, 0.0));
        let next = crate::clamp_element_scroll_offset(
            style,
            &layout.fragments,
            node,
            (
                current.0 + if self.scrolls_x(style) { dx } else { 0.0 },
                current.1 + if self.scrolls_y(style) { dy } else { 0.0 },
            ),
            range,
        );
        if next == current { None } else { Some(next) }
    }

    pub(in crate::document) fn scroll_extent(
        &self,
        layout: &LayoutState<D::NodeId>,
        node: D::NodeId,
    ) -> (f32, f32) {
        crate::scroll_metrics(&self.dom, &layout.styles, &layout.fragments, node)
            .unwrap_or_default()
            .max_offset()
    }

    pub(in crate::document) fn is_scroll_container(&self, style: &livery::ComputedValues) -> bool {
        self.scrolls_x(style) || self.scrolls_y(style)
    }

    pub(in crate::document) fn clips_content(&self, style: &livery::ComputedValues) -> bool {
        style.overflow_x != Overflow::Visible || style.overflow_y != Overflow::Visible
    }

    pub(in crate::document) fn scrolls_x(&self, style: &livery::ComputedValues) -> bool {
        matches!(style.overflow_x, Overflow::Auto | Overflow::Scroll)
    }

    pub(in crate::document) fn scrolls_y(&self, style: &livery::ComputedValues) -> bool {
        matches!(style.overflow_y, Overflow::Auto | Overflow::Scroll)
    }

    pub(in crate::document) fn scrollable_axes(
        &self,
        layout: &LayoutState<D::NodeId>,
    ) -> (bool, bool) {
        layout.styles.viewport_scroll_axes()
    }

    pub(in crate::document) fn ancestor_scroll(&self, id: D::NodeId) -> (f32, f32) {
        self.layout.as_ref().map_or((0.0, 0.0), |layout| {
            crate::ancestor_scroll(&layout.fragments, &self.nested_scroll, id)
        })
    }
}

fn intersect_viewport_rect(left: [f32; 4], right: [f32; 4]) -> Option<[f32; 4]> {
    let intersection = [
        left[0].max(right[0]),
        left[1].max(right[1]),
        left[2].min(right[2]),
        left[3].min(right[3]),
    ];
    (intersection.iter().all(|value| value.is_finite())
        && intersection[0] < intersection[2]
        && intersection[1] < intersection[3])
        .then_some(intersection)
}
