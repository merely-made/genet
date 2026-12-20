use super::*;

#[derive(Clone, Debug)]
pub(crate) struct TablePaintModel {
    pub(in crate::layout) fragments: TableFragments,
    pub(in crate::layout) separated: bool,
    pub(in crate::layout) collapsed_geometry: Option<CollapsedBorderGeometry<ComputedColor>>,
    pub(in crate::layout) clipped_cells: HashSet<BoxId>,
}

impl TablePaintModel {
    pub(crate) fn fragments(&self) -> &[buckram::TableFragment] {
        self.fragments.fragments()
    }

    pub(crate) fn is_separated(&self) -> bool {
        self.separated
    }

    pub(crate) fn is_collapsed(&self) -> bool {
        self.collapsed_geometry.is_some()
    }

    pub(crate) fn collapsed_segments(
        &self,
    ) -> Option<&[buckram::CollapsedBorderPaintSegment<ComputedColor>]> {
        self.collapsed_geometry
            .as_ref()
            .map(|geometry| geometry.segments.as_slice())
    }

    pub(crate) fn collapsed_table(&self) -> Option<BoxId> {
        self.collapsed_geometry
            .as_ref()
            .map(|geometry| geometry.table)
    }

    pub(in crate::layout) fn manages(&self, box_id: BoxId) -> bool {
        self.fragments.fragments().iter().any(|fragment| {
            fragment.box_id == Some(box_id)
                && (self.is_collapsed()
                    || (self.separated && fragment.role != TableFragmentRole::Grid))
        })
    }

    pub(in crate::layout) fn clips_cell(&self, box_id: BoxId) -> bool {
        self.clipped_cells.contains(&box_id)
    }

