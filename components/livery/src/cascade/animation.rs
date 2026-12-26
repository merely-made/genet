use crate::values::AnimationParts;
use crate::{PropertyId, PropertyValue};

pub(super) fn longhands(parts: AnimationParts) -> Vec<(PropertyId, PropertyValue)> {
    vec![
        (
            PropertyId::AnimationDuration,
            PropertyValue::AnimationDurationList(parts.durations),
        ),
        (
            PropertyId::AnimationTimingFunction,
            PropertyValue::TimingFunctionList(parts.timings),
        ),
        (
            PropertyId::AnimationDelay,
            PropertyValue::DelayList(parts.delays),
        ),
        (
            PropertyId::AnimationIterationCount,
            PropertyValue::AnimationIterationCountList(parts.counts),
        ),
        (
            PropertyId::AnimationDirection,
            PropertyValue::AnimationDirectionList(parts.directions),
        ),
        (
            PropertyId::AnimationFillMode,
            PropertyValue::AnimationFillModeList(parts.fills),
        ),
        (
            PropertyId::AnimationPlayState,
            PropertyValue::AnimationPlayStateList(parts.plays),
        ),
        (
            PropertyId::AnimationName,
            PropertyValue::AnimationNameList(parts.names),
        ),
    ]
}
