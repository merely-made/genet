use std::{borrow::Cow, sync::Arc};
use taffy::style::ExpandedDimension;

use crate::{
    BoxId, LogicalOffset, PerAxis, TableBlockLayout, TableCellOutput, TableCellRequest,
    TableColumns, TableGrid, TableStyles, layout_table_block, size_table_columns,
};

use super::*;

pub struct TableLayoutInput {
    pub grid: Arc<TableGrid>,
    pub styles: Arc<TableStyles>,
    pub cells: Vec<Option<AlgorithmNodeId>>,
    pub captions: Vec<AlgorithmNodeId>,
    pub relative_offsets: Vec<(BoxId, TableRelativeOffset)>,
}

#[derive(Clone, Copy)]
pub struct TableRelativeOffset {
    pub insets: LogicalSides<FlowLengthAuto>,
    pub definite_block: Option<f32>,
}

impl TableRelativeOffset {
    pub fn resolve(self, inline: f32) -> (f32, f32) {
        let inline_start = self.insets.inline_start.resolve(inline);
        let inline_end = self.insets.inline_end.resolve(inline);
        let block_start = self.insets.block_start.resolve_block(self.definite_block);
        let block_end = self.insets.block_end.resolve_block(self.definite_block);
        let offset = |start: Option<f32>, end: Option<f32>| {
            start
                .or_else(|| end.map(|value| -value))
                .unwrap_or_default()
        };
        (
            offset(inline_start, inline_end),
            offset(block_start, block_end),
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
struct TableBasis {
    inline: Option<f32>,
    block: Option<f32>,
}

pub(in crate::taffy_adapter) struct TableSizing {
    basis: TableBasis,
    columns: TableColumns,
    block: Option<TableBlockLayout>,
}

impl AlgorithmCore {
    pub fn set_table_layout(
        &mut self,
        wrapper: AlgorithmNodeId,
        grid: AlgorithmNodeId,
        input: TableLayoutInput,
    ) {
        assert_eq!(self.nodes[grid.index()].parent, Some(wrapper));
        self.nodes[grid.index()].kind = AlgorithmKind::Table;
        self.nodes[grid.index()].table_input = Some(Arc::new(input));
        self.nodes[wrapper.index()].table_grid = Some(grid);
        self.note_basis_use(grid);
        let mut affected = Some(wrapper);
        while let Some(id) = affected
            && self.note_basis_use(id)
        {
            affected = self.nodes[id.index()].parent;
        }
    }

    pub fn set_positioned_table_containing(
        &mut self,
        wrapper: AlgorithmNodeId,
        size: PhysicalSize,
    ) {
        let node = &mut self.nodes[wrapper.index()];
        assert!(
            node.table_grid.is_some(),
            "a positioned table is registered before layout"
        );
        node.positioned_table_containing = Some(size);
    }

    pub fn table_layout(
        &self,
        grid: AlgorithmNodeId,
    ) -> Option<(&TableColumns, &TableBlockLayout)> {
        let size = self.nodes[grid.index()].table_sizing.as_ref()?;
        Some((&size.columns, size.block.as_ref()?))
    }

    pub(in crate::taffy_adapter) fn table_replay_width(
        &self,
        wrapper: &AlgorithmNode,
    ) -> Option<(f32, Option<IntrinsicSizes>)> {
        let grid = &self.nodes[wrapper.table_grid?.index()];
        let columns = &grid.table_sizing.as_ref()?.columns;
        Some((
            columns.used_inline_size,
            grid.table_contribution.or(Some(columns.contribution)),
        ))
    }
}

impl AlgorithmRun<'_> {
    pub(super) fn table_inline_size(
        &mut self,
        wrapper: AlgorithmNodeId,
        available: PhysicalOptionalSize,
    ) -> Option<f32> {
        let wrapper = &self.tree.nodes[wrapper.index()];
        let grid = wrapper.table_grid?;
        let available = wrapper
            .positioned_table_containing
            .map_or(available, |size| PhysicalOptionalSize {
                width: Some(size.width),
                height: Some(size.height),
            });
        let style = self.tree.nodes[grid.index()].block_style;
        let flow = style.flow;
        let available = logical_optional_size(flow, available);
        let block = available.block.or_else(|| {
            if wrapper.block_style.is_out_of_flow() {
                None
            } else {
                self.quirks_height_basis(style, !flow.is_horizontal())
            }
        });
        let basis = TableBasis {
            inline: available.inline,
            block,
        };
        self.prepare_table(grid, basis);
        let sizing = self.tree.nodes[grid.index()].table_sizing.as_ref()?;
        Some(sizing.columns.used_inline_size)
    }

    pub(super) fn table_intrinsics(&mut self, id: AlgorithmNodeId) -> Option<IntrinsicSizes> {
        let node = &self.tree.nodes[id.index()];
        let grid = node
            .table_grid
            .or_else(|| node.table_input.is_some().then_some(id))?;
        if let Some(known) = self.tree.nodes[grid.index()].table_contribution {
            return Some(known);
        }
        let ideal = TableBasis {
            inline: None,
            block: None,
        };
        let columns = self.measure_table(grid, ideal);
        self.tree.nodes[grid.index()].table_contribution = Some(columns.contribution);
        Some(columns.contribution)
    }

    fn measure_table(&mut self, grid: AlgorithmNodeId, basis: TableBasis) -> TableColumns {
        let node = &self.tree.nodes[grid.index()];
        let flow = node.block_style.flow;
        let input = node
            .table_input
            .clone()
            .expect("the table's style and grid");
        let cells = input
            .cells
            .iter()
            .map(|cell| {
                cell.map_or(IntrinsicSizes::ZERO, |cell| {
                    self.isolated(|run| {
                        run.with_quirks(super::super::quirks::QuirksSpace::default(), |run| {
                            run.content_extent(cell, flow)
                        })
                    })
                })
            })
            .collect::<Vec<_>>();
        let caption = input
            .captions
            .iter()
            .map(|&caption| {
                let sides = self
                    .used_edges(caption, basis.inline.unwrap_or_default())
                    .margins();
                let margins = flow.logical_sides(sides);
                self.contribution(caption, flow, None).min_content
                    + margins.inline_start
                    + margins.inline_end
            })
            .fold(0.0, f32::max);
        let styles = self.table_styles_for(grid, basis, &input.styles);
        size_table_columns(&input.grid, &styles, &cells, basis.inline, caption)
    }

    fn table_styles_for<'s>(
        &self,
        grid: AlgorithmNodeId,
        basis: TableBasis,
        styles: &'s TableStyles,
    ) -> Cow<'s, TableStyles> {
        let node = &self.tree.nodes[grid.index()];
        let dimensions = [
            node.style.size,
            node.style.min_size.map(taffy::Dimension::from),
            node.style.max_size.map(taffy::Dimension::from),
        ];
        let mut styles = Cow::Borrowed(styles);
        let horizontal = node.block_style.flow.is_horizontal();
        for (axis, horizontal, basis) in [
            (crate::LogicalAxis::Inline, horizontal, basis.inline),
            (crate::LogicalAxis::Block, !horizontal, basis.block),
        ] {
            let Some(basis) = basis else {
                continue;
            };
            for (index, dimension) in dimensions.into_iter().enumerate() {
                let dimension = if horizontal {
                    dimension.width
                } else {
                    dimension.height
                };
                if let ExpandedDimension::Calc(calc) = dimension.expand() {
                    let length = BlockSizeValue::Length(FlowLength::px(
                        self.resolve_calc_value(calc, basis),
                    ));
                    let style = styles.to_mut().table.get_mut(axis);
                    let target = match index {
                        0 => &mut style.preferred,
                        1 => &mut style.minimum,
                        _ => &mut style.maximum,
                    };
                    *target = length;
                }
            }
        }
        styles
    }

