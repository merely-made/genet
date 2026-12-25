# Box alignment and positioned boxes

**Status (2026-12-25): in progress.** Phases 1 and 2 are on `main`: every value of CSS Box Alignment 3 is read
and computed, and flex and grid use them. Phases 3 to 7 are open. Phase 3 waits for the inline-block and block
layout work recorded in [Buckram remaining work](2026-12-07_buckram_remaining_plan.md) B2.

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
- `buckram::solve_positioned_box` knows no self-alignment. It centres auto margins only when space is left over.
- The static position is a finished rectangle, taken from wherever the box happened to be laid out. It can't say
  "the end of this line" or "the centre of that grid area".
- A positioned box in the middle of a line ends the line.
- `align-content` on a block container and `justify-self` on a block do nothing.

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
solved, its content is laid out at that size, and it is placed. Today every round of changed sizes lays out the
whole document again, up to eight times.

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
  `normal` and `stretch`.
- **2026-12-25. Rows that run right to left** are given to Taffy as a row with `Direction::Rtl`, so overflowing items
  start at the right. Axes that start at the bottom (vertical flows with `rtl`, and `sideways-lr`) still fall back
  to the top on overflow. Taffy's `AlignmentSafety` would need a "safe towards the end" value, and that takes a new
  `genet-taffy` release.
- **2026-12-25. `last baseline` ends at the end edge for now.** The draft's fallback is `safe end`, and that is all
  Genet does. About 20 WPT tests in `css-flexbox/alignment` and `css-grid/alignment` lost a subtest or two, because
  the value was refused before and the item stayed at the start by luck.
- **2026-12-25. Old names of `gap`.** `grid-gap`, `grid-row-gap` and `grid-column-gap` are aliases. A row in
  `properties.toml` names its aliases, for shorthands too, and `livery::PROPERTY_ALIASES` gives scripts the same
  list. `livery::specified_shorthands` is the one list of shorthands that `cssText` may write, longest first.
- **2026-12-25. The Taffy fork is a crates.io dependency.** `support/patches/taffy` is outside the workspace, so an
  edit there does nothing until `genet-taffy` is published again.

## Progress

- 2026-12-25: phases 1 and 2 landed (`fcc89fff677`). 2,266.3 to 2,426.1 points over 4,404 tests of `css-align`,
  `css-flexbox` and `css-grid`. With parts of `cssom`, `css-ui` and `css-multicol` (4,788 tests) 263 tests are
  better and 23 worse. Twenty of the 23 need real `last baseline` alignment, three are grid lanes.
