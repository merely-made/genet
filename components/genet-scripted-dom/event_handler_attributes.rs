use layout_dom_api::LayoutDom;
use markup5ever::QualName;

use crate::{NodeId, NodeKind, ScriptedDom};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandlerAttributeChange {
    pub element: NodeId,
    pub local: String,
    pub present: bool,
}

impl ScriptedDom {
    pub(crate) fn record_handler_attribute(&mut self, element: NodeId, name: &QualName) {
        let local: &str = &name.local;
        if name.ns != markup5ever::ns!()
            || local.len() <= 2
            || !local.starts_with("on")
            || !self.has_handler_namespace(element)
        {
            return;
        }
        let present = self.attribute_key(element, &name.ns, &name.local).is_some();
        self.handler_attribute_changes.push(HandlerAttributeChange {
            element,
            local: local.to_owned(),
            present,
        });
    }

    pub(crate) fn record_handler_attributes_of(&mut self, element: NodeId) {
        let names: Vec<QualName> = self
            .attribute_keys(element)
            .map(|attr| attr.name.clone())
            .collect();
        for name in &names {
            self.record_handler_attribute(element, name);
        }
    }

    fn has_handler_namespace(&self, element: NodeId) -> bool {
        self.kind(element) == NodeKind::Element
            && self.element_name(element).is_some_and(|q| {
                q.ns == markup5ever::ns!(html)
                    || q.ns == markup5ever::ns!(svg)
                    || q.ns == markup5ever::ns!(mathml)
            })
    }

    pub fn has_handler_attribute_changes(&self) -> bool {
        !self.handler_attribute_changes.is_empty()
    }

    pub fn take_handler_attribute_changes(&mut self) -> Vec<HandlerAttributeChange> {
        std::mem::take(&mut self.handler_attribute_changes)
    }
}

#[cfg(test)]
mod tests {
    use layout_dom_api::LayoutDomMut;
    use markup5ever::{LocalName, ns};

    use super::*;

    fn name(ns: markup5ever::Namespace, local: &str) -> QualName {
        QualName::new(None, ns, LocalName::from(local))
    }

    #[test]
    fn records_on_attributes_in_no_namespace_in_mutation_order() {
        let mut dom = ScriptedDom::new();
        let body = dom.create_element(name(ns!(html), "body"));
        dom.set_attribute(body, name(ns!(), "onload"), "a()");
        dom.set_attribute(body, name(ns!(), "class"), "x");
        dom.set_attribute(body, name(ns!(xlink), "onclick"), "b()");
        dom.set_attribute(body, name(ns!(), "on"), "c()");
        dom.remove_attribute(body, name(ns!(), "onload"));
        let changes = dom.take_handler_attribute_changes();
        let locals: Vec<_> = changes
            .iter()
            .map(|c| (c.element, c.local.as_str(), c.present))
            .collect();
        assert_eq!(locals, [(body, "onload", true), (body, "onload", false)]);
        assert!(!dom.has_handler_attribute_changes());
    }

    #[test]
    fn skips_elements_outside_html_svg_and_mathml() {
        let mut dom = ScriptedDom::new();
        let other = dom.create_element(QualName::new(
            None,
            markup5ever::Namespace::from("urn:x"),
            LocalName::from("a"),
        ));
        dom.set_attribute(other, name(ns!(), "onclick"), "a()");
        let svg = dom.create_element(name(ns!(svg), "rect"));
        dom.set_attribute(svg, name(ns!(), "onclick"), "b()");
        let changes = dom.take_handler_attribute_changes();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].element, svg);
    }
}
