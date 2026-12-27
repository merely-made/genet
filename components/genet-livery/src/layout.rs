use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    hash::Hash,
};

use buckram::{
    AlgorithmAvailableSpace, AlgorithmKind, AlgorithmNodeId, AlgorithmSize, AlgorithmTree,
    AnonymousBoxKind, Baselines, BlockBoxSizing, BlockCornerRadii, BlockCornerRadius,
    BlockDimensions, BlockPosition as BuckramBlockPosition, BlockSizeValue, BlockStyle,
    BoxGeneration, BoxId, BoxOrigin, BoxRatio, ClearSide, CollapsedBorderGeometry, ContainingBlock,
    CssBox, DisplayInside, DisplayOutside, FloatLineConstraints, FloatReferenceBox, FloatSide,
    FlowAxes, FlowLength, FlowLengthAuto, FormattingContextKind, Fragment as TreeFragment,
    FragmentId, FragmentTree, InternalTableRole, IntrinsicSizeKind, IntrinsicSizes, LayoutResult,
    LinePair, LogicalRect, OverconstrainedInlineAlignment, PerAxis, PhysicalOffset, PhysicalRect,
    PhysicalSide, PhysicalSides, PhysicalSize, PositioningScheme, StaticEdge, StaticPosition,
    StaticPositionSource, TableCellInput, TableCellOutput, TableCellRequest, TableFragmentRole,
    TableFragments, TableGrid, TableGridInputs, TableGridLines, TableRowSpan, TableTrackInput,
    resolve_collapsed_border_geometry,
};
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};
use livery::{
    ComputedValues,
    media::{Device, ViewportSizes},
    values::{
        BorderCollapse, BorderStyle, BorderWidth, BoxSizing as CssBoxSizing, CaptionSide,
        Clear as CssClear, ColumnCount, ColumnFill, ColumnWidth, ComputedColor, ContainerType,
        ContentPosition, Display as CssDisplay, FlexBasis as CssFlexBasis,
        FlexDirection as CssFlexDirection, Float as CssFloat, FontSize, Gap as CssGap, Inset,
        Length, LengthPercentage as CssLengthPercentage, LineHeight, Margin,
        Overflow as CssOverflow, Position as CssPosition, Radius, SelfPosition,
        ShapeOutside as CssShapeOutside, Size as CssSize, VerticalAlign, WhiteSpaceCollapse,
    },
};
use taffy::{
    geometry::{Point, Rect, Size},
    prelude::{Dimension, LengthPercentage, LengthPercentageAuto},
    style::{
        BoxSizing, CalcHandle, Direction as TaffyDirection, Display, FlexBasis as TaffyFlexBasis,
        FlexDirection, Overflow, Position, Style,
    },
};

use crate::{
    InteractionStates, LegacyDescendantAlignment, StylePlane, StyleSet, TextSystem,
    box_tree::GeneratedBoxTree,
    shown_children::is_text_area,
    table_block::{commit_table_block, verify_table_block},
    table_shadow::{
        LIVE_ROOT_FONT_SIZE, PendingTable, TableShadowLedger, verify_assigned_columns,
    },
    table_wrapper::{
        anonymous_table_style, grid_style, wrapped_table_grid, wrapped_table_style, wrapper_style,
    },
    text::{InlineLayout, InlineRequest, MovedText, TextFrame},
};

mod alignment;
mod build_block;
mod build_inline;
mod containers;
mod containment;
mod controls;
mod flex_axes;
mod generated_image;
mod grid_geometry;
mod grid_input;
mod hit_testing;
mod inline_measure;
mod line_boxes;
mod multicol;
mod positioned;
mod query;
mod replay;
mod replay_damage;
mod replay_session;
#[cfg(test)]
mod replay_tests;
mod retained;
mod retained_session;
mod scroll_batch;
mod scroll_batch_admit;
mod scroll_batch_boxes;
mod scroll_batch_delta;
mod scroll_batch_format;
mod scroll_batch_shape;
#[cfg(test)]
mod scroll_batch_tests;
mod table_pass;
mod table_styles;
mod tables;
mod taffy_style;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod grid_tests;
mod text_batch;
mod transaction;
mod used_values;

use build_block::*;
use build_inline::*;
pub use containers::{
    resolve_container_query_styles, resolve_container_query_styles_with_text_system,
};
use inline_measure::*;
use positioned::*;
use replay::*;
use retained::*;
use table_pass::*;
use table_styles::*;
use tables::*;
use taffy_style::*;
use transaction::*;
pub use retained_session::{BorrowedLayoutRoute, BorrowedLayoutWork};
pub(crate) use retained_session::{formatting_damage_root, reformat_retained_root};
pub use scroll_batch_boxes::BoxSpliceRefusal;
pub use scroll_batch_delta::ScrollBatchDelta;
pub use used_values::UsedValueContext;
use used_values::PercentageBasis;
pub(crate) use used_values::used_values;
pub use transaction::{
    estimated_used_value_context, layout, layout_with_text_system,
    used_value_context_with_text_system,
};
pub(crate) use taffy_style::{
    border_width_px, length_percentage_px, line_height_px, signed_length_percentage_px,
};
pub use hit_testing::{hit_test, hit_test_all_with_scroll, hit_test_with_scroll};
pub(crate) use hit_testing::{order_modified_children, z_index_stacking_level};
pub(crate) use tables::TablePaintModel;

pub(crate) type Fragment = PhysicalRect;

#[derive(Clone, Copy, Debug)]
pub(crate) struct StickyScrollport {
    pub rect: PhysicalRect,
    pub offset: PhysicalOffset,
}

fn supports_retained_sticky_table_part(role: InternalTableRole) -> bool {
    matches!(
        role,
        InternalTableRole::Wrapper
            | InternalTableRole::Caption
            | InternalTableRole::RowGroup
            | InternalTableRole::HeaderGroup
            | InternalTableRole::FooterGroup
            | InternalTableRole::Row
            | InternalTableRole::Cell
    )
}

#[derive(Clone, Debug)]
pub struct LiveryLayout<Id> {
    borrowed_revision: u64,
    pub(crate) viewport: (f32, f32),
    page_scroll: (f32, f32),
    buckram: LayoutResult<Id>,
    text_frame: Option<TextFrame<Id>>,
    table_paint: TablePaintPlane,
    table_shadow: TableShadowLedger,
    replay: ReplayPlane,
}

