use layout_dom_api::{ElementState, LayoutDom, TextDirection};

use crate::custom_elements::CustomElementState;
use crate::forms_directionality::FormDirection;
use crate::{LayerKind, NodeId, ScriptedDom};

impl ScriptedDom {
    pub(crate) fn known_element_state(&self, id: NodeId, state: ElementState) -> Option<bool> {
        match state {
            ElementState::Indeterminate => (self.is_input(id)
                && self.input_type_for_state(id) == "checkbox")
                .then(|| self.input_indeterminate(id)),
            ElementState::Defined => match self.custom_element_state(id) {
                CustomElementState::Uncustomized => None,
                state => Some(state == CustomElementState::Custom),
            },
            ElementState::InRange => Some(self.is_within_limits(id) == Some(true)),
            ElementState::OutOfRange => Some(self.is_within_limits(id) == Some(false)),
            ElementState::Modal => Some(self.layer_kind(id) == Some(LayerKind::Modal)),
            ElementState::PopoverOpen => Some(self.layer_kind(id) == Some(LayerKind::Popover)),
            _ => None,
        }
    }

    pub(crate) fn known_direction(&self, id: NodeId) -> TextDirection {
        match self.element_directionality(id) {
            FormDirection::Ltr => TextDirection::Ltr,
            FormDirection::Rtl => TextDirection::Rtl,
        }
    }

    fn is_input(&self, id: NodeId) -> bool {
        self.element_name(id)
            .is_some_and(|name| name.ns == markup5ever::ns!(html) && &*name.local == "input")
    }

    fn is_within_limits(&self, id: NodeId) -> Option<bool> {
        if !self.is_input(id) {
            return None;
        }
        let kind = self.input_type_for_state(id);
        let limits = |name: &str| {
            self.attribute(id, &markup5ever::ns!(), &name.into())
                .is_some_and(|bound| self.numeric_value(id, &kind, bound).is_some())
        };
        if kind != "range" && !limits("min") && !limits("max") {
            return None;
        }
        let validity = self.form_control_validity(id)?;
        let flags = validity.flags;
        validity
            .will_validate
            .then_some(!flags.range_underflow && !flags.range_overflow)
    }
}
