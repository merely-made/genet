use crate::values::TransitionParts;
use crate::{PropertyId, PropertyValue};

pub(super) fn longhands(parts: TransitionParts) -> Vec<(PropertyId, PropertyValue)> {
    vec![
        (
            PropertyId::TransitionProperty,
            PropertyValue::TransitionProperty(parts.property),
        ),
        (
            PropertyId::TransitionDuration,
            PropertyValue::DurationList(parts.duration),
        ),
        (
            PropertyId::TransitionTimingFunction,
            PropertyValue::TimingFunctionList(parts.timing),
        ),
        (
            PropertyId::TransitionDelay,
            PropertyValue::DelayList(parts.delay),
        ),
        (
            PropertyId::TransitionBehavior,
            PropertyValue::TransitionBehaviorList(parts.behavior),
        ),
    ]
}
