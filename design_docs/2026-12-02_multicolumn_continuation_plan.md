# Multicolumn continuation

**Status 2026-12-03** Block and direct inline continuations are implemented. The open fragmentation cases are listed below.

## Done-conditions

- Buckram measures normal-flow children at the column inline size and records continuations at block and line boundaries. Continued fragments keep their CSS box identity and remain visible to paint, text geometry, and hit testing.
- An inner multicolumn box owns a context parented to the outer column context. Both contexts supply independent rule geometry.
- Vertical writing modes resolve the column inline and block axes through `FlowAxes`. Rules and text placement follow the result.
- The live K6 continuation contracts and the upstream groove reftest are checked after the change.

## Findings

- 2026-12-02. The current live column path handles direct horizontal line boxes. The block kernel is experimental and the existing block and paragraph contracts are ignored.

## Progress

- 2026-12-02. Pulled Genet and identified the typed fragment tree as the common path for the three requested capabilities.
- Buckram sizes block and mixed flow at the used column inline size and packs measured block and line runs. Auto-height balancing keeps adjacent runs joined across an avoided break. Livery records one principal CSS box with a fragment per piece and uses its typed continuation when materializing the next piece.
- Nested containers that fit in one outer column own an independent context for their inner columns. Both vertical directions place sequential tracks and rules on the inline axis. Vertical text uses the existing sideways ASCII shaping path.

## Nested block continuations

Buckram retains the measured inner content runs. If an inner block multicolumn box spans outer columns, each outer piece gets its own set of inner tracks. The break token carries both the outer block offset and the next offset in the measured inner content. Earlier pieces fill the available tracks, and the final piece can balance or produce inline overflow according to the container's fill mode. Livery paints the rules from the owning fragment of each set.

The structural contract checks one CSS box identity, two independent sets of inner columns, and four source fragments, each painted in its own placement. The paired-engine GPU gate covers the four upstream `multicol-rule-nested-balancing` fixtures.

All four fixtures match on BoLE and Vano and in the shared Livery runner. Buckram and Genet Livery passed 798 native checks. The shared census went from 100 to 108 local matches with eight gains and zero losses. It recorded 294 mismatches and 521 skips across 923 entries.

## Nested direct inline continuations

Livery hands off the shaped line boundaries and resolved track width to Buckram. An inner container can resume the same line sequence in a new set of tracks. For an auto-height inner container, the available outer column height constrains each set. The line formatter applies the container's widows and orphans settings, and a single unbreakable line can overflow its column. With `column-fill: balance`, the last set that contains lines balances even when the box has a later empty piece.

The native contract checks the resumed line cursor and text placement for fixed and auto height. It also checks placement in both vertical writing directions. The scripted rendering check compares an eight-line continuation with an independently positioned reference and retains the upstream tall-line guard.

BoLE and Vano both match the eight recovered `multicol-breaking` reftests, and both pass the upstream widows and orphans test in `multicol-nested-006.html`. All 804 native checks passed. The shared census went from 108 to 116 local matches with eight gains and zero losses.

## Fragmented borders

Livery parses `box-decoration-break` with `slice` as the initial value. Buckram reserves cloned block edges on each outer piece of a nested direct inline multicolumn box. A sliced piece keeps the start and end edges only where they belong. The fragment records those edges so content-box queries, column rules, and border paint use the same geometry. [CSS Fragmentation 5.4](https://drafts.csswg.org/css-break/#break-decoration)

The native contract checks the size and painted borders of three cloned pieces and two sliced pieces. The paired GPU gate covers both `-004` clone references and the `-006` slice reference.

All three border reftests match on BoLE and Vano. Both engines pass all six upstream parsing and computed-style assertions. The native gate passed 864 checks. The shared census rose from 116 to 120 local matches with four gains and zero losses.

## Balancing short line sequences

Buckram compares each candidate line's extent relative to the start of its column in double precision. An absolute ceiling rounded at a later source offset previously let a run fit there even when the same extent would break in an earlier column. The native contract checks that five 20 px lines balance into three lines followed by two, even when the inner box continues as empty pieces.

Both short-content `-000` reftests match on BoLE and Vano. Buckram and Genet Livery passed 808 native checks after integrating the retained text-paint update. The shared multicolumn census rose from 120 to 141 local matches with 21 gains and zero losses across 923 entries.

## What stays whole, 2026-12-26

A box is kept in one column when it scrolls, has size containment, is inline-level, a button or an inner part of a table, or when it has a formatting context of its own and floats or holds floats (`BlockStyle.monolithic`, `taffy_adapter/run/columns.rs`). Flow roots, `contain: layout` or `paint` and blocks with `align-content` break between their lines and children like any block; before, every formatting context stayed whole. A block that is split isn't aligned. 30 pages with Chromium's numbers are in `genet-livery/tests/pages/split_columns.txt`; six differ because `orphans` and `widows` count only in a container's own lines, and one because the height of balanced columns isn't known when a block with a set height is aligned.

## Where a box is cut, 2026-12-26

- A box breaks only where there is a gap: between two lines or blocks, or between its last content and its own end (class C of css-break-3). Its padding stays with the content beside it.
- A box that goes on fills the column to its end, in balanced columns only down to the balanced height (`LineColumns.filled_block_size`).
- Fragments in columns keep their exact sizes, and the painter puts them on whole pixels. Rounded ones placed a block after a spanner in two columns.
- Left: an empty block exactly at the edge of two columns belongs to the end of the first, but the plan knows columns only by their place; nested columns are balanced once. `genet-livery/tests/pages/balanced_columns.txt` has 51 pages, nine of them marked for these reasons.

## Verification

- Buckram and Genet Livery passed 797 checks. The continuation contracts cover structural box identity, resumed line placement, paint, hit testing, preserved empty boxes, nested context ownership, and both vertical writing directions. Six existing checks remain ignored, including two table fragmentation contracts.
- The scripted GPU tests compare the upstream groove, block balancing, and nested column-rule fixtures with their references on BoLE and Vano.
- The shared Livery `css/css-multicol` census moved from 92 to 100 local pixel matches, with 21 gains and 13 losses across 923 entries. There were 302 mismatches and 521 skips. The losses include spanners and inner containers that need to continue into another outer column. The census still lacks independent reference qualification.

## Open in K6

- Extend cloned decoration sizing to other fragmented flows. Join sliced background images, radii, and shadows across pieces.
- Handle spanners, forced breaks, orthogonal children, floats, and positioned descendants in fragmented flow.
- Fragment tables and import replacement fragmentation contexts in the retained subtree splice.
