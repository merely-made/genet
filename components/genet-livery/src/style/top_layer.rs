use livery::values::Display;

use super::*;

pub(super) fn lift(style: &mut ComputedValues) {
    if !matches!(style.position, Position::Absolute | Position::Fixed) {
        style.position = Position::Absolute;
    }
    if style.display == Display::Contents {
        style.display = Display::BLOCK;
    }
}

pub(super) fn lift_backdrop(style: &mut ComputedValues) {
    lift(style);
    if style.display != Display::None {
        style.display = Display::BLOCK;
    }
}

impl<Id: Copy + Eq + Hash> StylePlane<Id> {
    pub(crate) fn top_layer(&self) -> &[Id] {
        &self.top_layer
    }

    pub(crate) fn in_top_layer(&self, id: Id) -> bool {
        self.top_layer.contains(&id)
    }

    pub(crate) fn follow_top_layer<D: LayoutDom<NodeId = Id>>(&mut self, dom: &D) -> Vec<Id> {
        let now = dom.top_layer();
        if self.top_layer == now {
            return Vec::new();
        }
        self.invalidate_used_colors();
        let before = std::mem::replace(&mut self.top_layer, now);
        let left = before.iter().filter(|id| !self.top_layer.contains(id));
        let entered = self.top_layer.iter().filter(|id| !before.contains(id));
        left.chain(entered).copied().collect()
    }
}
