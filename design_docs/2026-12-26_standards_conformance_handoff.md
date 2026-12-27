# Standards conformance: handoff of 2026-12-26

**Status (2026-12-26): open work, for a new agent to take over.** The rewrite of inline-blocks, line breaking
and block layout is on `main` ("Lay out inline-blocks in their line, and let Livery break its own lines"); this
page holds what is left around it. A plan that covers a subject is linked and stays the authority; what stands
only here is marked *(only here)*. Line numbers move, so search for the names. "Design" means the last agent's
own proposal, not a ruling, unless it says Mark.

## Mark's rulings that bind this work

- The goal: "We want to pass WPT tests, but we don't want to grind our way there: we want to grow a good
  architecture for a data-oriented web rendering engine!"
- Drawing (masks, gradients, SVG) comes after the CSS value work, then the animation engine. SVG is our own, on
  the live DOM, with `svgtypes` and `kurbo` underneath and usvg as a reference to port from, drawn in
  Netrender's page backend; `<animate>` and the other animation elements belong to it ("Yeah, it should include
  animate and animation elements."). [SVG plan](2026-12-23_svg_plan.md), D1 to D4.
- Line breaking: "I would prefer a livery only solution" (Parley stays unpatched); ruling 13, nearest common
  ancestor for a break at the border of two elements; ruling 379, text fragments use the font's content area.
- "Taffy is for flex only" ([Buckram plan](2026-12-07_buckram_remaining_plan.md)). The least size of an empty
  button is his (`bca9866c66c`).
- No agent-written comments in code, no attribution lines, no pull requests; owned Rust files under 600 lines; a
  fork with more than one good answer goes to him. Publishing a crate needs his word first.

## Questions still open for Mark

1. WPT wants a line break at an element's border in four tests (`word-break-break-all-inline-004`, `-007`,
   `-010`, `overflow-wrap-anywhere-inline-003`, all `.tentative`). Firefox passes three, Chromium none. Ruling
   13 says no; does it stay?
2. The default WebAssembly runtime of native hosts. `wasm/core` lost 107 of 259 points in the census of December
   25, nearly all because wasmi refuses heap types without the gc feature. Wasmtime is there behind the feature
   `wasmtime`. Measure `wasm/core` on both first ([WebAssembly plan](2026-11-25_webassembly_pages_plan.md),
   question 4).
3. A new `genet-taffy` release: `AlignmentSafety::SafeTowardsEnd` (draft below) and the 22 upstream fixes
   missing since 0.15.1 ([grid plan](2026-12-08_css_grid_plan.md), F20). **Answered 2026-12-27: "Yeah,
   absolutely."** `genet-taffy 0.17.0` has both (`support/patches/taffy/GENET_PATCHES.md`).

## Unfinished table work ([Buckram plan](2026-12-07_buckram_remaining_plan.md), B5)

Done and landed: sizes, rows, corners of collapsed borders, placement of spanning cells, linear time,
backgrounds inside cells.