    fn prepare_table(&mut self, grid: AlgorithmNodeId, basis: TableBasis) {
        let node = &self.tree.nodes[grid.index()];
        if node
            .table_sizing
            .as_ref()
            .is_some_and(|sizing| sizing.basis == basis)
        {
            return;
        }
        let columns = self.measure_table(grid, basis);
        let node = &mut self.tree.nodes[grid.index()];
        node.cache.clear();
        node.table_sizing = Some(Box::new(TableSizing {
            basis,
            columns,
            block: None,
        }));
    }

    pub(super) fn lay_out_table(&mut self, id: AlgorithmNodeId, inputs: LayoutInput) {
        let node = &self.tree.nodes[id.index()];
        let Some(input) = node.table_input.clone() else {
            return;
        };
        let flow = node.block_style.flow;
        if node.table_sizing.is_none() {
            let available =
                logical_optional_size(flow, PhysicalOptionalSize::from_taffy(inputs.parent_size));
            self.prepare_table(
                id,
                TableBasis {
                    inline: available.inline,
                    block: available.block,
                },
            );
        }
        let state = self.tree.nodes[id.index()]
            .table_sizing
            .as_ref()
            .expect("measured table");
        if state.block.is_some() {
            return;
        }
        let TableBasis { inline, block } = state.basis;
        let columns = state.columns.clone();
        let padding_basis = columns.padding_basis();
        for (cell, style) in input.cells.iter().zip(&input.styles.cells) {
            let Some(cell) = cell else {
                continue;
            };
            let inline = style.sizes.inline.padding;
            let block = style.sizes.block.padding;
            let resolve = |length: FlowLength| length.resolve(padding_basis).max(0.0);
            self.tree.set_padding(
                *cell,
                flow.physical_sides(LogicalSides {
                    inline_start: resolve(inline.start),
                    inline_end: resolve(inline.end),
                    block_start: resolve(block.start),
                    block_end: resolve(block.end),
                }),
            );
        }
        let basis = TableBasis { inline, block };
        let mut styles = self.table_styles_for(id, basis, &input.styles);
        let height = styles.table.block.preferred;
        let definite_height = height.resolve_definite(block).is_some()
            || (height == BlockSizeValue::Stretch && block.is_some());
        let cell_has_height = |style: &crate::TableCellStyle| {
            style.sizes.block.preferred.resolve_definite(None).is_some()
        };
        if !definite_height
            && styles
                .cells
                .iter()
                .any(|style| style.contents_follow_height && !cell_has_height(style))
        {
            for style in &mut styles.to_mut().cells {
                style.contents_follow_height &= cell_has_height(style);
            }
        }
        let mut layout = layout_table_block(
            &input.grid,
            &styles,
            &columns,
            PerAxis::new(inline, block),
            |request| {
                let Some(cell) = input.cells[request.cell] else {
                    return TableCellOutput::default();
                };
                let edge = styles.cells[request.cell].sizes.block.edge(padding_basis);
                self.isolated(|run| {
                    run.with_quirks(super::super::quirks::QuirksSpace::default(), |run| {
                        run.layout_table_cell(cell, flow, request, edge.start, edge.end)
                    })
                })
            },
        );
        let offsets = input
            .relative_offsets
            .iter()
            .copied()
            .collect::<std::collections::HashMap<_, _>>();
        let shifts = layout
            .fragments
            .apply_relative_offsets(|part| {
                offsets.get(&part).map_or((0.0, 0.0), |offset| {
                    offset.resolve(columns.used_inline_size)
                })
            })
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>();
        let physical = flow.physical_size(LogicalSize {
            inline: columns.used_inline_size,
            block: layout.used_block_size,
        });
        for ((placement, slot), cell) in layout
            .cells
            .iter_mut()
            .zip(&input.cells)
            .zip(&input.grid.cells)
        {
            let Some(slot) = slot else {
                continue;
            };
            let (inline, block) = shifts.get(&cell.source).copied().unwrap_or_default();
            placement.rect.inline_start += inline;
            placement.rect.block_start += block;
            let rect = flow.physical_rect(placement.rect, physical);
            self.tree.set_layout(
                *slot,
                AlgorithmLayout {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                },
            );
            let offset = flow.physical_offset(LogicalOffset {
                inline: 0.0,
                block: placement.content_offset,
            });
            if offset.x != 0.0 || offset.y != 0.0 {
                let children = self.tree.nodes[slot.index()].children.clone();
                for child in children {
                    let child = &mut self.tree.nodes[child.index()];
                    child.unrounded_layout.location.x += offset.x;
                    child.unrounded_layout.location.y += offset.y;
                }
            }
        }
        self.tree.set_table_column_rows(id, &layout);
        self.tree.set_baselines(id, layout.baselines);
        let offset = self.tree.unrounded_layout(id);
        self.tree.set_layout(
            id,
            AlgorithmLayout {
                width: physical.width,
                height: physical.height,
                ..offset
            },
        );
        self.tree.nodes[id.index()]
            .table_sizing
            .as_mut()
            .expect("measured table")
            .block = Some(layout);
    }

