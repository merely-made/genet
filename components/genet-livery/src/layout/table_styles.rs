use buckram::{
    BlockSizeValue, BlockStyle, CollapsedTracks, ContainingBlock, DisplayOutside, FloatSide,
    FlowLength, FlowLengthAuto, InternalTableRole, LinePair, LogicalAxis, PerAxis, TableAxisStyle,
    TableCellAlignment, TableCellStyle, TableStyles, TableTrack, TableTrackGroup,
};
use livery::values::{
    FlexDirection as CssFlexDirection, OverflowPosition, TableLayout as CssTableLayout, Visibility,
};

use super::*;
use crate::{table_block::has_percentage_heights, table_borders::table_cell_alignment};

pub(in crate::layout) fn table_styles<Id, Context, Source>(
    tree: &AlgorithmTree<Context, Source>,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    pending: &PendingTable<Id>,
    flow: FlowAxes,
) -> TableStyles
where
    Id: Copy + Eq + Hash,
{
    let grid = &pending.grid;
    let computed = &pending.table_style;
    let em = pending.font_size;
    let table = table_block_style(boxes, styles, pending, flow);
    let margin = flow.logical_sides(table.margin);
    let margins = |start, end| {
        LinePair::new(start, end).map(|side| match side {
            FlowLengthAuto::Auto => FlowLength::ZERO,
            FlowLengthAuto::Value(value) => value,
        })
    };
    let spacing = |length: Length| match computed.border_collapse {
        BorderCollapse::Collapse => 0.0,
        BorderCollapse::Separate => length.unit.to_px(length.value, em, LIVE_ROOT_FONT_SIZE),
    };
    let track = |source: BoxId, axis| {
        styles
            .of_box(&boxes[source])
            .map(|style| track_style(style, font_size_px(&style.font_size, em), flow, axis))
            .unwrap_or_default()
    };
    let tracks = |tracks: &[TableTrack], axis| {
        tracks
            .iter()
            .map(|one| {
                one.source
                    .map(|source| track(source, axis))
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
    };
    let groups = |groups: &[TableTrackGroup], axis| {
        groups
            .iter()
            .map(|one| track(one.source, axis))
            .collect::<Vec<_>>()
    };
    let has_height = |computed: &ComputedValues, basis: Option<f32>| match computed.height {
        CssSize::Value(height) => basis.is_some() || !height.has_percentage(),
        CssSize::Stretch => basis.is_some(),
        _ => false,
    };
    let table_has_height = has_height(computed, pending.containing_height);
    TableStyles {
        table: TableAxisStyle::of(&table, flow),
        margins: PerAxis::new(
            margins(margin.inline_start, margin.inline_end),
            margins(margin.block_start, margin.block_end),
        ),
        spacing: PerAxis::new(
            spacing(computed.border_spacing.horizontal),
            spacing(computed.border_spacing.vertical),
        ),
        is_fixed: computed.table_layout == CssTableLayout::Fixed,
        percentages_widen: percentages_widen(boxes, styles, pending.table, flow),
        columns: tracks(&grid.columns, LogicalAxis::Inline),
        column_groups: groups(&grid.column_groups, LogicalAxis::Inline),
        rows: tracks(&grid.rows, LogicalAxis::Block),
        row_groups: groups(&grid.row_groups, LogicalAxis::Block),
        cells: grid
            .cells
            .iter()
            .zip(&pending.cell_nodes)
            .map(|(cell, node)| {
                let computed = styles.of_box(&boxes[cell.source]);
                TableCellStyle {
                    sizes: node
                        .map(|node| TableAxisStyle::of(&tree.block_style(node), flow))
                        .unwrap_or_default(),
                    alignment: if node.is_some_and(|node| is_turned(&tree.block_style(node))) {
                        TableCellAlignment::Top
                    } else {
                        computed.map(table_cell_alignment).unwrap_or_default()
                    },
                    is_unsafe: computed.is_some_and(|computed| {
                        computed.align_content.0.overflow == Some(OverflowPosition::Unsafe)
                    }),
                    contents_follow_height: (table_has_height
                        || computed.is_some_and(|computed| has_height(computed, None)))
                        && has_percentage_heights(boxes, styles, cell.source),
                }
            })
            .collect(),
        collapsed: collapsed_tracks(boxes, styles, grid),
    }
}

fn percentages_widen<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    table: BoxId,
    flow: FlowAxes,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    let mut in_flex_column = false;
    let mut inner = table;
    while let ContainingBlock::Box(outer) = boxes[inner].containing_block {
        let css_box = &boxes[outer];
        let computed = styles.of_box(css_box);
        let stacks_items = css_box.display.inside == Some(DisplayInside::Flex)
            && computed.is_some_and(|computed| {
                let is_column = matches!(
                    computed.flex_direction,
                    CssFlexDirection::Column | CssFlexDirection::ColumnReverse
                );
                is_column == (css_box.flow.is_horizontal() == flow.is_horizontal())
            });
        if matches!(
            css_box.display.inside,
            Some(DisplayInside::Flex | DisplayInside::Grid)
        ) && !stacks_items
        {
            return false;
        }
        if computed.is_some_and(|computed| has_own_size(computed, flow)) {
            return true;
        }
        in_flex_column |= stacks_items;
        let fits_contents = css_box.display.outside == Some(DisplayOutside::Inline)
            || css_box.float != FloatSide::None
            || !css_box.positioning.is_in_flow();
        if css_box.display.internal_table == Some(InternalTableRole::Cell)
            || in_flex_column && fits_contents
        {
            return false;
        }
        inner = outer;
    }
    true
}

fn has_own_size(computed: &ComputedValues, flow: FlowAxes) -> bool {
    let size = if flow.is_horizontal() {
        computed.width
    } else {
        computed.height
    };
    matches!(size, CssSize::Value(size) if !size.has_percentage())
}

fn table_block_style<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    pending: &PendingTable<Id>,
    flow: FlowAxes,
) -> BlockStyle
where
    Id: Copy + Eq + Hash,
{
    let (computed, em) = (&pending.table_style, pending.font_size);
    let mut style = to_block_style(boxes, styles, pending.table, computed, em);
    let (width, height) = (pending.containing_width, pending.containing_height);
    let sizes = [
        (&mut style.size.width, computed.width, width),
        (&mut style.min_size.width, computed.min_width, width),
        (&mut style.max_size.width, computed.max_width, width),
        (&mut style.size.height, computed.height, height),
        (&mut style.min_size.height, computed.min_height, height),
        (&mut style.max_size.height, computed.max_height, height),
    ];
    for (size, specified, basis) in sizes {
        if let (CssSize::Value(value), Some(basis)) = (specified, basis)
            && mixes_percentages(value)
        {
            *size =
                BlockSizeValue::Length(FlowLength::px(value.to_px(em, LIVE_ROOT_FONT_SIZE, basis)));
        }
    }
    style.has_nonlinear_lengths &= width.is_none();
    if computed.border_collapse == BorderCollapse::Collapse {
        let outer = pending
            .collapsed_border_metrics
            .as_ref()
            .map(|metrics| metrics.table_outer);
        style.padding = PhysicalSides::splat(FlowLength::ZERO);
        style.border = outer.map_or(PhysicalSides::splat(0.0), |outer| {
            flow.physical_sides(outer)
        });
    }
    style
}

