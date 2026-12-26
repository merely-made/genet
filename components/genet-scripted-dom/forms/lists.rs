use layout_dom_api::LayoutDom;
use markup5ever::ns;

use crate::{NodeId, ScriptedDom};

impl ScriptedDom {
    fn elements_inside(&self, root: NodeId, wanted: impl Fn(NodeId) -> bool) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut stack: Vec<NodeId> = self.dom_children(root).collect();
        stack.reverse();
        while let Some(id) = stack.pop() {
            if wanted(id) {
                found.push(id);
            }
            let from = stack.len();
            stack.extend(self.dom_children(id));
            stack[from..].reverse();
        }
        found
    }

    pub fn form_elements(&self, form: NodeId) -> Vec<NodeId> {
        let mut controls = self.associated_form_controls(form);
        controls.retain(|&id| {
            self.html_name(id) != Some("input") || self.input_type_for_state(id) != "image"
        });
        controls
    }

    pub fn form_images(&self, form: NodeId) -> Vec<NodeId> {
        self.elements_inside(form, |id| self.html_name(id) == Some("img"))
    }

    pub fn listed_controls_inside(&self, root: NodeId) -> Vec<NodeId> {
        self.elements_inside(root, |id| self.is_listed_control(id))
    }

    pub fn selected_options(&self, select: NodeId) -> Vec<NodeId> {
        let mut options = self.select_options(select);
        options.retain(|&id| self.option_selected_state(id).is_some_and(|state| state.selected));
        options
    }

    pub fn suggestions(&self, input: NodeId) -> Option<NodeId> {
        let id = self.attribute(input, &ns!(), &layout_dom_api::LocalName::from("list"))?;
        self.element_by_id(self.form_control_tree_root(input), id)
            .filter(|&list| self.html_name(list) == Some("datalist"))
    }
}
