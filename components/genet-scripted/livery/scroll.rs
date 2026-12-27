use super::{LiveryState, NodeId, ScriptedDom, is_scroll_container, root_and_body, scroll_metrics};
use layout_dom_api::{LayoutDom, QuirksMode};
use livery::values::Overflow;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct ScrollTargets {
    seen: HashSet<Option<u64>>,
    order: Vec<Option<u64>>,
}

impl ScrollTargets {
    pub(super) fn add(&mut self, node: Option<NodeId>) {
        let target = node.map(|id| id.raw());
        if self.seen.insert(target) {
            self.order.push(target);
        }
    }

    pub(super) fn pending(&self) -> bool {
        !self.order.is_empty()
    }

    pub(super) fn take(&mut self) -> Vec<Option<u64>> {
        self.seen.clear();
        std::mem::take(&mut self.order)
    }
}

impl LiveryState {
    pub(super) fn scroll_element_to(&mut self, node: NodeId, next: (f32, f32)) {
        if self.element_scroll.get(&node).copied().unwrap_or_default() != next {
            self.element_scroll.insert(node, next);
            self.scroll_targets.add(Some(node));
            self.cached_frame = None;
            self.arrangements += 1;
        }
    }

    /// The first box that can move consumes the wheel. At the edge, try the next box.
    pub(super) fn scroll_from(
        &mut self,
        dom: &ScriptedDom,
        hit: NodeId,
        dx: f32,
        dy: f32,
    ) -> Option<(f32, f32)> {
        if !dom.is_connected(hit) {
            return None;
        }
        let frame = self.frame.as_ref()?;
        let (root, body) = root_and_body(dom);
        let holds_page = |node| {
            root == Some(node) || (body == Some(node) && dom.quirks_mode() == QuirksMode::Quirks)
        };
        let nested = std::iter::once(hit)
            .chain(genet_livery::carriers(&frame.fragments, hit))
            .find_map(|node| {
                let style = frame.styles.get(node)?;
                if holds_page(node) || !is_scroll_container(style) {
                    return None;
                }
                let max = scroll_metrics(dom, &frame.styles, &frame.fragments, node)?.max_offset();
                let current = self.element_scroll.get(&node).copied().unwrap_or_default();
                let step = |value: f32, overflow, delta: f32, end: f32| {
                    if matches!(overflow, Overflow::Auto | Overflow::Scroll) {
                        (value + delta).clamp(0.0, end)
                    } else {
                        value
                    }
                };
                let next = (
                    step(current.0, style.overflow_x, dx, max.0),
                    step(current.1, style.overflow_y, dy, max.1),
                );
                (next != current).then_some((node, next))
            });
        if let Some((node, next)) = nested {
            self.scroll_element_to(node, next);
            return Some(self.scroll);
        }
        let root_style = root.and_then(|id| frame.styles.get(id))?;
        let page = if root_style.overflow_x == Overflow::Visible
            && root_style.overflow_y == Overflow::Visible
        {
            body.and_then(|id| frame.styles.get(id))
                .unwrap_or(root_style)
        } else {
            root_style
        };
        let allowed = |overflow| !matches!(overflow, Overflow::Hidden | Overflow::Clip);
        let before = self.scroll;
        let next = self.scroll_page_to(
            before.0 + if allowed(page.overflow_x) { dx } else { 0.0 },
            before.1 + if allowed(page.overflow_y) { dy } else { 0.0 },
        );
        (next != before).then_some(next)
    }
}
