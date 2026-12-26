use super::{LayoutDom, flat_parent, states::labeled_control};

/// What the pointer is over in a page and what it presses, as far as a selector can ask.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PagePointer<Id> {
    over: Vec<Id>,
    pressed: Vec<Id>,
}

impl<Id> Default for PagePointer<Id> {
    fn default() -> Self {
        Self {
            over: Vec::new(),
            pressed: Vec::new(),
        }
    }
}

impl<Id: Copy + Eq> PagePointer<Id> {
    /// The pointer is over `over`, and holds down `pressed` since it went down there.
    pub fn at<D: LayoutDom<NodeId = Id> + ?Sized>(
        dom: &D,
        over: Option<Id>,
        pressed: Option<Id>,
    ) -> Self {
        Self {
            over: designated(dom, over),
            pressed: designated(dom, pressed),
        }
    }

    /// The elements that match `:hover`.
    pub fn over(&self) -> &[Id] {
        &self.over
    }

    /// The elements that match `:active`.
    pub fn pressed(&self) -> &[Id] {
        &self.pressed
    }
}

/// `node`, what holds it in the flat tree, and the controls that the labels among them name.
fn designated<D: LayoutDom + ?Sized>(dom: &D, node: Option<D::NodeId>) -> Vec<D::NodeId> {
    let mut elements: Vec<_> = std::iter::successors(node, |&id| flat_parent(dom, id))
        .filter(|&id| dom.element_name(id).is_some())
        .collect();
    let labels = elements.iter().filter_map(|&id| labeled_control(dom, id));
    for control in labels.collect::<Vec<_>>() {
        if !elements.contains(&control) {
            elements.push(control);
        }
    }
    elements
}