- **Item 1, tables in the main pass.** Both builders size a table before the main pass from a guessed container
  width (`layout/table_pass.rs`, `apply_buckram_table_layout` in `layout/build_inline.rs` and `build_block.rs`).
  It also makes the incremental layout refuse every page with a table in the changed region (`node.kind !=
  AlgorithmKind::Table` in Buckram's `replay.rs`).
- **Item 2, the table's own flow.** `table_flow` answers `HORIZONTAL_LTR`. To change with it:
  `commit_table_block` and `commit_table_structure` (write inline starts as x), `relative_table_part_offset`,
  the ledgers, `table_border_order`'s mirroring, `scroll_batch_admit.rs`, and `laid_out_flow` goes. Cambium
  waits for right-to-left columns. WPT: `css-writing-modes/table-progression-*`, `border-conflict-element-*`,
  `css-tables/absolute-tables-*`, `fixed-table-layout-collapsed-border-rtl-*`.
- **Item 5, one pass over collapsed borders** *(design only here)*. Replace `resolve_table_border_candidates`
  (`table/borders.rs`, 1,582 lines) by one flat array of edges, rows + 1 times columns, then columns + 1 times
  rows. Walk cells, rows, row groups, columns, column groups, table; a later source wins only when strictly
  stronger. Users: `table_borders.rs`, `table_shadow.rs`, `layout/table_pass.rs`, `layout/tables.rs`,
  `layout.rs`, `border_geometry.rs`.
- Look whether `CSS2/tables/table-visual-layout-018` (item 3) passes now, and look again at
  `visibility-collapse-rowspan-002`, `-005` and `visibility-collapse-rowcol-002`: the default sheet has
  `vertical-align: middle` for cells since.
- Not looked at: about 77 random pages with `visibility: collapse`, captions or a group height that differ from
  Chromium, and `css-tables/collapsed-border-background-inset`, which passed before the rewrite.

## `inline-flex`, `display` and baselines *(only here)*

Not started in the tree. Cambium waits for it (`.command-menu-bar`, its `tests/tip_layout.rs` and app rules in
Turnstone, Woodshed and Graphshell); tell that session when it is on `main`.

- **Draft**: `display.rs.draft`, never compiled. `Display` is a keyword list in Livery's
  `values/property/animation.rs`; the draft makes it `None | Contents | Box { outside, inside, list_item } |
  Part(TablePart)` with a parser for all word pairs. Ruby values stay out until ruby layout exists. All users
  are in genet-livery, `livery/build.rs` and `livery/tests/property_space.rs`; no other repository names the
  type. Questions that code asks: `is_inline_flow()`, `is_table()`, `is_flex()`, `is_grid()`, `is_list_item()`,
  `is_atomic_inline()`. `layout/flex_axes.rs` has a `debug_assert_eq!(parent.display, Display::Flex)`.
- **Second step**: the computed `display` of floats, positioned boxes, items and the root is blockified in the
  style walk, which must then know whether the nearest ancestor that isn't `contents` holds items. The value
  before that is kept for static positions.
- **Rules for baselines** (CSS Align 3, 9.1): a block takes its first and last baseline from the first and last
  line box or block child that has one; tables are skipped inside an inline-block; a box that scrolls in its
  block axis gives its bottom margin edge; a multicol container the highest first and the lowest last one of its
  columns; a flex item without a line box has its border box's edge.
- **Where they travel**: `LayoutOutput.baselines` during the run, `nodes[].baselines` after it
  (`propagate_baselines_within`), `line_baselines` for inline-blocks (`run/line_boxes.rs`). `run/containers.rs`
  gives an inline-block that ends with a flex or grid box its *first* baseline, as Chromium does; CSS Align
  wants the last item's.
- **Still wrong**: columns, text areas and text fields as the last child of an inline-block, vertical
  inline-blocks (`children_in_flow` uses `location.y`), `last baseline` alignment (20 WPT tests),
  `baseline-source`, `alignment-baseline` (17 tests).
- **Tests**: 40 pages with Chrome 159's numbers in the project library (`inline-flex/`, also `cases/iflex.txt`:
  20 of 40 as in Chromium now), `cases/ibbase.txt`, `cases/rv3_a2.txt`; WPT
  `css-flexbox/flexbox_computedstyle_display*`, `css-display/*`, `css-align/baseline-rules/*`,
  `css-flexbox/intrinsic-size/flex-item-compressible-002`.
- **`run-in`** after it (237 files in `css-display/run-in`): in Buckram's box fixup before `wrap_inline_runs`, a
  run-in sequence moves to the start of the block after it, after its marker, unless that is a flow root.

## `text-overflow: ellipsis` (target T4 of [line breaking](2026-10-02_livery_line_breaking_plan.md)) *(design only here)*

