# Box alignment and positioned boxes

**Status (2026-12-26): in progress.** On `main`: every value of CSS Box Alignment 3 is read and computed (phase 1),
flex and grid use them (phase 2), and so do blocks, captions, table cells and columns (phase 6, without
`last baseline` and the baselines of scroll containers). Phases 3, 4, 5 and 7 are open.

## Outcome

`align-*`, `justify-*`, `place-*` and `gap` mean the same thing in every kind of layout: flex, grid, block
containers, table cells, columns and absolutely positioned boxes. An absolutely positioned box is sized and
placed by CSS Position 3, from a static position that knows an alignment and not only a point.

## Evidence

A WPT run of the 1,734 tests of positioned boxes and alignment on 2026-12-24 (one device pixel per CSS pixel)
scored 1,064 points and lost 670. The largest groups:

| Folder | Tests | Lost |
|---|---|---|
| `CSS2/positioning` | 529 | 142 |
| `css-grid/abspos` | 211 | 93 |
| `css-align/abspos` | 93 | 80 |
| `css-position` | 164 | 62 |
| `css-align/blocks` | 60 | 44 |
| `css-grid/alignment` | 46 | 36 |
| `css-position/static-position` | 42 | 32 |
| `css-writing-modes` (`abs-pos-*`) | 263 | 31 |

Reading the code found the reasons:

- One `Alignment` type served six properties, so `safe`, `unsafe`, `self-start`, `last baseline`, `legacy` and
  half of the shorthands were refused.
- `buckram::solve_positioned_box` knows no self-alignment.
- The static position is a finished rectangle, taken from wherever the box happened to be laid out. It can't say
  "the end of this line" or "the centre of that grid area".
- A positioned box in the middle of a line ends the line.
- `align-content` on a block container and `justify-self` on a block did nothing.

## Decisions

No rulings yet. The design below is a proposal that the code follows, open to review.

## Design

### Who owns what

| Piece | Where |
|---|---|
| Grammar, serialization, computed values | `livery/src/values/property/alignment.rs`, `livery/src/cascade/alignment.rs` |
| Alignment in flow terms, without CSS syntax | `buckram/src/alignment.rs` |
| Turning one into the other for a container and an item | `genet-livery/src/layout/alignment.rs` |
| Flex axes and Taffy's vocabulary | `genet-livery/src/layout/flex_axes.rs` |
| Grid items | `buckram/src/grid/align.rs` |
| Blocks in their container, and a container's content | `buckram/src/block.rs`, `buckram/src/taffy_adapter/run/block_layout.rs` |
| Contents of table cells | `buckram/src/table/cells.rs` |
| Positioned boxes | `buckram/src/positioning.rs`, fed by `genet-livery/src/layout/positioned.rs` |

Livery's types hold what the author wrote. Buckram's hold where a box goes: `SelfPosition` has only `Start`,
`End`, `Center`, `Stretch`, `Baseline`, `LastBaseline`, `Normal` and `Auto`, all relative to the container's
flow. `self-start`, `left` and `flex-end` are resolved once, in `genet-livery`, where the writing modes of both
boxes are known.

### Values

`SelfAlignment` and `ContentAlignment` are a position and an optional `safe` or `unsafe`. Six property types wrap
them, because each property allows other keywords. `JustifyItems` also holds `legacy` and what it carries.
Computed values follow the draft: outside grid lanes `flex-start` reads `flow-start`, and `justify-items: legacy`
takes over the parent's `legacy` value, else it is `normal`. `ComputedValues::used_align_self` and
`used_justify_self` answer `auto` from the parent.

### Static-position rectangle

```rust
// illustrative
pub enum StaticEdge { Start, Center, End }
pub struct StaticSpan { start: f32, end: f32, edge: StaticEdge, safe: bool }
pub struct StaticRect { x: StaticSpan, y: StaticSpan }
```

The layout that would have placed the box records this rectangle, relative to its own border box, and no size.

| Parent | Inline axis | Block axis |
|---|---|---|
| Block container | its content edges, edge from the box's `justify-self` with the parent's `justify-items` | no thickness, at the place a block would start, edge from the box's own `align-self` |
| A line | no thickness, at the box's place in the line | from the line's over edge to its under edge |
| Flex | content edges across, the item's hypothetical place along the main axis | the same |
| Grid | the content box, or the grid area when the grid is the containing block | the same |

Margins are collapsed as if the box were in flow. `float` and `clear` don't count.

### Solver

Each axis of the containing block is solved in the containing block's own flow:

1. An `auto` inset is zero. With both `auto`, the static span and its edge give the insets.
2. If the inset-modified containing block is negative, the weaker inset gives way: the only `auto` one, else the
   end.
3. The size: stretch-fit for `stretch`, and for `normal` on a box that is neither replaced nor a table when no
   inset is `auto`. Otherwise fit-content. Then maximum, then minimum. A ratio decides the axis that depends on it.
4. Auto margins take what is left, also a negative rest, when neither inset is `auto`.
5. Otherwise self-alignment. The default overflow rule keeps the box inside the larger of the inset-modified and
   the original containing block. A scroll container has no limit on its scrollable side.

### Positioned boxes as roots

Normal flow records static rectangles only. Then, by the depth of their containing blocks, each positioned box is
solved, its content is laid out at that size, and it is placed. Today the document is laid out again until no
size changes, up to 32 times, though boxes that didn't change answer from memory.

## Phases

1. **Values.** Done when every longhand and shorthand reads, computes, serializes and refuses what the draft's
   grammar says, and `css-align/parsing` loses nothing to an accepted or refused value.
