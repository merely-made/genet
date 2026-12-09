/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Event handler content attributes (HTML "event handler content attributes").
//!
//! Every change to an `on*` attribute in no namespace, parser-set ones
//! included, is queued here. The script binding drains the queue before it
//! registers a listener, reads an event handler or dispatches, and activates,
//! updates or deactivates the element's handler from the attribute's current
//! value. The arena knows nothing of handler types or compilation.

use layout_dom_api::LayoutDom;
use markup5ever::QualName;

use crate::{NodeId, NodeKind, ScriptedDom};

/// One queued change: the element and the attribute's local name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandlerAttributeChange {
    pub element: NodeId,
    pub local: String,
}

impl ScriptedDom {
    pub(crate) fn record_handler_attribute(&mut self, element: NodeId, name: &QualName) {
        let local: &str = &name.local;
        if name.ns != markup5ever::ns!()
            || local.len() <= 2
            || !local.starts_with("on")
            || self.kind(element) != NodeKind::Element
        {
            return;
        }
        self.handler_attribute_changes.push(HandlerAttributeChange {
            element,
            local: local.to_owned(),
        });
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
            .map(|c| (c.element, c.local.as_str()))
            .collect();
        assert_eq!(locals, [(body, "onload"), (body, "onload")]);
        assert!(!dom.has_handler_attribute_changes());
    }
}