Cambium and four apps ask for it; tell that session when it is on `main`. CSS Overflow 4: one value acts at the
line box's end edge, two at line-left and line-right; whole letters and atomic boxes are hidden until the mark
fits; the mark takes the block's style; the first letter or box of a line is clipped, not replaced. Layout,
scroll sizes and hits don't change. `text-overflow-scroll-001` wants the mark to follow the scroll position, so
the cut belongs to painting, from the line's items (`LineContent`, `RunLines`) and the scroll offset. About 90
files: `css-ui/text-overflow-*`, `css-overflow/text-overflow-*`.

## Layout, by plan

- **Old layout kept after a DOM change** (B2 item 6), about 1 of 70 random changes, on `main` before too.
  `prepare_frame` in `document/frame.rs` tries `reformat_roots`, then `layout_retained_formatting_root` compares
  only the root's border box. *Ideas*: accept a root only if its recorded answers come out the same
  (`AlgorithmTree::answer_again`, `NodeReplay::answers_like`), or give `LiveryDocument` the `relayout_changed`
  route. Five cases in `reviews/block-layout.md`, item 1; `change.sh` finds more; WPT
  `css-grid/grid-items/grid-size-with-orthogonal-child-dynamic`, which passed before.
- **Positioned boxes** ([box alignment](2026-12-25_box_alignment_plan.md), phases 3 to 5 and 7): the static
  position as a rectangle with an alignment (Taffy hands over one in `oof_candidates`), `align-self` and
  `justify-self` in the solver with the overflow limit rectangle, and each such box laid out once as a root of
  its own. `positioning/area.rs` has the solver's new shape. WPT differs from the draft for `safe` on static
  positions (csswg issue 11934): follow WPT. `css-writing-modes/orthogonal-static-position-margin` passed
  before.
- **A float or positioned box in the middle of a line** still ends it (B3) *(design only here)*: they should
  become children of the text leaf like inline-blocks; `FloatLineConstraints` needs a method that places a float
  for the breaker, and `wrap_inline_runs` must keep out-of-flow boxes inside a run. Pages marked `.differs a
  positioned box or a float in the middle of a line`.
- **Real boxes for `::before`, `::after` and list markers** ([generated
  text](2026-09-26_generated_text_plan.md)) *(design only here)*. Only plain inline text and some positioned
  ones get a box; 483 WPT tests style them otherwise and lost 371 points. **Draft** `generated-boxes.patch` (11
  files; seven no longer apply): `BoxOrigin::{Pseudo, PseudoContent}` with `BoxSource = (Id,
  Option<PseudoElement>)` in Buckram, `GeneratedBox { style, content }` in the style plane. Then: box input, one
  `build_styled_box` in both builders, text maps keyed by `BoxSource`, the painter's child lists with `::before`
  first and `::after` last, hit testing and `getComputedStyle`. `StylePlane::of_box(&CssBox)` instead of
  `styles.get(origin.node())`, which takes the owner's style. A single image makes the pseudo-element the
  replaced box only when it sets its own size; else the content is a list.
- **Quirks mode heights** (B2 item 4); Chromium's answers in `cases/quirkh.txt` (19 of 83 right).
- **`contain-intrinsic-size`, `content-visibility: hidden`** (B2 item 1), about 110 tests.
- **Columns** ([multicolumn](2026-12-02_multicolumn_continuation_plan.md)): flex boxes, grids and tables that
  break, `orphans` and `widows`, positioned boxes when columns are balanced. Five tests passed before the
  rewrite and fail now: `css-break/box-shadow-001`,
  `css-multicol/{multicol-inherit-003,nested-after-float-clearance,spanner-fragmentation-012,non-adjacent-spanners-001}`.
  Look at these first; the last one is a spanner nested in a block with a height.
- **`box-decoration-break: clone`** on inline elements over several lines (43 files), `EdgeSide.is_cloned` is
  there.
- **Grid's own width** when an item's width follows its height ([grid F22](2026-12-08_css_grid_plan.md)); key
  the size query by `ContentBasis`.
- **Known and left**: percentages inside a box while its keyword limit is measured (32 of 160 `kwbasis` pages);
  nested spans take about cubic time in `LiveryDocument::frame` (400 deep: 12 s in a debug build); 1,500 nested
  blocks overflow an 8 MB stack.