fn track_style(
    computed: &ComputedValues,
    em: f32,
    flow: FlowAxes,
    axis: LogicalAxis,
) -> TableAxisStyle {
    let is_width = flow.is_horizontal() == (axis == LogicalAxis::Inline);
    let [preferred, minimum, maximum] = if is_width {
        [computed.width, computed.min_width, computed.max_width]
    } else {
        [computed.height, computed.min_height, computed.max_height]
    }
    .map(|size| match size {
        CssSize::Value(value) if mixes_percentages(value) => BlockSizeValue::Auto,
        CssSize::Value(CssLengthPercentage::Percentage(share)) if share <= 0.0 => {
            BlockSizeValue::Auto
        },
        size => block_size_value(size, em),
    });
    TableAxisStyle::track(preferred, minimum, maximum)
}

fn mixes_percentages(value: CssLengthPercentage) -> bool {
    matches!(
        value,
        CssLengthPercentage::Calc(_) | CssLengthPercentage::Math(_)
    ) && value.has_percentage()
}

pub(in crate::layout) fn collapsed_tracks<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &TableGrid,
) -> CollapsedTracks
where
    Id: Copy + Eq + Hash,
{
    let is_collapsed = |source: BoxId| {
        std::iter::successors(Some(source), |box_id| boxes[*box_id].parent())
            .find_map(|box_id| styles.of_box(&boxes[box_id]))
            .is_some_and(|computed| computed.visibility == Visibility::Collapse)
    };
    let tracks = |tracks: &[TableTrack], groups: &[TableTrackGroup]| {
        tracks
            .iter()
            .map(|track| {
                let group = track.group.map(|group| groups[group].source);
                track.source.is_some_and(is_collapsed) || group.is_some_and(is_collapsed)
            })
            .collect()
    };
    CollapsedTracks {
        rows: tracks(&grid.rows, &grid.row_groups),
        columns: tracks(&grid.columns, &grid.column_groups),
    }
}
