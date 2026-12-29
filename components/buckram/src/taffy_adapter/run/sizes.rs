use taffy::style::ExpandedDimension;
use taffy::{Dimension, LengthPercentageAuto};

use super::*;
use crate::LinePair;

pub(super) const NO_CONTENT: IntrinsicSizes = IntrinsicSizes {
    min_content: 0.0,
    max_content: 0.0,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Extent {
    Auto,
    Outer(f32),
    Stretch(f32),
    MinContent,
    MaxContent,
    FitContent,
    FitContentWithin(f32),
}

impl Extent {
    fn is_set(self) -> bool {
        matches!(self, Self::Outer(_) | Self::Stretch(_))
    }

    fn is_keyword(self) -> bool {
        self != Self::Auto && !self.is_set()
    }
}

#[derive(Clone, Copy)]
pub(super) struct AxisBasis {
    pub(super) horizontal: bool,
    pub(super) own: Option<f32>,
    pub(super) cross: Option<f32>,
    pub(super) known_cross: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Extents {
    preferred: Extent,
    minimum: Extent,
    maximum: Extent,
    transferred: Option<f32>,
    transferred_limits: [Option<f32>; 2],
    keeps_content: bool,
    caps_content: bool,
    pub(super) padding_border: f32,
}

impl Extents {
    pub(super) fn automatic(padding_border: f32) -> Self {
        Self {
            preferred: Extent::Auto,
            minimum: Extent::Auto,
            maximum: Extent::Auto,
            transferred: None,
            transferred_limits: [None; 2],
            keeps_content: true,
            caps_content: false,
            padding_border,
        }
    }

    pub(super) fn stretched_to(self, size: f32) -> Self {
        let stretched = |extent| match extent {
            Extent::Stretch(_) => Extent::Stretch(size),
            extent => extent,
        };
        Self {
            preferred: stretched(self.preferred),
            minimum: stretched(self.minimum),
            maximum: stretched(self.maximum),
            ..self
        }
    }

    fn by_ratio_alone(self) -> Self {
        Self {
            transferred: self.transferred,
            keeps_content: self.content_is_least(),
            ..Self::automatic(self.padding_border)
        }
    }

    fn across_flex_line(self) -> Self {
        let preferred = match self.preferred {
            Extent::Stretch(_) => self.preferred,
            _ => Extent::Auto,
        };
        Self {
            preferred,
            ..self.by_ratio_alone()
        }
    }

    fn flex_base(self) -> Self {
        Self {
            transferred: self.transferred,
            transferred_limits: self.transferred_limits,
            keeps_content: false,
            ..Self::automatic(self.padding_border)
        }
    }

    fn flex_minimum(self) -> Self {
        Self {
            transferred: self.transferred,
            transferred_limits: self.transferred_limits,
            keeps_content: self.keeps_content,
            caps_content: true,
            ..Self::automatic(self.padding_border)
        }
    }

    pub(super) fn border_boxes(self, space: f32, content: IntrinsicSizes) -> [Option<f32>; 3] {
        [
            self.preferred_box(space, content),
            self.border_box(self.minimum, space, content),
            self.border_box(self.maximum, space, content),
        ]
    }

    pub(super) fn limits_follow_content(self) -> bool {
        self.minimum.is_keyword() || self.maximum.is_keyword()
    }

    pub(super) fn limited_by(self, size: f32, content: f32) -> f32 {
        self.limited(size, content, both(content))
    }

    pub(super) fn content_is_least(self) -> bool {
        self.keeps_content && self.minimum == Extent::Auto
    }

    fn least(self, content: IntrinsicSizes) -> f32 {
        if self.content_is_least() {
            content.min_content + self.padding_border
        } else {
            0.0
        }
    }

    pub(super) fn is_min_content(self) -> bool {
        self.preferred == Extent::MinContent
    }

    pub(super) fn follows_content(self, fills: bool) -> bool {
        if self.transferred.is_some() {
            return !self.preferred.is_set() && self.content_is_least();
        }
        (self.preferred == Extent::Auto && !fills)
            || self.preferred.is_keyword()
            || self.limits_follow_content()
    }

    fn border_box(self, extent: Extent, space: f32, content: IntrinsicSizes) -> Option<f32> {
        let size = match extent {
            Extent::Auto => return None,
            Extent::Outer(size) | Extent::Stretch(size) => return Some(size),
            _ if self.transferred.is_some() => return self.transferred,
            Extent::MinContent => content.min_content,
            Extent::MaxContent => content.max_content,
            Extent::FitContent => fit(content, space),
            Extent::FitContentWithin(limit) => fit(content, limit),
        };
        Some(self.within_transferred_limits(size + self.padding_border))
    }

    fn preferred_box(self, space: f32, content: IntrinsicSizes) -> Option<f32> {
        let size = self.border_box(self.preferred, space, content)?;
        Some(if self.preferred.is_set() || self.transferred.is_none() {
            size
        } else {
            size.max(self.least(content))
        })
    }

    fn within_transferred_limits(self, size: f32) -> f32 {
        let [minimum, maximum] = self.transferred_limits;
        let size = maximum.map_or(size, |maximum| size.min(maximum));
        minimum.map_or(size, |minimum| size.max(minimum))
    }

    pub(super) fn limited(self, size: f32, space: f32, content: IntrinsicSizes) -> f32 {
        let size = self
            .border_box(self.maximum, space, content)
            .map_or(size, |maximum| size.min(maximum));
        self.border_box(self.minimum, space, content)
            .map_or(size, |minimum| size.max(minimum))
            .max(self.padding_border)
    }

    pub(super) fn used(self, space: f32, fills: bool, content: IntrinsicSizes) -> f32 {
        let automatic = || {
            let size = match self.transferred {
                Some(size) if !self.caps_content => return size.max(self.least(content)),
                Some(size) => size.max(self.least(content)),
                None if fills => space + self.padding_border,
                None => fit(content, space) + self.padding_border,
            };
            self.within_transferred_limits(size)
        };
        let size = self.preferred_box(space, content).unwrap_or_else(automatic);
        self.limited(size, space, content)
    }

    pub(super) fn used_by(self, content: f32) -> f32 {
        self.used(content, false, both(content))
    }

    pub(super) fn maximum(self, content: f32) -> Option<f32> {
        self.border_box(self.maximum, content, both(content))
    }

    pub(super) fn by_ratio(self) -> Option<f32> {
        self.transferred
    }

    fn limits_are_definite(self) -> bool {
        self.transferred.is_some() || !self.limits_follow_content()
    }

    pub(super) fn definite(self) -> Option<f32> {
        (self.preferred.is_set() && self.limits_are_definite())
            .then(|| self.used(0.0, false, NO_CONTENT))
    }

    pub(super) fn percentage_basis(self) -> Option<f32> {
        let unless_content = |limit: Extent, none| if limit.is_keyword() { none } else { limit };
        let limited = Self {
            minimum: unless_content(self.minimum, Extent::Outer(0.0)),
            maximum: unless_content(self.maximum, Extent::Auto),
            ..self
        };
        limited.definite().or(self.definite_transferred())
    }

    pub(super) fn definite_limits(self) -> LinePair<Option<f32>> {
        let set = |extent| match extent {
            Extent::Outer(size) | Extent::Stretch(size) => Some(size),
            _ => None,
        };
        let [least, most] = self.transferred_limits;
        let either = |set: Option<f32>, transferred: Option<f32>, pick: fn(f32, f32) -> f32| match (
            set,
            transferred,
        ) {
            (Some(set), Some(transferred)) => Some(pick(set, transferred)),
            (set, transferred) => set.or(transferred),
        };
        LinePair::new(
            either(set(self.minimum), least, f32::max),
            either(set(self.maximum), most, f32::min),
        )
    }

    pub(super) fn definite_transferred(self) -> Option<f32> {
        let size = self.transferred.filter(|_| !self.preferred.is_set())?;
        Some(self.limited(size, 0.0, NO_CONTENT))
    }

    pub(super) fn space_within(self, window: f32) -> f32 {
        let inside = |outer: f32| (outer - self.padding_border).max(0.0);
        if let Some(size) = self.definite().or(self.definite_transferred()) {
            return inside(size);
        }
        if !self.limits_are_definite() {
            return window;
        }
        let limited = self.limited(window + self.padding_border, 0.0, NO_CONTENT);
        inside(limited).min(window)
    }
}

fn both(size: f32) -> IntrinsicSizes {
    IntrinsicSizes {
        min_content: size,
        max_content: size,
    }
}

fn fit(content: IntrinsicSizes, space: f32) -> f32 {
    content.min_content.max(space).min(content.max_content)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct UsedEdges {
    pub(super) padding: PhysicalSides<f32>,
    pub(super) border: PhysicalSides<f32>,
    pub(super) margin: PhysicalSides<Option<f32>>,
    pub(super) open: PhysicalSides<bool>,
}

impl UsedEdges {
    pub(super) fn padding_border(&self) -> PhysicalSides<f32> {
        self.padding
            .zip_map(self.border, |padding, border| padding + border)
    }

    pub(super) fn margins(&self) -> PhysicalSides<f32> {
        self.margin.map(|margin| margin.unwrap_or(0.0))
    }

    pub(super) fn inside(&self, horizontal: bool) -> f32 {
        sum_along(self.padding_border(), horizontal)
    }

    pub(super) fn outside(&self, horizontal: bool) -> f32 {
        sum_along(self.margins(), horizontal)
    }

    pub(super) fn close_margins(&mut self, horizontal: bool) -> bool {
        let sides = if horizontal {
            [&mut self.margin.left, &mut self.margin.right]
        } else {
            [&mut self.margin.top, &mut self.margin.bottom]
        };
        let is_open = sides.iter().any(|side| side.is_none());
        for side in sides {
            side.get_or_insert(0.0);
        }
        is_open
    }

    fn outside_when_stretched(&self, horizontal: bool) -> f32 {
        let closed = self
            .margins()
            .zip_map(self.open, |margin, open| if open { 0.0 } else { margin });
        sum_along(closed, horizontal)
    }
}

fn sum_along(sides: PhysicalSides<f32>, horizontal: bool) -> f32 {
    if horizontal {
        sides.left + sides.right
    } else {
        sides.top + sides.bottom
    }
}

type Sizes = (
    crate::BlockDimensions<BlockSizeValue>,
    taffy::Size<Dimension>,
);

impl AlgorithmRun<'_> {
    pub(super) fn length(&self, value: Dimension, basis: Option<f32>) -> Option<f32> {
        match value.expand() {
            ExpandedDimension::Length(length) => Some(length),
            ExpandedDimension::Percent(share) => basis.map(|basis| share * basis),
            ExpandedDimension::Calc(value) => {
                basis.map(|basis| self.resolve_calc_value(value, basis))
            },
            _ => None,
        }
    }

    pub(super) fn used_edges(&self, id: AlgorithmNodeId, basis: f32) -> UsedEdges {
        let node = &self.tree.nodes[id.index()];
        let block = node.block_style;
        let open = self.tree.open_sides_around(id);
        let open = block.containing_flow.physical_sides(LogicalSides {
            block_start: open.start,
            block_end: open.end,
            ..LogicalSides::default()
        });
        if !block.has_nonlinear_lengths {
            return UsedEdges {
                padding: block
                    .resolved_padding(basis)
                    .map(|padding| padding.max(0.0)),
                border: block.border,
                margin: block.margin.map(|margin| margin.resolve(basis)),
                open,
            };
        }
        let length = |value: LengthPercentageAuto| self.length(value.into(), Some(basis));
        UsedEdges {
            padding: from_taffy_rect(node.style.padding)
                .map(|padding| length(padding.into()).unwrap_or(0.0).max(0.0)),
            border: block.border,
            margin: from_taffy_rect(node.style.margin).map(length),
            open,
        }
    }

    fn sizes_of(&self, id: AlgorithmNodeId) -> [Sizes; 3] {
        let node = &self.tree.nodes[id.index()];
        let block = node.block_style;
        let limits = |size: taffy::Size<LengthPercentageAuto>| size.map(Dimension::from);
        [
            (block.size, node.style.size),
            (block.min_size, limits(node.style.min_size)),
            (block.max_size, limits(node.style.max_size)),
        ]
    }

    fn outer(
        &self,
        id: AlgorithmNodeId,
        (sizes, lowered): Sizes,
        horizontal: bool,
        basis: Option<f32>,
        edges: &UsedEdges,
    ) -> Option<f32> {
        let style = self.tree.nodes[id.index()].block_style;
        let size = sizes.along(horizontal);
        if size == BlockSizeValue::Stretch {
            let basis = basis.or_else(|| self.quirks_stretch_basis(horizontal))?;
            let room = basis - edges.outside_when_stretched(horizontal);
            return Some(room.max(edges.inside(horizontal)));
        }
        let basis = basis.or_else(|| self.quirks_height_basis(style, horizontal));
        let specified = if style.has_nonlinear_lengths && matches!(size, BlockSizeValue::Length(_))
        {
            let lowered = if horizontal {
                lowered.width
            } else {
                lowered.height
            };
            self.length(lowered, basis)
        } else {
            size.resolve_definite(basis)
        };
        specified.map(|size| specified_outer_size(size, edges.inside(horizontal), style.box_sizing))
    }

    pub(super) fn outer_sizes(
        &self,
        id: AlgorithmNodeId,
        containing: PhysicalOptionalSize,
        edges: &UsedEdges,
    ) -> [crate::BlockDimensions<Option<f32>>; 3] {
        self.sizes_of(id).map(|sizes| {
            crate::BlockDimensions::new(
                self.outer(id, sizes, true, containing.width, edges),
                self.outer(id, sizes, false, containing.height, edges),
            )
        })
    }

    pub(super) fn extents(
        &self,
        id: AlgorithmNodeId,
        basis: AxisBasis,
        edges: &UsedEdges,
    ) -> Extents {
        let node = &self.tree.nodes[id.index()];
        let style = node.block_style;
        let horizontal = basis.horizontal;
        let sizes = self.sizes_of(id);
        let own = basis
            .own
            .or_else(|| self.quirks_height_basis(style, horizontal));
        let extent = |sizes: Sizes, indefinite: Extent| {
            let outer = || self.outer(id, sizes, horizontal, basis.own, edges);
            match sizes.0.along(horizontal) {
                BlockSizeValue::MinContent => Extent::MinContent,
                BlockSizeValue::MaxContent => Extent::MaxContent,
                BlockSizeValue::FitContent => Extent::FitContent,
                BlockSizeValue::FitContentWithin(limit) => limit
                    .definite_px()
                    .or_else(|| own.map(|own| limit.resolve(own)))
                    .map_or(indefinite, Extent::FitContentWithin),
                BlockSizeValue::Stretch => outer().map_or(indefinite, Extent::Stretch),
                BlockSizeValue::Length(_) => outer().map_or(indefinite, Extent::Outer),
                BlockSizeValue::Auto | BlockSizeValue::None => Extent::Auto,
            }
        };
        let padding_border = edges.inside(horizontal);
        let cross_edges = edges.inside(!horizontal);
        let ratio = style.aspect_ratio.filter(|_| !style.replaced);
        let inside = PhysicalSize {
            width: edges.inside(true),
            height: edges.inside(false),
        };
        let transfer = |cross: f32| {
            let cross = (cross - cross_edges).max(0.0);
            ratio.map(|ratio| ratio.content_size(horizontal, cross, inside) + padding_border)
        };
        let cross = |sizes| self.outer(id, sizes, !horizontal, basis.cross, edges);
        let [preferred, minimum, maximum] = sizes;
        let limits = [cross(minimum), cross(maximum)];
        let cross_size = basis.known_cross.or_else(|| {
            let size = cross(preferred)?;
            let size = limits[1].map_or(size, |maximum| size.min(maximum));
            Some(limits[0].map_or(size, |minimum| size.max(minimum)))
        });
        let overflow = node.style.overflow;
        Extents {
            preferred: extent(preferred, Extent::Auto),
            minimum: extent(minimum, Extent::Outer(0.0)),
            maximum: extent(maximum, Extent::Auto),
            transferred: cross_size.and_then(transfer),
            transferred_limits: limits.map(|limit| limit.and_then(transfer)),
            keeps_content: !if horizontal { overflow.x } else { overflow.y }.is_scroll_container(),
            caps_content: false,
            padding_border,
        }
    }

    pub(super) fn asked_extents(
        &self,
        id: AlgorithmNodeId,
        axis: AxisBasis,
        edges: &UsedEdges,
        inputs: &LayoutInput,
    ) -> Extents {
        let is_asked = match inputs.axis {
            taffy::RequestedAxis::Horizontal => axis.horizontal,
            taffy::RequestedAxis::Vertical => !axis.horizontal,
            taffy::RequestedAxis::Both => true,
        };
        let style = self.tree.nodes[id.index()].block_style;
        let extents = self.extents(id, axis, edges);
        if inputs.sizing_mode == SizingMode::InherentSize {
            return extents;
        }
        if !is_asked {
            let transferred = extents.transferred.filter(|_| axis.known_cross.is_some());
            return Extents {
                transferred,
                ..extents
            };
        }
        if inputs.sizing_mode == SizingMode::ContentSize {
            return match self.is_asked_along_flex_line(id, inputs.axis) {
                Some(true) => extents.flex_base(),
                Some(false) if style.is_limited_by_content(axis.horizontal) => extents,
                Some(false) => extents.across_flex_line(),
                None => extents.by_ratio_alone(),
            };
        }
        extents.flex_minimum()
    }

    pub(super) fn settled_style(
        &self,
        id: AlgorithmNodeId,
        containing: PhysicalOptionalSize,
        edges: &UsedEdges,
    ) -> BlockStyle {
        let style = self.tree.nodes[id.index()].block_style;
        let [size, min_size, max_size] = self.outer_sizes(id, containing, edges);
        let settle = |sizes: crate::BlockDimensions<Option<f32>>, initial: BlockSizeValue| {
            let length = |size: Option<f32>| {
                size.map_or(initial, |size| BlockSizeValue::Length(FlowLength::px(size)))
            };
            crate::BlockDimensions::new(length(sizes.width), length(sizes.height))
        };
        BlockStyle {
            size: settle(size, BlockSizeValue::Auto),
            min_size: settle(min_size, BlockSizeValue::Auto),
            max_size: settle(max_size, BlockSizeValue::None),
            box_sizing: BlockBoxSizing::BorderBox,
            margin: edges.margin.map(|margin| {
                margin.map_or(FlowLengthAuto::Auto, |margin| {
                    FlowLengthAuto::Value(FlowLength::px(margin))
                })
            }),
            padding: edges.padding.map(FlowLength::px),
            has_nonlinear_lengths: false,
            establishes_bfc: style.establishes_bfc
                || style.replaced
                || style.float != FloatSide::None
                || style.is_out_of_flow()
                || style.flow.writing_mode != style.containing_flow.writing_mode,
            ..style
        }
    }
}
