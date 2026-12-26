# Buckram: remaining layout work

**Date:** 2026-12-07

**Status (2026-12-26):** in progress. Successor cut from the
[Buckram master](archive_docs/2026-12-07/2026-07-26_buckram_css_layout_engine_plan.md),
the [lane program](archive_docs/2026-12-07/2026-08-21_buckram_livery_lane_program_plan.md),
the [K6 execution plan](archive_docs/2026-12-07/2026-08-15_buckram_k6_fragmentation_execution_plan.md),
the [K7 atomic-inline note](archive_docs/2026-12-07/2026-09-24_buckram_k7_atomic_inline_basis_execution_plan.md)
and the four Row 12 float and shape reconciliations
([rectangular](archive_docs/2026-12-07/2026-08-25_buckram_float_shape_boxes_reconciliation.md),
[rounded](archive_docs/2026-12-07/2026-08-25_buckram_rounded_shape_boxes_reconciliation.md),
[relative float state](archive_docs/2026-12-07/2026-08-25_buckram_relative_float_state_reconciliation.md),
[horizontal direction](archive_docs/2026-12-07/2026-08-25_buckram_horizontal_float_direction_reconciliation.md)).
Those are archived whole. Their receipts, commit ids and corpus counts stay
there; this plan keeps only the open work, the rulings and the stop rules.

## What is closed

K0 through K5 are accepted on main. K4 closed when K4h deleted the table
compatibility bridge; what was left of table sizing is B5. Wave 1 lanes 8, 1+2+7, 3, 4, 5+6, 11, 14, 15, 16 and
19+20+21 and Wave 2 lanes 9 and 10 are complete. The Stylo fork and the old
genet-layout cone are gone (2026-08-21). K6 is partly live: typed inputs,
the retained fragmentation model, sequential and balanced multicol with block
and direct inline continuations, nested column sets, vertical tracks, column
rules, forced column breaks, retained table pieces and
`box-decoration-break`, under the
[multicolumn continuation plan](2026-12-02_multicolumn_continuation_plan.md).

## Rulings kept

- Livery is the CSS style engine; Buckram is the CSS layout engine. Buckram
  owns box generation, formatting contexts, positioning, intrinsic sizing,
  logical geometry, fragmentation, persistent relayout and the one-to-many
  `FragmentTree`.
