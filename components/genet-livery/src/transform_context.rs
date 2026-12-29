use livery::{
    ComputedValues,
    values::{Display, Float, Perspective, Position, Rotate, Scale, TransformStyle, Translate},
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct TransformContextFacts {
    own_transform: bool,
    perspective: bool,
    preserves_3d: bool,
    filter: bool,
    backdrop_filter: bool,
}

impl TransformContextFacts {
    pub(crate) fn for_box(style: &ComputedValues, replaced: bool, flex_grid_item: bool) -> Self {
        let blockified = flex_grid_item
            || matches!(style.position, Position::Absolute | Position::Fixed)
            || style.float != Float::None;
        let transformable = match style.display {
            Display::None | Display::Contents => false,
            Display::INLINE => replaced || blockified,
            Display::Part(livery::values::TablePart::Column)
            | Display::Part(livery::values::TablePart::ColumnGroup) => replaced,
            _ => true,
        };
        Self {
            own_transform: transformable
                && (!style.transform.is_none()
                    || style.rotate != Rotate::None
                    || style.scale != Scale::None
                    || style.translate != Translate::None),
            perspective: transformable && style.perspective != Perspective::None,
            preserves_3d: transformable && style.transform_style == TransformStyle::Preserve3d,
            filter: !matches!(style.display, Display::None | Display::Contents)
                && !style.filter.is_none(),
            backdrop_filter: !matches!(style.display, Display::None | Display::Contents)
                && !style.backdrop_filter.is_none(),
        }
    }

    pub(crate) fn paints_own_transform(self) -> bool {
        self.own_transform
    }

    pub(crate) fn provides_perspective(self) -> bool {
        self.perspective
    }

    pub(crate) fn preserves_3d(self) -> bool {
        self.preserves_3d
    }

    pub(crate) fn establishes_stacking_context(self) -> bool {
        self.own_transform || self.perspective || self.preserves_3d || self.backdrop_filter
    }

    pub(crate) fn establishes_positioned_containing_block(self) -> bool {
        self.establishes_stacking_context() || self.filter
    }
}
