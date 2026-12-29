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

    pub(crate) fn cells_by_track(&self) -> Vec<Vec<usize>> {
        self.fragments.cells_by_track()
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

    fn manages(&self, part: InternalTableRole) -> bool {
        self.is_collapsed() || (self.separated && part != InternalTableRole::Grid)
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

    fn table_around<Id: Copy + Eq + Hash>(
        &self,
        boxes: &buckram::CssBoxTree<Id>,
        part: BoxId,
    ) -> Option<&TablePaintModel> {
        let role_of = |id: BoxId| boxes[id].display.internal_table;
        let outside = [InternalTableRole::Wrapper, InternalTableRole::Caption];
        role_of(part).filter(|role| !outside.contains(role))?;
        let grid = std::iter::successors(Some(part), |id| boxes[*id].parent())
            .find(|id| role_of(*id) == Some(InternalTableRole::Grid))?;
        self.table(grid)
    }

    pub(in crate::layout) fn manages<Id: Copy + Eq + Hash>(
        &self,
        boxes: &buckram::CssBoxTree<Id>,
        box_id: BoxId,
    ) -> bool {
        boxes[box_id].display.internal_table.is_some_and(|part| {
            self.table_around(boxes, box_id)
                .is_some_and(|table| table.manages(part))
        })
    }

    pub(in crate::layout) fn clips_cell<Id: Copy + Eq + Hash>(
        &self,
        boxes: &buckram::CssBoxTree<Id>,
        box_id: BoxId,
    ) -> bool {
        self.table_around(boxes, box_id)
            .is_some_and(|table| table.clipped_cells.contains(&box_id))
    }

    pub(in crate::layout) fn fragments(&self) -> TableFragmentPlane {
        self.tables
            .iter()
            .map(|(grid, table)| (*grid, table.fragments.clone()))
            .collect()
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
    let computed = styles.of_box(css_box)?;
    let font_size = font_size_px(&computed.font_size, table_font_size);
    let block_axis = if boxes[table].flow.is_horizontal() {
        computed.height
    } else {
        computed.width
    };
    match block_size_value(block_axis, font_size) {
        BlockSizeValue::Length(length) => length.definite_px(),
        _ => None,
    }
}

pub(in crate::layout) fn table_part_relative_style<Id>(
    box_id: BoxId,
    table: BoxId,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    table_font_size: f32,
) -> Option<buckram::TableRelativeOffset>
where
    Id: Copy + Eq + Hash,
{
    if box_id == table {
        return None;
    }
    let BoxOrigin::Element(node) = boxes[box_id].origin else {
        return None;
    };
    let computed = styles
        .get(node)
        .filter(|style| style.position == CssPosition::Relative)?;
    let font_size = font_size_px(&computed.font_size, table_font_size);
    let insets = boxes[table].flow.logical_sides(PhysicalSides {
        left: block_inset(computed.left, font_size),
        right: block_inset(computed.right, font_size),
        top: block_inset(computed.top, font_size),
        bottom: block_inset(computed.bottom, font_size),
    });
    Some(buckram::TableRelativeOffset {
        insets,
        definite_block: specified_table_block_basis(boxes, styles, box_id, table, table_font_size),
    })
}

pub(in crate::layout) fn table_paint_plane<Context, Source>(
    tree: &AlgorithmTree<Context, Source>,
    pending_tables: &[PendingTable],
) -> TablePaintPlane {
    if !crate::TABLE_LAYOUT {
        return TablePaintPlane::default();
    }
    let mut tables = HashMap::new();
    for pending in pending_tables {
        let Some((columns, block)) = tree.table_layout(pending.table_node) else {
            continue;
        };
        let clipped_cells = pending
            .grid
            .cells
            .iter()
            .filter(|cell| pending.styles.collapsed.clip(cell))
            .map(|cell| cell.source)
            .collect();
        let separated = pending.table_style.border_collapse == BorderCollapse::Separate;
        let collapsed_geometry = pending.collapsed_borders.as_ref().map(|winners| {
            let lines = TableGridLines::of(columns, block);
            resolve_collapsed_border_geometry(pending.table, &lines, winners)
                .expect("the winning borders and the tracks belong to the same grid")
        });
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

pub(in crate::layout) fn commit_table_structure(
    emitted: &TableFragments,
    flow: FlowAxes,
    grid_fragment: FragmentId,
    output: &mut FragmentOutput<'_>,
) {
    if !crate::TABLE_LAYOUT {
        return;
    }
    let grid = output
        .fragments
        .get(grid_fragment)
        .expect("committed table grid");
    let rect = grid.physical_rect();
    let size = PhysicalSize {
        width: rect.width,
        height: rect.height,
    };
    let piece = output.column.map(|_| {
        let mut offset = 0.0;
        let mut count = 0;
        for previous in output
            .fragments
            .fragments_for_box(grid.box_id())
            .take_while(|item| item.id() != grid_fragment)
        {
            let prior = previous.physical_rect();
            offset += flow
                .logical_size(PhysicalSize {
                    width: prior.width,
                    height: prior.height,
                })
                .block;
            count += 1;
        }
        buckram::TableSlice::from_grid(
            emitted.fragments(),
            offset,
            count,
            flow.logical_size(size).block,
        )
    });
    let mut ids: Vec<Option<FragmentId>> = vec![None; emitted.fragments().len()];
    for (index, fragment) in emitted.fragments().iter().enumerate() {
        if fragment.role == TableFragmentRole::Grid {
            ids[index] = Some(grid_fragment);
            continue;
        }
        let box_id = fragment.box_id;
        let parent = fragment
            .parent
            .and_then(|at| ids.get(at).copied().flatten())
            .unwrap_or(grid_fragment);
        let Some(local) = piece.map_or(Some(fragment.rect), |piece| piece.project(fragment.rect))
        else {
            continue;
        };
        let mut physical = flow.physical_rect(local, size);
        physical.x += rect.x;
        physical.y += rect.y;
        let fragment = TreeFragment::from_physical(box_id, physical, flow);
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
