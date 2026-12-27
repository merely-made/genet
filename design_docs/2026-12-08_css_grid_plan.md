# CSS grid: from track lists to grid geometry

**Date:** 2026-12-08

**Status (2026-12-23):** in progress; rulings D1 to D7 taken, G0 to G2 landed, G3 under way (the grid
port and grid items on Buckram's block layout are in). On `main` since
2026-12-23. The branch `grid` was cut from the `writing-modes` tip
`9f000fe8e7b` with `main` `f6e6c6dd7fb`, then `a8d21833ba7` (2026-12-16),
merged.
Successor to item 3 of [flex and grid remaining](2026-11-03_flex_grid_remaining_plan.md),
which keeps flex; its item 4 (the sixteen grid pass-to-fail cases) moves here.

The 2026-12-07 upstream run (WPT 4683b81f, Vano on the M4) put `css/css-grid`
at 21%. This plan treats grid as one formatting context with a style model,
a layout model and a retained result that CSSOM, positioning and
fragmentation read, not as a test family.

## Evidence

From the 2026-12-01 census at `fe59211e404` (maps under
`Code/testing/genet/wpt-census-fe59211e404/maps/`), same corpus family as
4683b81f:

- **Reftests:** 1,092 run, 335 pass, 757 fail. 454 of the reds are in
  `grid-lanes/` (CSS Grid 3, 497 files). Outside it: `alignment` 104,
  `abspos` 59, `grid-items` 54, `subgrid` 50, `grid-model` 18, the rest
  under 10 each.
- **Testharness (Vano, Bole identical):** 606 files, 16 pass, 128 fail,
  462 error. 421 of the errors are harness timeouts, 41 harness errors.
  `parsing/` is 54 fail of 60.

Local probes on the `writing-modes` runner (2026-12-08, both engines, same
result): `window.onload = fn` and `addEventListener('load')` complete;
`<body onload="...">` never runs; `document.fonts` is undefined.

Feature scan of the red files (regex over sources, so an upper bound per
feature; `classify.py` beside the maps):

| Feature in source | Reftest red | Testharness red or error |
|---|---|---|
| `<body onload=…>` | 3 | 389 |
| `document.fonts` | 0 | 292 |
| vertical or sideways writing mode | 139 | 184 |
| `position: absolute/fixed` | 159 | 103 |
| `baseline` | 161 | 81 |
| `auto-fill` / `auto-fit` | 147 | 86 |
| subgrid | 86 | 12 |
| named lines | 23 | 66 |
| `grid-auto-rows/columns` | 28 | 40 |
| `fit-content()` | 20 | 37 |

## Findings

Read on `9f000fe8e7b`.

**F1. The testharness reds are mostly unrun, not wrong.** `check-layout-th.js`
starts from `<body onload="checkLayout(...)">`, often inside
`document.fonts.ready.then(...)`. The event-handler IDL attributes exist
(`script-runtime-api/dom/bootstrap.js:7330`), with window reflection for
`<body>`; the content-attribute form is marked deferred there. There is no
`FontFaceSet`. Both gaps are engine-wide: `css-flexbox`, `css-align` and
`css-sizing` use the same driver.

**F2. Livery's grid value model was a subset of Grid 1** (closed by G1). `livery/src/values/property/grid.rs`:
`GridTrack` is `auto | min-content | max-content | <length> | <percentage> | <flex>`,
with `minmax()` and integer `repeat()`. Missing: line names, `auto-fill` and
`auto-fit`, `fit-content()`, `calc()` breadths, `subgrid`. Placement
(`grid-row-start` and friends) is `auto | <integer> | span <integer>`: no
custom idents, no `<integer> <ident>` or `span <ident>`. `grid-auto-rows`,
`grid-auto-columns` and `grid-template-areas` are `[[unimplemented]]` in
`livery/properties.toml`. The
`grid`, `grid-template` and `grid-area` shorthands accept the line grammar
only, and serialization does not follow shortest-form rules.

**F3. The lowering drops what Taffy can already do.** `genet-taffy 0.16.2`
(upstream 0.15.1) has named lines, `grid-template-areas`, auto tracks,
`auto-fill`/`auto-fit`, `fit-content()` and `calc`.
`genet-livery/src/layout/taffy_style.rs:164` lowers only template tracks,
flow and integer placement. Taffy has no subgrid and no grid-lanes.

**F4. Grid axes are physical.** Taffy's grid works in x/y. Vertical grids are
handled only for out-of-flow static positions
(`taffy_style.rs:561`, `map_vertical_grid_static_alignment`); in-flow
vertical grid layout is not logical.

**F5. No layout result reaches CSSOM.** `getComputedStyle` reads the style
plane only (`genet-livery/src/document.rs:514`). CSSOM resolved values for
`grid-template-rows/columns` are the used track sizes when the element is a
grid container; the `computed-withcontent` and `implicit-track` parsing
files test exactly that. Buckram already enables Taffy's
`detailed_layout_info` (`DetailedGridInfo` carries track sizes), but nothing
retains it.

**F6. Grid-lanes is a draft.** `display: grid-lanes` is the CSSWG's masonry
switch in CSS Grid 3 (Working Draft 2026-01-21). WPT 4683b81f tests
`grid-lanes-direction`, `grid-lanes-pack`, `flow-tolerance` and a
`grid-lanes` shorthand; parts of the syntax were still moving in early 2026.

**F7. Two engine gaps shape content-attribute handlers (2026-12-09).** Vano's
`with` statement does not bind its object (`with({b:2}){b}` resolves past
it), so on Vano handlers compile against the global scope; the bootstrap
probes for this (`scopedCompile` in `dom/bootstrap.js`) and the scope test is
Bole only. Bole's `new Function(params, body)` does not parse the body
alone, so a body that closes the wrapper's braces would escape it; the
bootstrap parses each body in a plain `Function` first. Both are engine
work outside this lane.

**F8. Disk mode refused module imports (2026-12-09).** A module script's
`import` resolves against the document URL to `http://web-platform.test/...`;
the disk loader refused absolute URLs for document scripts, though the
worker route already mapped that origin (`ports/genet-wpt/src/harness.rs`,
`disk_origin_path`). The 32 `css-grid/abspos/*positioned-grid-descendants-*`
files reach `document.fonts.ready` only through such an import.

**F9. Left open by the G0 review (2026-12-09).** Every `addEventListener`
and dispatch makes one native `__ehTake` call, empty or not. The
`beforeunload` return-value case needs a `BeforeUnloadEvent`, which Genet
lacks. An arena with no
script binding never drains its handler queue. `FontFace` descriptors are
stored unparsed; there are no `loading*` events; `@import`ed sheets are not
walked for faces. `insertAdjacentHTML` does not exist in Genet.

**F10. What G0 leaves in the css-grid error column (2026-12-09).** Four
`grid-lanes/items/*intrinsic*` files load
`../../../grid-definition/support/testing-utils.js`, a path that does not
exist at WPT 4683b81f, so they fail in any browser. On Vano, abspos and
`animation/*-interpolation` files exceed the 30-second process cap under
load, a different handful each run; Bole finishes all of them.
`css-align/gaps/grid-gap-parsing-001` and `grid-column-gap-parsing-001`
fail their `vw` cases in style resolution, which is G1's ground.

**F11. The Fable review of G0 (2026-12-09).** Read of `d083e1c69dc`,
`5c2927bcecf` and `65fd91d5d30`, code only. Fixed with tests in G1's
commit: CSS-connected `FontFace` identity (a shadowed `var key` in
`font_loading.js` cached every face under one key, so faces were rebuilt
on each read), `<body onload>` in XHTML documents (matched on the
uppercased `nodeName`), and a slash inside a math function read as the line-height separator in
`check()`. Open, not grid ground:

- A queued handler change is dropped when its element moves to another
  arena before a drain (`transfer` in `dom/adoption.rs` does not carry the
  queue).
- A handler attribute first set during a dispatch, on a target with no
  wrapper yet, is missed for that dispatch: activation happens at drain,
  not at `setAttribute`.
- Vano has no element, form or document scope for handler bodies; the
  scope tests run on Boa only.
- CSS-connected faces start `loaded`, so a 404 source passes `check()`
  and a sheet injected after load leaves `ready` already resolved.
- `on*` accessors sit on `Node.prototype`, so Text nodes take handlers;
  `__handlers` and `__handlerWrappers` are page-writable expandos.
- Each fragment-copied element clones its attribute names into a Vec, and
  `document.fonts` re-walks every sheet per call.
- `disk_origin_path` maps only `http://web-platform.test/` and does not
  check `..` segments (harness only).

**F12. What G1 leaves in `css-grid/parsing` (2026-12-09).** Outside the
resolved-value files (G2) and the intrinsic auto-repeat `.tentative` files
(the `repeat(auto-fill, auto)` grammar from css-grid-3, with grid-lanes in
G5): eight `grid-auto-*-valid` subtests use `ex`, which Livery's length
type does not have; one `grid-area-computed` subtest uses `cqw` inside
`sign()`. Both are css-values ground. The `grid-template-*-computed` and
`grid-columns-rows-get-set-multiple` files set values on grid containers,
so they read resolved values and belong to G2. Ten
`animation/*-interpolation` subtests that passed at G0 now fail: the
target's animated value is `none` in both maps (CSS animations do not
apply there), and G0 passed them only because its parser also rejected
the `calc()` expectations, so both sides read `none`.

