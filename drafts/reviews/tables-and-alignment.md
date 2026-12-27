# Review 3: tables, scroll sizes, alignment values, @supports (Genet main at 3eb19b7431b)

Worktree is clean, nothing committed. Pages and probes: rv3_* and cases/rv3_*.

## Findings, by weight

1. Table layout time grows with the square of the cell count. Ran.
   Where: buckram/src/taffy_adapter.rs:610-616 (clear_layout_cache walks every node of the tree), called twice at :973 and :978 inside compute_layout_with_measure_excluding_out_of_flow_children. genet-livery/src/layout/build_block.rs:232-258 (measure_cell_intrinsics) reaches it twice per cell, so four whole-tree sweeps per cell.
   Page: <table> of <td>x</td>, 20 per row. Debug, layout phase only: 250 cells 0.9 s, 500 2.8 s, 1000 10 s. Whole first frame: 2000 37 s, 4000 148 s, 8000 582 s. One row of 1000 takes 9.4 s, 1000 rows of one cell 10.6 s, 1000 separate one-cell tables 22.7 s (5.2 s for 500). Control: 1000 plain divs 1.2 s, linear. Paint is linear (84 ms at 1000 cells).
   Cause read from the code, not profiled. Probe rv3_zz_rv_probe2.rs, test phases.
2. A cell is placed at the first column where its whole span is free, and each cell searches from column 0. Ran; both browsers disagree.
   Where: buckram/src/table.rs:374-383. HTML only skips slots taken at the current position, then lets the span overlap; the cursor never moves back.
   Page: <table><tr><td>a<td rowspan=2>b<tr><td colspan=2>c<td>d</table>. Browsers: c at x=0 width 40, d at x=40. Genet: c at x=40, d at x=0. (cases/rv3_m4.txt)
3. align-items: baseline in flex and grid aligns the bottoms of items that hold text directly. Ran; both browsers disagree. (cases/rv3_a3.txt)
4. Scrollable size ignores transforms and overflow to the left. Ran. scroll_geometry/extent.rs:103-105
5. Row, row-group and column backgrounds paint across the border spacing. Ran in Genet; browsers read from the draft only. paint/table_pieces.rs:56, buckram/src/table/fragments.rs:129,140. css-tables-3 lines 3118-3148.
   table_row_and_group_backgrounds_paint uses border-spacing: 0 and cannot catch this.
6. clientWidth of an inline table subtracts the border. scroll_geometry.rs:186 tests Display::Table only. Chromium 100x50, Genet 90x40.
7. Box alignment outside flex and grid is not applied (block align-content, abspos justify-self/align-self, align-content on a cell). inline-flex isn't a flex container.
8. Smaller: min-content counts the trailing space; @supports with more than about 60 nested parentheses is false (Chromium true at 5000); at-rule(@page), @property, @scope, @starting-style, @font-palette-values answer false; a visible col in a collapsed colgroup is collapsed (Firefox agrees with Genet, Chromium keeps it); same for a visible row in a collapsed tbody.
9. Only read: layout/tables.rs:38-45,94-100 manages and clips_cell scan every fragment of every table for each painted node. flex_axes.rs:275 debug_assert_eq!(parent.display, Display::Flex).

## Checked and found right
- Tables: 450 random pages (auto widths, fixed layout, row heights; seed 11) the same as Chromium. Collapsed borders 140 of 150.
- Structure by hand: rowspan=0, spans past the group, col spans, two thead/tfoot, empty rows, captions, collapsed rows and columns.
- Percentage padding on cells: as Firefox.
- 600 random mutations on each of three table sets: 0 differences, 0 panics.
- Scroll sizes: 25 of 31 pages match Chromium.
- Alignment values: 49 of 51 flex pages and the grid pages match.
- @supports: 167 conditions; only the unsupported at-rules and align-self: safe normal differ (draft and WPT).

## Not reached
- 50 `groups` and 27 `mix` random pages that still differ (nearly all with visibility: collapse, a caption or a group height).
- Collapsed border painting, border_geometry.rs beyond reading; table_shadow.rs past line 150; page_extent, reveal, root and body scroll sizes; mutations of colspan, rowspan, span; Firefox for the scroll pages.
