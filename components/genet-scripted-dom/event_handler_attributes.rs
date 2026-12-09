/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Event handler content attributes (HTML "event handler content attributes").
//!
//! Every change to an `on*` attribute in no namespace on an HTML, SVG or
//! MathML element is queued here: script and parser sets through
//! `change_attribute`, fragment parsing (`innerHTML` and its kin) through
//! [`ScriptedDom::record_handler_attributes_of`]. Each entry says whether the
//! attribute is present after that change, so a remove followed by a set
//! replays as a deactivate then an activate. The script binding drains the
//! queue before it registers a listener, reads an event handler or
//! dispatches. The arena knows nothing of handler types or compilation.

use layout_dom_api::LayoutDom;
use markup5ever::QualName;

use crate::{NodeId, NodeKind, ScriptedDom};

/// One queued change: the element, the attribute's local name, and whether
/// the attribute exists after the change.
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

    /// Queue every `on*` attribute an element was built with outside
    /// `change_attribute` (a parsed fragment copied into the arena).
    pub(crate) fn record_handler_attributes_of(&mut self, element: NodeId) {
        let names: Vec<QualName> = self
            .attribute_keys(element)
            .map(|attr| attr.name.clone())
            .collect();
        for name in &names {
            self.record_handler_attribute(element, name);
        }
    }

    /// Event handler content attributes belong to HTML, SVG and MathML
    /// elements only.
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

    /// The queued changes in mutation order, leaving the queue empty.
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