    pub(in crate::layout) fn remap_box_ids(&mut self, identities: &buckram::LayoutIdentityMap) {
        self.fragments
            .remap_box_ids(|box_id| identities.box_id(box_id));
        if let Some(geometry) = &mut self.collapsed_geometry {
            geometry.table = identities.box_id(geometry.table);
            for segment in &mut geometry.segments {
                segment.table = identities.box_id(segment.table);
                segment.winner = identities.box_id(segment.winner);
            }
        }
        self.clipped_cells = std::mem::take(&mut self.clipped_cells)
            .into_iter()
            .map(|box_id| identities.box_id(box_id))
            .collect();
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TablePaintPlane {
    pub(in crate::layout) tables: HashMap<BoxId, TablePaintModel>,
}

impl TablePaintPlane {
    pub(in crate::layout) fn table(&self, grid: BoxId) -> Option<&TablePaintModel> {
        self.tables.get(&grid)
    }

    pub(in crate::layout) fn manages(&self, box_id: BoxId) -> bool {
        self.tables.values().any(|table| table.manages(box_id))
    }

    pub(in crate::layout) fn clips_cell(&self, box_id: BoxId) -> bool {
        self.tables.values().any(|table| table.clips_cell(box_id))
    }

    pub(in crate::layout) fn fragments(&self) -> TableFragmentPlane {
        self.tables
            .iter()
            .map(|(grid, table)| (*grid, table.fragments.clone()))
            .collect()
    }

    pub(in crate::layout) fn merge(&mut self, other: Self) {
        self.tables.extend(other.tables);
    }

    pub(in crate::layout) fn replace_subtree_from<Id>(
        &mut self,
        fresh: &Self,
        boxes: &buckram::CssBoxTree<Id>,
        fresh_boxes: &buckram::CssBoxTree<Id>,
        root: BoxId,
        fresh_root: BoxId,
    ) where
        Id: Copy + Eq + Hash,
    {
        self.tables
            .retain(|grid, _| !box_is_descendant_of(boxes, *grid, root));
        self.tables.extend(
            fresh
                .tables
                .iter()
                .filter(|(grid, _)| box_is_descendant_of(fresh_boxes, **grid, fresh_root))
                .map(|(grid, table)| (*grid, table.clone())),
        );
    }

    pub(in crate::layout) fn remap_box_ids(&mut self, identities: &buckram::LayoutIdentityMap) {
        self.tables = std::mem::take(&mut self.tables)
            .into_iter()
            .map(|(grid, mut table)| {
                table.remap_box_ids(identities);
                (identities.box_id(grid), table)
            })
            .collect();
    }
}

pub(in crate::layout) fn table_cell_spans_collapsed_track(
    visibility: &TableTrackVisibility,
    cell: &TableCell,
) -> bool {
    let straddles = |collapsed: &dyn Fn(usize) -> bool, start: usize, span: usize| {
        let mut tracks = start..start.saturating_add(span);
        tracks.clone().any(collapsed) && tracks.any(|index| !collapsed(index))
    };
    straddles(
        &|index| visibility.column_is_collapsed(index),
        cell.column,
        cell.column_span,
    ) || straddles(
        &|index| visibility.row_is_collapsed(index),
        cell.row,
        cell.row_span,
    )
}

pub(in crate::layout) fn relative_table_part_offset(
    computed: &ComputedValues,
    font_size: f32,
    inline_basis: f32,
    block_basis: Option<f32>,
) -> (f32, f32) {
    if computed.position != CssPosition::Relative {
        return (0.0, 0.0);
    }
    let inline_inset = |value: Inset| match value {
        Inset::Auto => None,
        Inset::Value(value) => Some(signed_length_percentage_px(value, font_size, inline_basis)),
    };
    let block_inset = |value: Inset| match value {
        Inset::Auto => None,
        Inset::Value(value) => {
            FlowLengthAuto::Value(flow_length(value, font_size)).resolve_block(block_basis)
        },
    };
    let inline =
        inline_inset(computed.left).or_else(|| inline_inset(computed.right).map(|value| -value));
    let block =
        block_inset(computed.top).or_else(|| block_inset(computed.bottom).map(|value| -value));
    (inline.unwrap_or(0.0), block.unwrap_or(0.0))
}

pub(in crate::layout) fn specified_table_block_basis<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    part: BoxId,
    table: BoxId,
    table_font_size: f32,
) -> Option<f32>
where
    Id: Copy + Eq + Hash,
{
    let owner = if boxes[part].display.internal_table == Some(InternalTableRole::Cell) {
        boxes[part].parent()?
    } else {
        table
    };
    let css_box = &boxes[owner];
    let computed = styles.get(css_box.origin.node()?)?;
    let font_size = font_size_px(&computed.font_size, table_font_size);
    let block_axis = if css_box.flow.is_horizontal() {
        computed.height
    } else {
        computed.width
    };
    match block_size_value(block_axis, font_size) {
        BlockSizeValue::Length(length) if length.percentage == 0.0 => Some(length.px),
        _ => None,
    }
}

pub(in crate::layout) fn apply_relative_table_part_offsets<Id>(
    block: &mut buckram::TableBlockLayout,
    table: BoxId,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    table_font_size: f32,
    inline_basis: f32,
    positioning_gaps: &mut Vec<TablePositioningGapRecord>,
) where
    Id: Copy + Eq + Hash,
{
    for fragment in block.fragments.fragments() {
        let Some(part) = fragment.box_id else {
            continue;
        };
        let BoxOrigin::Element(node) = boxes[part].origin else {
            continue;
        };
        let Some(computed) = styles.get(node) else {
            continue;
        };
        let gap = match computed.position {
            CssPosition::Absolute | CssPosition::Fixed if part == table => None,
            CssPosition::Absolute => Some(TablePositioningGap::Absolute),
            CssPosition::Fixed => Some(TablePositioningGap::Fixed),
            CssPosition::Sticky
                if part == table
                    || boxes[part]
                        .display
                        .internal_table
                        .is_some_and(supports_retained_sticky_table_part) =>
            {
                None
            },
            CssPosition::Sticky => Some(TablePositioningGap::Sticky),
            CssPosition::Static | CssPosition::Relative => None,
        };
        if let Some(gap) = gap {
            let record = TablePositioningGapRecord { table, part, gap };
            if !positioning_gaps.contains(&record) {
                positioning_gaps.push(record);
            }
        }
    }
    let offsets = block.fragments.apply_relative_offsets(|box_id| {
        table_part_relative_offset(box_id, table, boxes, styles, table_font_size, inline_basis)
    });

    for placement in &mut block.alignment.cells {
        let Some((_, (inline, block))) = offsets
            .iter()
            .find(|(box_id, _)| *box_id == placement.box_id)
        else {
            continue;
        };
        placement.rect.inline_start += inline;
        placement.rect.block_start += block;
    }
}

pub(in crate::layout) fn table_part_relative_offset<Id>(
    box_id: BoxId,
    table: BoxId,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    table_font_size: f32,
    inline_basis: f32,
) -> (f32, f32)
where
    Id: Copy + Eq + Hash,
{
    if box_id == table {
        return (0.0, 0.0);
    }
    let BoxOrigin::Element(node) = boxes[box_id].origin else {
        return (0.0, 0.0);
    };
    let Some(computed) = styles.get(node) else {
        return (0.0, 0.0);
    };
    let font_size = font_size_px(&computed.font_size, table_font_size);
    let block_basis = specified_table_block_basis(boxes, styles, box_id, table, table_font_size);
    relative_table_part_offset(computed, font_size, inline_basis, block_basis)
}

pub(in crate::layout) fn table_paint_plane<Id>(
    pending_tables: &[PendingTable<Id>],
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
) -> TablePaintPlane
where
    Id: Copy + Eq + Hash,
{
    if !crate::TABLE_LAYOUT {
        return TablePaintPlane::default();
    }
    let mut tables = HashMap::new();
    for pending in pending_tables {
        let Some(block) = &pending.block else {
            continue;
        };
        let visibility = crate::table_shadow::track_visibility(boxes, styles, &pending.grid);
        let clipped_cells = pending
            .grid
            .cells
            .iter()
            .filter(|cell| table_cell_spans_collapsed_track(&visibility, cell))
            .map(|cell| cell.source)
            .collect();
        let separated = pending.table_style.border_collapse == BorderCollapse::Separate;
        let collapsed = pending.table_style.border_collapse == BorderCollapse::Collapse;
        let collapsed_geometry = if !collapsed {
            None
        } else {
            let winners = pending.collapsed_borders.as_ref().expect(
                "a K4g4 collapsed table with emitted fragments retains its resolved winner grid",
            );
            let mut grid_fragments = block.fragments.clone();
            let inline_basis = grid_fragments
                .grid()
                .map_or(0.0, |grid| grid.rect.inline_size);
            grid_fragments.apply_relative_offsets(|box_id| {
                let (inline, block) = table_part_relative_offset(
                    box_id,
                    pending.table,
                    boxes,
                    styles,
                    pending.font_size,
                    inline_basis,
                );
                (-inline, -block)
            });
            let lines = TableGridLines::from_fragments(&grid_fragments)
                .expect("K4d6 table fragments provide finite final lines for K4g5");
            Some(
                resolve_collapsed_border_geometry(pending.table, &lines, winners)
                    .expect("K4g2 winners lower once against K4g4 final table lines"),
            )
        };
        tables.insert(
            pending.table,
            TablePaintModel {
                fragments: block.fragments.clone(),
                separated,
                collapsed_geometry,
                clipped_cells,
            },
        );
    }
    TablePaintPlane { tables }
}

pub(in crate::layout) fn commit_table_structure<Id>(
    emitted: &TableFragments,
    grid_origin: Point<f32>,
    grid_fragment: FragmentId,
    boxes: &GeneratedBoxTree<Id>,
    output: &mut FragmentOutput<'_>,
) where
    Id: Copy + Eq + Hash,
{
    if !crate::TABLE_LAYOUT {
        return;
    }
    let grid = output
        .fragments
        .get(grid_fragment)
        .expect("committed table grid");
    let grid_origin = if output.column.is_some() {
        Point {
            x: grid.physical_rect().x,
            y: grid.physical_rect().y,
        }
    } else {
        grid_origin
    };
    let piece = output.column.map(|_| {
        let mut offset = 0.0;
        let mut count = 0;
        for previous in output
            .fragments
            .fragments_for_box(grid.box_id())
            .take_while(|item| item.id() != grid_fragment)
        {
            offset += previous.physical_rect().height;
            count += 1;
        }
        buckram::TableSlice::from_grid(
            emitted.fragments(),
            offset,
            count,
            grid.physical_rect().height,
        )
    });
    let mut ids: Vec<Option<FragmentId>> = vec![None; emitted.fragments().len()];
    for (index, fragment) in emitted.fragments().iter().enumerate() {
        if fragment.role == TableFragmentRole::Grid {
            ids[index] = Some(grid_fragment);
            if piece.is_some() {
                continue;
            }
            output.fragments.set_overflow(
                grid_fragment,
                LogicalRect {
                    inline_start: grid_origin.x + fragment.overflow.inline_start,
                    block_start: grid_origin.y + fragment.overflow.block_start,
                    inline_size: fragment.overflow.inline_size,
                    block_size: fragment.overflow.block_size,
                },
            );
            continue;
        }
        let Some(box_id) = fragment.box_id else {
            continue;
        };
        let parent = fragment
            .parent
            .and_then(|at| ids.get(at).copied().flatten())
            .unwrap_or(grid_fragment);
        let Some(local) = piece.map_or(Some(fragment.rect), |piece| piece.project(fragment.rect))
        else {
            continue;
        };
        let rect = Fragment {
            x: grid_origin.x + local.inline_start,
            y: grid_origin.y + local.block_start,
            width: local.inline_size,
            height: local.block_size,
        };
        record_static_position(boxes, box_id, Some(parent), local, None, output);
        let fragment = TreeFragment::from_horizontal_physical(box_id, rect);
        ids[index] = Some(if let Some(column) = output.column {
            output.fragments.push_in_fragmentainer(
                fragment,
                Some(parent),
                Some(column.container),
                column.id,
            )
        } else {
            output.fragments.push(fragment, Some(parent), Some(parent))
        });
    }
}
