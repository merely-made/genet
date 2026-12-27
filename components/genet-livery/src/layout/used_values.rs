use std::{array, iter};

use buckram::AnonymousBoxKind;
use livery::values::TransformBox;

use super::*;
use crate::scroll_geometry::is_scroll_container;

#[derive(Clone, Debug, PartialEq)]
pub struct UsedValueContext {
    pub border_box: (f32, f32),
    pub edges: FragmentEdges,
    pub margins: [f32; 4],
    pub paddings: [f32; 4],
    pub insets: [Option<f32>; 4],
    pub inline: bool,
    pub grid: Option<buckram::GridGeometry>,
}

impl UsedValueContext {
    pub fn content_box(&self) -> (f32, f32) {
        self.edges.content_size(self.border_box)
    }

    pub(crate) fn sized_box(&self, sizing: CssBoxSizing) -> Option<(f32, f32)> {
        (!self.inline).then(|| match sizing {
            CssBoxSizing::ContentBox => self.content_box(),
            CssBoxSizing::BorderBox => self.border_box,
        })
    }

    pub(crate) fn reference_box(&self, transform_box: TransformBox) -> Option<(f32, f32)> {
        (!self.inline).then(|| match transform_box {
            TransformBox::ContentBox | TransformBox::FillBox => self.content_box(),
            TransformBox::BorderBox | TransformBox::StrokeBox | TransformBox::ViewBox => {
                self.border_box
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::layout) struct PercentageBasis {
    pub(in crate::layout) inline: f32,
    pub(in crate::layout) width: Option<f32>,
    pub(in crate::layout) height: Option<f32>,
}

impl PercentageBasis {
    fn definite(flow: FlowAxes, size: PhysicalSize) -> Self {
        Self {
            inline: flow.logical_size(size).inline,
            width: Some(size.width),
            height: Some(size.height),
        }
    }

    pub(in crate::layout) fn in_flow<Id>(
        boxes: &buckram::CssBoxTree<Id>,
        styles: &StylePlane<Id>,
        fragments: &FragmentTree,
        viewport: PhysicalSize,
        box_id: BoxId,
    ) -> Self
    where
        Id: Copy + Eq + Hash,
    {
        let Some((containing, fragment)) = containing_box(boxes, box_id)
            .and_then(|id| Some((id, fragments.fragments_for_box(id).next()?)))
        else {
            return Self::definite(boxes.initial_flow(), viewport);
        };
        let style = match boxes[containing].origin {
            BoxOrigin::Element(node) => styles.get(node),
            _ => None,
        };
        let (width, height) = style.map_or((fragment.width, fragment.height), |style| {
            content_box_size(style, fragment)
        });
        let flow = boxes[containing].flow;
        let block_is_definite =
            definite_containing_block_size(boxes, styles, fragments, fragment).is_some();
        Self {
            width: (flow.is_horizontal() || block_is_definite).then_some(width),
            height: (!flow.is_horizontal() || block_is_definite).then_some(height),
            ..Self::definite(flow, PhysicalSize { width, height })
        }
    }
}

fn containing_box<Id>(boxes: &buckram::CssBoxTree<Id>, box_id: BoxId) -> Option<BoxId> {
    let mut containing = boxes[box_id].containing_block;
    while let ContainingBlock::Box(id) = containing {
        if !matches!(
            boxes[id].origin,
            BoxOrigin::Anonymous {
                kind: AnonymousBoxKind::Block | AnonymousBoxKind::Inline,
                ..
            }
        ) {
            return Some(id);
        }
        containing = boxes[id].containing_block;
    }
    None
}

fn scrollport<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    styles: &StylePlane<Id>,
    fragments: &FragmentTree,
    box_id: BoxId,
) -> Option<PhysicalSize>
where
    Id: Copy + Eq + Hash,
{
    iter::successors(boxes[box_id].parent(), |id| boxes[*id].parent()).find_map(|id| {
        let BoxOrigin::Element(node) = boxes[id].origin else {
            return None;
        };
        let style = styles
            .get(node)
            .filter(|style| is_scroll_container(style))?;
        let fragment = fragments.fragments_for_box(id).next()?;
        let (width, height) = content_box_size(style, fragment);
        Some(PhysicalSize { width, height })
    })
}

pub(crate) fn used_values<Id>(
    styles: &StylePlane<Id>,
    layout: &LiveryLayout<Id>,
    node: Id,
) -> Option<UsedValueContext>
where
    Id: Copy + Eq + Hash,
{
    let style = styles.get(node)?;
    let boxes = layout.boxes();
    let fragments = layout.fragments();
    let principal = boxes.principal_box(node)?;
    let outer = *boxes.boxes_for_node(node).first()?;
    let fragment = layout.principal_fragment(node);
    let inline = is_inline_flow(&boxes[principal]);
    if fragment.is_none() && !inline {
        return None;
    }

    let em = crate::paint::used_font_size(style);
    let viewport = PhysicalSize {
        width: layout.viewport.0,
        height: layout.viewport.1,
    };
    let scheme = boxes[outer].positioning;
    let area = fragments
        .static_position_for_box(outer)
        .filter(|_| !scheme.is_in_flow())
        .and_then(|position| containing_area(fragments, boxes, styles, layout.viewport, position));
    let basis = area.map_or_else(
        || PercentageBasis::in_flow(boxes, styles, fragments, viewport, outer),
        |area| {
            PercentageBasis::definite(
                area.flow,
                PhysicalSize {
                    width: area.rect.width,
                    height: area.rect.height,
                },
            )
        },
    );
    let (inset_width, inset_height) = if scheme == PositioningScheme::Sticky {
        let port = scrollport(boxes, styles, fragments, outer).unwrap_or(viewport);
        (Some(port.width), Some(port.height))
    } else {
        (basis.width, basis.height)
    };

    let outer_fragment = fragments.fragments_for_box(outer).next();
    let gaps = area.zip(outer_fragment).map(|(area, fragment)| {
        [
            fragment.y - area.rect.y,
            area.rect.x + area.rect.width - fragment.x - fragment.width,
            area.rect.y + area.rect.height - fragment.y - fragment.height,
            fragment.x - area.rect.x,
        ]
    });
    let insets = [style.top, style.right, style.bottom, style.left];
    let given: [Option<f32>; 4] = array::from_fn(|side| match insets[side] {
        Inset::Auto => None,
        Inset::Value(value) if value.has_percentage() => {
            let basis = if side % 2 == 0 {
                inset_height
            } else {
                inset_width
            };
            Some(signed_length_percentage_px(value, em, basis?))
        },
        Inset::Value(value) => Some(signed_length_percentage_px(value, em, 0.0)),
    });
    let opposite = |side: usize| given[(side + 2) % 4];

    let laid_out = outer_fragment
        .filter(|_| gaps.is_none())
        .and_then(|fragment| fragment.used_margins())
        .map(|margins| [margins.top, margins.right, margins.bottom, margins.left]);
    let margins = [
        style.margin_top,
        style.margin_right,
        style.margin_bottom,
        style.margin_left,
    ];
    let margins: [f32; 4] = array::from_fn(|side| match (margins[side], gaps, laid_out) {
        (Margin::Value(value), _, Some(laid_out)) if value.has_percentage() => laid_out[side],
        (Margin::Value(value), ..) => signed_length_percentage_px(value, em, basis.inline),
        (Margin::Auto, Some(gaps), _) => match (given[side], opposite(side)) {
            (Some(inset), Some(_)) => gaps[side] - inset,
            _ => 0.0,
        },
        (Margin::Auto, None, laid_out) => laid_out.map_or(0.0, |margins| margins[side]),
    });

    let paddings = [
        style.padding_top,
        style.padding_right,
        style.padding_bottom,
        style.padding_left,
    ];
    let paddings = fragment
        .and_then(|fragment| fragment.used_padding())
        .map_or_else(
            || paddings.map(|padding| length_percentage_px(padding.0, em, basis.inline)),
            |padding| [padding.top, padding.right, padding.bottom, padding.left],
        );

    Some(UsedValueContext {
        border_box: fragment.map_or((0.0, 0.0), |fragment| (fragment.width, fragment.height)),
        edges: fragment.map_or_else(FragmentEdges::default, |fragment| {
            fragment_edges(style, fragment)
        }),
        margins,
        paddings,
        insets: array::from_fn(|side| match scheme {
            PositioningScheme::Static => None,
            PositioningScheme::Sticky => given[side],
            PositioningScheme::Relative => {
                given[side].or_else(|| Some(opposite(side).map_or(0.0, |inset| 0.0 - inset)))
            },
            PositioningScheme::Absolute | PositioningScheme::Fixed => {
                given[side].or_else(|| Some(gaps?[side] - margins[side]))
            },
        }),
        inline,
        grid: layout.grid_geometry(node).cloned(),
    })
}

pub(in crate::layout) fn is_inline_flow<Id>(css_box: &CssBox<Id>) -> bool {
    css_box.display.outside == Some(DisplayOutside::Inline)
        && css_box.display.inside == Some(DisplayInside::Flow)
        && css_box.display.internal_table.is_none()
        && css_box.float == FloatSide::None
        && css_box.positioning.is_in_flow()
        && !css_box.replaced
}
