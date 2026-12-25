use super::{Declaration, DeclarationBlock, DeclaredValue, invalid_shorthand};
use crate::values::read::whole;
use crate::values::{
    AlignContent, AlignItems, AlignSelf, ContentAlignment, ContentPosition, Gap, JustifyContent,
    JustifyItems, JustifySelf, SelfAlignment, SelfPosition,
};
use crate::{ComputedValues, PropertyId, PropertyValue, ShorthandId};

pub(super) fn expand(
    block: &mut DeclarationBlock,
    shorthand: ShorthandId,
    value: &str,
    important: bool,
) {
    let Some(values) = longhands(shorthand, value) else {
        return invalid_shorthand(block, shorthand, value);
    };
    block
        .declarations
        .extend(values.map(|(property, value)| Declaration {
            property,
            value: DeclaredValue::Value(value),
            important,
        }));
}

fn longhands(shorthand: ShorthandId, value: &str) -> Option<[(PropertyId, PropertyValue); 2]> {
    whole(value, |parser| {
        Some(match shorthand {
            ShorthandId::Gap => {
                let rows = crate::values::read::value::<Gap>(parser)?;
                let columns = if parser.is_exhausted() {
                    rows
                } else {
                    crate::values::read::value(parser)?
                };
                [
                    (PropertyId::RowGap, PropertyValue::Gap(rows)),
                    (PropertyId::ColumnGap, PropertyValue::Gap(columns)),
                ]
            },
            ShorthandId::PlaceContent => {
                let align = AlignContent::read(parser)?;
                let justify = if parser.is_exhausted() {
                    JustifyContent(match align.0.position {
                        ContentPosition::Baseline | ContentPosition::LastBaseline => {
                            ContentAlignment::of(ContentPosition::Start)
                        },
                        _ => align.0,
                    })
                } else {
                    JustifyContent::read(parser)?
                };
                [
                    (PropertyId::AlignContent, PropertyValue::AlignContent(align)),
                    (
                        PropertyId::JustifyContent,
                        PropertyValue::JustifyContent(justify),
                    ),
                ]
            },
            ShorthandId::PlaceItems => {
                let align = AlignItems::read(parser)?;
                let justify = if parser.is_exhausted() {
                    JustifyItems::Alignment(align.0)
                } else {
                    JustifyItems::read(parser)?
                };
                [
                    (PropertyId::AlignItems, PropertyValue::AlignItems(align)),
                    (
                        PropertyId::JustifyItems,
                        PropertyValue::JustifyItems(justify),
                    ),
                ]
            },
            ShorthandId::PlaceSelf => {
                let align = AlignSelf::read(parser)?;
                let justify = if parser.is_exhausted() {
                    JustifySelf(align.0)
                } else {
                    JustifySelf::read(parser)?
                };
                [
                    (PropertyId::AlignSelf, PropertyValue::AlignSelf(align)),
                    (PropertyId::JustifySelf, PropertyValue::JustifySelf(justify)),
                ]
            },
            _ => return None,
        })
    })
}

impl ComputedValues {
    pub fn compute_alignment(&mut self, parent: Option<&Self>) {
        self.align_content = self.align_content.computed();
        self.justify_content = self.justify_content.computed();
        self.align_items = self.align_items.computed();
        self.align_self = self.align_self.computed();
        self.justify_self = self.justify_self.computed();
        self.justify_items = self
            .justify_items
            .computed(parent.map(|parent| parent.justify_items));
    }

    pub fn legacy_alignment(&self) -> Option<SelfPosition> {
        match self.justify_items {
            JustifyItems::Legacy(position) => position,
            JustifyItems::Alignment(_) => None,
        }
    }

    pub fn used_align_self(&self, parent: Option<&Self>) -> SelfAlignment {
        match self.align_self.0 {
            SelfAlignment::AUTO => parent.map_or(SelfAlignment::NORMAL, |parent| parent.align_items.0),
            alignment => alignment,
        }
    }

    pub fn used_justify_self(&self, parent: Option<&Self>) -> SelfAlignment {
        match self.justify_self.0 {
            SelfAlignment::AUTO => parent.map_or(SelfAlignment::NORMAL, |parent| {
                parent.justify_items.alignment()
            }),
            alignment => alignment,
        }
    }
}
