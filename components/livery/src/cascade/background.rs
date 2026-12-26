use crate::values::{BackgroundParts, BackgroundPositions};
use crate::{PropertyId, PropertyValue};

pub(super) fn places(places: BackgroundPositions) -> Vec<(PropertyId, PropertyValue)> {
    vec![
        (
            PropertyId::BackgroundPositionX,
            PropertyValue::PositionXList(places.x),
        ),
        (
            PropertyId::BackgroundPositionY,
            PropertyValue::PositionYList(places.y),
        ),
    ]
}

pub(super) fn longhands(parts: BackgroundParts) -> Vec<(PropertyId, PropertyValue)> {
    let mut longhands = vec![
        (
            PropertyId::BackgroundColor,
            PropertyValue::Color(parts.color),
        ),
        (
            PropertyId::BackgroundImage,
            PropertyValue::ImageList(parts.images),
        ),
    ];
    longhands.extend(places(parts.places));
    longhands.extend([
        (
            PropertyId::BackgroundSize,
            PropertyValue::BackgroundSizeList(parts.sizes),
        ),
        (
            PropertyId::BackgroundRepeat,
            PropertyValue::BackgroundRepeatList(parts.repeats),
        ),
        (
            PropertyId::BackgroundAttachment,
            PropertyValue::BackgroundAttachmentList(parts.attachments),
        ),
        (
            PropertyId::BackgroundOrigin,
            PropertyValue::BackgroundBoxList(parts.origins),
        ),
        (
            PropertyId::BackgroundClip,
            PropertyValue::BackgroundClipList(parts.clips),
        ),
    ]);
    longhands
}