pub(crate) enum RetainedRootFormatting<Id> {
    Formatted(Box<LiveryLayout<Id>>),
    PromoteParent,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LayoutError(String);

impl fmt::Display for LayoutError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl LayoutError {
    pub(crate) fn retained_state(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl Error for LayoutError {}

#[derive(Clone, Copy)]
struct TextMeasure {
    min_width: f32,
    max_width: f32,
    height: f32,
}

fn feed_line_baselines<Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    root: AlgorithmNodeId,
    line_baselines: impl Fn(&Context, AlgorithmSize<f32>) -> Baselines,
) -> bool {
    let mut found = false;
    let mut hidden = Vec::new();
    let mut stack = vec![(root, false)];
    while let Some((id, muted)) = stack.pop() {
        if id != root && tree.kind(id) == AlgorithmKind::Table {
            let rows = tree.baselines(id);
            if muted {
                hidden.push((id, rows));
                tree.set_baselines(id, Baselines::default());
            } else {
                found |= rows.first.is_some();
            }
            continue;
        }
        if let Some(context) = tree.context(id) {
            let size = tree.layout(id);
            let lines = if muted {
                Baselines::default()
            } else {
                line_baselines(context, AlgorithmSize::new(size.width, size.height))
            };
            found |= lines != Baselines::default();
            tree.set_baselines(id, lines);
            continue;
        }
        let wrapper = tree
            .children(id)
            .iter()
            .any(|child| tree.kind(*child) == AlgorithmKind::Table);
        stack.extend(tree.children(id).iter().map(|child| {
            (
                *child,
                muted || (wrapper && tree.kind(*child) != AlgorithmKind::Table),
            )
        }));
        tree.set_baselines(id, Baselines::default());
    }
    tree.propagate_declared_baselines_within(root);
    for (id, rows) in hidden {
        tree.set_baselines(id, rows);
    }
    found
}

fn measure_text_algorithm_node(
    known: AlgorithmSize<Option<f32>>,
    available: AlgorithmSize<AlgorithmAvailableSpace>,
    context: Option<&mut TextMeasure>,
) -> AlgorithmSize<f32> {
    let Some(context) = context else {
        return AlgorithmSize::new(0.0, 0.0);
    };
    let available = match available.width {
        AlgorithmAvailableSpace::Definite(size) => size,
        AlgorithmAvailableSpace::MinContent => context.min_width,
        AlgorithmAvailableSpace::MaxContent => context.max_width,
    };
    AlgorithmSize::new(
        known
            .width
            .unwrap_or(context.max_width.min(available.max(0.0))),
        known.height.unwrap_or(context.height),
    )
}

fn verify_one_table<Id>(
    pending: &PendingTable<Id>,
    live_rect_of: &impl Fn(BoxId) -> Option<Fragment>,
    ledger: &mut TableShadowLedger,
) {
    if let Some(columns) = &pending.columns {
        let assigned = columns
            .tracks
            .iter()
            .map(|column| column.size)
            .collect::<Vec<_>>();
        let live = pending
            .grid
            .columns
            .iter()
            .enumerate()
            .map(|(index, _)| {
                pending
                    .grid
                    .cells
                    .iter()
                    .find(|cell| cell.column == index && cell.column_span == 1)
                    .and_then(|cell| live_rect_of(cell.source))
                    .map(|rect| rect.width)
            })
            .collect::<Vec<_>>();
        verify_assigned_columns(pending.table, &assigned, &live, ledger);
    }
    let (Some(block), Some(grid)) = (pending.block.as_ref(), live_rect_of(pending.table)) else {
        return;
    };
    verify_table_block(
        pending.table,
        &pending.grid,
        block,
        |box_id| live_rect_of(box_id).map(|rect| (rect.y - grid.y, rect.height)),
        &mut ledger.block,
    );
}

fn is_turned(style: &BlockStyle) -> bool {
    style.flow.is_horizontal() != style.containing_flow.is_horizontal()
}

fn format_table_cell<Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    node: AlgorithmNodeId,
    request: TableCellRequest,
    edge: LinePair<f32>,
    measure: impl FnMut(
        AlgorithmSize<Option<f32>>,
        AlgorithmSize<AlgorithmAvailableSpace>,
        AlgorithmNodeId,
        Option<&mut Context>,
        Option<&FloatLineConstraints>,
    ) -> AlgorithmSize<f32>,
    line_baselines: impl Fn(&Context, AlgorithmSize<f32>) -> Baselines,
) -> TableCellOutput {
    let style = tree.block_style(node);
    let is_turned = is_turned(&style);
    let (inline, block) = if is_turned {
        (
            request.content_block_size,
            Some(request.content_inline_size),
        )
    } else {
        (
            Some(request.content_inline_size),
            request.content_block_size,
        )
    };
    tree.lay_out_content(node, inline, block, measure);
    let lines = !is_turned && feed_line_baselines(tree, node, line_baselines);
    let border_box = tree.unrounded_layout(node).height;
    let own = tree.baselines(node);
    let baselines = Baselines::new(
        own.first.map(|baseline| baseline - edge.start),
        own.last.map(|baseline| baseline - edge.start),
    )
    .filter(|_| lines && own.first.is_some())
    .unwrap_or_default();
    TableCellOutput {
        content_block_size: (border_box - edge.start - edge.end).max(0.0),
        baselines,
    }
}

fn positioned_intrinsic_sizes<Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    candidates: &[(BoxId, AlgorithmNodeId)],
    mut measure: impl FnMut(
        AlgorithmSize<Option<f32>>,
        AlgorithmSize<AlgorithmAvailableSpace>,
        AlgorithmNodeId,
        Option<&mut Context>,
        Option<&FloatLineConstraints>,
    ) -> AlgorithmSize<f32>,
) -> HashMap<BoxId, IntrinsicSizes> {
    candidates
        .iter()
        .map(|(box_id, node)| {
            let flow = tree.block_style(*node).flow;
            (
                *box_id,
                tree.content_inline_sizes(*node, flow, &mut measure),
            )
        })
        .collect()
}

type ResolvedLayout<Id> = (StylePlane<Id>, LiveryLayout<Id>);

pub fn content_box_size(style: &ComputedValues, fragment: &TreeFragment) -> (f32, f32) {
    fragment_edges(style, fragment).content_size((fragment.width, fragment.height))
}

