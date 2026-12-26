use super::DeclaredValue;
use super::pending::resolve_pending;
use crate::custom::CustomProperties;
use crate::{ComputedValues, PropertyId, PropertyValue};

pub fn keyframe_value(
    property: PropertyId,
    declared: &DeclaredValue,
    style: &ComputedValues,
    parent: Option<&ComputedValues>,
    custom: &CustomProperties,
) -> (PropertyId, PropertyValue) {
    let target = property.to_physical(style.writing_mode, style.direction);
    let resolved;
    let declared = match declared {
        DeclaredValue::Pending(pending) => {
            resolved = resolve_pending(pending, property, custom);
            &resolved
        },
        declared => declared,
    };
    let initial = ComputedValues::initial();
    let source = match declared {
        DeclaredValue::Value(value) => return (target, value.clone()),
        DeclaredValue::Inherit => parent.unwrap_or(initial),
        DeclaredValue::Unset if target.metadata().inherited => parent.unwrap_or(initial),
        DeclaredValue::Unset | DeclaredValue::Initial | DeclaredValue::Pending(_) => initial,
        DeclaredValue::Revert(_) => style,
    };
    (target, source.get(target))
}
