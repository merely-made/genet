use std::sync::Arc;

use super::style_rule::RuleCondition;
use crate::media::{Device, MediaQueryList};

#[derive(Clone, Debug, PartialEq)]
pub struct Conditional<T> {
    rule: T,
    media: Arc<[MediaQueryList]>,
}

impl<T> Conditional<T> {
    pub fn rule(&self) -> &T {
        &self.rule
    }

    pub fn into_rule(self) -> T {
        self.rule
    }

    pub fn applies(&self, device: &Device) -> bool {
        self.media.iter().all(|media| media.matches(device))
    }

    pub fn is_unconditional(&self) -> bool {
        self.media.is_empty()
    }

    pub fn map<U>(self, map: impl FnOnce(T) -> U) -> Conditional<U> {
        Conditional {
            rule: map(self.rule),
            media: self.media,
        }
    }
}

impl<T: Clone> Conditional<T> {
    pub(super) fn new(rule: &T, conditions: &[RuleCondition]) -> Self {
        Self {
            rule: rule.clone(),
            media: conditions
                .iter()
                .filter_map(|condition| match condition {
                    RuleCondition::Media(media) => Some(media.clone()),
                    RuleCondition::Container(_) => None,
                })
                .collect(),
        }
    }
}