pub fn content_box_rect(style: &ComputedValues, fragment: &TreeFragment) -> (f32, f32, f32, f32) {
    let edges = fragment_edges(style, fragment);
    let (width, height) = edges.content_size((fragment.width, fragment.height));
    (
        fragment.x + edges.border[3] + edges.padding[3],
        fragment.y + edges.border[0] + edges.padding[0],
        width,
        height,
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FragmentEdges {
    pub border: [f32; 4],
    pub padding: [f32; 4],
}

impl FragmentEdges {
    pub fn content_size(&self, (width, height): (f32, f32)) -> (f32, f32) {
        let [top, right, bottom, left] = self.padding;
        let [border_top, border_right, border_bottom, border_left] = self.border;
        (
            (width - left - right - border_left - border_right).max(0.0),
            (height - top - bottom - border_top - border_bottom).max(0.0),
        )
    }
}

pub fn fragment_edges(style: &ComputedValues, fragment: &TreeFragment) -> FragmentEdges {
    let em = crate::paint::used_font_size(style);
    let pad = |value| length_percentage_px(value, em, fragment.width);
    let padding = fragment.used_padding().unwrap_or_else(|| PhysicalSides {
        top: pad(style.padding_top.0),
        right: pad(style.padding_right.0),
        bottom: pad(style.padding_bottom.0),
        left: pad(style.padding_left.0),
    });
    let mut edges = FragmentEdges {
        border: [
            border_width_px(style.border_top_style, style.border_top_width, em),
            border_width_px(style.border_right_style, style.border_right_width, em),
            border_width_px(style.border_bottom_style, style.border_bottom_width, em),
            border_width_px(style.border_left_style, style.border_left_width, em),
        ],
        padding: [padding.top, padding.right, padding.bottom, padding.left],
    };
    for (side, present) in fragment.decoration_edges().into_iter().enumerate() {
        if !present {
            edges.border[side] = 0.0;
            edges.padding[side] = 0.0;
        }
    }
    edges
}

struct FragmentOutput<'a> {
    fragments: &'a mut FragmentTree,
    column: Option<multicol::ColumnVisit>,
}

#[derive(Clone, Copy)]
struct FragmentCursor {
    origin: Point<f32>,
    containing: Fragment,
    parent: Option<FragmentId>,
}

fn box_is_inline<Id>(boxes: &GeneratedBoxTree<Id>, box_id: BoxId) -> bool
where
    Id: Copy + Eq + Hash,
{
    let css_box = &boxes[box_id];
    css_box.display.outside == Some(DisplayOutside::Inline)
        && css_box.float == FloatSide::None
        && matches!(
            css_box.positioning,
            PositioningScheme::Static | PositioningScheme::Relative | PositioningScheme::Sticky
        )
}

fn positioned_roots_in_inline_group<Id>(boxes: &GeneratedBoxTree<Id>, roots: &[BoxId]) -> Vec<BoxId>
where
    Id: Copy + Eq + Hash,
{
    fn visit<Id>(boxes: &GeneratedBoxTree<Id>, box_id: BoxId, positioned: &mut Vec<BoxId>)
    where
        Id: Copy + Eq + Hash,
    {
        for child in boxes[box_id].children() {
            if matches!(
                boxes[*child].positioning,
                PositioningScheme::Absolute | PositioningScheme::Fixed
            ) {
                positioned.push(*child);
            } else if !crate::text::is_line_box(boxes, *child) {
                visit(boxes, *child, positioned);
            }
        }
    }

    let mut positioned = Vec::new();
    for root in roots {
        if !boxes[*root].positioning.is_in_flow() {
            positioned.push(*root);
        } else if !crate::text::is_line_box(boxes, *root) {
            visit(boxes, *root, &mut positioned);
        }
    }
    positioned
}

fn anonymous_block_style<Id>(boxes: &GeneratedBoxTree<Id>, box_id: BoxId) -> BlockStyle
where
    Id: Copy + Eq + Hash,
{
    let css_box = &boxes[box_id];
    BlockStyle {
        anonymous: css_box.display.internal_table != Some(InternalTableRole::Cell),
        ..BlockStyle::anonymous(
            table_pass::laid_out_flow(boxes, box_id),
            table_pass::laid_out_containing_flow(boxes, box_id),
        )
    }
}

fn positioned_pseudo_style<'a, Id: Copy + Eq + Hash>(
    css_box: &buckram::CssBox<Id>,
    styles: &'a StylePlane<Id>,
) -> Option<&'a ComputedValues> {
    if let BoxOrigin::Pseudo { owner, pseudo } = css_box.origin
        && matches!(
            css_box.positioning,
            PositioningScheme::Absolute | PositioningScheme::Fixed
        )
    {
        return styles.generated_style(owner, pseudo);
    }
    None
}

fn generated_box_styles<Id: Copy + Eq + Hash>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    id: BoxId,
    computed: Option<&ComputedValues>,
    parent_font_size: f32,
) -> (BlockStyle, Style) {
    if let Some(style) = computed {
        let font_size = font_size_px(&style.font_size, parent_font_size);
        (
            to_block_style(boxes, styles, id, style, font_size),
            to_taffy_style(style, boxes[id].flow, font_size),
        )
    } else {
        (
            anonymous_block_style(boxes, id),
            anonymous_taffy_style(&boxes[id]),
        )
    }
}

fn to_block_style<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    styles: &StylePlane<Id>,
    box_id: BoxId,
    computed: &ComputedValues,
    font_size: f32,
) -> BlockStyle
where
    Id: Copy + Eq + Hash,
{
    let css_box = &boxes[box_id];
    let flow = table_pass::laid_out_flow(boxes, box_id);
    let containing_flow = table_pass::laid_out_containing_flow(boxes, box_id);
    let is_a_turned_cell = css_box.display.internal_table == Some(InternalTableRole::Cell)
        && flow.is_horizontal() != containing_flow.is_horizontal();
    let size_containment = containment::size_containment(computed, css_box);
    let establishes_bfc = matches!(
        css_box.display.inside,
        Some(DisplayInside::FlowRoot | DisplayInside::Flex | DisplayInside::Grid)
    ) || matches!(
        computed.display,
        CssDisplay::InlineBlock
            | CssDisplay::Table
            | CssDisplay::InlineTable
            | CssDisplay::TableCell
            | CssDisplay::TableCaption
    ) || matches!(
        computed.position,
        CssPosition::Absolute | CssPosition::Fixed
    ) || computed.float != CssFloat::None
        || crate::is_scroll_container(computed)
        || computed.contain.has_layout()
        || computed.contain.has_paint()
        || computed.container_type != ContainerType::Normal
        || css_box.display.internal_table == Some(InternalTableRole::Wrapper)
        || (computed.column_span == livery::values::ColumnSpan::All
            && css_box.display.outside == Some(DisplayOutside::Block)
            && css_box.display.internal_table.is_none())
        || (computed.align_content.0.position != ContentPosition::Normal
            && css_box.display.inside == Some(DisplayInside::Flow));
    let monolithic = !matches!(
        css_box.display.inside,
        Some(DisplayInside::Flow | DisplayInside::FlowRoot)
    ) || css_box.display.internal_table.is_some()
        || css_box.display.outside == Some(DisplayOutside::Inline)
        || crate::is_scroll_container(computed)
        || (size_containment.width && size_containment.height);
    let shape_reference_box = shape_outside_reference_box(computed);
    let nonlinear_shape_radius = shape_outside_has_nonlinear_radius(computed);

    BlockStyle {
        anonymous: false,
        flow,
        containing_flow,
        size: BlockDimensions::new(
            block_size_value(computed.width, font_size),
            block_size_value(computed.height, font_size),
        ),
        min_size: BlockDimensions::new(
            block_size_value(computed.min_width, font_size),
            block_size_value(computed.min_height, font_size),
        ),
        max_size: BlockDimensions::new(
            block_size_value(computed.max_width, font_size),
            block_size_value(computed.max_height, font_size),
        ),
        margin: PhysicalSides {
            top: block_margin(computed.margin_top, font_size),
            right: block_margin(computed.margin_right, font_size),
            bottom: block_margin(computed.margin_bottom, font_size),
            left: block_margin(computed.margin_left, font_size),
        },
        inset: PhysicalSides {
            top: block_inset(computed.top, font_size),
            right: block_inset(computed.right, font_size),
            bottom: block_inset(computed.bottom, font_size),
            left: block_inset(computed.left, font_size),
        },
        padding: PhysicalSides {
            top: flow_length(computed.padding_top.0, font_size),
            right: flow_length(computed.padding_right.0, font_size),
            bottom: flow_length(computed.padding_bottom.0, font_size),
            left: flow_length(computed.padding_left.0, font_size),
        },
        border: PhysicalSides {
            top: border_width_px(
                computed.border_top_style,
                computed.border_top_width,
                font_size,
            ),
            right: border_width_px(
                computed.border_right_style,
                computed.border_right_width,
                font_size,
            ),
            bottom: border_width_px(
                computed.border_bottom_style,
                computed.border_bottom_width,
                font_size,
            ),
            left: border_width_px(
                computed.border_left_style,
                computed.border_left_width,
                font_size,
            ),
        },
        box_sizing: match computed.box_sizing {
            CssBoxSizing::ContentBox => BlockBoxSizing::ContentBox,
            CssBoxSizing::BorderBox => BlockBoxSizing::BorderBox,
        },
        position: match computed.position {
            CssPosition::Static => BuckramBlockPosition::Static,
            CssPosition::Relative => BuckramBlockPosition::Relative,
            CssPosition::Absolute => BuckramBlockPosition::Absolute,
            CssPosition::Fixed => BuckramBlockPosition::Fixed,
            CssPosition::Sticky => BuckramBlockPosition::Sticky,
        },
        float: match computed.float {
            CssFloat::None => FloatSide::None,
            CssFloat::Left => FloatSide::Left,
            CssFloat::Right => FloatSide::Right,
        },
        float_reference_box: shape_reference_box.unwrap_or(FloatReferenceBox::MarginBox),
        has_shape_outside_box: shape_reference_box.is_some() && !nonlinear_shape_radius,
        corner_radii: BlockCornerRadii {
            top_left: block_corner_radius(computed.border_top_left_radius, font_size),
            top_right: block_corner_radius(computed.border_top_right_radius, font_size),
            bottom_right: block_corner_radius(computed.border_bottom_right_radius, font_size),
            bottom_left: block_corner_radius(computed.border_bottom_left_radius, font_size),
        },
        clear: match computed.clear {
            CssClear::None => ClearSide::None,
            CssClear::Left => ClearSide::Left,
            CssClear::Right => ClearSide::Right,
            CssClear::Both => ClearSide::Both,
        },
        establishes_bfc,
        monolithic,
        shrink_to_fit: matches!(
            if computed.writing_mode.is_vertical() {
                computed.height
            } else {
                computed.width
            },
            CssSize::Auto
        ) && ((matches!(
            computed.display,
            CssDisplay::InlineBlock | CssDisplay::InlineGrid
        ) && css_box.display.outside == Some(DisplayOutside::Inline))
            || computed.float != CssFloat::None),
        replaced: css_box.replaced,
        aspect_ratio: box_ratio(computed),
        size_containment,
        hides_baselines: containment::hides_baselines(computed, css_box),
        has_nonlinear_lengths: block_style_has_nonlinear_lengths(computed),
        overconstrained_inline_alignment: boxes
            .origin_node(box_id)
            .and_then(|id| styles.legacy_descendant_alignment(id))
            .map(|alignment| match alignment {
                LegacyDescendantAlignment::LineLeft => OverconstrainedInlineAlignment::LineLeft,
                LegacyDescendantAlignment::Center => OverconstrainedInlineAlignment::Center,
                LegacyDescendantAlignment::LineRight => OverconstrainedInlineAlignment::LineRight,
            }),
        justify_self: buckram::SelfAlignment::default(),
        align_content: if is_a_turned_cell {
            alignment::cell_alignment(crate::table_borders::table_cell_alignment(computed))
        } else if matches!(
            css_box.display.inside,
            Some(DisplayInside::Flow | DisplayInside::FlowRoot)
        ) || css_box.display.internal_table == Some(InternalTableRole::Caption)
        {
            alignment::content_alignment(computed.align_content.0, css_box.flow)
        } else {
            buckram::ContentAlignment::default()
        },
        is_root_element: css_box.parent().is_none()
            && matches!(css_box.origin, BoxOrigin::Element(_)),
    }
}

