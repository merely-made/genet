use crate::QuirksElement;

use super::super::quirks::QuirksSpace;
use super::sizes::UsedEdges;
use super::*;

impl AlgorithmRun<'_> {
    pub(super) fn quirks_floor(
        &self,
        style: BlockStyle,
        edges: &UsedEdges,
        margins: Option<BlockMarginState>,
    ) -> Option<f32> {
        let across = !style.flow.is_horizontal();
        if style.size.along(across) != BlockSizeValue::Auto {
            return None;
        }
        let along = |width, height| if across { width } else { height };
        let area = match style.quirks.element {
            QuirksElement::Document => Some(along(
                self.initial_containing_block.width,
                self.initial_containing_block.height,
            )),
            QuirksElement::Body => {
                let html = self.quirks.html_content;
                if across { html.width } else { html.height }
            },
            QuirksElement::None | QuirksElement::Other => None,
        }?;
        area.is_finite().then(|| {
            let outside = margins.map_or_else(
                || edges.outside(across),
                |margins| margins.block_start.resolve() + margins.block_end.resolve(),
            );
            (area - outside).max(edges.inside(across))
        })
    }

    pub(super) fn quirks_inside_block(
        &self,
        style: BlockStyle,
        column_context: bool,
        inline: f32,
        definite: Option<f32>,
        floor: Option<f32>,
    ) -> QuirksSpace {
        let role = style.quirks.element;
        if role == QuirksElement::None && !style.anonymous {
            return QuirksSpace::default();
        }
        let block = definite.or(floor);
        let html_content = if role == QuirksElement::Document {
            physical_optional_size(
                style.flow,
                LogicalOptionalSize {
                    inline: Some(inline),
                    block,
                },
            )
        } else {
            PhysicalOptionalSize::default()
        };
        let traverses =
            !column_context && !style.is_out_of_flow() && style.size.height == BlockSizeValue::Auto;
        let percentage_height = if style.flow.is_horizontal() && !column_context {
            block.or_else(|| traverses.then_some(self.quirks.percentage_height).flatten())
        } else {
            None
        };
        let body_stretch = if role == QuirksElement::Body {
            floor.map(|size| (!style.flow.is_horizontal(), size))
        } else if style.anonymous {
            self.quirks.body_stretch
        } else {
            None
        };
        QuirksSpace {
            percentage_height,
            html_content,
            body_stretch,
        }
    }

    pub(super) fn quirks_height_basis(&self, style: BlockStyle, horizontal: bool) -> Option<f32> {
        (!horizontal && style.quirks.percentage_height)
            .then_some(self.quirks.percentage_height)
            .flatten()
    }

    pub(super) fn quirks_stretch_basis(&self, horizontal: bool) -> Option<f32> {
        let (axis, size) = self.quirks.body_stretch?;
        (axis == horizontal).then_some(size)
    }
}
