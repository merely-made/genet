use std::hash::Hash;

use buckram::{
    AlgorithmKind, AlgorithmLayout, AlgorithmNodeId, AlgorithmTree, BoxId, BoxOrigin,
    CellBlockOffsets, CollapsedBorderMetrics, FlowAxes, InternalTableRole, TableBlockBorderMetrics,
    TableBlockConstraint, TableBlockDeferral, TableBlockLayout, TableBlockSizingInput,
    TableBoxSizing, TableCellBlockStyle, TableCellFormatter, TableCellLayoutInput,
    TableCellLayoutOutput, TableCollapsedBlockMetrics, TableGrid, TableInlineSizingError,
    TableInlineSizingResult, TableRowLayoutError, TableSeparatedBlockMetrics, TableTrackVisibility,
    layout_table_block,
};
use livery::{
    ComputedValues,
    values::{BorderCollapse, Size},
};

use crate::{
    StylePlane,
    box_tree::GeneratedBoxTree,
    table_shadow::LIVE_ROOT_FONT_SIZE,
    table_sizing::{
        block_size_constraint, collapsed_cell_block_style, collapsed_cell_inline_style,
        table_cell_block_style, table_cell_inline_style,
    },
};

#[derive(Clone, Debug, PartialEq)]
pub enum TableBlockSkip {
    Deferred(TableBlockDeferral),
    DeferredInLowering(TableInlineSizingError),
    IncompleteCells,
    IncompleteRowGroup,
    Error(TableRowLayoutError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableBlockQuantity {
    CellBlockStart,
    CellBlockSize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableBlockDivergence {
    pub table: BoxId,
    pub cell: BoxId,
    pub quantity: TableBlockQuantity,
    pub buckram: f32,
    pub livery: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableBlockLedger {
    pub laid_out: usize,
    pub relaid_out: usize,
    pub verified: usize,
    pub agreed: usize,
    pub divergences: Vec<TableBlockDivergence>,
    pub skipped: Vec<(BoxId, TableBlockSkip)>,
}

impl TableBlockLedger {
    pub fn merge(&mut self, other: Self) {
        self.laid_out += other.laid_out;
        self.relaid_out += other.relaid_out;
        self.verified += other.verified;
        self.agreed += other.agreed;
        self.divergences.extend(other.divergences);
        self.skipped.extend(other.skipped);
    }

    pub(crate) fn remap_box_ids(&mut self, mut id_of: impl FnMut(BoxId) -> BoxId) {
        for divergence in &mut self.divergences {
            divergence.table = id_of(divergence.table);
            divergence.cell = id_of(divergence.cell);
        }
        for (table, _) in &mut self.skipped {
            *table = id_of(*table);
        }
    }

    fn skip(&mut self, table: BoxId, reason: TableBlockSkip) {
        self.skipped.push((table, reason));
    }

    pub fn deferral_count(&self, deferral: TableBlockDeferral) -> usize {
        self.skipped
            .iter()
            .filter(|(_, skip)| matches!(skip, TableBlockSkip::Deferred(one) if *one == deferral))
            .count()
    }
}

pub(crate) struct CellBlockInput {
    pub style: TableCellBlockStyle,
    pub inline_offsets: f32,
}

pub(crate) struct TableBlockInputs {
    pub cells: Vec<CellBlockInput>,
    pub rows: Vec<TableBlockConstraint>,
    pub row_groups: Vec<TableBlockConstraint>,
    pub table_constraint: TableBlockConstraint,
    pub table_box_sizing: TableBoxSizing,
    pub border_metrics: TableBlockBorderMetrics,
    pub inline_spacing: f32,
    pub track_visibility: TableTrackVisibility,
}

#[expect(clippy::too_many_arguments, reason = "one call site per route")]
pub(crate) fn table_block_inputs<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &TableGrid,
    table: BoxId,
    computed: &ComputedValues,
    collapsed_border_metrics: Option<&CollapsedBorderMetrics>,
    font_size: f32,
    containing_block_size: Option<f32>,
    ledger: &mut TableBlockLedger,
) -> Option<TableBlockInputs>
where
    Id: Copy + Eq + Hash,
{
    let axes = FlowAxes::HORIZONTAL_LTR;
    let root = LIVE_ROOT_FONT_SIZE;
    let style_of = |source: BoxId| {
        boxes
            .origin_node(source)
            .and_then(|node| styles.get(node))
            .cloned()
    };

    let border_metrics = match computed.border_collapse {
        BorderCollapse::Collapse => {
            let metrics = collapsed_border_metrics
                .expect("an assigned collapsed table retains its winner-derived metrics");
            let table_style = match table_cell_block_style(computed, axes, font_size, root) {
                Ok(style) => style,
                Err(error) => {
                    ledger.skip(table, TableBlockSkip::DeferredInLowering(error));
                    return None;
                },
            };
            let values = [
                table_style.offsets.padding_start,
                table_style.offsets.padding_end,
                metrics.table_outer.block_start,
                metrics.table_outer.block_end,
            ];
            if !values
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
            {
                ledger.skip(
                    table,
                    TableBlockSkip::Error(TableRowLayoutError::InvalidCellOutput { box_id: table }),
                );
                return None;
            }
            TableBlockBorderMetrics::Collapsed(TableCollapsedBlockMetrics {
                table_padding_start: table_style.offsets.padding_start,
                table_padding_end: table_style.offsets.padding_end,
                outer_start: metrics.overflow.block_start,
                outer_end: metrics.overflow.block_end,
            })
        },
        BorderCollapse::Separate => {
            let table_style = match table_cell_block_style(computed, axes, font_size, root) {
                Ok(style) => style,
                Err(error) => {
                    ledger.skip(table, TableBlockSkip::DeferredInLowering(error));
                    return None;
                },
            };
            let spacing = computed.border_spacing.vertical;
            TableBlockBorderMetrics::Separated(TableSeparatedBlockMetrics {
                table_offset_start: table_style.offsets.padding_start
                    + table_style.offsets.border_start,
                table_offset_end: table_style.offsets.padding_end + table_style.offsets.border_end,
                block_spacing: spacing.unit.to_px(spacing.value, font_size, root),
            })
        },
    };

    let mut cells = Vec::with_capacity(grid.cells.len());
    for cell in &grid.cells {
        let style = match boxes[cell.source].origin {
            BoxOrigin::Anonymous { .. } => ComputedValues::default(),
            _ => match style_of(cell.source) {
                Some(style) => style,
                None => {
                    ledger.skip(table, TableBlockSkip::IncompleteCells);
                    return None;
                },
            },
        };
        let lowered = match lower_cell(
            boxes,
            styles,
            &style,
            cell.source,
            axes,
            font_size,
            collapsed_border_metrics,
        ) {
            Ok(lowered) => lowered,
            Err(error) => {
                ledger.skip(table, TableBlockSkip::DeferredInLowering(error));
                return None;
            },
        };
        cells.push(lowered);
    }

    let mut rows = Vec::with_capacity(grid.rows.len());
    for track in &grid.rows {
        let Some(style) = track.source.and_then(style_of) else {
            rows.push(TableBlockConstraint::Auto);
            continue;
        };
        rows.push(block_size_constraint(style.height, font_size, root));
    }

    let mut row_groups = Vec::with_capacity(grid.row_groups.len());
    for group in &grid.row_groups {
        if !matches!(boxes[group.source].origin, BoxOrigin::Element(_))
            || !matches!(
                boxes[group.source].display.internal_table,
                Some(
                    InternalTableRole::RowGroup
                        | InternalTableRole::HeaderGroup
                        | InternalTableRole::FooterGroup
                )
            )
        {
            row_groups.push(TableBlockConstraint::Auto);
            continue;
        }
        let Some(style) = style_of(group.source) else {
            ledger.skip(table, TableBlockSkip::IncompleteRowGroup);
            return None;
        };
        row_groups.push(block_size_constraint(style.height, font_size, root));
    }

    let spacing = computed.border_spacing.horizontal;
    Some(TableBlockInputs {
        cells,
        rows,
        row_groups,
        table_constraint: resolved_table_block_size(
            block_size_constraint(computed.height, font_size, root),
            containing_block_size,
        ),
        table_box_sizing: match computed.box_sizing {
            livery::values::BoxSizing::ContentBox => TableBoxSizing::ContentBox,
            livery::values::BoxSizing::BorderBox => TableBoxSizing::BorderBox,
        },
        border_metrics,
        inline_spacing: match computed.border_collapse {
            BorderCollapse::Collapse => 0.0,
            BorderCollapse::Separate => spacing.unit.to_px(spacing.value, font_size, root),
        },
        track_visibility: crate::table_shadow::track_visibility(boxes, styles, grid),
    })
}

fn resolved_table_block_size(
    constraint: TableBlockConstraint,
    containing_block_size: Option<f32>,
) -> TableBlockConstraint {
    let TableBlockConstraint::Value(value) = constraint else {
        return constraint;
    };
    if !value.needs_percentage_basis() {
        return constraint;
    }
    match containing_block_size.and_then(|basis| value.resolve(basis)) {
        Some(resolved) if resolved.is_finite() && resolved >= 0.0 => {
            TableBlockConstraint::Value(buckram::AffineLengthPercentage::px(resolved))
        },
        _ => TableBlockConstraint::Auto,
    }
}

fn lower_cell<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    computed: &ComputedValues,
    source: BoxId,
    axes: FlowAxes,
    font_size: f32,
    collapsed_border_metrics: Option<&CollapsedBorderMetrics>,
) -> Result<CellBlockInput, TableInlineSizingError>
where
    Id: Copy + Eq + Hash,
{
    let root = LIVE_ROOT_FONT_SIZE;
    let mut style = match collapsed_border_metrics {
        Some(metrics) => {
            collapsed_cell_block_style(computed, axes, font_size, root, metrics, source)?
        },
        None => table_cell_block_style(computed, axes, font_size, root)?,
    };
    style.percentage_dependent_contents =
        contents_depend_on_block_size(boxes, styles, source, computed);
    let inline_style = match collapsed_border_metrics {
        Some(metrics) => {
            collapsed_cell_inline_style(computed, axes, font_size, root, metrics, source)?
        },
        None => table_cell_inline_style(computed, axes, font_size, root)?,
    };
    let inline_offsets =
        inline_style
            .offsets
            .absolute_total()
            .ok_or(TableInlineSizingError::Deferral(
                buckram::TableDeferral::PercentagePaddingPendingBasis,
            ))?;
    Ok(CellBlockInput {
        style,
        inline_offsets,
    })
}

fn contents_depend_on_block_size<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    cell: BoxId,
    cell_style: &ComputedValues,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    if cell_style.height == Size::Auto {
        return false;
    }
    let mut stack = boxes[cell].children().to_vec();
    while let Some(box_id) = stack.pop() {
        if let Some(style) = boxes.origin_node(box_id).and_then(|node| styles.get(node))
            && [style.height, style.min_height, style.max_height]
                .into_iter()
                .any(is_percentage_size)
        {
            return true;
        }
        stack.extend_from_slice(boxes[box_id].children());
    }
    false
}

fn is_percentage_size(size: Size) -> bool {
    matches!(
        size,
        Size::Value(
            livery::values::LengthPercentage::Percentage(_)
                | livery::values::LengthPercentage::Calc(_)
        )
    )
}

pub(crate) fn buckram_table_block(
    grid: &TableGrid,
    table: BoxId,
    inline: &TableInlineSizingResult,
    inputs: &TableBlockInputs,
    available_block_size: Option<f32>,
    formatter: &mut impl TableCellFormatter,
    ledger: &mut TableBlockLedger,
) -> Option<TableBlockLayout> {
    let cell_styles = inputs
        .cells
        .iter()
        .map(|cell| cell.style)
        .collect::<Vec<_>>();
    let input = TableBlockSizingInput {
        grid,
        inline,
        table_constraint: inputs.table_constraint,
        table_box_sizing: inputs.table_box_sizing,
        row_group_constraints: &inputs.row_groups,
        border_metrics: inputs.border_metrics,
        available_block_size,
        track_visibility: inputs.track_visibility.clone(),
    };
    match layout_table_block(
        &input,
        &cell_styles,
        &inputs.rows,
        inputs.inline_spacing,
        |index, _| {
            inputs
                .cells
                .get(index)
                .map_or(0.0, |cell| cell.inline_offsets)
        },
        formatter,
    ) {
        Ok(layout) => {
            ledger.laid_out += 1;
            ledger.relaid_out += layout.relaid_out.len();
            Some(layout)
        },
        Err(TableRowLayoutError::Deferral(deferral)) => {
            ledger.skip(table, TableBlockSkip::Deferred(deferral));
            None
        },
        Err(error) => {
            ledger.skip(table, TableBlockSkip::Error(error));
            None
        },
    }
}

pub(crate) struct CellFormatter<F>(pub F);

impl<F> TableCellFormatter for CellFormatter<F>
where
    F: FnMut(TableCellLayoutInput) -> Result<TableCellLayoutOutput, TableRowLayoutError>,
{
    fn format_cell(
        &mut self,
        input: TableCellLayoutInput,
    ) -> Result<TableCellLayoutOutput, TableRowLayoutError> {
        (self.0)(input)
    }
}

pub(crate) fn cell_content_block_size(border_box: f32, offsets: CellBlockOffsets) -> f32 {
    (border_box - offsets.total().unwrap_or(0.0)).max(0.0)
}

pub(crate) fn commit_table_block<Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    table_node: AlgorithmNodeId,
    layout: &TableBlockLayout,
    inline: &TableInlineSizingResult,
    node_of: impl Fn(BoxId) -> Option<AlgorithmNodeId>,
) {
    for placement in &layout.alignment.cells {
        let Some(node) = node_of(placement.box_id) else {
            continue;
        };
        tree.set_layout(
            node,
            AlgorithmLayout {
                x: placement.rect.inline_start,
                y: placement.rect.block_start,
                width: placement.rect.inline_size,
                height: placement.rect.block_size,
            },
        );
        if placement.content_block_offset.abs() > f32::EPSILON {
            for child in tree.children(node).to_vec() {
                let mut child_layout = tree.unrounded_layout(child);
                child_layout.y += placement.content_block_offset;
                tree.set_layout(child, child_layout);
            }
        }
    }
    tree.set_table_column_rows(table_node, layout);
    let position = tree.unrounded_layout(table_node);
    tree.set_layout(
        table_node,
        AlgorithmLayout {
            x: position.x,
            y: position.y,
            width: inline.used_grid_inline_size,
            height: layout.sizing.used_table_block_size,
        },
    );
    tree.set_baselines(table_node, layout.alignment.baselines);
    tree.set_kind(table_node, AlgorithmKind::Table);
}

const FRAGMENT_TOLERANCE: f32 = 1.0;

pub(crate) fn verify_table_block(
    table: BoxId,
    layout: &TableBlockLayout,
    live_cell: impl Fn(BoxId) -> Option<(f32, f32)>,
    ledger: &mut TableBlockLedger,
) {
    let mut comparable = 0usize;
    let mut agreed = true;
    for placement in &layout.alignment.cells {
        let Some((block_start, block_size)) = live_cell(placement.box_id) else {
            continue;
        };
        comparable += 1;
        for (quantity, buckram, livery) in [
            (
                TableBlockQuantity::CellBlockStart,
                placement.rect.block_start,
                block_start,
            ),
            (
                TableBlockQuantity::CellBlockSize,
                placement.rect.block_size,
                block_size,
            ),
        ] {
            if (buckram - livery).abs() > FRAGMENT_TOLERANCE {
                agreed = false;
                ledger.divergences.push(TableBlockDivergence {
                    table,
                    cell: placement.box_id,
                    quantity,
                    buckram,
                    livery,
                });
            }
        }
    }
    if comparable == 0 {
        return;
    }
    ledger.verified += 1;
    if agreed {
        ledger.agreed += 1;
    }
}