fn shape_outside_reference_box(computed: &ComputedValues) -> Option<FloatReferenceBox> {
    match computed.shape_outside {
        CssShapeOutside::None => None,
        CssShapeOutside::MarginBox => Some(FloatReferenceBox::MarginBox),
        CssShapeOutside::BorderBox => Some(FloatReferenceBox::BorderBox),
        CssShapeOutside::PaddingBox => Some(FloatReferenceBox::PaddingBox),
        CssShapeOutside::ContentBox => Some(FloatReferenceBox::ContentBox),
    }
}

fn block_corner_radius(radius: Radius, em: f32) -> BlockCornerRadius {
    BlockCornerRadius {
        horizontal: flow_length(radius.horizontal, em),
        vertical: flow_length(radius.vertical, em),
    }
}

fn shape_outside_has_nonlinear_radius(computed: &ComputedValues) -> bool {
    shape_outside_reference_box(computed).is_some()
        && [
            computed.border_top_left_radius,
            computed.border_top_right_radius,
            computed.border_bottom_right_radius,
            computed.border_bottom_left_radius,
        ]
        .into_iter()
        .any(|radius| length_has_math(radius.horizontal) || length_has_math(radius.vertical))
}

fn block_size_value(value: CssSize, em: f32) -> BlockSizeValue {
    match value {
        CssSize::Auto => BlockSizeValue::Auto,
        CssSize::None => BlockSizeValue::None,
        CssSize::MinContent => BlockSizeValue::MinContent,
        CssSize::MaxContent => BlockSizeValue::MaxContent,
        CssSize::FitContent => BlockSizeValue::FitContent,
        CssSize::Stretch => BlockSizeValue::Stretch,
        CssSize::FitContentWithin(value) => {
            BlockSizeValue::FitContentWithin(flow_length(value, em))
        },
        CssSize::Value(value) => BlockSizeValue::Length(flow_length(value, em)),
    }
}

fn block_margin(value: Margin, em: f32) -> FlowLengthAuto {
    match value {
        Margin::Auto => FlowLengthAuto::Auto,
        Margin::Value(value) => FlowLengthAuto::Value(flow_length(value, em)),
    }
}

fn block_inset(value: Inset, em: f32) -> FlowLengthAuto {
    match value {
        Inset::Auto => FlowLengthAuto::Auto,
        Inset::Value(value) => FlowLengthAuto::Value(flow_length(value, em)),
    }
}

fn flow_length(value: CssLengthPercentage, em: f32) -> FlowLength {
    if let Some(length) = value.linear(em, 16.0) {
        return FlowLength {
            px: length.px,
            percentage: length.percentage,
            at_least: length.at_least,
            at_most: length.at_most,
        };
    }
    let px = value.to_px(em, 16.0, 0.0);
    FlowLength::new(px, value.to_px(em, 16.0, 1.0) - px)
}

fn block_style_has_nonlinear_lengths(computed: &ComputedValues) -> bool {
    let size_has_math = |size| match size {
        CssSize::FitContentWithin(value) | CssSize::Value(value) => length_has_math(value),
        CssSize::Auto
        | CssSize::None
        | CssSize::MinContent
        | CssSize::MaxContent
        | CssSize::FitContent
        | CssSize::Stretch => false,
    };
    let margin_has_math = |margin| match margin {
        Margin::Value(value) => length_has_math(value),
        Margin::Auto => false,
    };

    [
        computed.width,
        computed.height,
        computed.min_width,
        computed.min_height,
        computed.max_width,
        computed.max_height,
    ]
    .into_iter()
    .any(size_has_math)
        || [
            computed.margin_top,
            computed.margin_right,
            computed.margin_bottom,
            computed.margin_left,
        ]
        .into_iter()
        .any(margin_has_math)
        || [
            computed.padding_top.0,
            computed.padding_right.0,
            computed.padding_bottom.0,
            computed.padding_left.0,
        ]
        .into_iter()
        .any(length_has_math)
}

fn length_has_math(value: CssLengthPercentage) -> bool {
    matches!(value, CssLengthPercentage::Math(_)) && value.linear(16.0, 16.0).is_none()
}