2. **Flex and grid.** Done when both use one lowering that knows the flow of container and item, and a matched run
   of `css-align`, `css-flexbox` and `css-grid` has a cause for every test that got worse.
3. **Static-position rectangle.** Done when block, line, flex, grid and table cell parents record it and the
   numbers of WPT's `align-self-static-position-001` to `-008` and `justify-self-static-position-001` are met.
4. **Solver.** Done when the steps above are in Buckram with the numbers of WPT's `css-align/abspos` and the
   negative and ratio cases of `css-position` and `css-sizing/aspect-ratio/abspos-*` as unit tests.
5. **Positioned boxes as roots.** Done when a page with positioned boxes lays out its normal flow once, checked by a
   count of measurements.
6. **Blocks, cells and columns.** Done when `justify-self` places blocks in flow, `align-content` works on block
   containers and table cells, and scroll containers have the baselines of section 9.1.
7. **Floats and positioned boxes inside a line.** Done when neither ends the line, and both take their place from
   it.

`last baseline` as real alignment, with sharing groups at the end edge, belongs to phase 6. It needs the text
baselines that reach flex and grid with the inline-block work.

## Findings

- **2026-12-25. `safe` in WPT and the draft.** On overflow the draft aligns a `safe` item as `flow-start`. WPT's
  `css-flexbox/flexbox-safe-overflow-position-002` to `-005` and the `abspos` tests with `safe` want `start`.
  Several of those are marked tentative and point to csswg-drafts issue 11934. Genet follows WPT.
- **2026-12-25. Auto margins come before self-alignment, also when the item overflows.** An auto margin is zero
  then, and the item starts at the start edge even with `unsafe end`. The draft says so in two notes, and
  `css-grid/alignment/grid-item-auto-margins-overflow-001` and `-002` check it (`buckram/src/grid/align.rs`).
- **2026-12-25. Taffy compares whole alignment values.** Its flex code asks `align_content == AlignContent::STRETCH`,
  so a `stretch` lowered with an explicit safety stops stretching. `FlexAxes::content` leaves the safety out for
  `normal` and `stretch`. *2026-12-27: `genet-taffy 0.17.0` compares keywords.*
- **2026-12-25. Rows that run right to left** are given to Taffy as a row with `Direction::Rtl`, so overflowing items
  start at the right. Axes that start at the bottom (vertical flows with `rtl`, and `sideways-lr`) still fall back
  to the top on overflow. Taffy's `AlignmentSafety` would need a "safe towards the end" value, and that takes a new
  `genet-taffy` release. *2026-12-27: done with `AlignmentSafety::SafeTowardsEnd` in 0.17.0, compared with Edge in
  `tests/pages/bottom_start_flex.txt`. Edge ignores `safe` for a positioned flex child on every axis; Genet follows
  WPT there and falls back to the start edge.*
- **2026-12-25. `last baseline` ends at the end edge for now.** The draft's fallback is `safe end`, and that is all
  Genet does. About 20 WPT tests in `css-flexbox/alignment` and `css-grid/alignment` lost a subtest or two, because
  the value was refused before and the item stayed at the start by luck.
- **2026-12-25. Old names of `gap`.** `grid-gap`, `grid-row-gap` and `grid-column-gap` are aliases. A row in
  `properties.toml` names its aliases, for shorthands too, and `livery::PROPERTY_ALIASES` gives scripts the same
  list. `livery::specified_shorthands` is the one list of shorthands that `cssText` may write, longest first.
- **2026-12-25. The Taffy fork is a crates.io dependency.** `support/patches/taffy` is outside the workspace, so an
  edit there does nothing until `genet-taffy` is published again.

- **2026-12-26. Blocks.** `justify-self` other than `normal` and `stretch` makes an automatic width fit-content and
  places the margin box in what the containing block leaves; beside a float, in the band. Auto margins win, and it
  wins over the legacy `align` attribute. A block-level button's automatic width is fit-content without it too. The
  parent of a block for `justify-items` is its nearest ancestor in the flat tree that has a box; a block inside an
  inline element has none.
- **2026-12-26. `align-content` on a block container** moves its content as one group, with its floats and the static
  positions of its positioned boxes, and makes the container a formatting context. Columns move by the tallest one.
  Content that is too high stays at the start unless the value says `unsafe`. The draft wants that in a scrollable
  axis only; Chromium does it everywhere, and so does Genet. A container that is split between columns isn't
  aligned (WPT `align-content-block-break-content-010` and `-020`, which Chromium and Firefox match that way).
- **2026-12-26. Checked against Chromium** on 587 small pages, 130 of them kept in
  `genet-livery/tests/pages/aligned_blocks.txt`. 516 are the same; 60 of the others use `last baseline`, which
  Chromium doesn't know on blocks, 7 have a float after text on the same line (phase 7). In 4 a flow root with margins
  stands beside a float, and Chromium leaves the margins out of the space it aligns in.

## Progress

- 2026-12-26: phase 6 landed for blocks, captions, cells and columns, with the block layout of
  [Buckram remaining work](2026-12-07_buckram_remaining_plan.md) B2.
- 2026-12-25: phases 1 and 2 landed (`fcc89fff677`). 2,266.3 to 2,426.1 points over 4,404 tests of `css-align`,
  `css-flexbox` and `css-grid`. With parts of `cssom`, `css-ui` and `css-multicol` (4,788 tests) 263 tests are
  better and 23 worse. Twenty of the 23 need real `last baseline` alignment, three are grid lanes.
