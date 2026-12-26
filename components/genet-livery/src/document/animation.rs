use super::*;
use crate::animations::AnimatedPage;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn animate_opacity(
        &mut self,
        node: D::NodeId,
        from: f32,
        to: f32,
        start_ms: f64,
        duration_ms: f64,
    ) -> bool {
        if !from.is_finite()
            || !to.is_finite()
            || !start_ms.is_finite()
            || !duration_ms.is_finite()
            || duration_ms < 0.0
        {
            return false;
        }
        let opacity =
            |value: f32| PropertyValue::Opacity(Opacity::from_value(value.clamp(0.0, 1.0)));
        self.transitions.play(
            node,
            PropertyId::Opacity,
            [opacity(from), opacity(to)],
            start_ms,
            duration_ms,
        );
        if let Some(layout) = self.layout.as_mut() {
            layout.sampled = false;
        }
        self.cached = None;
        true
    }

    pub fn pump(&mut self, now_ms: f64) -> bool {
        if !now_ms.is_finite() || now_ms <= self.clock_ms {
            return false;
        }
        let moves = !self.settled();
        self.clock_ms = now_ms;
        if moves {
            self.mark_layout_dirty();
        }
        moves
    }

    pub fn settled(&self) -> bool {
        self.transitions.settled(self.clock_ms) && self.animations.settled(self.clock_ms)
    }

    pub(in crate::document) fn shows_motion(&self) -> bool {
        !self.transitions.is_empty() || self.animations.show(self.clock_ms)
    }

    pub(in crate::document) fn animate(&self, styles: &mut StylePlane<D::NodeId>) {
        styles.take_overflow_back();
        self.animations.apply(styles, self.clock_ms);
        self.transitions.apply(styles, self.clock_ms);
        styles.give_overflow_to_viewport(&self.dom);
    }

    pub(in crate::document) fn follow_animations(&mut self, styles: &StylePlane<D::NodeId>) {
        let measures_containers =
            self.style_set.has_container_queries() || styles.container_sizes_in_use().is_some();
        let page = AnimatedPage {
            dom: &self.dom,
            style_set: &self.style_set,
            device: &self.device,
            text: &mut self.text,
            now_ms: self.clock_ms,
        };
        let restyles = (!measures_containers).then(|| self.style_session.restyles());
        self.animations.update(page, styles, restyles);
    }

    pub(in crate::document) fn schedule_transitions(&mut self, styles: &StylePlane<D::NodeId>) {
        let Some(layout) = self.layout.as_ref().or(self.identity_source.as_ref()) else {
            return;
        };
        let now_ms = self.clock_ms;
        self.transitions.update(
            &self.dom,
            &layout.styles,
            styles,
            now_ms,
            |target, property| self.animations.animates(target, property, now_ms),
        );
    }
}