fn algorithm_kind<Id>(css_box: &CssBox<Id>, leaf: bool) -> AlgorithmKind {
    let grid = css_box.formatting_context == Some(FormattingContextKind::Grid);
    if leaf && (css_box.replaced || !grid) {
        return AlgorithmKind::Leaf;
    }
    match (css_box.formatting_context, css_box.display.internal_table) {
        (_, Some(InternalTableRole::Grid)) => AlgorithmKind::Table,
        (Some(FormattingContextKind::Flex), _) => AlgorithmKind::Flex,
        (Some(FormattingContextKind::Grid), _) => AlgorithmKind::Grid,
        _ => AlgorithmKind::Block,
    }
}

fn wrapper_width_from_grid(grid: &Style) -> Option<Dimension> {
    let width = definite_px(grid.size.width)?;
    if grid.box_sizing == BoxSizing::BorderBox {
        return Some(Dimension::length(width));
    }
    let outside = [
        grid.padding.left,
        grid.padding.right,
        grid.border.left,
        grid.border.right,
    ]
    .into_iter()
    .map(|edge| definite_px(Dimension::from(edge)))
    .sum::<Option<f32>>()?;
    Some(Dimension::length(width + outside))
}

fn definite_px(dimension: Dimension) -> Option<f32> {
    (dimension.tag() == taffy::style::CompactLength::LENGTH_TAG).then(|| dimension.value())
}

fn wrapper_children_in_caption_order<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    wrapper: BoxId,
) -> Vec<BoxId>
where
    Id: Copy + Eq + Hash,
{
    let below = |child: BoxId| {
        boxes[child].display.internal_table == Some(InternalTableRole::Caption)
            && boxes
                .origin_node(child)
                .and_then(|node| styles.get(node))
                .is_some_and(|computed| computed.caption_side == CaptionSide::Bottom)
    };
    let children = boxes[wrapper].children();
    children
        .iter()
        .copied()
        .filter(|child| !below(*child))
        .chain(children.iter().copied().filter(|child| below(*child)))
        .collect()
}

fn wrapper_uses_logical_block_axis(style: &mut Style, flow: FlowAxes) -> bool {
    style.flex_direction = match flow.block_start() {
        PhysicalSide::Top => return false,
        PhysicalSide::Bottom => FlexDirection::ColumnReverse,
        PhysicalSide::Left => FlexDirection::Row,
        PhysicalSide::Right => FlexDirection::RowReverse,
    };
    style.display = Display::Flex;
    true
}

fn caption_horizontal_margins(computed: &ComputedValues, em: f32, basis: Option<f32>) -> f32 {
    let resolve = |margin: Margin| match margin {
        Margin::Auto => 0.0,
        Margin::Value(value) => {
            absolute_length_percentage(value, em, LIVE_ROOT_FONT_SIZE, basis.unwrap_or(0.0))
        },
    };
    resolve(computed.margin_left) + resolve(computed.margin_right)
}

fn anonymous_taffy_style<Id>(css_box: &CssBox<Id>) -> Style {
    let display = match (css_box.formatting_context, css_box.display.internal_table) {
        (Some(FormattingContextKind::Flex), _) => Display::Flex,
        (Some(FormattingContextKind::Grid), _) => Display::FlowRoot,
        _ => Display::Block,
    };
    Style {
        display,
        ..Style::default()
    }
}

fn legacy_origin_node<Id>(boxes: &GeneratedBoxTree<Id>, box_id: BoxId) -> Option<Id>
where
    Id: Copy + Eq + Hash,
{
    match boxes[box_id].origin {
        BoxOrigin::Element(node) if boxes.principal_box(node) == Some(box_id) => Some(node),
        BoxOrigin::Text(node) => Some(node),
        BoxOrigin::Element(_) | BoxOrigin::Pseudo { .. } | BoxOrigin::Anonymous { .. } => None,
    }
}


type TableFragmentPlane = HashMap<BoxId, TableFragments>;

