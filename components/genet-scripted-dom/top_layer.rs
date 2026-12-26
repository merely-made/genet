use layout_dom_api::LayoutDom;

use super::{DomMutation, NodeId, ScriptedDom};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayerKind {
    Modal,
    Popover,
}

#[derive(Clone, Copy)]
struct Layer {
    node: NodeId,
    kind: LayerKind,
    trigger: Option<NodeId>,
    left: bool,
}

#[derive(Default)]
pub(super) struct TopLayer(Vec<Layer>);

impl ScriptedDom {
    pub fn enter_top_layer(&mut self, node: NodeId, kind: LayerKind) -> bool {
        if !self.is_live(node) || !self.is_connected(node) {
            return false;
        }
        self.top_layer.0.retain(|layer| layer.node != node);
        self.top_layer.0.push(Layer {
            node,
            kind,
            trigger: None,
            left: false,
        });
        self.record_layer_change(node);
        true
    }

    pub fn leave_top_layer(&mut self, node: NodeId) -> bool {
        let before = self.top_layer.0.len();
        self.top_layer.0.retain(|layer| layer.node != node);
        let left = self.top_layer.0.len() != before;
        if left && self.is_live(node) {
            self.record_layer_change(node);
        }
        left
    }

    pub fn layer_kind(&self, node: NodeId) -> Option<LayerKind> {
        self.layers()
            .find(|&(layer, _)| layer == node)
            .map(|(_, kind)| kind)
    }

    pub fn layers(&self) -> impl DoubleEndedIterator<Item = (NodeId, LayerKind)> + '_ {
        self.top_layer
            .0
            .iter()
            .filter(|layer| !layer.left)
            .map(|layer| (layer.node, layer.kind))
    }

    pub fn set_layer_trigger(&mut self, node: NodeId, trigger: NodeId) {
        let layers = self.top_layer.0.iter_mut();
        for layer in layers.filter(|layer| layer.node == node) {
            layer.trigger = Some(trigger);
        }
    }

    pub fn layer_trigger(&self, node: NodeId) -> Option<NodeId> {
        let mut layers = self.top_layer.0.iter();
        layers
            .find(|layer| layer.node == node && !layer.left)?
            .trigger
            .filter(|trigger| self.is_live(*trigger))
    }

    pub fn has_layers(&self) -> bool {
        !self.top_layer.0.is_empty()
    }

    pub fn layers_of(
        &self,
        document: NodeId,
    ) -> impl DoubleEndedIterator<Item = (NodeId, LayerKind)> + '_ {
        self.layers()
            .filter(move |&(node, _)| self.tree_root(node) == Some(document))
    }

    pub fn blocking_dialog(&self, document: NodeId) -> Option<NodeId> {
        self.layers_of(document)
            .rev()
            .find(|&(_, kind)| kind == LayerKind::Modal)
            .map(|(node, _)| node)
    }

    pub fn take_departed_layers(&mut self) -> Vec<NodeId> {
        let departed = self.top_layer.0.iter().filter(|layer| layer.left);
        let departed = departed.map(|layer| layer.node).collect();
        self.top_layer.0.retain(|layer| !layer.left);
        departed
    }

    pub(super) fn nodes_departed(&mut self) {
        self.prune_autofocus();
        if self.top_layer.0.is_empty() {
            return;
        }
        let mut layers = std::mem::take(&mut self.top_layer);
        for layer in &mut layers.0 {
            layer.left |= !self.is_connected(layer.node);
        }
        self.top_layer = layers;
    }

    fn record_layer_change(&mut self, node: NodeId) {
        self.mutations
            .push(DomMutation::FormControlInteractionStateChanged { node });
    }
}

#[cfg(test)]
mod tests {
    use layout_dom_api::{ElementState, LayoutDom, LayoutDomMut, LocalName, QualName};

    use super::*;

    fn element(dom: &mut ScriptedDom, parent: NodeId, name: &str) -> NodeId {
        let name = QualName::new(None, markup5ever::ns!(html), LocalName::from(name));
        let node = dom.create_element(name);
        dom.append_child(parent, node);
        node
    }

    #[test]
    fn layers_keep_the_order_in_which_they_were_opened() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let body = element(&mut dom, root, "body");
        let (popover, dialog) = (
            element(&mut dom, body, "div"),
            element(&mut dom, body, "dialog"),
        );
        assert!(dom.enter_top_layer(dialog, LayerKind::Modal));
        assert!(dom.enter_top_layer(popover, LayerKind::Popover));
        assert_eq!(dom.top_layer(), [dialog, popover]);
        dom.set_layer_trigger(popover, body);
        assert_eq!(dom.layer_trigger(popover), Some(body));
        assert_eq!(dom.layer_trigger(dialog), None);
        assert_eq!(dom.blocking_dialog(root), Some(dialog));
        assert!(ElementState::Modal.holds(&dom, dialog));
        assert!(!ElementState::Modal.holds(&dom, popover));
        assert!(ElementState::PopoverOpen.holds(&dom, popover));
        assert!(dom.leave_top_layer(dialog));
        assert!(!dom.leave_top_layer(dialog));
        assert_eq!(dom.top_layer(), [popover]);
        assert_eq!(dom.blocking_dialog(root), None);
        assert!(dom.enter_top_layer(dialog, LayerKind::Modal));
        assert!(dom.enter_top_layer(popover, LayerKind::Popover));
        assert_eq!(dom.top_layer(), [dialog, popover]);
        assert_eq!(dom.layer_trigger(popover), None);
    }

    #[test]
    fn a_frame_has_layers_of_its_own() {
        let mut dom = ScriptedDom::new();
        let (outer, inner) = (dom.document(), dom.create_document());
        let page = element(&mut dom, outer, "body");
        let popover = element(&mut dom, page, "div");
        let framed = element(&mut dom, inner, "body");
        let dialog = element(&mut dom, framed, "dialog");
        assert!(dom.enter_top_layer(popover, LayerKind::Popover));
        assert!(dom.enter_top_layer(dialog, LayerKind::Modal));
        assert_eq!(dom.top_layer(), [popover]);
        assert_eq!(dom.blocking_dialog(outer), None);
        assert_eq!(dom.blocking_dialog(inner), Some(dialog));
    }

    #[test]
    fn an_element_that_leaves_the_page_leaves_the_top_layer() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let body = element(&mut dom, root, "body");
        let holder = element(&mut dom, body, "div");
        let dialog = element(&mut dom, holder, "dialog");
        dom.enter_top_layer(dialog, LayerKind::Modal);
        dom.append_child(body, holder);
        assert!(dom.is_connected(dialog));
        assert!(dom.top_layer().is_empty());
        assert_eq!(dom.take_departed_layers(), [dialog]);
        assert!(!dom.has_layers());

        dom.enter_top_layer(dialog, LayerKind::Modal);
        dom.move_before(root, holder, None);
        assert_eq!(dom.top_layer(), [dialog]);
        dom.set_text_content(body, "");
        assert_eq!(dom.top_layer(), [dialog]);
        dom.remove_child(holder);
        assert_eq!(dom.take_departed_layers(), [dialog]);
        assert!(!dom.enter_top_layer(dialog, LayerKind::Modal));
    }
}
