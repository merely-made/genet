use super::conditions::Conditions;
use crate::media::Device;

/// A rule that defines a name, with what its place in the sheet means for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Conditional<T> {
    rule: T,
    conditions: Conditions,
    layer: Option<usize>,
}

impl<T> Conditional<T> {
    pub(super) fn new(rule: T, conditions: Conditions, layer: Option<usize>) -> Self {
        Self {
            rule,
            conditions,
            layer,
        }
    }

    pub fn rule(&self) -> &T {
        &self.rule
    }

    pub fn into_rule(self) -> T {
        self.rule
    }

    pub fn applies(&self, device: &Device) -> bool {
        self.conditions.hold_for_names(device)
    }

    pub fn is_unconditional(&self) -> bool {
        !self.conditions.read_the_device()
    }

    /// The layer around the rule in the list of its sheet.
    pub fn layer(&self) -> Option<usize> {
        self.layer
    }

    pub fn map<U>(self, map: impl FnOnce(T) -> U) -> Conditional<U> {
        Conditional {
            rule: map(self.rule),
            conditions: self.conditions,
            layer: self.layer,
        }
    }
}