fn collect_fragments<Id>(
    tree: &AlgorithmTree<TextMeasure, Option<BoxId>>,
    boxes: &GeneratedBoxTree<Id>,
    node: AlgorithmNodeId,
    cursor: FragmentCursor,
    tables: &TableFragmentPlane,
    output: &mut FragmentOutput<'_>,
) -> Result<(), LayoutError>
where
    Id: Copy + Eq + Hash,
{
    grid_geometry::record(tree, node, output.fragments);
    let computed = tree.layout(node);
    let static_computed = tree.static_layout(node);
    let origin = Point {
        x: cursor.origin.x + computed.x,
        y: cursor.origin.y + computed.y,
    };
    let rect = Fragment {
        x: origin.x,
        y: origin.y,
        width: computed.width,
        height: computed.height,
    };
    let mut child_parent = cursor.parent;
    {
        let source = *tree.source(node);
        let origin_node = match source {
            Some(box_id) => {
                if let Some(existing) = output
                    .fragments
                    .fragment_ids_for_box(box_id)
                    .last()
                    .copied()
                {
                    child_parent = Some(existing);
                } else {
                    let structural_parent = boxes[box_id].parent().and_then(|parent_box| {
                        output
                            .fragments
                            .fragment_ids_for_box(parent_box)
                            .last()
                            .copied()
                    });
                    let parent = structural_parent.or(cursor.parent);
                    let flow = boxes[box_id].flow;
                    let static_rect = flow.logical_rect(
                        PhysicalRect {
                            x: static_computed.x,
                            y: static_computed.y,
                            width: static_computed.width,
                            height: static_computed.height,
                        },
                        PhysicalSize {
                            width: cursor.containing.width,
                            height: cursor.containing.height,
                        },
                    );
                    let fragment = TreeFragment::from_physical(box_id, rect, flow);
                    record_static_position(
                        boxes,
                        box_id,
                        parent,
                        static_rect,
                        tree.grid_positioned_area(node),
                        output,
                    );
                    let id = output.fragments.push(
                        fragment
                            .with_baselines(fragment_baselines(tree, boxes, node, box_id, rect))
                            .with_used_margins(tree.used_margins(node))
                            .with_used_padding(tree.used_padding(node)),
                        parent,
                        parent,
                    );
                    child_parent = Some(id);
                    if let Some(emitted) = tables.get(&box_id) {
                        commit_table_structure(emitted, origin, id, output);
                    }
                }
                legacy_origin_node(boxes, box_id)
            },
            None => None,
        };
        let _ = origin_node;
    }
    for child in tree.children(node) {
        collect_fragments(
            tree,
            boxes,
            *child,
            FragmentCursor {
                origin,
                containing: rect,
                parent: child_parent,
            },
            tables,
            output,
        )?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "one recursive walk; six of the eight are context invariant across               the whole walk and the other two are the per-node cursor"
)]
fn collect_inline_fragments<Id>(
    tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    boxes: &GeneratedBoxTree<Id>,
    node: AlgorithmNodeId,
    cursor: FragmentCursor,
    tables: &TableFragmentPlane,
    output: &mut FragmentOutput<'_>,
    text_frame: &mut TextFrame<Id>,
    styles: &StylePlane<Id>,
) -> Result<(), LayoutError>
where
    Id: Copy + Eq + Hash,
{
    grid_geometry::record_boxes(tree, node, output.fragments);
    let computed = if output.column.is_some() {
        tree.unrounded_layout(node)
    } else {
        tree.layout(node)
    };
    let static_computed = tree.static_layout(node);
    let laid_out_rect = Fragment {
        x: cursor.origin.x + computed.x,
        y: cursor.origin.y + computed.y,
        width: computed.width,
        height: computed.height,
    };
    let rect = multicol::cell_origin(tree, boxes, node, output, laid_out_rect);
    let column = output.column;
    let direct_group = column.and_then(|column| column.direct_group_rect(node));
    let rect = direct_group.unwrap_or(rect);
    let source_in_column = column.map(|column| column.logical(rect));
    if let Some((column, source)) = column.zip(source_in_column)
        && let Some(result) = multicol::visit_parallel(
            tree, boxes, node, cursor, rect, column, source, tables, output, text_frame, styles,
        )
    {
        return result;
    }
    let origin = Point {
        x: rect.x,
        y: rect.y,
    };
    let formatting = tree.context(node).and_then(|context| {
        let group_width = direct_group.map_or_else(
            || context.physical_inline_size(computed.width, computed.height),
            |group| context.physical_inline_size(group.width, group.height),
        );
        let tracks = direct_group
            .is_none()
            .then(|| context.column_tracks(group_width))
            .flatten();
        let width = tracks.map_or(group_width, |tracks| tracks.inline_size);
        let layout = context.layout_for_width(width)?;
        Some((context, layout, group_width, width, tracks))
    });
    let columns = formatting.and_then(|(context, layout, _, _, tracks)| {
        multicol::line_columns(context, layout, tracks?)
    });
    let column_flow = formatting.map(|(context, ..)| boxes[context.formatting_owner].flow);
    let translated = column
        .zip(source_in_column)
        .map_or(rect, |(column, source)| column.project(source, false));
    let line_slice = column
        .zip(source_in_column)
        .filter(|_| columns.is_none())
        .map(|(column, source)| {
            (
                column.start - source.block_start,
                column.end - source.block_start,
            )
        });
    let placement = formatting.map(|(context, layout, group_width, width, _)| {
        layout.place_in_flow(
            text_frame,
            styles,
            boxes.origin_node(context.formatting_owner),
            |box_id| crate::generated_image::inline_node(boxes, box_id),
            (translated.x, translated.y),
            width,
            context
                .uses_vertical_text()
                .then_some(crate::text::VerticalTextPlacement {
                    width: direct_group.map_or(computed.width, |group| group.width),
                    columns_start_on_right: matches!(
                        context.style.writing_mode,
                        livery::values::WritingMode::VerticalRl
                            | livery::values::WritingMode::SidewaysRl
                    ),
                    turned_left: context.style.writing_mode
                        == livery::values::WritingMode::SidewaysLr,
                    inline_size: width,
                }),
            columns
                .as_ref()
                .map(|plan| crate::text::InlineColumnPlacement {
                    plan,
                    available_inline: group_width,
                    block_size: boxes[context.formatting_owner]
                        .flow
                        .logical_size(PhysicalSize {
                            width: computed.width,
                            height: computed.height,
                        })
                        .block,
                    flow: boxes[context.formatting_owner].flow,
                }),
            line_slice,
        )
    });
    let fragmentainers = columns.as_ref().zip(column_flow).and_then(|(plan, flow)| {
        let (context, ..) = formatting?;
        let owner = last_fragment_in_column(output.fragments, context.formatting_owner, column)?;
        Some(multicol::register_columns(
            output.fragments,
            owner,
            flow,
            plan,
        ))
    });
    if column.is_none()
        && let Some(placement) = &placement
        && let Some(parent) = cursor.parent
        && let Some(source) = output
            .fragments
            .get(parent)
            .map(TreeFragment::physical_rect)
    {
        for &(box_id, mut anchor) in &placement.positioned_anchors {
            anchor.x -= source.x;
            anchor.y -= source.y;
            let logical = boxes[box_id].flow.logical_rect(
                anchor,
                PhysicalSize {
                    width: source.width,
                    height: source.height,
                },
            );
            record_static_position(boxes, box_id, Some(parent), logical, None, output);
        }
    }
    let mut child_parent = cursor.parent;
    {
        let mut source_ids = if line_slice.is_some() && placement.is_some() {
            Vec::new()
        } else {
            tree.source(node).clone()
        };
        if let Some(placement) = &placement {
            source_ids.extend(placement.fragments.keys().copied());
        }
        source_ids.sort_unstable();
        source_ids.dedup();
        for box_id in source_ids {
            if let Some(existing) = last_fragment_in_column(output.fragments, box_id, column) {
                child_parent.get_or_insert(existing);
                continue;
            }
            let parent = if tree.active_column_spanner(node) {
                cursor.parent
            } else {
                boxes[box_id].parent().and_then(|parent_box| {
                    last_fragment_in_column(output.fragments, parent_box, column)
                }).or(cursor.parent)
            };
            let line_fragments = placement
                .as_ref()
                .and_then(|placement| placement.fragments.get(&box_id))
                .filter(|fragments| !fragments.is_empty())
                .map(Vec::as_slice);
            if let Some(line_fragments) = line_fragments {
                for (line_index, line_fragment) in line_fragments.iter().enumerate() {
                    let relative_line = Fragment {
                        x: line_fragment.x - cursor.origin.x,
                        y: line_fragment.y - cursor.origin.y,
                        width: line_fragment.width,
                        height: line_fragment.height,
                    };
                    let inner_column = fragmentainers
                        .as_ref()
                        .zip(columns.as_ref())
                        .zip(column_flow)
                        .and_then(|((ids, columns), flow)| {
                            let line = placement.as_ref()?.source_line(box_id, line_index)?;
                            let index = columns.column_at_block_offset(line);
                            Some((ids[index], flow))
                        });
                    let flow = inner_column.map_or(boxes[box_id].flow, |(_, flow)| flow);
                    let static_rect = flow.logical_rect(
                        relative_line,
                        PhysicalSize {
                            width: cursor.containing.width,
                            height: cursor.containing.height,
                        },
                    );
                    record_static_position(boxes, box_id, parent, static_rect, None, output);
                    let baselines = fragment_baselines(tree, boxes, node, box_id, *line_fragment);
                    let fragment = TreeFragment::from_physical(box_id, *line_fragment, flow)
                        .with_baselines(baselines);
                    let fragment_id = if let Some((fragmentainer, _)) = inner_column {
                        output.fragments.push_in_fragmentainer(
                            fragment,
                            parent,
                            parent,
                            fragmentainer,
                        )
                    } else if let Some(column) = column {
                        output.fragments.push_in_fragmentainer(
                            fragment,
                            parent,
                            Some(column.container),
                            column.id,
                        )
                    } else {
                        output.fragments.push(fragment, parent, parent)
                    };
                    child_parent.get_or_insert(fragment_id);
                }
            } else {
                let flow = boxes[box_id].flow;
                multicol::static_anchor(
                    tree, boxes, node, box_id, cursor, parent, static_computed, output,
                );
                let baselines = fragment_baselines(tree, boxes, node, box_id, rect);
                let fragment_id = if let Some((column, source)) = column.zip(source_in_column) {
                    let column = column.resume(output.fragments, box_id, source);
                    let piece = column.project(source, true);
                    let mut fragment = TreeFragment::from_physical(box_id, piece, flow)
                        .with_baselines(baselines)
                        .with_used_margins(tree.used_margins(node))
                        .with_used_padding(tree.used_padding(node));
                    let (resumed_ancestor, split_ancestor) = tree.column_slice(node);
                    if boxes.origin_node(box_id)
                        .and_then(|node| styles.get(node))
                        .is_none_or(|style| {
                            style.box_decoration_break == livery::values::BoxDecorationBreak::Slice
                        })
                    {
                        fragment = fragment.with_sliced_block_edges(
                            resumed_ancestor || source.block_start < column.start,
                            split_ancestor || source.block_start + source.block_size > column.end,
                        );
                    }
                    if source.block_start + source.block_size > column.end {
                        fragment.continuation = Some(buckram::BreakToken::ColumnFlow {
                            block_offset: column.end - source.block_start,
                            nested_content: None,
                        });
                    } else if split_ancestor {
                        fragment.continuation = Some(buckram::BreakToken::ColumnSpanner);
                    }
                    output.fragments.push_in_fragmentainer(
                        fragment,
                        parent,
                        Some(column.container),
                        column.id,
                    )
                } else {
                    output.fragments.push(
                        TreeFragment::from_physical(box_id, rect, flow)
                            .with_baselines(baselines)
                            .with_used_margins(tree.used_margins(node))
                            .with_used_padding(tree.used_padding(node)),
                        parent,
                        parent,
                    )
                };
                if let Some(emitted) = tables.get(&box_id) {
                    commit_table_structure(emitted, origin, fragment_id, output);
                }
                child_parent.get_or_insert(fragment_id);
            }
        }
    }
    if let Some(column_layout) = tree.block_columns(node)
        && (!column_layout.plan.columns.is_empty() || !column_layout.sections.is_empty())
        && let [box_id] = tree.source(node).as_slice()
        && let Some(owner) = last_fragment_in_column(output.fragments, *box_id, column)
        && (!column_layout.is_direct_inline()
            || !column_layout.direct_outer_breaks().is_empty()
            || column.is_some_and(|column| {
                column.resumes_direct_group(output.fragments, *box_id, owner)
            }))
    {
        return multicol::collect_block_columns(
            tree,
            boxes,
            node,
            *box_id,
            owner,
            rect,
            column_layout,
            tables,
            output,
            text_frame,
            styles,
        );
    }
    if tree.context(node).is_some() {
        let placed = placement.map(|placement| placement.fragments);
        return collect_line_boxes(
            tree,
            boxes,
            node,
            placed.unwrap_or_default(),
            tables,
            output.fragments,
            text_frame,
            styles,
        );
    }
    for child in tree.children(node) {
        collect_inline_fragments(
            tree,
            boxes,
            *child,
            FragmentCursor {
                origin,
                containing: rect,
                parent: child_parent,
            },
            tables,
            output,
            text_frame,
            styles,
        )?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "continues the fragment walk below a line with the walk's own inputs"
)]
fn collect_line_boxes<Id>(
    tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    boxes: &GeneratedBoxTree<Id>,
    lines: AlgorithmNodeId,
    placed: HashMap<BoxId, Vec<Fragment>>,
    tables: &TableFragmentPlane,
    fragments: &mut FragmentTree,
    text_frame: &mut TextFrame<Id>,
    styles: &StylePlane<Id>,
) -> Result<(), LayoutError>
where
    Id: Copy + Eq + Hash,
{
    for &child in tree.children(lines) {
        let [box_id] = *tree.source(child).as_slice() else {
            continue;
        };
        if placed.get(&box_id).is_none_or(Vec::is_empty) {
            continue;
        }
        let Some(id) = fragments.fragment_ids_for_box(box_id).last().copied() else {
            continue;
        };
        fragments.record_used_edges(id, tree.used_margins(child), tree.used_padding(child));
        let rect = fragments
            .get(id)
            .expect("a box found by its id is in the tree")
            .physical_rect();
        collect_inline_fragments(
            tree,
            boxes,
            child,
            FragmentCursor {
                origin: Point {
                    x: rect.x,
                    y: rect.y,
                },
                containing: rect,
                parent: Some(id),
            },
            tables,
            &mut FragmentOutput {
                fragments,
                column: None,
            },
            text_frame,
            styles,
        )?;
    }
    Ok(())
}