- Taffy is an algorithm library for flex only (grid moved to a Buckram
  formatting context by [css_grid D1](2026-12-08_css_grid_plan.md#decisions),
  2026-12-09). Block layout through Taffy is a migration aid to be deleted.
- K6 extends the retained `CssBoxTree`, `FragmentTree` and dirty-root model
  across fragmentainers. No second layout result, print-only box tree, or
  Livery-owned continuation cache.
- Historical Stylo differential results are an interop ledger, never a source
  of browser semantics.

## Phases

### B1. K6 fragmentation, remainder

Open items, in order:

1. Extend the column run model to mixed inline and parallel flows,
   orthogonal children and the remaining positioned descendants. Keep
   forced breaks scoped to their set, including across spanners.
2. Cloned decoration sizing for the other fragmented flows; join sliced
   background images, radii and shadows across pieces.
3. Extend table fragmentation beyond measured grids. Resolve percentage
   widths against the actual column and keep row, rowspan, paint and hit
   geometry aligned wherever the grid is deferred.
4. Pagination and the print-media host, including fixed-position
   replication.
5. Flex and grid fragmentation as separate sub-gates.
6. Dirty-root relayout that replaces an affected continuation chain without
   invalidating unrelated fragmentainers, and retained subtree splice of
   replacement fragmentation contexts.

**Done when** fragment-tree assertions cover continuation, containing
fragment, fragmentation context, coordinate space and stable unaffected
identity; named `css/css-multicol` and paged-media families pass with
reference qualification; paint, hit testing, accessibility, CSSOM, scrolling
and incremental relayout all consume continued fragments.

### B2. K7 sizing and dispatch closure

1. Replaced-content sizing and aspect-ratio transfer across normal flow,
   atomic inlines, flex/grid and intrinsic queries. Percentage min/max on
   replaced elements still rides Taffy's indefinite clamp.
2. Size containment inputs and outputs.
3. Nonlinear lengths, percentage and cyclic intrinsic queries, and
   continuous-media indefinite inline sizes, with explicit cycle rules.
4. Flex/grid cyclic baselines, intrinsic auto block size, and the
   writing-mode and text-orientation gaps from the K3 closure.
5. Audit and delete the `BlockDeferral` routes. As of 2026-12-07 the tree
   still names 15 variants across `buckram/src/taffy_adapter/run.rs`,
   `block.rs` and `table/rows.rs`, led by `IntrinsicSize`,
   `BackendSizingMode` and `NestedFloatState`.

Atomic inline roots already resolve against their real containing block
through a contribution pass and a basis pass (two slices, 2026-09-24).

**Done when** each former deferral has a structural fixture and a focused
corpus receipt, the dispatch inventory has no Taffy block route, and every
surviving unsupported feature is named under its own module.

### B3. Row 12, floats and shapes

The exact shape-box map last stood at 15 red files: two horizontal
padding-box paint/overlap cases, two rounded margin-box cases with floats split
from an inline formatting context, eight vertical or sideways rounded cases
that need the axis transform, and three `shape-margin` cases that need an
expanded contour. `shape-margin` is declared in `livery/properties.toml` but
not consumed by layout. Basic shapes, paths, image and gradient alpha maps and
threshold semantics are unimplemented.

**Done when** the shape-box map has no unassigned red file and each shape
family has a structural fixture.

### B4. Deletion

Delete `FragmentPlane`, `BoxFragmentPlane` and every node-to-rect
compatibility path once fragment consumers have moved. On 2026-12-07 they
are still referenced from `genet-livery/src/layout.rs`, `build_block.rs`,
`build_inline.rs`, `multicol.rs` and `tables.rs`.

**Done when** those types are gone and Taffy is reachable only through the
flex adapter.

Rows 17 (generated content) and 18 (flex and grid) keep their own plans:
[generated text](2026-09-26_generated_text_plan.md) and
[flex and grid remaining](2026-11-03_flex_grid_remaining_plan.md).

### B5. Tables

Sizes, collapsed borders and rows are Buckram's since 2026-12-25 (Findings).
Open items:

1. Lay tables out inside Buckram's own run. Both Livery builders still measure
   the cells, size the columns and place the rows before the main pass, from a
   containing width they guess. A `width: 100%` table in a float, a positioned
   box, a flex item or another table's cell gets the wrong width for that
   reason, and the body's margins are not taken off. With tables in the run,
   the table code in both builders goes, and so do `TableShadowLedger` and
   `TableBlockLedger`, which only compare what was written with what is read.
2. The table's own flow. `table_flow` answers left-to-right rows for every
   table, so a right-to-left table puts its first column on the left and a
   vertical one is sized by its physical width. Collapsed borders already read
   the table's real flow, so in a vertical table they go to the wrong sides
   (`css-writing-modes/border-conflict-element-{vlr-003,vlr-005,vrl-004}`
   passed before, while cells took no part of their borders).
3. Column and row backgrounds with collapsed borders
   (`CSS2/tables/table-visual-layout-018`).
4. Dashed, dotted, groove and ridge lines of collapsed borders have their own
   drawing in `paint.rs`. They should be drawn as other borders are.
5. One pass over collapsed borders. `resolve_table_border_candidates` looks
   through every candidate for each grid edge, so its cost grows with the
   square of the table. Walking cells, rows, row groups, columns, column groups
   and the table in that order and replacing an edge only by a stronger border
   gives the same answer in one pass, and the candidate types can go.

**Done when** `genet-livery/tests/pages/table_*.txt` marks no page as different
because of its container, `css-writing-modes/table-progression-*` passes, and
the two ledgers are gone.

## Lane rules

Start from current `main` in an isolated worktree and target directory. Freeze
the release `genet-wpt` runner and the generated lockfile for before/after
maps. An unexplained pass-to-fail stops the lane. A row closes only when its
plan names the native and WPT receipts that prove it. The full rule set is in
the archived lane program.

## Stop rules

- Stop a slice that can represent a CSS distinction only by collapsing it onto
  a backend enum. Extend the Buckram model first.
- Stop a fragment slice if paint, hit testing, accessibility or CSSOM would
  keep reading only a principal rectangle.
- Stop a Taffy patch that changes generic algorithm behavior without a focused
  upstream-shaped fixture and a patch-log entry.
- Do not claim a formatting context from a WPT count alone.

## Findings

- 2026-12-07. Code read for this cut: `column-span` and `shape-margin` have
  no layout implementation; 15 `BlockDeferral` variants are live; the
  fragment planes are still referenced from five Livery layout files.
- 2026-12-12. `taffy_adapter/run/spanners.rs` uses two block coordinates.
  A set's measured child offsets index shaped lines and block runs, while
  the balanced height advances the next set. A spanner uses the multicol
  content inline size. Its margins can collapse with another spanner's,
  but not through a set boundary. A zero-height spanner still ends a set.
- 2026-12-12. The CSSOM client-rect query read all pieces. Pointer placement
  and accessibility used only the first. `LiveryLayout::outer_box_fragments`
  now distinguishes continuations from other boxes with the same DOM owner.
  Hit testing checks the individual pieces, so a gap stays with the container.
  Accessibility reports the enclosing bounds with ancestor scroll applied once.
- 2026-12-12. `layout/transaction.rs` has two entries. The retained document
  and scripted browser use `layout_with_text_system`, which measures and
  emits columns. The stateless `layout` entry for estimated text still uses
  the older block-only path. Its output is not evidence of fragmentation;
  the accessibility check projects the actual retained document layout.
- 2026-12-12. A promoted spanner has the same CSS parent but a different
  containing fragment. After the existing block-in-inline split,
  `taffy_adapter/promotion.rs` splits only the ancestor's formatting work.
  Its pieces retain one source box, share the original size budget, and
  carry a `ColumnSpanner` break between sets. The spanner belongs to the
  multicol container, not to the last piece of its interrupted parent.
  Another multicol, a spanner, an independent formatting context or a
  fixed-position containing block prevents promotion through that box.
- 2026-12-12. `multicol/rows.rs` gives each occupied outer piece a bounded
  range of measured runs. The next set can start at a different measured
  block offset than the space consumed by the preceding columns; a line
  that does not fit is still intact at the next cursor. A specified block
  size with a short final line has breakable space after that line in both
  ordinary and spanner-separated sets.
- 2026-12-12. The nested row planner uses an already definite outer track
  size, the child's normal-flow position and the existing split budget. It
  cannot predict a later forced break or an outer size known only after
  balancing. Separate gates remain for those inputs, parallel overflow
  from fixed-size ancestors, and cloned edges on nested interrupted sets.
  The existing block kernel also declines floats, out-of-flow descendants,
  orthogonal children and non-block algorithms. Promotion leaves the
  scratch topology alone on that fallback route.
- 2026-12-14. Buckram's `multicol/table.rs` projects retained grid tracks
  into fragmentainers. Repeated groups consume space in each piece, but
  the source grid keeps one set of tracks. Body cells resume at the
  consumed offset. The repeated-header fixture is a K6 contract: Firefox
  kept the table tall and Chromium sliced it without repeating the groups.
  Count those assertions separately from browser agreement.
- 2026-12-25. A made-up table part (`BoxOrigin::Anonymous`) answers
  `origin.node()` with the table element. Layout and paint asked that node for
  its style, so a made-up row or cell repeated the table's border, background,
  height and spans. `StylePlane::of_box` answers for a box, and with nothing
  for a made-up one. Every reader of a table part goes through it.
- 2026-12-25. Tables had two width algorithms, each with inputs of its own and
  a list of cases it skipped. A skipped table kept the widths Taffy gave it.
  `table/columns.rs` and `table/rows.rs` now size every table from one
  description (`TableStyles`), which `layout/table_styles.rs` lowers once.
- 2026-12-25. Where Chromium differs from CSS Tables 3 and no WPT test asks for
  the draft, Buckram follows Chromium. The width of a cell or column is no minimum:
  a table shrinks below it (except `nowrap` cells in quirks mode). A column
  group hands its length width to its columns, but neither its percentage nor
  its minimum. A `calc()` that mixes lengths and percentages counts as `auto`
  on a cell or column. A column's `max-width` limits it as the draft and
  `col-definite-max-size-001` ask; Chromium ignores it.
- 2026-12-25. Height is shared by groups first and then by the rows of each
  group. The draft shares it among all rows at once and ignores the height of a
  row group. A cell over several rows makes its rows higher, but the group's
  share is worked out as if it had not. Row percentages are of their group's
  height and are capped at 100% together.
- 2026-12-25. Chromium's own slips are not followed: it takes the left border
  of a row's next neighbour for the table's right edge, and it gives columns
  without width a rectangle without height.
- 2026-12-25. Collapsed borders ran from grid line to grid line, so the corners
  of every collapsed table stayed empty. At each crossing one border now goes
  through and the others stop at its edge: the widest, then by style, then the
  box that comes first in CSS 2.1's order of origins. Only the double borders
  of one box cross each other. `CSS2/tables/border-conflict-element-001d` and
  Chromium's pixels agree with that order.
- 2026-12-25. A positioned or floated child of a table, a row group or a row is
  inline content for the table fixup (CSS 2.1 17.2.1, CSS Tables 3), so it gets
  a row and a cell of its own, and `tr::before { position: absolute }` takes a
  column. Buckram set positioned cells, rows and groups aside for a layout of
  their own and dropped every other positioned child. That list
  (`TableGrid::out_of_flow_parts`) is gone. A table part that floats, is
  positioned or is a flex or grid item is a block (CSS 2.1 9.7).
- 2026-12-25. Small pages are quick to compare with a real browser.
  `genet-livery/tests/pages.rs` keeps 630 table pages with Chromium's numbers.
  `measure.py` beside them asks an installed Chromium or Edge again.
- 2026-12-26. A percentage column can ask for more room than its contents need,
  up to all there is. That must not count where the container's width comes from
  its contents: in an item of a flex row or a grid, or in a cell. There such a
  table would push its container to the width of the window.
  `TableStyles::percentages_widen` says which it is. A box in between with a
  width of its own makes it true again. `width: max-content` never counts the
  percentages (`css-flexbox/table-as-item-percent-width-cell-001.html`), while a
  fixed table in percent always asks for all there is
  (`css-flexbox/intrinsic-size/row-compat-001.html`).
- 2026-12-26. Rows of a table without columns are as wide as the table inside its
  borders and padding. The spacing is taken off the height they share, but not
  put between them (`css-tables/tentative/table-rows-with-zero-columns.html`).
- 2026-12-26. WPT disagrees with itself on a header beside a body:
  `height-distribution/extra-height-given-to-all-row-groups-004.html` lets both
  grow alike, `tentative/table-height-redistribution.html` gives everything to
  the body. Buckram follows the second, as Chromium does.
- 2026-12-26. The spacing after a table's last row has to end with the column or
  page it is in (`css-break/table/final-border-spacing-at-fragmentainer-boundary.html`):
  part of the open table work in B1.

## Progress

- 2026-12-07. Cut from the master, lane program, K6 plan, K7 note and Row 12
  reconciliations, which moved to `archive_docs/2026-12-07/`.
- 2026-12-12. B1: Livery parses `column-span: none | all`. Buckram formats
  in-flow block children in independently balanced column sets and full-width
  spanners. The retained fragment tree gives each set its own rule extents,
  including the remaining block size for the final set. Sets preceding a
  spanner balance even under `column-fill: auto`. The K6 spanner contracts
  cover retained identity, line placement, vertical writing, margins, hits
  and rasterized rules. For a nested container, each outer piece retains
  only its own completed sets. A spanner can continue in the outer flow.
  The accessibility traversal test checks the bounds of a continued box
  adjacent to a spanner.
- 2026-12-12. Local matches recovered in `css/css-multicol` include
  `always-balancing-before-column-span`, `multicol-fill-auto-block-children`
  001 and 002, `multicol-span-all` 012 and 020, the children-height 003,
  margin 001 and margin-bottom 001 cases, `multicol-list-item` 003 through
  005, `column-balancing-paged-001-print`, and `spanner-fragmentation` 000
  through 003. A screen-renderer match of a print fixture does not qualify
  pagination. On the M4 the 923-file walk moved from 141 to 157 local
  matches with zero losses (245 mismatches and 521 skips). Independently
  serving the 15 screen gains and their references to headless Firefox
  at 800 by 600 produced 13 byte-identical PNG pairs. The two margin
  pairs differed, so keep those and the print fixture unqualified.
  The 20 enabled K6 contracts, 110 enabled accessibility tests, 44 Livery
  value tests and 302 Buckram library tests passed. All 485 enabled
  genet-livery library tests passed in the test profile. In release,
  `transactional_candidates_require_key_group_and_pass` intermittently
  failed its positive wall-time assertion both before and after the
  layout change. B1 remains open.
- 2026-12-12. B1: nested spanners now interrupt intervening normal-flow
  blocks. Tall sets in a spanned multicol resume in successive outer
  columns, including when a sibling uses the top of the first column.
  The retained K6 contracts check shared box identity, edge slicing,
  collapsing margins, barriers, both vertical directions, resumed shaped
  text, hit targets and raster coverage. The comparison against the
  preceding pinned walk recovered `multicol-span-all` 013, 018 and 019,
  block-sibling 003, children-height 001, 002, 004a, 005 and 007 through
  010, margin 003, margin-nested 001 and 002, `non-adjacent-spanners`
  000 and 001, and `spanner-in-opacity`. These are renderer-local matches.
  Against `a98aa310938`, the M4 walk moved from 157 to 175 matches,
  227 differences, 521 skips and zero losses across the same 923 files.
  Headless Firefox at 800 by 600 independently produced identical
  test/reference PNGs on 12 of the 18 gains. Keep 018, children-height
  009 and 010, margin-nested 001 and 002 and the opacity case unqualified.
  All 30 enabled K6 contracts, 110 enabled accessibility tests and the
  test-profile library suites (302 Buckram, 485 genet-livery) passed.
  Netrender stayed at 0.3.1 (`d1ef7b4c`).
- 2026-12-14. Column runs carry forced boundaries and map parallel and
  positioned content into column visits. Both retained table contracts in
  `k6_fragmentation_contracts.rs` now run, including paint and hit controls.
- 2026-12-25. B5: table sizing is rewritten. Four Buckram files went
  (`automatic`, `automatic_used`, `fixed`, `sizing`) with their skip reasons.
  Of 429 generated tables with missing parts 421 have Chromium's boxes
  (40 before), of 1,050 generated for column widths and row heights 1,016, once
  their texts have no spaces (a trailing space still counts in min-content).
  Collapsed borders fill their corners. Items 1 to 5 of B5 are open.
- 2026-12-26. B5 on WPT, against `e68fb623922`: 3,295 tests whose files name
  tables or scroll sizes, at one device pixel per CSS pixel, went from 1,741.2
  to 1,996.6 points; 289 are better and 13 worse. One of the 13 was the rule
  for scroll sizes (`2026-10-20_observers_and_timing_plan.md` F6); with the
  final rule its 396 tests have 8 better and none worse. The other twelve:
  - Five need HTML's `vertical-align: middle` in cells, which the default
    style sheet doesn't have yet: `visibility-collapse-rowspan-002`, `-005`
    and `-002-border-separate`, `visibility-collapse-rowcol-002`,
    `tentative/rowspan-height-redistribution`. Read from their failing
    subtests, except `-005`, a reference test that is only assumed here.
  - Vertical tables (item 2): `border-conflict-element-vlr-003`, `-vlr-005`
    and `-vrl-004`.
  - Table fragmentation: `final-border-spacing-at-fragmentainer-boundary`.
  - An inline table with a height (`CSS2/normal-flow/inline-table-height-002`)
    and a positioned image in a cell's line
    (`quirks/table-cell-width-calculation-abspos`): item 1.
  - `extra-height-given-to-all-row-groups-004`: Chromium fails it too, and
    other WPT tests ask for what is done here.