    fn layout_table_cell(
        &mut self,
        cell: AlgorithmNodeId,
        flow: FlowAxes,
        request: TableCellRequest,
        edge_start: f32,
        edge_end: f32,
    ) -> TableCellOutput {
        let cell_flow = self.tree.nodes[cell.index()].block_style.flow;
        let parallel = flow.is_horizontal() == cell_flow.is_horizontal();
        let (inline, block) = if parallel {
            (
                Some(request.content_inline_size),
                request.content_block_size,
            )
        } else {
            (
                request.content_block_size,
                Some(request.content_inline_size),
            )
        };
        self.lay_out_content(cell, LogicalOptionalSize { inline, block });
        let size = self.tree.nodes[cell.index()].unrounded_layout.size;
        let block_extent = flow
            .logical_size(PhysicalSize {
                width: size.width,
                height: size.height,
            })
            .block;
        let baselines = if parallel {
            let own = self.tree.line_baselines_below(cell, true);
            Baselines {
                first: own.first.map(|baseline| baseline - edge_start),
                last: own.last.map(|baseline| baseline - edge_start),
            }
        } else {
            Baselines::default()
        };
        TableCellOutput {
            content_block_size: (block_extent - edge_start - edge_end).max(0.0),
            baselines,
        }
    }
}