**F13. The Fable review of G1 (2026-12-09).** Read of the uncommitted G1
diff, code only; no parse or serialize deviation found in the WPT cases it
traced, and no panic path. Fixed before the commit: `fit-content()` limits
clamp to zero like other breadths; `repeat(calc(n), ...)` and `span
calc(n)` take math integers, clamped to the grammar's range; area
derivation indexes names instead of scanning per cell (quadratic on a
long row); one `GridTemplate::map_tracks` walk replaces two copies; dead
`GridLine` helpers and the public `split_slashes` went;
`reconstruct_grid` refuses a short value list instead of indexing past
it. It also caught that the `beforeunload` change made for F11 applied to
plain `Event`s, so it was reverted. Open: `rem` in tracks (and in
`flex-basis` and spacing before them) resolves against a fixed 16px in
`genet-livery/src/style.rs` `resolve_font_metrics`, not the root font
size; a specified math integer serializes as its value, not as `calc()`.

**F14. What G2 found (2026-12-09).** The testharness rendering session
installed its CSSOM with no fetcher, so `<link rel=stylesheet>` never
loaded: `document.styleSheets` was empty and `/css/support/grid.css`'s
`.grid { display: grid }` never applied. Every css-grid file built on the
support sheets was testing block layout. The session now fetches sheets and
the fonts they name (Ahem) through the page's resource route; images stay
unfetched. Passes lost to that change were vacuous before it:
`grid-*-resolved-values-001.tentative` asserts the withdrawn proposal that
resolved values omit implicit tracks (csswg-drafts#4475, the opposite of
the `implicit-track` files that now pass); `grid-container-ignores-first-line-001`
and `grid-item-accepts-first-letter-001` show `inline-grid` items at the
font's 17px line height instead of the inherited `line-height: 20px` (G3);
`css-flexbox` `flex-shorthand-flex-basis-middle` (items 167px wide, want
50px) and `abspos/position-absolute-003` (two bottom-aligned abspos boxes
at y=0) are flexbox layout, next door. An empty grid container ran the
Leaf algorithm, so its explicit tracks neither sized it nor reached the
resolved value; it now runs Grid. Left in `css-grid/parsing`:
`grid-content-sized-columns-resolution` (17 of 42, intrinsic track sizing,
G3), the `ex` cases (F12), `sign()` in a repeat count and `cqw` in
`grid-area-computed` (Livery's calc has no `sign()` or `abs()`), and the
intrinsic auto-repeat `.tentative` files (css-grid-3 grammar).

**F15. The Fable review of G2 (2026-12-09).** Read of the uncommitted G2
diff. Fixed before the commit: the used-value measurement zeroes the
queried element's margins, so a grid with `margin: 0 50px` in 300px
reported `150px 150px` for two `1fr` tracks; a grid container now keeps
its margins there. A subtree replacement dropped only incoming boxes'
geometry, so a retired grid kept its entry; retired boxes go too. Track
sizes print through the same four-decimal formatter as `width`, and line
names through the identifier serializer; serialization moved from Buckram
to `genet-livery/src/style/resolved_grid.rs`, leaving Buckram data only.
Server mode had no sheet route (its loader has no resource route, on
purpose, so workers use the network seam); `ScriptSrcLoader` gained a
`stylesheet_route`, and server mode GETs sheets from `wpt serve`. A
replaced box with `display: grid` and no content stays on the Leaf path.
Open: every other element's resolved `width` still comes from the
margin-zeroed measurement (a block with `margin: 0 50px` in 300px reports
`300px`), which predates this plan (`8090da1e044`); the sheet route fetches
only `.css` and font URLs, so a sheet served by a `.py` handler or an
extensionless URL stays unloaded; the XML route's session gets no sheets;
an empty abspos grid with `contain: size` loses `contain-intrinsic-width`,
as a non-empty one already did (G3); `grid-template` and `grid` still
report computed values; `record_boxes` stamps every source box of a node,
harmless while each grid node has one.

**F16. Fifteen reftests lost at G1 were vacuous (2026-12-09).** The local
reftest map after `ex` (`8e241a3265f`): 367 pass, 776 fail, 37 gained and 15
lost against the baseline. A G1 runner built at `41e1932cd1f` fails all 15,
so each was lost at G1. Every one uses syntax Livery rejected before G1
(named lines in `repeat(auto-fill, …)`, `subgrid`, `display: grid-lanes`
with auto-repeat), so test and reference both fell back to the same
layout. They now reach layout and fail on its gaps: two
`grid-auto-repeat-multiple-values` files (G3 placement), six `subgrid`
files (G4), seven `grid-lanes` files (G5).

**F17. What G3 faces (2026-12-09, after `ex`).** Reftest reds in the G3
directories: 225 (`alignment` 87, `abspos` 55, `grid-items` 55, `grid-model`
17, `grid-definition` 9, `layout-algorithm` 1, `placement` 1). Bole
testharness files with a failing subtest there: 367, carrying 5,358
failing subtests (`abspos` 2,881, `alignment` 1,246, `grid-items` 597,
`layout-algorithm` 375). Feature scan of the 225 (regex upper bound):
abspos 105, baseline 100, vertical or sideways writing mode 44,
percentages 36, overflow 30, images or aspect ratio 27, `rtl` 25, intrinsic
keywords 15, auto-repeat 14; 30 name none of these, mostly painting order
of `order`-reordered inline grids and gutters. Taffy's grid is physical
(F4), sizes rows with no baseline pass (`TODO: Support baseline alignment
in the vertical axis`), and reaches items through its own trait set.

**F18. Inline grids and grid items before the port (2026-12-09, G3).**
Livery's line builder treated only inline flow-roots as atoms, so it walked
into every inline grid and laid its items out as atoms of the outer line;
the grid's fragment then came from those atoms, not from the grid. Ten
reftests and two subgrid testharness files passed through that by
coincidence (receipts, G3) and fail once the inline grid is one atom. The
two non-subgrid files probed fail on a second gap: grid items never reach
Buckram's block formatter, whose admission takes only block and flex
parents (`BlockDeferral::BackendSizingMode`). Taffy's block fallback lays
them out instead, blind to the item's writing mode, with percentages
pre-resolved by Livery's Taffy style. Admitting grid items to Buckram's
block formatter, with the grid area as their containing block, is G3 work.
(Since 2026-12-26 every item goes through Buckram's block layout, and the block
route through Taffy is gone.)
Replaced items: the port lets `normal` act as `start` for every replaced
item, where the spec says only for one with a natural ratio or a natural
size in that axis (a broken image stretches).

**F19. Fable review of the G3 port (2026-12-09).** Nothing serious; no
behaviour lost from Taffy's grid. Fixed before commit: a grid container's
percentage padding resolved against the physical width rather than the
containing block's inline size; names after an empty auto-repeat landed one
line late; the unused relative-inset path (the host applies relative
offsets) and a second `resolve_self` removed; `buckram` declares
`MPL-2.0 AND MIT`, and `LICENSE-TAFFY` matches upstream verbatim. Open:
vertical grids export and use no item baselines (the adapter drops them);
the out-of-flow scratch pass resolves areas for bubbled candidates that
are not direct children, which only the K5 result should do; `lower_grid`
never clears a node's grid inputs; keyword-size space is computed twice
with different answers for a percentage `fit-content()` on an indefinite
basis; `grid_input.rs` copies `taffy_style.rs`'s length lowering with its
literal 16px root em; `finish_grid` finds each child by linear search;
Livery produces no `safe` or `last baseline` alignment.

**F20. Upstream Taffy grid since 0.15.1 (2026-12-10).** The port began
from `genet-taffy 0.16.2`, upstream `taffy 0.15.1`. Upstream `main` at
`6d53ad8f` has two grid fixes past that tag, both now carried into
`buckram/src/grid/`: the content-based minimum's fixed-track clamp fits the
item's margin box and baseline shim, not its border box (#1362); and a
block size measured from content reaches the item's layout as indefinite,
so percentages inside do not resolve against it (#1438; the Taffy block
fallback ignores the flag, and Buckram's block layout reads it since F22). Every other
upstream grid change since the 0.13 rebase was already in 0.15.1. Twenty-two
flex, block and abspos fixes on upstream `main` since 0.15.1 (#1363 to
#1459) are not in `genet-taffy`; that fork is outside this lane.
*2026-12-27: they are in `genet-taffy 0.17.0`, based on upstream 0.17.0, with
eight later ones (`support/patches/taffy/GENET_PATCHES.md`).*

**F21. Merging main (2026-12-16).** main and this branch had each built
event handler content attributes (F7, F9). They are now one: this branch's
arena change queue feeds every `on*` type, and main's private agent-wide
slots hold the handlers under its CSP, sandbox and inactive-document policy.
The css-grid reftest map and the css-grid, css-align and css-writing-modes
testharness maps lose nothing to the merge.

**F22. Grid items on Buckram's block layout (2026-12-16, changed
2026-12-26).** A grid container's block children, positioned ones included,
run in Buckram's block layout with their own writing mode. The item's inline
size is settled first in its own flow, then the item is laid out at it. At
first some questions still went to Taffy; with
[one block algorithm](2026-12-07_buckram_remaining_plan.md) none does, and
`grid-size-with-orthogonal-child-001` and
`grid-with-orthogonal-child-within-flexbox` pass.
Left open: the second column pass that Grid 2 section 12.1 asks for when a
contribution changes does not reach the grid's own intrinsic size. A grid that
fits its content is too narrow for an item whose width follows its height
(`layout-algorithm/grid-intrinsic-size-dynamic-block-size`, and case 6 of
`layout-algorithm/grid-spanning-items-orthogonal-flows-001`).

**F23. Fable review of F22 (2026-12-16).** No blocker. Fixed: a size query
on an item left its children's rectangles behind under a cached layout of a
grid above it, and the guard against that also dropped the item's
measurements; float, line and column state from around the grid reached items
that are not blocks; a block size measured from content counted as definite
for an orthogonal item; the first-baseline comment cited the wrong source;
tests for each, for limits and for baselines. Open: the mixed answers in
F22; each block-size query formats the item in full, so nested grids cost no
less than under Taffy; the search for ratio boxes with percentage block
sizes walks the item's subtree on each inline query.

**F24. Merging main after its comment sweep (2026-12-23).** main removed
every source comment (`fde0139c084`) after the last merge, so the merge base
and this branch were stripped the same way first, which left two real
conflicts. Livery's value exports keep this branch's list, take
`ListStyleType` from main's counter styles and add `StepPosition`; the index
keeps both sides' entries. One comment stays, in the Taffy patch:
`genet-taffy 0.16.2` is published and its fork record holds that file's hash.
`SOURCE-NOTICES.md` names the ported grid files and the Parley patch.

The merge itself loses no test. Each file that passes on one side and fails
here already failed on the other, or flips between runs on one-level
antialiasing. Passing on main but not on this branch, beyond F14, F16, F18
and the writing-modes plan:
- `grid-justify-baseline-001`: `justify-items: baseline` puts a `vertical-lr`
  item at the container's start edge, not at its own block-start edge.
- CSS2 `border-*-width-078` and `max-height-078`: Livery accepts negative
  values in every unit, and main passed only because it has no `ex`.
- CSS2 `text-indent-091` and `-092`: a fractional `text-indent` paints at a
  sub-pixel position while a fractional margin snaps. main differs the same
  way with `153.6px`.
- css-flexbox `overflow-auto-006` and `percentage-heights-001`: F14's cause.

Passing on this branch but not on main, all from main's CSS work: eleven files
where outside markers are now painted and differ from the reference,
`counters-scope-001` to `-004` after its change to counter inheritance, two
font-family files whose rules after an unclosed quote now apply, and the six
in its receipt.

**F25. Laying a box out in place depends on its writing mode (2026-12-23).**
main's `a50379d678f` lays out any number of changed boxes in place, positioned
ones included, when a box's size is its own, and takes a fixed `width` as proof
of that. In vertical text the size that comes from the container is the
height, so on the merge an edited vertical box could keep a stale size. Of
2,880 edits compared with a freshly laid out document, 20 were wrong on the
merge and right on both sides.

`layout/retained.rs` now asks for a fixed inline size when a box has vertical
text in or around it, for both sizes when its content mixes axes, and tries
the parent otherwise. In the same sweep every edit still wrong on the merge is
also wrong on both sides. Edits in vertical boxes without a fixed size take a
full layout, where this branch laid some of them out in place, not always
correctly. Giving the in-place formatter the parent's writing mode would win
those back, but it runs into a bug that main and this branch share: after text
is shortened inside a box that shrinks to fit, such as an absolutely
positioned box with automatic width, the blocks between the two keep their old
width.

**F26. Limits by content (2026-12-26).** `min-width: max-content` and the other
keywords as limits of a grid item were taken for no limit. The grid now asks
the item for them (`ItemMeasure::keyword_limits`), when it sizes tracks and
when it places the item. An item with a ratio and a set height is at least as
wide as its content. Compared with Chromium on 58 small pages, all the same
(`genet-livery/tests/pages/{item_limits,ratio_keywords}.txt` keep them).

**F27. Repeated tracks and open rows (2026-12-26).** `repeat(auto-fill, …)`
counts its tracks against the grid's own size and limits also while the grid is
only asked how wide its content is, with percentages and paddings taken in
(`ContainerFrame.limits`). A height in percent of a row that has no size yet is
automatic. A vertical item takes its first width from the nearest scroll box or
the window, because its area has none yet
(`genet-livery/tests/pages/{repeated_columns,orthogonal_boxes}.txt`).

## Target model

### Style (Livery)

Illustrative, not compile-ready.

```rust
pub enum TrackBreadth { Auto, MinContent, MaxContent, Fr(f32), LengthPercentage(LengthPercentage) }
pub enum TrackSize { Breadth(TrackBreadth), MinMax(TrackBreadth, TrackBreadth), FitContent(LengthPercentage) }
pub enum RepeatCount { Count(u32), AutoFill, AutoFit }
pub enum TrackListEntry { Names(Box<[Atom]>), Track(TrackSize), Repeat(RepeatCount, Box<[TrackListEntry]>) }
pub enum GridTemplate { None, Tracks(Box<[TrackListEntry]>), Subgrid(Box<[LineNamesEntry]>) }
pub struct GridAreas { columns: u32, rows: u32, cells: Box<[Option<Atom>]>, areas: Box<[NamedArea]> }
pub enum GridLine { Auto, Ident(Atom), Line(NonZeroI32, Option<Atom>), Span(NonZeroU32, Option<Atom>) }
```

`LengthPercentage` is the shared calc-capable type, so `calc(-0.5em + 10px)`
and percentage provenance are not grid special cases. Computed values keep
authored repeat structure; serialization follows CSS Grid §7 and the
shortest-form rules for `grid-row`, `grid-column` and `grid-area`.
Shorthands are generated from `properties.toml` metadata like `flex`.

### Layout (Buckram)

One grid formatting context whose passes are tables over the container's
items, in logical axes (`FlowAxes`), whichever engine runs the algorithm (Q1):

1. **Input.** Items in order-modified document order, each with its
   `GridLine` quad, logical margins, and an intrinsic-contribution handle
   into Buckram's intrinsic queries.
2. **Placement.** A `LineNameMap` per axis (explicit names, area-derived
   `-start`/`-end`, implicit names) resolves every item to
   `GridArea { inline: Range<i32>, block: Range<i32> }`; auto-placement with
   `dense`; implicit grid extent. Output is a column of areas indexed by item.
3. **Track sizing.** Per axis, `Tracks { base: Vec<f32>, limit: Vec<f32>, kind: Vec<TrackKind> }`
   through CSS Grid §11; `auto-fill`/`auto-fit` repetition resolved against
   the definite size before sizing, collapsed empty `auto-fit` tracks after.
4. **Subgrid.** A subgridded axis reuses the parent's track slice; its items
   join the parent's sizing with the subgrid's margin, border and padding as
   edge contributions.
5. **Alignment.** Content distribution, self alignment and baseline sharing
   groups per track, in logical axes.
6. **Result.** `GridGeometry` retained on the container's fragment: line
   offsets per axis, used track sizes, the expanded line-name map and item
   areas. Consumers: CSSOM resolved values, the positioned containing block
   (grid-area rectangle), fragmentation (Buckram B1.5) and paint order.

Grid-lanes reuses placement and track sizing with one axis as lanes and
running-position placement in the other.

### CSSOM (Livery document)

A resolved-value seam beside `computed_style`: for layout-dependent
properties, read the retained fragment tree when the box exists, else the
computed value. Grid template properties are the first consumer; `width`,
`height`, margins, padding and insets follow the same seam.

### Harness reach (script runtime)

- **Event handler content attributes** (HTML §8.1.8.1): attribute set or
  parse stores uncompiled source; first get or dispatch compiles with the
  document, form owner and element scope chain, `event` parameter (five
  arguments for `onerror` on the window), return-value cancellation, and
  `<body>`/`<frameset>` window reflection. Both engines.
- **`document.fonts`** (CSS Font Loading): a `FontFaceSet` over the
  document's `@font-face` rules and Livery's font loads, with `status`,
  `ready`, `check()`, `load()` and iteration.

## Phases

Each phase is done when its named maps move with every pass-to-fail
explained, `css-flexbox`, `css-align` and `css-writing-modes` maps hold, and
its structural tests are in the repository.

### G0. Harness reach

Content-attribute event handlers and `document.fonts`, per the model above.
**Done when** the local `css/css-grid` testharness map has no harness timeout
caused by either, on both engines, and DOM tests cover compile scope,
reflection, cancellation and lazy compile.

### G1. Grid value model and CSSOM

The style model above, all grid longhands and shorthands, specified and
computed CSSOM, serialization. **Done when** `css/css-grid/parsing` passes
outside the resolved-value files and grid-lanes properties (G5).

### G2. Resolved values

The CSSOM seam and `GridGeometry`. **Done when** the `computed-withcontent`,
`implicit-track` and auto-repeat `computed` parsing files pass.

### G3. Grid formatting context

Logical axes, full placement, auto-repeat, `fit-content()`, auto tracks,
abspos with grid-area containing blocks, alignment and baselines, intrinsic
sizing through Buckram. Absorbs the sixteen grid pass-to-fail cases from the
September 6 comparison. **Done when** `alignment`, `abspos`, `grid-items`,
`grid-model`, `layout-algorithm`, `placement`, `grid-definition` and
`implicit-grids` have no unassigned red file in either map.

### G4. Subgrid

**Done when** `css/css-grid/subgrid` has no unassigned red file.

### G5. Grid-lanes

Properties at the grammar WPT 4683b81f tests, and the layout. **Done when**
`grid-lanes/` has no unassigned red file outside `tentative/` (subject to Q3).

### G6. Interpolation

Track-list interpolation and discrete grid properties. **Done when**
`css/css-grid/animation` passes.

### Final receipt

A rerun of `css/css-grid` on the M4 at 4683b81f, both lanes, against the
2026-12-07 21%.

## Decisions

Mark, 2026-12-09, on Q1 to Q4: "Go with the recommended."

- **css_grid D1** (Q1 a): Buckram owns a native grid formatting context, starting
  from Taffy's MIT grid code; Taffy keeps flex. *Contradicts* the Buckram
  ruling "Taffy is an algorithm library for flex and grid only", which now
  reads flex only.
- **css_grid D2** (Q2 a): G0 harness reach is done in this lane.
- **css_grid D3** (Q3 a): grid-lanes is in this plan (G5).
- **css_grid D4** (Q4 a): base is `writing-modes` plus `main`; this branch lands
  after `writing-modes`.

Mark, 2026-12-10, on the G3 questions: "aaa", with upstream Taffy commits
taken where they fit (F20).

- **css_grid D5** (G3 Q1 a): the port lives in `buckram/src/grid/` in logical
  axes; the adapter maps through the container's flow.
- **css_grid D6** (G3 Q2 a): Livery fills Buckram's grid inputs directly
  (`grid_input.rs`); the Taffy grid lowering is gone.
- **css_grid D7** (G3 Q3 a): Taffy's `grid` feature is off; `genet-taffy`
  keeps flex and the block fallback.

The questions as asked:



- **Q1. Who runs the grid algorithm.** (a) Buckram owns a native grid
  formatting context (logical, tables above), starting from Taffy's MIT grid
  code; Taffy keeps flex. (b) Extend `genet-taffy` with subgrid, grid-lanes
  and logical axes; Buckram keeps lowering to it. Subgrid crosses container
  boundaries that Taffy's per-node tree API does not model, and grid
  fragmentation is Buckram's model; both favour (a). The Buckram ruling
  "Taffy is an algorithm library for flex and grid only" would change.
- **Q2. Harness reach in this lane.** G0 is engine-wide DOM work. Here, or a
  separate lane?
- **Q3. Grid-lanes scope.** In this plan, or its own plan once the spec
  settles?
- **Q4. Base.** `writing-modes` plus `main` (as now; carries `genet-taffy 0.16.2`
  and the adapter changes, and lands after `writing-modes`) or `main` alone.

## Lane rules

Isolated worktree and target (`C:\t\cargo-targets\genet-grid`). Freeze the
release `genet-wpt` runner per before/after pair. An unexplained
pass-to-fail stops the lane. Fable review of code and diff at each phase
landing, critique recorded in Findings.

## Progress

- 2026-12-08. Plan cut; census maps classified; harness probes run.
- 2026-12-09. Local baseline at `b0fba8d539c`: reftest 345 pass, 798 fail;
  Vano testharness 16 pass, 125 fail, 465 error. Rulings D1 to D4.
- 2026-12-09. G0 landed (`d083e1c69dc`, review fixes `5c2927bcecf`): event
  handler content attributes and `document.fonts`; the disk runner loads
  module imports. Local css-grid testharness: 36 all-pass files on both
  engines, Bole 1443/12561 subtests, Vano 1265 to 1443 by run, 4 to 14
  errored files left (F10). Neighbour maps against the fe59211e404 census:
  css-flexbox 578 to 2873 passing subtests, css-align 1298 to 1611,
  css-writing-modes 116 to 182, no file losing a pass except F10's `vw`
  gaps. Milestone review (Opus, since Fable subagents are off the table
  for this workspace) found two high and six medium issues; all fixed
  except those in F9. `ortet` moved to winit 0.31.0-beta.5's
  `run_on_demand_ext` (`65fd91d5d30`), which blocked every commit.
- 2026-12-09. G1 landed: Livery's grid value model (track lists with line
  names, `repeat()` with `auto-fill`/`auto-fit`, `fit-content()`, math
  breadths, `subgrid` name lists, `grid-template-areas`, `<grid-line>`), all
  grid longhands and the five shorthands with specified and computed
  serialization, and a Taffy lowering in `genet-livery/src/layout/taffy_grid.rs`
  that now passes line names, areas, named placements and auto tracks.
  `css-grid/parsing` 363 to 1220 of 1591 subtests on both engines (F12 for
  what is left). Local css-grid testharness: Bole 1443 to 2826, Vano 1265
  to 2826, 84 all-pass files on each; css-align 1611 to 1615 and
  css-writing-modes unchanged on Vano. Fable reviewed G0 after its reset
  (F11) and G1 (F13), both read against the code.
- 2026-12-09. G2: Buckram keeps a `GridGeometry` (used track sizes and
  explicit line names per axis, from Taffy's `DetailedGridInfo`) beside each
  grid container's fragment, through subtree replacement and renumbering;
  `getComputedStyle` reads it for `grid-template-columns`/`-rows`. The
  testharness session now loads linked sheets and fonts (F14).
  `css-grid/parsing` 1220 to 1434 of 1591 on both engines, the
  done-condition files all passing. Local css-grid: Bole 2826 to 4918, Vano 2826 to 4455 (two
  animation files hang-killed under load, 200/336 alone as before); Vano
  css-flexbox 2434 to 2962, css-align 1615 to 1672, css-writing-modes 182 to
  184; losses in F14. Fable reviewed G2 (F15).
- 2026-12-09. Mark: "yeah and yah" to pushing G0 to G2 and to this lane
  adding `ex`. Livery's `ex` is the x-height of the element's first
  available font, resolved in the `ch`/`cap` pass, 0.5em without a metric;
  relative calc slots widen to 6 bits for the 33rd relative unit.
  `css-grid/parsing` 1434 to 1442 on both engines (the F12 `ex` cases);
  Bole css-grid 4918 to 4926 and Vano css-flexbox 2962 to 2963, none lost.
- 2026-12-09. G3, first step: Taffy's grid ported (MIT, `LICENSE-TAFFY`)
  into `buckram/src/grid/` in logical axes, driven by an adapter that maps
  through the container's flow; Livery fills Buckram's grid inputs
  (`grid_input.rs`), `taffy_grid.rs` is gone and Taffy's `grid` feature is
  off. Abspos areas come from the grid per box; inline grids are one atom
  on their line (F18). Local css-grid: Bole 4926 to 5823, reftests 367 to
  411; Vano css-flexbox 2963, css-align 1672 to 1674, css-writing-modes
  184. Losses in F18 and the receipts. Fable reviewed it (F19). The G3
  questions on the recommended answers, confirmed 2026-12-10 (D5 to D7).
- 2026-12-16. Merged `main` `a8d21833ba7` (`09f8f3f685c`, F21). G3, second
  step: grid items on Buckram's block layout (F22). Against the merge:
  Bole css-grid 5823 to 5874 subtests, 214 to 245 all-pass files, none lost;
  css-grid reftests 5 gained, 1 lost (F22); Vano css-flexbox 2963, css-align
  1681, css-writing-modes 184, none lost; css-flexbox, css-multicol and
  css-break reftests unchanged. Fable reviewed it (F23).
- 2026-12-23. Merged into `main` with the CSS gaps work already there (F24,
  F25). WPT
  4683b81f on the M4, for main's side, this branch and the merge: css-grid
  subtests 1581, 7392, 7392 and reftests 534, 623, 623; css-writing-modes
  reftests 437, 664, 665; css-flexbox subtests 3028, 3149, 3160; CSS2 reftests
  4316, 4524, 4573; selectors subtests 4091, 2405, 4091.
