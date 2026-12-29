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

Built 2026-12-26 (Findings): one block algorithm for every block container, line
boxes laid out inside the text they stand in, one aspect ratio per box, `stretch`
as a size, and no Taffy block route or `BlockDeferral` any more. What is left:

1. `contain-intrinsic-size` is read for positioned boxes only, and
   `content-visibility` isn't there (`css-sizing/contain-intrinsic-size/*`,
   `css-contain/content-visibility/*`). `BlockStyle.size_containment` could hold the
   content size of a contained box in each axis instead of a flag.
2. A grid whose item's width follows its height still gets its own max-content
   width from the columns alone
   ([css_grid F22](2026-12-08_css_grid_plan.md)).
3. `last baseline` alignment in flex and grid, and `align-content: baseline` of
   items ([box alignment](2026-12-25_box_alignment_plan.md)).
4. Heights in quirks mode: `html` and `body` fill the window, and a percentage
   height looks through boxes without a height (`quirks/percentage-height-*`,
   `quirks/{html-fills-viewport,body-fills-html}-quirk*`,
   `css-sizing/stretch/stretch-quirk-*`). The first is a flag on `BlockStyle`
   that gives the box the transferred height a ratio gives it, the second a kind
   of block basis that only a plain percentage `height` may use.
5. Flex and grid children switch the columns of a multicol container off
   (`supports_column_children`); that belongs to B1 item 5.
6. A kept root is judged by its border box alone. `layout_retained_formatting_root`
   lays a changed text root out in the size it had and doesn't ask whether it still
   tells its parent the same (baselines, content widths). Of 1,800 random changes 26
   left a box in another place than a fresh layout does, 25 on main before this
   work. Either the root's recorded answers have to come out the same
   (`AlgorithmTree::answer_again`), or that route goes.

**Done when** the six are gone and `genet-livery/tests/pages.rs` marks no page
with one of them.

### B3. Row 12, floats and shapes

The exact shape-box map last stood at 15 red files: two horizontal
padding-box paint/overlap cases, two rounded margin-box cases with floats split
from an inline formatting context (a float in the middle of a line still ends the
line), eight vertical or sideways rounded cases
that need the axis transform, and three `shape-margin` cases that need an
expanded contour. `shape-margin` is declared in `livery/properties.toml` but
not consumed by layout. Basic shapes, paths, image and gradient alpha maps and
threshold semantics are unimplemented.

**Done when** the shape-box map has no unassigned red file and each shape
family has a structural fixture.

### B4. Deletion

`FragmentPlane` and `BoxFragmentPlane` are gone (checked 2026-12-26), and Taffy
is reached only for flex containers. `TableFragmentPlane` in
`genet-livery/src/layout.rs` goes when tables are laid out in the run (B5,
item 1).

**Done when** no map from boxes to rectangles stands beside the fragment tree.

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

- 2026-12-28. The table wrapper registers its grid with Buckram. The run
  measures and places the table from its containing block, and the fragment collector reads the
  resulting columns and rows. Positioned tables also use the containing
  block supplied by the positioning solver. The edge sweep projects border
  winners in the grid's logical flow; it does not mirror them after conflict
  resolution. The table shadow and block ledgers are gone.
- 2026-12-28. A positioned subtree can answer different sizing questions
  before and after its size settles. Reusing only the settled answers can
  cause a changed menu to keep its old intrinsic width. Buckram separates
  those answers, and a missed answer in a positioned subtree reopens that
  subtree. The document's local formatting-root route still needs a general
  parent-answer proof: routing it directly to borrowed replay lost
  previously retained fragment identities and was not kept.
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
- 2026-12-26. **Fixed tables.** CSS Tables 3 lays a table out by its first row with
  every width but `auto` and `max-content`, and WPT asks for that
  (`css-tables/fixed-layout-2.html`). Both browsers use the automatic way for
  `fit-content(…)`. What the first row's cells hold counts only for a table that
  takes its width from them (`min-content`, `fit-content`).
