// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Paint retained table pieces using the original K4d track winners.

use super::*;

pub(super) fn emit_table_backgrounds<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    table: &TablePaintModel,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    for phase in 0..6 {
        for table_fragment in table.fragments() {
            let belongs_to_phase = match phase {
                0 => table.is_collapsed() && matches!(table_fragment.role, TableFragmentRole::Grid),
                1 => matches!(table_fragment.role, TableFragmentRole::ColumnGroup),
                2 => matches!(table_fragment.role, TableFragmentRole::Column),
                3 => matches!(table_fragment.role, TableFragmentRole::RowGroup(_)),
                4 => matches!(table_fragment.role, TableFragmentRole::Row),
                5 => matches!(table_fragment.role, TableFragmentRole::Cell),
                _ => false,
            };
            if !belongs_to_phase {
                continue;
            }
            let Some(box_id) = table_fragment.box_id else {
                continue;
            };
            let Some(node) = fragments.boxes().origin_node(box_id) else {
                continue;
            };
            let Some(style) = styles.get(node) else {
                continue;
            };
            if style.display == Display::None || style.visibility != Visibility::Visible {
                continue;
            }
            for fragment in fragments.fragments().fragments_for_box(box_id) {
                if !paintable_fragment(fragment) {
                    continue;
                }
                let empty_hidden = matches!(table_fragment.role, TableFragmentRole::Cell)
                    && style.border_collapse == BorderCollapse::Separate
                    && style.empty_cells == EmptyCells::Hide
                    && !table_cell_has_visible_content(dom, styles, node, true);
                if empty_hidden {
                    continue;
                }
                let is_grid = matches!(table_fragment.role, TableFragmentRole::Grid);
                if is_grid {
                    emit_shadow(list, style, fragment, BoxShadowClipMode::Outset);
                }
                emit_background(list, style, fragment);
                if is_grid {
                    emit_shadow(list, style, fragment, BoxShadowClipMode::Inset);
                }
                // In the separated model `empty-cells: hide` hides the complete
                // cell box. Structural tracks have background layers but no
                // independently painted borders; the table and cell boxes own
                // their borders.
                if table.is_separated() && matches!(table_fragment.role, TableFragmentRole::Cell) {
                    emit_border(list, style, fragment);
                }
            }
        }
    }
}

/// Emit K4g5's already-resolved atomic border winners. Logical strip geometry
/// reaches this boundary unchanged; `FlowAxes` performs the one physical
/// conversion against the table fragment, and the paint list keeps fractional
/// CSS pixels rather than device-rounding them.
pub(super) fn emit_collapsed_table_borders<Id>(
    styles: &StylePlane<Id>,
    fragments: &LiveryLayout<Id>,
    table: &TablePaintModel,
    list: &mut LiveryPaintList,
) where
    Id: Copy + Eq + Hash,
{
    if !crate::TABLE_LAYOUT {
        return;
    }
    let Some(segments) = table.collapsed_segments() else {
        return;
    };
    let table_box = table
        .collapsed_table()
        .expect("a collapsed table paint model owns its grid box");
    let mut offset = 0.0;
    for (index, grid_fragment) in fragments
        .fragments()
        .fragments_for_box(table_box)
        .enumerate()
    {
        let piece = grid_fragment.fragmentainer().map(|_| {
            buckram::TableSlice::from_grid(
                table.fragments(),
                offset,
                index,
                grid_fragment.physical_rect().height,
            )
        });
        offset += grid_fragment.physical_rect().height;
        let table_fragment = grid_fragment.id();
        let grid_rect = grid_fragment.physical_rect();
        let flow = grid_fragment.flow();
        let grid_size = PhysicalSize {
            width: grid_rect.width,
            height: grid_rect.height,
        };

        for segment in segments {
            debug_assert_eq!(segment.table, table_box);
            let source = fragments
                .boxes()
                .origin_node(segment.winner)
                .or_else(|| fragments.boxes().origin_node(table_box))
                .expect("a collapsed-border winner or its table originates at a source node");
            let context = styles
                .used_color_context(source)
                .expect("a collapsed-border winner has a retained used color context");
            let color = resolve_color(&ComputedColor::Absolute(
                segment.color.resolve_used(context),
            ));
            let Some(rect) = piece.map_or(Some(segment.rect), |piece| {
                piece.border(
                    segment.rect,
                    segment.edge.orientation == GridEdgeOrientation::InlineRunning,
                )
            }) else {
                continue;
            };
            let local = flow.physical_rect(rect, grid_size);
            let rect = LayoutRect::new(
                LayoutPoint::new(grid_rect.x + local.x, grid_rect.y + local.y),
                LayoutPoint::new(
                    grid_rect.x + local.x + local.width,
                    grid_rect.y + local.y + local.height,
                ),
            );
            let segment = FinalCollapsedBorderPaintSegment {
                winner: segment.winner,
                table_fragment,
                rect,
                orientation: segment.edge.orientation,
                style: segment.style,
                color,
            };
            emit_collapsed_border_style(list, &segment);
        }
    }
}
