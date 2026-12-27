use css_flow::LogicalAxis;

use super::lines::{LinePair, PerAxis, other_axis};
use crate::block::{BlockBoxSizing, BlockSizeValue, FlowLength, FlowLengthAuto};
use crate::{BoxRatio, PhysicalSize};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemRatio {
    pub ratio: BoxRatio,
    pub inline_is_horizontal: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemBox {
    pub size: PerAxis<BlockSizeValue>,
    pub min_size: PerAxis<BlockSizeValue>,
    pub max_size: PerAxis<BlockSizeValue>,
    pub margin: PerAxis<LinePair<FlowLengthAuto>>,
    pub padding: PerAxis<LinePair<FlowLength>>,
    pub border: PerAxis<LinePair<f32>>,
    pub box_sizing: BlockBoxSizing,
    pub ratio: Option<ItemRatio>,
    pub replaced: bool,
    pub compressible: bool,
    pub scroll_container: PerAxis<bool>,
}

impl Default for ItemBox {
    fn default() -> Self {
        let auto = PerAxis::new(BlockSizeValue::Auto, BlockSizeValue::Auto);
        Self {
            size: auto,
            min_size: auto,
            max_size: PerAxis::new(BlockSizeValue::None, BlockSizeValue::None),
            margin: PerAxis::new(
                LinePair::new(FlowLengthAuto::ZERO, FlowLengthAuto::ZERO),
                LinePair::new(FlowLengthAuto::ZERO, FlowLengthAuto::ZERO),
            ),
            padding: PerAxis::default(),
            border: PerAxis::default(),
            box_sizing: BlockBoxSizing::ContentBox,
            ratio: None,
            replaced: false,
            compressible: false,
            scroll_container: PerAxis::default(),
        }
    }
}

pub(crate) fn or_zero(length: FlowLength, basis: Option<f32>) -> f32 {
    length.resolve(basis.unwrap_or(0.0))
}

pub(crate) fn resolve_size(value: BlockSizeValue, basis: Option<f32>) -> Option<f32> {
    value.resolve_definite(basis)
}

#[derive(Clone, Copy)]
pub(crate) struct ItemArea {
    pub size: PerAxis<Option<f32>>,
    pub margins: PerAxis<f32>,
}

pub(crate) fn is_sizing_keyword(value: BlockSizeValue) -> bool {
    value.is_keyword()
}

pub(crate) fn follows_area(value: BlockSizeValue) -> bool {
    match value {
        BlockSizeValue::Length(length) | BlockSizeValue::FitContentWithin(length) => {
            length.has_percentage()
        },
        value => value == BlockSizeValue::Stretch,
    }
}

pub(crate) fn clamp(value: f32, min: Option<f32>, max: Option<f32>) -> f32 {
    let value = max.map_or(value, |max| value.min(max));
    min.map_or(value, |min| value.max(min))
}

pub(crate) fn add(value: Option<f32>, extra: f32) -> Option<f32> {
    value.map(|value| value + extra)
}

impl ItemBox {
    pub(crate) fn by_ratio(
        &self,
        axis: LogicalAxis,
        across: f32,
        padding_border: PerAxis<f32>,
    ) -> Option<f32> {
        let ItemRatio {
            ratio,
            inline_is_horizontal,
        } = self.ratio?;
        let edges = if inline_is_horizontal {
            PhysicalSize {
                width: padding_border.inline,
                height: padding_border.block,
            }
        } else {
            PhysicalSize {
                width: padding_border.block,
                height: padding_border.inline,
            }
        };
        let across = (across - padding_border.copied(other_axis(axis))).max(0.0);
        let horizontal = (axis == LogicalAxis::Inline) == inline_is_horizontal;
        Some(ratio.content_size(horizontal, across, edges) + padding_border.copied(axis))
    }

    pub(crate) fn padding_border(&self, inline_basis: Option<f32>) -> PerAxis<f32> {
        let sum = |axis: LogicalAxis| {
            let padding = self.padding.get(axis);
            let border = self.border.get(axis);
            or_zero(padding.start, inline_basis)
                + or_zero(padding.end, inline_basis)
                + border.start
                + border.end
        };
        PerAxis::new(sum(LogicalAxis::Inline), sum(LogicalAxis::Block))
    }

    pub(crate) fn sizing_adjustment(&self, inline_basis: Option<f32>) -> PerAxis<f32> {
        match self.box_sizing {
            BlockBoxSizing::ContentBox => self.padding_border(inline_basis),
            BlockBoxSizing::BorderBox => PerAxis::default(),
        }
    }

    pub(crate) fn border_box(
        &self,
        values: PerAxis<BlockSizeValue>,
        area: ItemArea,
        adjustment: PerAxis<f32>,
    ) -> PerAxis<Option<f32>> {
        let along = |axis: LogicalAxis| {
            let basis = area.size.copied(axis);
            match values.copied(axis) {
                BlockSizeValue::Stretch => {
                    basis.map(|basis| (basis - area.margins.copied(axis)).max(0.0))
                },
                value => add(resolve_size(value, basis), adjustment.copied(axis)),
            }
        };
        PerAxis::new(along(LogicalAxis::Inline), along(LogicalAxis::Block))
    }

    pub(crate) fn margins(
        &self,
        axis: LogicalAxis,
        inline_basis: Option<f32>,
    ) -> LinePair<Option<f32>> {
        self.margin.get(axis).map(|margin| match margin {
            FlowLengthAuto::Auto => None,
            FlowLengthAuto::Value(length) => Some(or_zero(length, inline_basis)),
        })
    }
}