- 2026-12-26. **Vertical tables run from left to right for now.** `laid_out_flow` in
  `layout/table_pass.rs` gives all their parts but cells and captions a horizontal
  flow until open item 2 is done. The width of the columns counts for the parent only
  when both run the same way, so a table in a vertical box has its own height.
- 2026-12-26. **A cell takes the first free slot of its row**, as HTML's table model
  says, even if its span then runs into a cell from the row above. Before, it looked
  for a place where the whole span was free, from the first column on.
- 2026-12-26. **Rows and columns draw nothing themselves.** Each cell draws the
  backgrounds of the column group, column, row group and row it starts in, inside its
  own box and corners, but positioned by the whole track (CSS Tables 3, "Drawing cell
  backgrounds"; `TableFragments::cells_by_track`). So the gaps between cells, missing
  cells and cells hidden by `empty-cells` show the table. A hidden row gives its
  visible cells no background; Chromium paints it there.
- 2026-12-26. **Nothing inside the layout of one cell may walk the whole tree.** Three
  places did (the baselines of all nodes, the text batch's check for errors, the grid
  a table part belongs to), so 1,000 cells took ten seconds in a debug build.
- 2026-12-26. The client size of a table holds its borders, for `inline-table` too, and
  `clientLeft` and `clientTop` are 0 (WPT `cssom-view/table-client-props`; Chromium
  answers with the border there).

- 2026-12-26. **One block algorithm.** Blocks had two layout routes, Taffy's and
  Buckram's, with 15 reasons to choose the first, and each inline-block was laid
  out apart from the page by a third, without lines. `taffy_adapter/run/` now lays
  out every block container: `block_layout.rs` and `block_children.rs` place the
  children, `sizes.rs` resolves sizes, `content_sizes.rs` answers min- and
  max-content, `block_columns.rs` the columns, `line_boxes.rs` the boxes that
  stand in a line, `replaced_leaf.rs` images and controls, `flex_items.rs` what
  Taffy's flex code needs to know about its items, `roots.rs` the entry points.
  4,143 pages with Chromium's numbers check it, beside the 630 of the tables
  (`genet-livery/tests/pages/`).
- 2026-12-26. **An inline-block is a child of its text.** The text leaf asks for
  the box's contribution, breaks its lines, then has the box laid out in the space
  its line has (`InlineContent`, `LineHooks` in `taffy_adapter/content.rs`). In
  the tree such a box sits at (0, 0) of its leaf; its place comes from the line.
- 2026-12-26. **Facts the code rests on**
  - Sizes come from `BlockStyle`. Only a box with `has_nonlinear_lengths` reads the
    Taffy style, so a setter must change both.
  - A box without children is a leaf without a context and goes through the block
    code; a leaf with a context asks its measure function.
  - Taffy's measurement cache compares only the parent's width, so `NodeCache`
    keeps answers apart by the parent's height too. Its flex code asks items
    without a parent size along the line; Buckram fills that in. It takes a known
    cross size for definite even where a maximum cut it; Buckram drops it then.
  - Before each flex pass Buckram writes keyword and stretched sizes of the items
    as lengths. Taffy knows `stretch` as a size, but not as a limit, not beside
    auto margins and not in its automatic minimum.
  - What shapes an answer must be part of the question, or of `NodeReplay`. That is
    why a stretched box is told which of its parent's margin sides are open.
  - In turned flows a fragment's logical rectangle starts at (0, 0) and never moves;
    in horizontal ones it is in page coordinates.
  - `final_layout` is rounded, `unrounded_layout` and static positions are not.
    A used end margin holds the space an over-constrained box leaves over.
- 2026-12-26. **Floats and content widths.** The max-content width of a block with
  floats adds the floats of one line to the widest thing beside them. Text that is
  only white space between two floats has no line and doesn't end that line of floats;
  an empty block does. A box that avoids floats goes where its margin box fits, its own
  margin overlapping the float (614 generated pages, all as in Chromium).
- 2026-12-26. **Clearance** (`block/block_start.rs`). A box needs it when a float of its
  side ends below its hypothetical top edge, with its own margins and those of its first
  descendants collapsed with everything before it. While the start of its parents is
  still open, that margin moves them too, and with them the floats placed since it
  opened. With clearance the box stands right below the float, and its margins don't
  join the parent's. An empty one goes on collapsing its margins with what follows, but
  not with the parent's end. A parent is judged by its own margins, as if its cleared
  descendants were already apart. Of 900 random pages 833 are the same in Chromium,
  Firefox and Genet, 62 as in one of the two, 5 as in neither. Where Genet follows
  CSS 2 against Chromium, the pages say so (`tests/pages/clearance.txt`): Chromium keeps
  the margins of an empty cleared box apart though they carry it past the float (Firefox
  doesn't), and lets a cleared flow root's margin collapse with its parent.
- 2026-12-26. **Baselines of inline-blocks.** The last line box or block with baselines
  gives it; tables are skipped, and a child that scrolls counts with its bottom margin
  edge. For a flex or grid child Genet takes the first baseline, as Chromium does; CSS
  Align 3 wants the last item's. Columns, text fields and text areas as last child, and
  `baseline-source`, are open.
- 2026-12-26. **Keywords as sizes and limits.** `min-content`, `max-content` and
  `fit-content` mean the content's size, whatever `box-sizing` says. A box with a ratio
  takes the transferred size instead when its other axis is known, and else its content
  within the other axis's transferred limits. Grid items and items of a flex row are
  asked for the content size when such a limit cuts a set size (`run/item_limits.rs`).
  Flex boxes with a ratio keep the automatic minimum; Chromium leaves it out.
- 2026-12-26. **A least height by content beats a smaller maximum**, as every minimum
  does: `min-height: min-content; max-height: 5px` leaves an image, a flex box or a grid
  at its content's height (`BlockStyle::is_limited_by_content`). Taffy clamps a flex
  container by the limits of its own style even when the size is given, so the container's
  maximum leaves that style during its layout. Of 623 pages 572 are as in Chromium, 437
  before. In the other pages a flex box has a definite height of 5 or 10px, set or by
  stretching: its content is the height of its items here, as CSS Flexbox 9.9.2 has it, and
  that definite height in both browsers. WPT's `range-percent-intrinsic-size-2` and `-2a` want the
  minimum of a range input to count for its grid row and not for the input; Firefox
  does that, Genet and Chromium don't.
- 2026-12-26. **A percentage of an unknown height** is no limit, in a column too. Taffy
  passes the main size it found on as the parent's size when it measures and lays out the
  items, so `max-height: 50%` cut images and flex boxes in a column without a height, and
  `min-height: 200%` fell back to the automatic minimum. `with_item_basis` gives the
  items the definite size only, and `settle_least_share` writes such a minimum as 0
  (`run/flex_items.rs`; 180 pages, all as in Chromium).
- 2026-12-26. **What a column may cut.** Scroll containers, boxes with size containment,
  inline-level boxes, buttons and table parts stay whole (`BlockStyle.monolithic`), and
  boxes with a formatting context of their own when they float or hold floats. Flow
  roots, `contain: layout` and blocks with `align-content` are cut like other blocks.
- 2026-12-26. **One ratio.** `BoxRatio` on `BlockStyle` is the only place that
  holds one, and every box applies its own; no Taffy style has a ratio. A natural
  ratio and one written with `auto` are always the content box's. Images follow
  CSS 2.1's table of limits (`replaced.rs`). Before, 53 of 190 pages with canvases
  came out distorted.
- 2026-12-26. **`stretch`** fits the margin box into the available space; without
  one, `width` and `height` act as `auto`, `min-*` as 0 and `max-*` as `none`
  (css-sizing-4). In the block axis a margin that collapses through the parent's
  open side counts as zero, which is what WPT and Chromium do; the draft doesn't
  say it. 364 of 381 generated pages are as in Chromium; the rest wait for static
  positions, tables in the run, quirk heights and `inline-flex`.
- 2026-12-26. **Content widths depend on the height.** A column that wraps and a grid
  that repeats its rows are as wide as their own height makes them, so what a node
  remembers of its content widths is keyed by `ContentBasis`: its height or the
  limits of it, and for repeated columns the limits of its width
  (`run/content_basis.rs`). Whatever else comes to shape a content width has to
  join that key.
- 2026-12-26. **Percentages inside a box whose limit is a keyword** follow the
  height that is set, as if the limit weren't there (`Extents::percentage_basis`).
  The limit then counts for the box itself, in flex boxes and grids too.
- 2026-12-26. **Lengths with bounds.** `FlowLength` holds one linear length between
  two constants, so `min()`, `max()` and `clamp()` with one percentage are exact in
  every place that resolves a length. Only math that has no such form still marks a
  box `has_nonlinear_lengths`.
- 2026-12-26. **Containment goes by the box**, not by the element
  (`genet-livery/src/layout/containment.rs`). Size containment does nothing on
  tables, their inner parts and inline boxes. A contained image has neither a
  natural size nor a ratio. A box with layout containment gives no baseline to
  anything around it, and one with `container-type` is a formatting context.
- 2026-12-26. **Positioned boxes** (`positioning.rs`, `positioning/area.rs`,
  `taffy_adapter/positioned.rs`, genet-livery's `layout/positioned/settle.rs`).
  - One axis at a time is solved between the two insets. A static position is that
    of the margin box, with the edge of the parent that the box keeps to.
  - Automatic margins share what is left between two set insets, also when too
    little is left; in the inline axis the end margin takes that alone.
  - Percentages of sizes, limits, paddings and margins are written into the tree as
    lengths once the containing block is known. The layout runs again until no size
    changes, at most 32 times, and forgets only what the changed boxes and their
    ancestors had answered. Content widths are measured again when a height becomes
    known.
  - `width` and `height` are read in the flow of the containing block, not of the
    parent. A box with content is placed by the size it is shown with, in whole
    pixels (`PositionedBoxGeometry::with_size`), so a centred dialog stands in the
    middle of its window.
  - Of 200 random pages 197 are as in Chromium, 117 before. Missing are
    `align-self`, `justify-self` and static positions that alignment moves
    ([box alignment](2026-12-25_box_alignment_plan.md), phases 3 to 5).
- 2026-12-26. **`html`'s box has the principal writing mode** (that of `body`), so
  around a vertical body it fills the window's height. Flex and block layout ask
  the box for its flow, not the computed style.
- 2026-12-26. **Controls.** A block-level button is as wide as its label, its
  content always stands in the middle, and a control between two set insets fills
  the space (WPT `position-absolute-semi-replaced-stretch-*`). The least size of an
  empty button is Mark's ruling of 2026-09-25 (`bca9866c66c`) and stays; browsers
  have none.
- 2026-12-26. A cell whose content ends above its baseline (a nested table with a
  negative bottom margin) made its row as high as the baseline.
- 2026-12-26. Other faults that went with the old routes: a maximum won over a
  minimum; percentage heights stopped at anonymous blocks; limits of positioned
  boxes counted twice; inline images ignored percentages; `calc()` on images counted
  as 0; percentage paddings of flex items were missing from the width of a
  container that shrinks to fit; floats in vertical flows went to the wrong side;
  layouts doubled with each nesting level once a float was near.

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
- 2026-12-26. B2 closed but for its six open items. WPT numbers in the
  [receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-07_buckram_remaining_plan_receipts.md).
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