fn last_fragment_in_column(
    fragments: &FragmentTree,
    box_id: BoxId,
    column: Option<multicol::ColumnVisit>,
) -> Option<FragmentId> {
    let mut ids = fragments.fragment_ids_for_box(box_id).iter().copied();
    if let Some(column) = column {
        ids.rfind(|id| fragments.get(*id).and_then(TreeFragment::fragmentainer) == Some(column.id))
    } else {
        ids.next_back()
    }
}

fn build_table_grid<D>(boxes: &GeneratedBoxTree<D::NodeId>, dom: &D, grid: BoxId) -> TableGrid
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    fn visit<D>(
        boxes: &GeneratedBoxTree<D::NodeId>,
        dom: &D,
        box_id: BoxId,
        inputs: &mut TableGridInputs,
    ) where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        if let BoxOrigin::Element(node) = boxes[box_id].origin {
            match boxes[box_id].display.internal_table {
                Some(InternalTableRole::Cell) if html_element(dom, node, &["td", "th"]) => {
                    inputs.set_cell(box_id, html_cell_input(dom, node));
                },
                Some(InternalTableRole::Column) if html_element(dom, node, &["col"]) => {
                    inputs.set_column(
                        box_id,
                        TableTrackInput {
                            span: html_limited_span(html_attribute(dom, node, "span"), 1_000),
                        },
                    );
                },
                Some(InternalTableRole::ColumnGroup) if html_element(dom, node, &["colgroup"]) => {
                    inputs.set_column_group(
                        box_id,
                        TableTrackInput {
                            span: html_limited_span(html_attribute(dom, node, "span"), 1_000),
                        },
                    );
                },
                _ => {},
            }
        }
        for child in boxes[box_id].children() {
            visit(boxes, dom, *child, inputs);
        }
    }

    let mut inputs = TableGridInputs::default();
    visit(boxes, dom, grid, &mut inputs);
    TableGrid::from_box_tree(&**boxes, grid, &inputs)
}

fn html_element<D>(dom: &D, node: D::NodeId, names: &[&str]) -> bool
where
    D: LayoutDom,
{
    dom.element_name(node).is_some_and(|name| {
        name.ns.as_str() == "http://www.w3.org/1999/xhtml"
            && names
                .iter()
                .any(|candidate| name.local.as_str().eq_ignore_ascii_case(candidate))
    })
}

fn html_attribute<'dom, D>(dom: &'dom D, node: D::NodeId, local: &str) -> Option<&'dom str>
where
    D: LayoutDom,
{
    dom.attribute(node, &Namespace::from(""), &LocalName::from(local))
}

fn html_limited_span(value: Option<&str>, maximum: usize) -> usize {
    value
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| *value > 0)
        .map(|value| value.min(maximum))
        .unwrap_or(1)
}

