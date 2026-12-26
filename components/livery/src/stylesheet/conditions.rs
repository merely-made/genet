use std::sync::Arc;

use super::container::{ContainerQuery, ContainerSnapshot};
use crate::media::{Device, MediaQueryList};
use crate::values::MissingLengths;

/// The queries around a rule. All of them have to hold for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conditions(Option<Arc<[RuleCondition]>>);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum RuleCondition {
    Media(MediaQueryList),
    Container(ContainerQuery),
}

impl FromIterator<RuleCondition> for Conditions {
    fn from_iter<I: IntoIterator<Item = RuleCondition>>(conditions: I) -> Self {
        let conditions: Arc<[_]> = conditions.into_iter().collect();
        Self((!conditions.is_empty()).then_some(conditions))
    }
}

impl Conditions {
    fn iter(&self) -> impl Iterator<Item = &RuleCondition> {
        self.0.iter().flat_map(|conditions| conditions.iter())
    }

    pub(super) fn and(&self, condition: RuleCondition) -> Self {
        self.iter()
            .cloned()
            .chain(std::iter::once(condition))
            .collect()
    }

    pub fn hold(&self, device: &Device, containers: &[ContainerSnapshot]) -> bool {
        self.iter().all(|condition| match condition {
            RuleCondition::Media(media) => media.matches(device),
            RuleCondition::Container(query) => query.matches(containers, device),
        })
    }

    /// Whether they hold for a rule that defines a name, such as `@keyframes` or `@layer`.
    /// Container queries don't restrict those.
    pub fn hold_for_names(&self, device: &Device) -> bool {
        self.iter().all(|condition| match condition {
            RuleCondition::Media(media) => media.matches(device),
            RuleCondition::Container(_) => true,
        })
    }

    pub fn read_the_device(&self) -> bool {
        self.iter()
            .any(|condition| matches!(condition, RuleCondition::Media(_)))
    }

    pub fn read_containers(&self) -> bool {
        self.iter()
            .any(|condition| matches!(condition, RuleCondition::Container(_)))
    }

    pub(super) fn container_query_lengths(&self) -> MissingLengths {
        self.iter()
            .filter_map(|condition| match condition {
                RuleCondition::Container(query) => Some(query.relative_lengths()),
                RuleCondition::Media(_) => None,
            })
            .fold(MissingLengths::default(), MissingLengths::union)
    }
}
