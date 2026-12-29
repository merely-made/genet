use super::*;

pub(super) fn emit_table_backgrounds<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    table: &TablePaintModel,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let parts = table.fragments();
    let cells = table.cells_by_track();
    let shown_style = |part: &buckram::TableFragment| {
        let css_box = &fragments.boxes()[part.box_id];
        let node = css_box.origin.node()?;
        let style = styles.of_box(css_box)?;
        let hides_when_empty = part.role == TableFragmentRole::Cell
            && style.border_collapse == BorderCollapse::Separate
            && style.empty_cells == EmptyCells::Hide;
        let is_shown = style.display != Display::None
            && style.visibility == Visibility::Visible
            && !(hides_when_empty && !table_cell_has_visible_content(dom, styles, node, true));
        is_shown.then_some((node, style))
    };
    let pieces = |box_id| {
        let pieces = fragments.fragments().fragments_for_box(box_id);
        pieces.filter(|piece| paintable_fragment(piece))
    };
    for phase in 0..6 {
        for (index, table_fragment) in parts.iter().enumerate() {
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
            let Some((node, style)) = shown_style(table_fragment) else {
                continue;
            };
            let letters = letters(dom, styles, fragments, node, text);
            let is_track = !matches!(
                table_fragment.role,
                TableFragmentRole::Grid | TableFragmentRole::Cell
            );
            let casts_shadows = match table_fragment.role {
                TableFragmentRole::Grid => true,
                TableFragmentRole::ColumnGroup | TableFragmentRole::Column => false,
                _ => table.is_separated(),
            };
            for piece in pieces(table_fragment.box_id) {
                let fragment = &list.pixels().snapped(piece);
                if casts_shadows {
                    emit_shadow(list, style, fragment, BoxShadowClipMode::Outset);
                }
                if !is_track {
                    emit_background(list, style, fragment, letters.as_ref());
                } else if has_background(style) {
                    for cell in cells[index].iter().map(|cell| &parts[*cell]) {
                        let Some((_, cell_style)) = shown_style(cell) else {
                            continue;
                        };
                        for cell in pieces(cell.box_id) {
                            if cell.fragmentainer() != piece.fragmentainer() {
                                continue;
                            }
                            let cell = &list.pixels().snapped(cell);
                            emit_track_background(
                                list,
                                (style, fragment),
                                (cell_style, cell),
                                letters.as_ref(),
                            );
                        }
                    }
                }
                if casts_shadows {
                    emit_shadow(list, style, fragment, BoxShadowClipMode::Inset);
                }
                if table.is_separated() && matches!(table_fragment.role, TableFragmentRole::Cell) {
                    emit_border(list, style, fragment);
                }
            }
        }
    }
}

pub(super) fn emit_collapsed_table_borders<Id>(
    styles: &StylePlane<Id>,
    fragments: &LiveryLayout<Id>,
    table: &TablePaintModel,
    pixels: Pixels,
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
        let flow = fragments.boxes()[table_box].flow;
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
            let (left, right) = pixels.along(grid_rect.x + local.x, local.width);
            let (top, bottom) = pixels.along(grid_rect.y + local.y, local.height);
            let rect =
                LayoutRect::new(LayoutPoint::new(left, top), LayoutPoint::new(right, bottom));
            let segment = FinalCollapsedBorderPaintSegment {
                winner: segment.winner,
                table_fragment,
                rect,
                orientation: if flow.is_horizontal() {
                    segment.edge.orientation
                } else {
                    match segment.edge.orientation {
                        GridEdgeOrientation::InlineRunning => GridEdgeOrientation::BlockRunning,
                        GridEdgeOrientation::BlockRunning => GridEdgeOrientation::InlineRunning,
                    }
                },
                style: segment.style,
                color,
            };
            emit_collapsed_border_style(list, &segment);
        }
    }
}
