mod area;

#[cfg(test)]
mod tests;

use area::Area;

use crate::{
    BlockBoxSizing, BlockDimensions, BlockSizeValue, BlockStyle, BoxRatio, FlowLength,
    IntrinsicSizes, LogicalRect, LogicalSides, LogicalSize, PerAxis, PhysicalSize, ReplacedBox,
};

const PIXEL: f32 = 1.0;
const SAME: f32 = 0.01;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StaticEdge {
    #[default]
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedBoxInput {
    pub containing_size: LogicalSize,
    pub static_rect: LogicalRect,
    pub static_edges: PerAxis<StaticEdge>,
    pub measured_size: LogicalSize,
    pub intrinsic: PerAxis<Option<IntrinsicSizes>>,
    pub scrolls: PerAxis<bool>,
    pub replaced: Option<ReplacedSize>,
    pub is_table: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplacedSize {
    pub intrinsic_size: Option<LogicalSize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedBoxGeometry {
    pub logical_rect: LogicalRect,
    pub margin: LogicalSides<f32>,
    pub block_size_solved: bool,
    areas: PerAxis<Area>,
}

impl PositionedBoxGeometry {
    pub fn with_size(self, size: LogicalSize) -> Self {
        let inline = self.areas.inline.place(size.inline);
        let block = self.areas.block.place(size.block);
        Self {
            logical_rect: LogicalRect {
                inline_start: inline.start,
                block_start: block.start,
                inline_size: size.inline,
                block_size: size.block,
            },
            margin: LogicalSides {
                inline_start: inline.margins.start,
                inline_end: inline.margins.end,
                block_start: block.margins.start,
                block_end: block.margins.end,
            },
            ..self
        }
    }
}

pub fn solve_positioned_box(
    mut style: BlockStyle,
    input: PositionedBoxInput,
) -> PositionedBoxGeometry {
    let areas = Area::around(&style, &input);
    settle_stretched_sizes(&mut style, &areas);
    settle_keyword_sizes(&mut style);
    let measured = input.measured_size;
    let sizes = AxisSizes::of(&style, &input, &areas);
    let ratio = style.aspect_ratio.filter(|_| !style.replaced);
    let (size, block_size_solved) = if input.is_table {
        (measured, false)
    } else if let Some(ratio) = ratio {
        sizes_by_ratio(ratio, &style, measured, &areas, &sizes)
    } else {
        let size = LogicalSize {
            inline: sizes.inline.used(),
            block: sizes.block.used(),
        };
        (size, (size.block - measured.block).abs() > SAME)
    };
    PositionedBoxGeometry {
        logical_rect: LogicalRect::default(),
        margin: LogicalSides::default(),
        block_size_solved,
        areas,
    }
    .with_size(size)
}

fn settle_stretched_sizes(style: &mut BlockStyle, areas: &PerAxis<Area>) {
    let filled = |area: Area| {
        let outer = area.filled();
        BlockSizeValue::Length(FlowLength::px(match style.box_sizing {
            BlockBoxSizing::ContentBox => outer - area.padding_border,
            BlockBoxSizing::BorderBox => outer,
        }))
    };
    let (inline, block) = (filled(areas.inline), filled(areas.block));
    let (width, height) = if style.containing_flow.is_horizontal() {
        (inline, block)
    } else {
        (block, inline)
    };
    for size in [&mut style.size, &mut style.min_size, &mut style.max_size] {
        if size.width == BlockSizeValue::Stretch {
            size.width = width;
        }
        if size.height == BlockSizeValue::Stretch {
            size.height = height;
        }
    }
}

fn settle_keyword_sizes(style: &mut BlockStyle) {
    if style.aspect_ratio.is_none() || style.replaced {
        return;
    }
    let along_blocks = if style.flow.is_horizontal() {
        &mut style.size.height
    } else {
        &mut style.size.width
    };
    if along_blocks.is_keyword() {
        *along_blocks = BlockSizeValue::Auto;
    }
}

#[derive(Clone, Copy, Debug)]
struct AxisSizes {
    preferred: Option<f32>,
    automatic: f32,
    minimum: f32,
    maximum: Option<f32>,
    least_content: f32,
}

impl AxisSizes {
    fn of(style: &BlockStyle, input: &PositionedBoxInput, areas: &PerAxis<Area>) -> PerAxis<Self> {
        let horizontal = style.containing_flow.is_horizontal();
        let along = |sizes: BlockDimensions<BlockSizeValue>| {
            PerAxis::new(sizes.along(horizontal), sizes.along(!horizontal))
        };
        let (preferred, minimum, maximum) = (
            along(style.size),
            along(style.min_size),
            along(style.max_size),
        );
        let natural = input
            .replaced
            .map(|replaced| resolve_replaced_size(*style, replaced, input.containing_size))
            .unwrap_or_default();
        let one = |area: Area,
                   [preferred, minimum, maximum]: [BlockSizeValue; 3],
                   intrinsic: Option<IntrinsicSizes>,
                   natural: Option<f32>,
                   measured: f32,
                   scrolls: bool| {
            let inside = area.padding_border;
            let filled = area.filled();
            let sized = |value: BlockSizeValue| {
                let length = specified_border_box(value, area.containing, inside, style.box_sizing);
                length.or_else(|| {
                    let content = |intrinsic: IntrinsicSizes| match value {
                        BlockSizeValue::MinContent => intrinsic.min_content,
                        BlockSizeValue::MaxContent => intrinsic.max_content,
                        BlockSizeValue::FitContentWithin(limit) => {
                            intrinsic.fit_content(limit.resolve(area.containing))
                        },
                        _ => intrinsic.fit_content(filled - inside),
                    };
                    value.is_keyword().then(|| {
                        intrinsic.map_or(measured, |intrinsic| content(intrinsic) + inside)
                    })
                })
            };
            let automatic = natural.unwrap_or_else(|| {
                if area.has_both_insets() {
                    filled
                } else {
                    intrinsic.map_or(measured, |intrinsic| {
                        intrinsic.fit_content(filled - inside) + inside
                    })
                }
            });
            let keeps_content = minimum == BlockSizeValue::Auto && !scrolls;
            Self {
                preferred: sized(preferred),
                automatic,
                minimum: sized(minimum).unwrap_or(inside).max(inside),
                maximum: sized(maximum),
                least_content: intrinsic
                    .filter(|_| keeps_content)
                    .map_or(0.0, |intrinsic| intrinsic.min_content + inside),
            }
        };
        PerAxis::new(
            one(
                areas.inline,
                [preferred.inline, minimum.inline, maximum.inline],
                input.intrinsic.inline,
                natural.inline,
                input.measured_size.inline,
                input.scrolls.inline,
            ),
            one(
                areas.block,
                [preferred.block, minimum.block, maximum.block],
                input.intrinsic.block,
                natural.block,
                input.measured_size.block,
                input.scrolls.block,
            ),
        )
    }

    fn within(&self, size: f32) -> f32 {
        self.maximum
            .map_or(size, |maximum| size.min(maximum))
            .max(self.minimum)
    }

    fn used(&self) -> f32 {
        self.within(self.preferred.unwrap_or(self.automatic))
    }
}

fn sizes_by_ratio(
    ratio: BoxRatio,
    style: &BlockStyle,
    measured: LogicalSize,
    areas: &PerAxis<Area>,
    sizes: &PerAxis<AxisSizes>,
) -> (LogicalSize, bool) {
    let horizontal = style.containing_flow.is_horizontal();
    let inside = LogicalSize {
        inline: areas.inline.padding_border,
        block: areas.block.padding_border,
    };
    let edges = style.containing_flow.physical_size(inside);
    let block_for = |inline: f32| {
        ratio.content_size(!horizontal, (inline - inside.inline).max(0.0), edges) + inside.block
    };
    let inline_for = |block: f32| {
        ratio.content_size(horizontal, (block - inside.block).max(0.0), edges) + inside.inline
    };
    let inline_follows = match (sizes.inline.preferred, sizes.block.preferred) {
        (None, None) => !areas.inline.has_both_insets() && areas.block.has_both_insets(),
        (None, Some(_)) => true,
        _ => false,
    };
    if inline_follows || sizes.block.preferred.is_some() {
        let block = sizes.block.used();
        let inline = if inline_follows {
            let by_ratio = inline_for(block).max(sizes.inline.least_content);
            sizes.inline.within(by_ratio)
        } else {
            sizes.inline.used()
        };
        return (
            LogicalSize { inline, block },
            (block - measured.block).abs() > SAME,
        );
    }
    let mut inline = sizes.inline.used();
    if sizes.inline.preferred.is_none() {
        let by_ratio = block_for(inline);
        let limited = sizes.block.within(by_ratio);
        if (limited - by_ratio).abs() > SAME {
            inline = sizes.inline.within(inline_for(limited));
        }
    }
    let by_ratio = block_for(inline);
    let content_is_higher = measured.block > by_ratio + PIXEL;
    let block = sizes.block.within(if content_is_higher {
        measured.block
    } else {
        by_ratio
    });
    let solved =
        (inline - measured.inline).abs() <= PIXEL && (block - measured.block).abs() > PIXEL;
    (LogicalSize { inline, block }, solved)
}

fn resolve_replaced_size(
    style: BlockStyle,
    input: ReplacedSize,
    containing_size: LogicalSize,
) -> PerAxis<Option<f32>> {
    let flow = style.containing_flow;
    let containing = flow.physical_size(containing_size);
    let edges = flow.physical_sides(style.logical_padding_border(containing_size.inline));
    let padding_border = PhysicalSize {
        width: edges.left + edges.right,
        height: edges.top + edges.bottom,
    };
    let content = |sizes: BlockDimensions<BlockSizeValue>| {
        let content = |size: BlockSizeValue, containing, padding_border| {
            specified_border_box(size, containing, padding_border, style.box_sizing)
                .map(|size| (size - padding_border).max(0.0))
        };
        BlockDimensions::new(
            content(sizes.width, containing.width, padding_border.width),
            content(sizes.height, containing.height, padding_border.height),
        )
    };
    let natural = input.intrinsic_size.map(|size| flow.physical_size(size));
    let natural_ratio = natural.and_then(|size| BoxRatio::of_content(size.width / size.height));
    let ratio = style.aspect_ratio.or(natural_ratio);
    let preferred = content(style.size);
    let used = ReplacedBox {
        natural: natural.unwrap_or_default(),
        ratio,
        padding_border,
        preferred,
        minimum: content(style.min_size),
        maximum: content(style.max_size),
    }
    .content_size();
    let known = |own: Option<f32>, across: Option<f32>| {
        natural.is_some() || own.is_some() || (ratio.is_some() && across.is_some())
    };
    let width =
        known(preferred.width, preferred.height).then_some(used.width + padding_border.width);
    let height =
        known(preferred.height, preferred.width).then_some(used.height + padding_border.height);
    let (inline, block) = if flow.is_horizontal() {
        (width, height)
    } else {
        (height, width)
    };
    PerAxis::new(inline, block)
}

fn specified_border_box(
    value: BlockSizeValue,
    containing: f32,
    padding_border: f32,
    box_sizing: BlockBoxSizing,
) -> Option<f32> {
    value
        .resolve_definite(Some(containing))
        .map(|value| match box_sizing {
            BlockBoxSizing::ContentBox => value + padding_border,
            BlockBoxSizing::BorderBox => value,
        })
}