## Text and painting *(only here unless linked)*

- **Visible children of `visibility: hidden` elements aren't drawn.** `begin_node` in `paint.rs` returns `None`
  and the children are skipped. A hidden element should paint nothing of its own but keep its clips, transform
  and opacity. Mind the host slots that store command indices. WPT `CSS2/visufx/visibility-*` (27).
- **Line feeds between East Asian letters** and `white-space-trim` (about 45 tests,
  `css-text/line-breaking/segment-break-transformation-*`): the decision belongs into `for_each_unit`
  (`text/white_space.rs`), and `text/authoring.rs` maps offsets through the same function.
- **A range's rectangles** by CSSOM View: whole letters, element boxes, offsets mapped to shown text
  (`LiverySelection::range_rects`).
- **Sizes for scripts.** Chromium rounds `offsetWidth` alone from the exact width; Genet takes rounded boxes
  (`css-flexbox/percentage-heights-012`). The painter snaps by itself now, so layout could stop rounding.
- **Paint order inside a line**: each inline box's background and shadow belong right before its own text
  (`css-backgrounds/box-shadow-overlapping-001`). Best as one flat list of items for each line.
- **Scroll sizes** ignore transforms and what lies to the left in right-to-left scrollers. `::first-line`,
  `::selection`, `unicode-bidi` (ruling 5 of the line breaking plan) and `zoom` are missing.
- `css-text-decor/text-decoration-thickness-percent-001` and `css-variables/vars-font-shorthand-001` changed on
  the Mac with letters that keep their exact place; not looked at.
- The text-less `layout()` with `build_block.rs`, `sequential_multicol` and the second collector in `text.rs`
  can go once genet-render's accessibility tests and `document/colors.rs` use the layout with text.

## Style and scripts