fn html_cell_input<D>(dom: &D, node: D::NodeId) -> TableCellInput
where
    D: LayoutDom,
{
    let is_quirky = dom.quirks_mode() == layout_dom_api::QuirksMode::Quirks;
    let row_span = match html_attribute(dom, node, "rowspan")
        .and_then(|value| value.trim().parse::<usize>().ok())
    {
        Some(0) => TableRowSpan::ToEndOfGroup,
        Some(value) => TableRowSpan::Count(value.min(65_534)),
        None => TableRowSpan::Count(1),
    };
    TableCellInput {
        column_span: html_limited_span(html_attribute(dom, node, "colspan"), 1_000),
        row_span,
        keeps_width: is_quirky && html_attribute(dom, node, "nowrap").is_some(),
    }
}

fn is_collapsible_whitespace(text: &str) -> bool {
    text.chars()
        .all(|ch| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}'))
}

fn has_default_object_size_only<D>(dom: &D, id: D::NodeId) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy,
{
    dom.kind(id) == NodeKind::Element
        && dom
            .element_name(id)
            .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("iframe"))
}

const DEFAULT_OBJECT_SIZE: (f32, f32) = (300.0, 150.0);

fn stretched_by_ancestor_context<Id>(boxes: &GeneratedBoxTree<Id>, box_id: BoxId) -> bool
where
    Id: Copy + Eq + Hash,
{
    let mut parent = boxes[box_id].parent();
    while let Some(id) = parent {
        let css_box = &boxes[id];
        if matches!(css_box.origin, BoxOrigin::Anonymous { .. }) {
            parent = css_box.parent();
            continue;
        }
        return matches!(
            css_box.formatting_context,
            Some(FormattingContextKind::Flex | FormattingContextKind::Grid)
        );
    }
    false
}

fn apply_replaced_intrinsic_style<D>(
    style: &mut BlockStyle,
    dom: &D,
    id: D::NodeId,
    computed: &ComputedValues,
    image_sources: &dyn crate::ImageSourceLookup,
) -> Option<(f32, f32)>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if has_default_object_size_only(dom, id) {
        return Some(containment::natural_size_of(style, DEFAULT_OBJECT_SIZE));
    }
    let natural = replaced_intrinsic_size(dom, id, image_sources)?;
    let natural = containment::natural_size_of(style, natural);
    apply_natural_ratio(style, natural, computed);
    Some(natural)
}

fn apply_natural_ratio(
    style: &mut BlockStyle,
    (width, height): (f32, f32),
    computed: &ComputedValues,
) {
    if computed.aspect_ratio.uses_natural_ratio()
        && let Some(ratio) = BoxRatio::of_content(width / height)
    {
        style.aspect_ratio = Some(ratio);
    }
}

fn box_ratio(computed: &ComputedValues) -> Option<BoxRatio> {
    let box_sizing = match computed.box_sizing {
        CssBoxSizing::BorderBox if !computed.aspect_ratio.uses_natural_ratio() => {
            BlockBoxSizing::BorderBox
        },
        _ => BlockBoxSizing::ContentBox,
    };
    BoxRatio::new(computed.aspect_ratio.preferred_ratio()?, box_sizing)
}

fn box_edges(computed: &ComputedValues, font_size: f32, containing_width: f32) -> (f32, f32) {
    let px = |value: CssLengthPercentage| {
        absolute_length_percentage(value, font_size, 16.0, containing_width)
    };
    let edge_x = px(computed.padding_left.0)
        + px(computed.padding_right.0)
        + border_width_px(
            computed.border_left_style,
            computed.border_left_width,
            font_size,
        )
        + border_width_px(
            computed.border_right_style,
            computed.border_right_width,
            font_size,
        );
    let edge_y = px(computed.padding_top.0)
        + px(computed.padding_bottom.0)
        + border_width_px(
            computed.border_top_style,
            computed.border_top_width,
            font_size,
        )
        + border_width_px(
            computed.border_bottom_style,
            computed.border_bottom_width,
            font_size,
        );
    (edge_x, edge_y)
}

fn has_own_content<D>(dom: &D, id: D::NodeId) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy,
{
    dom.flat_children(id).any(|child| match dom.kind(child) {
        NodeKind::Element => true,
        NodeKind::Text | NodeKind::CdataSection => dom
            .text(child)
            .is_some_and(|text| text.chars().any(|c| !matches!(c, ' ' | '\t' | '\n' | '\r'))),
        _ => false,
    })
}

fn positioned_replaced_input<D>(
    dom: &D,
    id: D::NodeId,
    image_sources: &dyn crate::ImageSourceLookup,
    style: &BlockStyle,
) -> Option<buckram::ReplacedSize>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !style.replaced {
        return None;
    }
    let contained = style.size_containment;
    let natural = replaced_intrinsic_size(dom, id, image_sources)
        .or((contained.width || contained.height).then_some(DEFAULT_OBJECT_SIZE));
    let intrinsic_size = natural.map(|natural| {
        let (width, height) = containment::natural_size_of(style, natural);
        style
            .containing_flow
            .logical_size(PhysicalSize { width, height })
    });
    Some(buckram::ReplacedSize { intrinsic_size })
}

fn replaced_intrinsic_size<D>(
    dom: &D,
    id: D::NodeId,
    image_sources: &dyn crate::ImageSourceLookup,
) -> Option<(f32, f32)>
where
    D: LayoutDom,
    D::NodeId: Copy,
{
    if dom.kind(id) != NodeKind::Element {
        return None;
    }
    let local = dom.element_name(id)?.local.as_str().to_ascii_lowercase();
    if local == "canvas" {
        return Some((
            canvas_intrinsic_dimension(dom, id, "width", 300.0),
            canvas_intrinsic_dimension(dom, id, "height", 150.0),
        ));
    }
    if local != "img" {
        return None;
    }
    let source = dom.attributes(id).find_map(|attribute| {
        (attribute.name.ns.as_str().is_empty()
            && attribute.name.local.as_str().eq_ignore_ascii_case("src"))
        .then_some(attribute.value)
    })?;
    if let Some(vector) = image_sources.vector_document(source) {
        return Some(vector.intrinsic_size());
    }
    let image = image_sources.decoded_document(source)?;
    Some((image.width as f32, image.height as f32))
}

fn canvas_intrinsic_dimension<D>(dom: &D, id: D::NodeId, attribute: &str, default: f32) -> f32
where
    D: LayoutDom,
    D::NodeId: Copy,
{
    dom.attributes(id)
        .find_map(|candidate| {
            (candidate.name.ns.as_str().is_empty()
                && candidate
                    .name
                    .local
                    .as_str()
                    .eq_ignore_ascii_case(attribute))
            .then_some(candidate.value)
        })
        .and_then(crate::presentational_hints::parse_non_negative_integer_px)
        .unwrap_or(default)
}

fn collapsed_word_width(text: &str) -> usize {
    let mut maximum = 0;
    let mut current = 0;
    for character in text.chars() {
        if matches!(
            character,
            '\u{0009}' | '\u{000A}' | '\u{000C}' | '\u{000D}' | ' '
        ) {
            maximum = maximum.max(current);
            current = 0;
        } else {
            current += 1;
        }
    }
    maximum.max(current)
}

fn collapsed_text_width(text: &str) -> usize {
    let mut width = 0;
    let mut pending_space = false;
    for character in text.chars() {
        if matches!(
            character,
            '\u{0009}' | '\u{000A}' | '\u{000C}' | '\u{000D}' | ' '
        ) {
            pending_space = width != 0;
        } else {
            if pending_space {
                width += 1;
                pending_space = false;
            }
            width += 1;
        }
    }
    width
}