- **The cascade** ([plan](2026-12-24_single_cascade_plan.md)): phase 3 (matched rules by reference) and phase 6
  (`@scope`). **Draft** `cascade/` (never compiled, older than `main`'s layers): use `MatchedRule<'a>` and the
  one sorted run. `:scope` and `&` need a root given from outside; ask the session that owns Cadency's `State`.
- **CSS values** ([plan](2026-12-23_css_values_plan.md)), phases 5 to 9: one style session for all pages (script
  pages run no transitions, keyframes or `position: sticky` today, and every read of a used value lays the page
  out anew), typed readers, `calc()` everywhere, missing properties.
- **Style objects**: `element.style` as a real `CSSStyleProperties` interface with accessors on its prototype;
  closes `css-conditional/js/CSS-supports-CSSStyleDeclaration` (1,070 of 1,495 subtests) *(only here)*.
- **`cssRules` of another site's sheet must throw a `SecurityError`** *(only here)*.
- **Fonts** ([plan](2026-12-23_font_faces_plan.md)): each awaited family costs a full rebuild; a page's fonts,
  sheets and images are fetched synchronously.
- **Vano: an index for long key lists** *(only here)*. Opening a frame spends most of its time in linear scans
  (`property_storage.rs`, `ordinary/shape.rs`). Design: for more than 32 or 64 keys a table from key to
  position, dropped at a collection.

## Drawing (after the values, by Mark's order)

Netrender's page backend lacks a fill rule on `PathItem` and `ClipKind::Path`, brushes for path fills, masks
from drawn content (`LayerSpec.mask` is dropped in `paint_list_render/src/emit.rs`), most blend modes, and draws
double, ridge, inset and outset borders solid. Then clip paths and the [SVG plan](2026-12-23_svg_plan.md).
Emblem's `pictograph`, Cambium, Graphshell and Turnstone use `paint_list_api` too.

## What changed for hosts

Cambium, Graphshell, Turnstone, Woodshed, Emblem and Isocosm take Genet by `branch = "main"`. None of them used
the removed names when they were searched. Cambium (`9a958ff7`) compiles against this without a change; the
others weren't compiled.

- **No host sets `Device.resolution`** (only `genet-scripted/livery.rs` does). Boxes, pictures and baselines are
  painted on whole device pixels now, so at a window scale other than 1 they snap to whole CSS pixels until the
  host gives its window's scale there. `resolution` media queries become right with it. A host's vector images
  keep their exact place.
- **Three of Cambium's tests need a new number**: `check` in `cambium-rootstock/src/semantics/text/measure/tests.rs`
  compares the top of a letter's box with that of the painted selection. A letter is as high as its font's
  content area now (16px in the test), the selection as the line (20px); compare their middles. The other
  1,646 tests of `cambium`, `cambium-rootstock` and `cambium-desktop` pass.
- Try `.command-menu-bar` once `inline-flex` works. Cambium's workarounds for transforms in scroll sizes and for
  right-to-left tables stay needed.
- Sizes that move: buttons and drop-downs are as wide as their label, floats beside text count in shrink-to-fit
  widths, an inline element has one box per line as high as its font, `Range` and `text_rects` give the font's
  content area, a minimum wins over a smaller maximum, positioned boxes follow their containing block in
  percentages, `clientWidth` of an inline table holds its borders.
- New: `LiveryLayout::text_rects`, `Size::Stretch` and `FlexBasis { Content, Width(Size) }` in Livery,
  `BlockSizeValue::Stretch`, `BoxRatio`, `PositionedBoxGeometry::with_size`, `TableFragments::cells_by_track`,
  `InlineContent` with `AlgorithmTree::with_lines` in Buckram.
- Gone or changed: `BlockAlgorithm`, `BlockDeferral`, `set_column_line_reader`,
  `Fragment::from_physical_with_logical` (now `from_physical`),
  `FloatLineConstraints::horizontal_physical_space` (now `line_left_space`), `propagate_baselines()` (now
  `propagate_baselines_within(root)`), `fragmentation_output()` gives a value, `static_layout` is the margin
  box, four fields of `TextShapingStats`. `max-width: auto` and `width: none` are refused.

## Not this work

Mouse, pointer, key, wheel and scroll events belong to the Graphshell project's thread; the `Window` interface,
custom elements in forms, `::first-letter` and variable font drawing to the session on browser standards; WebGL
to the agent that has it.

## Tools and drafts (machine-local)

`Code/testing/genet/page-compare/` on O-PC, a copy on the M4 iMac in the same place; its `README.md` says how to
run each. The drafts are also on the branch `standards-drafts` of this repository, folder `drafts/`.

- `cases.sh <set>` lays out the pages of `cases/<set>.txt` in Genet and in headless Edge and prints the
  differences; `fox.sh` adds Firefox, `change.sh` compares a kept layout with a fresh one after DOM changes,
  `draw.sh` compares pixels, `wptedge.py` asks both browsers about a WPT file.
- The same pages, 4,143 and 630 for tables, are tests: `cargo test -p genet-livery --test pages` (format in
  `genet-livery/tests/pages/README.md`). A page marked `.differs` fails once it is right; take the mark off
  then.
- WPT: `genet-wpt` on this machine for reference tests (`wpt/dirs.py`, whole folders side by side), upstream
  wptrunner on the M4 (`~/Code/output/genet-conformance-20261222/runset1.sh <build> <list> <out>`). Use one
  device pixel per CSS pixel. Lists: `bigA.txt`, `bigB.txt`, `worse20.txt`, `worseA22.txt`, `worseB22.txt`.
  Builds: `after24` (this rewrite) and `main22` (main before it). `build24.sh` makes one from a worktree
  `~/Code/worktrees/genet-conformance`, which is gone and has to be made again; `tools/` holds the scripts that
  compare runs.
  Numbers in the [Buckram
  receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-07_buckram_remaining_plan_receipts.md).
- Compare a new fault with `main` before calling it a regression, and with a second browser before calling it a
  fault. Where Chromium fails a WPT file, WPT decides.
