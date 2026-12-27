# Writing modes: logical layout end to end

**Date:** 2026-12-07

**Status (2026-12-26):** rulings R1 to R5 taken; W1 and W2 in progress as one lane. What the branch
`writing-modes` held is on `main`, merged through the grid branch.

The 2026-12-07 upstream run (WPT 4683b81f, Vano on the M4) put
`css/css-writing-modes` at 12%. Grid and fragmentation both lean on the
same axis handling, so this plan treats writing modes as a layout-core
change rather than a test family.

## Evidence

Local baseline on main `5a249665fc4`, release `genet-wpt reftest
--renderer livery`, corpus `crates/wpt` at 36d1762 (Nov 26; eight files
differ from 4683b81f, all additions):
**435 of 1,126 run reftests pass (39%)**, 691 fail, 764 skipped as
non-reftest. Map: `Code/testing/genet/wpt-writing-modes/baseline-5a24966.json`.
The upstream 12% also scores testharness files and Ortet's own frames, so
the two numbers do not compare directly; the local map is the before/after
instrument for this lane, and the M4 rerun is the final receipt.

Failing families, largest first: `sizing-orthog*` (84), `block-flow-direction`
(48), `line-box-direction` (36), `abs-pos-non-replaced-icb` (24),
`vertical-alignment` (24), `wm-propagation-body` (24), `available-size` (22),
`text-indent` (16), `clip-rect` (14), the six `bidi-*` families (63 together),
`float*` (44), `row-` and `table-progression` (19), `text-align` (12),
`text-combine-upright*` (16), `text-orientation*` (16), `text-baseline` (8).

`block-flow-direction-vrl-002` shows the shape of the failure: a
`vertical-rl` root with Ahem lines renders as one horizontal line across a
full-width box. The reference is four upright columns at the right edge.

## Findings

Read on main `5a249665fc4`.

**F1. The inline formatting context is horizontal.** Parley shapes and
breaks every line along x. A vertical inline context is admitted only when
the writing mode is `vertical-rl` or `vertical-lr`, the text is ASCII, it
holds no atomic inlines, *and* it sits in a positioned box or vertical
columns (`genet-livery/src/text/prepared.rs:461`). Everything else is laid
out horizontally inside its vertical box. The admitted case rotates whole
runs 90 degrees at paint (`genet-livery/src/text.rs:3476`), which is
sideways text: there is no upright glyph path, so CJK and `text-orientation:
upright` cannot render. Sideways modes are never admitted.

**F2. The vertical text properties do not exist.** `text-orientation` and
`text-combine-upright` are absent from `livery/properties.toml`. Nothing
reads Unicode's Vertical_Orientation property, although `icu_properties`
2.x (already a dependency) carries it. `genet-parley` never passes
`TopToBottom` to HarfRust, which supports it with `vmtx`/`VORG` metrics.

**F3. Axis handling is scattered swaps, not one transform.** Buckram's block
equations are logical (`buckram/src/block.rs`, `flow.rs` with
`FlowAxes::logical_rect`/`physical_rect`), but around them 85 sites branch on
`is_horizontal()`/`is_vertical()` to swap width and height (38 in Buckram,
45 in genet-livery, mostly `taffy_adapter/run.rs`, `layout.rs`,
`positioned.rs`, `tables.rs`, `multicol.rs`). Each consumer decides for
itself which physical axis is inline, and orthogonal cases are patched one
at a time.

**F4. The native Buckram lanes admit horizontal flows only.** Nested float
state, float avoidance, intrinsic shrink-to-fit and sequential multicol all
require `flow.is_horizontal() && containing_flow.is_horizontal()`
(`genet-livery/src/layout.rs:1841`, `:1868`, `:1906`;
`layout/build_block.rs:20`). Vertical and orthogonal boxes therefore fall
back to the Taffy block route the Buckram plan is deleting, which has no
writing-mode model of its own. Float exclusions are mirrored across
`direction` but have no axis transform (comment at `layout.rs:1838`).

**F5. There is no principal writing mode.** The initial containing block
always takes `FlowAxes::HORIZONTAL_LTR` (`layout.rs:1571`). CSS Writing
Modes 3 section 8 takes the principal writing mode from the root, or from
the first `<body>` child when one exists; the viewport, ICB, scroll origin
and root background follow it. The 24 `wm-propagation-body` tests and the
`vrl`/`vlr` root cases of most other families depend on it.

**F6. Orthogonal flows lack the section 7.3 available-size rule.** An
orthogonal child with an indefinite inline size must use the smaller of
the containing block's size and the ICB's in that axis. The adapter
approximates this per call site (`taffy_adapter/run.rs:498`, `:754`,
`:1255`, `:1286`), which is the `sizing-orthog*` and `available-size`
failures (106 together).

**F7. Bidi failures are a separate cause.** The `bidi-*` and
`block-plaintext` families are horizontal: `unicode-bidi` override, isolate
and `plaintext` resolution plus a WOFF webfont. They share no code with
F1 to F6 and are kept here only because the corpus files them here.

## Target model

One rule: **layout works in flow-relative coordinates, and each fragment is
mapped to physical coordinates once, at emission, by its containing
`FlowAxes`.** Paint, hit testing, CSSOM and scrolling read physical
fragments as they do today.

### Style (Livery)

- `text-orientation: mixed | upright | sideways`, inherited, initial
  `mixed`.
- `text-combine-upright: none | all | digits <integer [2,4]>?`, inherited.
- Principal writing mode, computed from root and body (F5), carried on the
  box tree as `initial_flow` and fed to the ICB `FlowAxes`.

### Text (genet-parley and genet-livery text)

- `GlyphOrientation { Upright, Sideways }` per shaped run. Itemization
  splits on it: `upright` gives Upright, `sideways` and the sideways writing
  modes give Sideways, `mixed` resolves each grapheme cluster from its base
  character's Vertical_Orientation (marks follow the base): R sideways; U,
  Tu and Tr upright, with HarfRust's `vert` and Unicode vertical-form
  fallback choosing the glyph (R5).
- `text-orientation: upright` makes the used `direction` `ltr` and treats
  every character as strong LTR for bidi (Writing Modes 4 section 5.1).
- Upright runs shape with HarfRust `Direction::TopToBottom`, which applies
  `vert` and takes advances from `vmtx` (font height when absent) and the
  vertical origin from `VORG` or `vhea`.
- Sideways runs shape horizontally and carry a quarter-turn (clockwise for
  `vertical-*` and `sideways-rl`, counter-clockwise for `sideways-lr`).
- Line breaking measures each run's inline advance whatever its
  orientation, so Parley's breaker stays one-dimensional.
- Lines are built in line-relative coordinates
  (`line_left`, `over`, `inline_size`, `block_size`). The dominant baseline
  is `central` for vertical modes with `mixed`/`upright`, `alphabetic` for
  sideways (CSS Inline 3 and Writing Modes 4 section 4.2). Parley's line
  metrics take run ascent and descent about one baseline
  (`line_break.rs` around 1050), so run metrics are rewritten at shape time
  about the line's dominant baseline: upright runs split the em box half
  each side, sideways runs in a central-baseline line shift by
  `(ascent - descent) / 2`. Inline boxes feed their line-relative extents.
- `text-combine-upright` is an atomic inline built by Livery: a horizontal
  sub-layout placed on Parley's inline-box path, so it breaks, spaces and
  decorates as one U+FFFC. Full-width characters convert to their
  non-full-width forms first; `all` does nothing in horizontal modes; a run
  split by a box boundary does not combine. When wider than 1em it is
  reshaped with `hwid`/`twid`/`qwid` if the font substitutes every glyph,
  else scaled horizontally (R3).
- Underline and overline sides, emphasis marks and synthetic oblique
  follow the line-relative over/under sides in vertical lines.
- The `vertical_text` admission flag and the `physical_inline_size` swaps in
  `layout.rs` and `text.rs` are deleted; every inline context goes through
  the same path.

### Layout (Buckram and the Livery adapter)

- Algorithm inputs and outputs are logical (`LogicalSize`, `LogicalRect`,
  inline/block available space). The adapter converts once on entry from
  computed physical properties and once on exit to physical fragments.
  The 85 swap sites become calls to `FlowAxes` or disappear.
- Native lanes drop their horizontal-only gates. Float exclusions,
  line constraints and clearance run in the BFC root's logical space, so an
  exclusion area is a logical rect and a vertical BFC needs no special case.
  `FloatLineConstraints` gives the line breaker a line-relative interval;
  `horizontal_physical_space` goes away. This is the seam W1 and W2 share.
- Vertical and orthogonal boxes move onto Buckram's native block lane now,
  not onto Taffy with logical inputs (R2).
- Orthogonal flows: one helper implements section 7.3 (available inline
  size from the containing block or ICB, whichever is smaller, when
  indefinite) and is the only place an orthogonal child gets its size.
- Tables, multicol, absolute positioning and flex/grid inputs take their
  axes from the same helpers; grid and flex alignment use logical edges.

### Bidi (separate workstream)

`unicode-bidi` values reach Parley's bidi run builder as explicit embedding
controls (override, isolate, isolate-override, plaintext with first-strong
paragraph direction), with `block-plaintext` resolving direction per
paragraph.

## Workstreams

W1 and W2 share files (deleting the `vertical_text` flag edits the layout
core, and the float seam belongs to both), so they run as one lane (R4). W3
follows in its own lane once W1's Parley analysis changes land, since it
touches the same itemization. Each starts from this branch, keeps its own target
directory, and gates on the writing-modes map: no unexplained
pass-to-fail.

### W1. Vertical text

Files: `livery/properties.toml` and generated values, `support/patches/parley`
(with a `GENET_PATCHES.md` entry), `genet-livery/src/text*`, text paint.

**Done when** `text-orientation`, `text-combine-upright`, `line-box-direction`,
`block-flow-direction` (with W2's root flow), `vertical-alignment`,
`text-baseline` and `inline-block-alignment` have no failing file whose cause
is inline geometry; the `vertical_text` flag is gone; a Parley unit fixture
covers upright, sideways and mixed itemization with Ahem and a CJK face.

### W2. Logical layout core

Files: `buckram/src/{flow,block,positioning,intrinsic}.rs`,
`buckram/src/taffy_adapter*`, `genet-livery/src/layout.rs`,
`layout/{build_block,positioned,tables,multicol,taffy_style}.rs`,
`genet-livery/src/box_tree.rs`.

Principal writing mode (F5), the section 7.3 helper (F6), native lanes in
logical space (F4), and the swap sites folded into `FlowAxes` (F3).

**Done when** no layout module outside `flow.rs` branches on
`is_horizontal()` to choose a dimension; the four native-lane gates admit
every writing mode; `wm-propagation-body`, `sizing-orthog*`,
`available-size`, `abs-pos-non-replaced*`, `float*`, `clearance-*`,
`margin-collapse`, `row-`/`table-progression`, `clip-rect` and
`text-indent` have no failing file whose cause is block geometry; the
existing Buckram writing-mode unit tests and the `css/css-position` and
`css/css-grid` maps hold.

### W3. Bidi controls

Files: `genet-livery/src/text/prepared.rs` bidi collection and the Parley
bidi builder.

**Done when** the `bidi-*`, `block-plaintext` and `css/CSS2/bidi-text`
families pass or each failure is attributed to a named non-bidi cause.

### Final receipt

Rerun `css/css-writing-modes`, `css/css-grid`, `css/css-break` and
`css/css-multicol` upstream on the M4 with the display awake and record the
before/after in this plan.

## Rulings (2026-12-08)

Mark accepted these after a Fable review of the forks (recommendations
stripped from the review copy).

- **R1.** Vertical shaping and orientation itemization live in
  `genet-parley`, recorded in `GENET_PATCHES.md`. Parley's breaker, min/max
  content and alignment already sum scalar advances.
- **R2.** Vertical and orthogonal boxes move onto Buckram's native block
  lane now; no logical-input work on the Taffy block route.
- **R3.** `text-combine-upright` compression uses the font's
  `hwid`/`twid`/`qwid` forms when every glyph substitutes, else horizontal
  scaling.
- **R4.** W1 and W2 run as one lane; W3 (bidi) is a separate lane.
- **R5.** Vertical_Orientation Tu and Tr are treated as upright at
  itemization; HarfRust's `vert` and vertical-form fallback choose glyphs.

## Progress

- 2026-12-07. Assessment and baseline; plan cut.
- 2026-12-07. Principal writing mode landed on the branch (`948c255c4b6`
  and the review follow-up): the box tree carries `initial_flow`, read by
  root boxes, the synthetic ICB and ICB-relative positioned boxes; a
  scroll-batch splice that would move it is refused. Nested float state is
  gated to horizontal flows until W1 gives the line breaker a vertical
  consumer. `text-orientation` and `text-combine-upright` are computed
  values with no consumers yet. Writing-modes map 435 to 436, no
  pass-to-fail; `css-contain`, `css-position` and `CSS2/floats` unchanged.
  The principal flow alone moves little because nearly every vertical
  family also needs W1 (for example `block-flow-direction-vrl-002`, whose
  horizontally measured text becomes the vertical box's block size).
- 2026-12-07. Review of that diff (Fable): fixed `text-combine-upright`
  inheritance (inherited, per spec), `digits` shortest serialization, the
  scroll-batch staleness, the HTML namespace check and anonymous parentless
  boxes; added `principal_flow` tests. Open from the review, carried into
  W2: document scroll extent (`genet-livery/src/document/scrolling.rs`)
  still assumes overflow grows right and down, so a `vertical-rl` or `rtl`
  principal flow cannot scroll to its start; containment induced by
  `container-type` or `content-visibility` does not yet block body
  propagation (nor the canvas background's); and whether the root
  element's own used writing mode should follow `body` needs a spec check
  against the `wm-propagation-body` references.
- 2026-12-08. Rulings R1 to R5 taken; fork review gaps folded into the
  target model (baseline metrics, upright bidi, per-cluster orientation,
  combine-upright as an atomic, decoration sides).
- 2026-12-08. W1a landed (`77d83733a2e`, review fixes `6a91fa2a608`):
  genet-parley takes a per-span orientation policy and splits runs by
  UAX #50 orientation; upright runs shape top to bottom; `upright` spans
  resolve as strong LTR. Review (Fable) findings fixed: upright bidi order,
  grapheme-based cluster continuation, consistent upright extents, tests
  for glyph offsets. Carried forward: decorations on upright runs use the
  alphabetic offsets (W1b decoration sides), and Tr characters with no
  vertical form stay upright (R5).
- 2026-12-08. W1b first cut: Livery feeds the policy from `writing-mode`
  and `text-orientation`; box metrics measure about the central baseline
  where glyphs stand upright; upright runs paint unrotated per glyph; the
  vertical line path now admits every `vertical-rl`, `vertical-lr` and
  `sideways-rl` group without atomic inlines (it was ASCII-only and
  positioned or multicol only). Text under `display: contents` now takes
  its parent element's style. Writing-modes map 436 to 527; `css-display`
  +6 (display-contents family), `css-position` +1, `CSS2/floats` and
  `css-contain` unchanged. Six pass-to-fail, each an earlier accidental
  pass where test and reference were equally wrong: `available-size-011`
  (orthogonal available size, W2), `slr-alongside-vlr-floats` (vertical
  floats, W2), `mongolian-orientation-001/002` (a few pixels: a fallback
  font's central baseline against the primary font's), `svg-aliasing-002`
  (SVG text is unsupported; its inline fallback now measures vertical
  metrics), `text-combine-upright-shadow` (`text-shadow` exists since
  2026-12-26, W1c for the combination). Open for the rest of W1b: atomic inlines in
  vertical lines, `sideways-lr` (counter-clockwise lines), vertical
  decoration sides, and the dominant baseline of a nested span whose
  `text-orientation` differs from its line's (the span's own policy picks
  central or alphabetic today; CSS aligns it to the parent's).
- 2026-12-08. W1b review (Fable) and atoms. Fixed from the review:
  sideways-rl lines stacked from the left (`columns_start_on_right` now
  covers it); inline-box and empty-span fragments were left in
  line-relative coordinates, and inline decorations grew along the inline
  axis; vertical-lr rects were not mirrored within their line the way the
  rotated glyphs are (`physical_rect` now takes the line). Form-control
  text keeps horizontal lines, so its glyphs are never shaped upright.
  Atomic inlines now enter vertical lines with line-relative margin boxes,
  aligned on their central baseline; their recorded intrinsic
  contributions are physical widths, so vertical lines use the laid-out
  extent instead. Map 527 to 541. New pass-to-fail:
  `abs-pos-with-replaced-child` (a percentage-width canvas inside an
  auto-height vertical box: the atom is laid out before the vertical
  line knows its block size; W2 orthogonal and logical sizing). Open from
  the review: the nested dominant baseline (also `vertical-align: middle`
  on a central baseline), upright placement bounds (unused by netrender),
  `display: contents` resolution through the flat tree for slotted text,
  and two horizontal-only placement paths (`place()` for positioned
  inline children and list markers) that still shape with the vertical
  policy.
- 2026-12-08. Sideways-lr lines turn counter-clockwise (`fd2660b6ac5`,
  map 541 to 550, `slr-alongside-vlr-floats` back to passing). Every span
  now aligns on its line's dominant baseline: the root's policy sets Parley's
  central flag for all spans and Livery's box metrics while those lines are
  shaped, so a `sideways` span on a `mixed` line keeps its alphabetic offset
  from the central baseline. Map 550 to 551 (`svg-aliasing-002` back: its
  horizontal root no longer measures a vertical span about central).
- 2026-12-08. Third review (Fable, on the sideways-lr and dominant
  baseline commits). Fixed: atoms on alphabetic vertical lines (sideways
  modes) sat on a central baseline; they now sit on their line-under
  edge. Sideways-lr took inline-start and line-over margins, borders and
  padding from the vertical-rl sides; one table (`line_relative_sides`)
  now maps each mode's inline start, end, line-over and line-under to
  physical sides for atoms, edges and margins. Inline decorations grow
  along the axis the line was placed on, not the owner's writing mode, so
  the horizontal `place()` paths stay self-consistent. Empty spans carry
  their line, so vertical-lr mirrors them within it. Form-control
  baselines are measured on the control's horizontal lines, matching its
  text. Parley: an upright span on an alphabetic line keeps alphabetic
  metrics and lifts its glyphs to its central baseline (the mirror of the
  sideways case). `PreparedInlineGroup.vertical_text` became
  `line_mode: Option<WritingMode>` plus the line's central flag. Tests:
  `tests/vertical_atom_sides.rs` (sideways-lr margins, vertical-rl
  margins, alphabetic atom baseline; each fails without its fix) and a
  Parley receipt. Note: `genet_livery::layout` without a text system
  takes the fragment path that never calls `place_in_flow`, so vertical
  inline tests must use `layout_with_text_system`. Map holds at 551 with
  no status changes. Still open from the review: hit-testing, caret and
  selection are horizontal-only for every vertical mode (sideways-lr also
  runs bottom to top); `vertical-align: middle` on central lines.
- 2026-12-08. W2, orthogonal shrink-to-fit roots on the native lane.
  An orthogonal float or inline-block (a vertical box in a horizontal
  parent, or the converse) carried a shrink-to-fit deferral, so Buckram's
  native lane refused it and Taffy's physical block algorithm laid out its
  children top to bottom whatever their writing mode. Shrink-to-fit sizes
  the containing flow's inline axis, which is the orthogonal box's own
  block axis; its content decides that, and its own inline size already
  resolves through the native lane's orthogonal path (section 7.3). The
  native lane now admits those roots. Map 551 to 561, no pass-to-fail
  (block-flow-direction srl-045, vrl-005 and eight line-box-direction
  float tests). Neighbour suites: floats, display and contain unchanged;
  css-position flips `position-absolute-center-002` again, which main
  also fails: the branch render differs from the reference by 20 rows
  (an orthogonal absolute box centred in a flex item sits 20px high),
  main's by 60, and the Buckram change alone does not move it (checked by
  reverting it). Test: `tests/vertical_block_flow.rs`. Livery's
  `shrink_to_fit` flag now keys on the box's own inline size (`height`
  in vertical modes) rather than physical `width`: map 561 to 562
  (`relpos-inline-overflowing-block-vrl`), neighbour suites unchanged.
  Open: the nested-float-state deferral for an orthogonal float in its
  parent still sends that parent to Taffy.
- 2026-12-08. W2, fit-content inline size for orthogonal boxes (section
  7.3). Buckram's orthogonal auto-inline helper refused every vertical
  box whose children were not a direct perpendicular block, and refused
  vertical text leaves outright, so a vertical box in a horizontal parent
  took the whole initial containing block's height. Both refusals predate
  vertical text: a vertical leaf now answers whenever its formatter
  measures height intrinsics (`vertical_leaf_intrinsics`), and the helper
  walks same-flow wrappers. The Buckram test that pinned the refusal
  (`orthogonal_auto_inline_rejects_a_nested_flow_boundary`) now asserts
  the spec size and is renamed. Map 562 to 575 (thirteen sizing-orthog
  tests, `three-levels-of-orthogonal-flows`, `text-orientation-016`,
  `writing-mode-vertical-rl-003`). Explained pass-to-fail:
  `text-combine-upright-rtl-001/002` and `-gen-con-001` passed only
  because both boxes filled the viewport height and pushed the second,
  differing box off screen; correct sizing shows the missing
  `text-combine-upright` (W1c). css-flexbox against main: three gains and
  `webkit-box-vertical-writing-mode`, whose test (a block here, since
  `-webkit-box` is not mapped to flex) now sizes its width by its one
  column while the reference's orthogonal flex container still fills the
  available width: the flex lane's orthogonal auto block size is the
  wrong one (W2 follow-up). Position, floats, display and contain
  unchanged. Test: `tests/vertical_block_flow.rs`.
- 2026-12-08. W2, the root in the principal writing mode (CSS Writing
  Modes 4 section 8, CSS Overflow 3 section 3.3). The initial containing
  block now carries the principal flow, so a vertical-rl body makes the
  root an orthogonal box sized by fit-content and placed at the right
  edge. The non-standard UA rule `html { width: 100% }` is gone (it hid
  the root's fit-content size); an absolutely positioned box whose two
  logical inline insets are both non-auto now takes its inline size from
  them, which restores the root-element abs/fixed flex and grid tests in
  css-position. The root's (or body's) overflow propagates to the
  viewport, so `overflow: hidden` on the root no longer clips a narrow
  root box. Buckram's orthogonal auto-inline helper measures with fixed
  leaf intrinsics on. Map 575 to 580 (background-position-vrl-018/020/022,
  normal-flow-overconstrained-vrl-002/004), no pass-to-fail. Neighbour
  suites: CSS2 floats +1 (`float-root`), flexbox +4
  (`flexbox-definite-sizes-003/004`, `percentage-heights-002`,
  `percentage-widths-001`), position, display and contain unchanged.
  Test: `tests/principal_writing_mode.rs`. Open: wm-propagation-body
  tests still differ by a 16px square.
- 2026-12-08. W2, Fable's review of the orthogonal sizing commits.
  (1) The orthogonal fit-content query now runs an admission walk first
  (`orthogonal_intrinsic_subtree_is_admitted`): the root measures in its
  own flow, a perpendicular descendant is admitted as the root of its own
  nested query, and tables, vertical flex or grid, and vertical leaves
  without height intrinsics (unless their inline size is definite) refuse.
  (2) An orthogonal shrink-to-fit root admitted to the native lane still
  returns any later deferral (aspect ratio, size containment, nonlinear
  lengths, replaced). (3) When its fit-content query fails it returns to
  its shrink-to-fit deferral instead of stretching to the available size.
  (4) Livery's resolved shrink-to-fit lane now takes a vertical box in a
  vertical flow as well as a horizontal one in a horizontal flow.
  (5) Checked and kept: the atomic-basis fallback keys on physical width,
  but that is the containing flow's inline axis in a horizontal parent and
  the box's block size in a vertical one; gating it on writing mode broke
  four vertical textarea tests and `relpos-inline-overflowing-block-vrl`.
  Map 580 to 576: four `select-multiple-appearance-*-vlr/vrl.optional`
  mismatch tests passed only through the stretch in (3). A vertical select
  holds a measured leaf with no height intrinsics, and Livery's form
  control sizing is physical, so it now returns to Taffy, which lays the
  options out horizontally in both directions. Vertical form controls are
  a W2 follow-up. Position, floats, display, contain, flexbox, sizing and
  forms unchanged. Tests: `tests/vertical_block_flow.rs`.
- 2026-12-08. Replaced images with padding (the references of
  `wm-propagation-body`, `vertical-alignment`, `text-baseline`,
  `clip-rect` and others). genet-taffy's leaf sizing raised the height to
  the border-box width over the aspect ratio, so a 100x100 image with
  `padding-left: 16px` was laid out 116px tall; the floor now relates the
  box-sizing box, as the leaf's `style_size` already does. Livery painted
  replaced content into the border box; it now paints the content box.
  The Taffy fix is in `support/patches/taffy` and reaches the build through
  a `[patch.crates-io]` path entry until genet-taffy 0.16.2 is published.
  Map 576 to 634, no pass-to-fail. Neighbours: css-sizing +1
  (`block-aspect-ratio-005`), css-backgrounds +2 (`origin-content-box`,
  with radius), flexbox +1 (`css-flexbox-img-expand-evenly`); position,
  floats, display, contain, forms, CSS2 visudet and css-images unchanged.
  Test: `tests/replaced_image.rs`.
- 2026-12-08. W2, available inline space for orthogonal flows (section
  7.3). With an indefinite containing block, an orthogonal box's
  fit-content constraint is now the smaller of the parent's definite,
  absolute max block size (as a content size) and the available space.
  Map 634 to 635 (`available-size-011`). Most of the family still fails
  on a different gap: an inline-block inside a vertical line is built by
  the atomic pass, whose text leaves take static horizontal measures
  (`prepare_text_measures`) and never get height intrinsics, so the
  inline-block is sized as horizontal text. That is the next W2 item.
  Position, floats, flexbox and sizing unchanged. Test:
  `tests/vertical_block_flow.rs`.
- 2026-12-08. W2, vertical text inside atomic inline roots. The atomic
  pass builds an inline-block's text as a leaf with a static measure from
  `prepare_text_measures`, which took the inline sizes as physical widths
  and never asked for height intrinsics. `TextMeasure` now records
  `vertical` (the prepared group sets vertical lines), such leaves get
  `enable_vertical_leaf_intrinsics`, and the atomic measure reads its
  inline size from the height axis and answers the block size as the
  width. The wrapper block that stands in for an admitted root's
  containing block now carries that block's writing mode, so a vertical
  inline-block in a vertical line shrinks along the height instead of
  filling it. Map 635 to 639: the four `select-multiple-appearance`
  tests lost to the Fable fixes are back. Most `available-size` tests now
  render the green inline-block over the red marker but sit about 0.6px
  off in the line's block axis (a baseline question in vertical lines,
  W1b). Position, floats, display, contain, flexbox, sizing, forms and
  inline unchanged. Test: `tests/vertical_block_flow.rs`.
- 2026-12-08. References of `sizing-orthog-htb-in-vrl/vlr` place their
  expected box with an absolutely positioned table whose `width` counts
  its padding. The UA stylesheet now carries the HTML rendering rule
  `table { box-sizing: border-box }`: css-tables +3
  (`table-has-box-sizing-border-box-001`, `subpixel-table-width-001`,
  `percent-height-replaced-in-percent-cell`), CSS2 tables and the map
  unchanged. Those references still fail because table padding does not
  offset the cells (a cell starts at the table's border edge); that is a
  table layout gap outside this lane, noted for Mark.
- 2026-12-08. Second Fable review of W2, findings fixed. Text leaves now
  share one vertical-aware static measure (`measure_text_leaf`) across the
  main layout, the atomic pass, intrinsic width queries and table cells.
  The viewport's overflow source (CSS Overflow 3 section 3.3) is one
  function, `viewport_overflow_source`, used by layout, the container
  query pass, paint clipping and scrolling; it skips `display: none` and
  respects containment. Positioned boxes take an inline size from their
  insets only on their own inline axis. Buckram's perpendicular admission
  refuses what `measure_orthogonal_block_outer_contribution` refuses
  (replaced boxes, aspect ratios, size containment, nonlinear lengths).
  Replaced content resolves percentage padding against the parent's
  content width, as layout does; CSS Writing Modes 4 asks for the
  containing block's inline size, a gap that layout and paint share and
  must close together. Sizing an inline-block in a vertical line by its
  real column showed that its text had always painted in horizontal
  lines (`flush_group` is horizontal only); lines layout left unplaced in
  a vertical box are now formatted and placed with the vertical placement
  layout uses. The shrink-to-fit fallback no longer clamps a vertical
  root's width: that width is its block size, the max-content measure.
  Map 639 to 642 (`baseline-inline-non-replaced-004/005`,
  `outline-inline-block-vrl-006`), no pass-to-fail; position, floats,
  display, contain, flexbox, sizing, forms, inline, both table suites,
  backgrounds and images unchanged. Known gaps found: a vertical block
  with a block-level image child falls back to Taffy, which stretches it
  to its container's width; the vertical root fallback is Taffy's
  horizontal stacking, so a vertical root with several block children
  that Buckram does not admit measures the widest child, not the sum.
  Tests: `principal_flow` unit tests, `tests/principal_writing_mode.rs`,
  `tests/replaced_image.rs`, `tests/vertical_block_flow.rs`.
- 2026-12-08. genet-taffy 0.16.2 published (the replaced leaf height
  floor); Buckram and Genet-Livery take `>=0.16.2` from crates.io and the
  root path patch is gone. The complete fork delta was regenerated against
  pristine taffy 0.15.1 and reproduces the vendored `src/` byte for byte
  (`support/patches/taffy/GENET_PATCHES.md`).
- 2026-12-08. Table padding, ruled into this lane by Mark. Buckram placed
  a separated table's first column at its border edge plus spacing, so the
  table's own inline border and padding (and a collapsed table's padding
  and outer winner) never offset the cells, while the block axis already
  counted them. `TableInlineSizingResult::inline_offset_start` now starts
  both the cell and column cursors. CSS2 tables +4
  (`border-collapse-006`, `collapsing-border-model-007`,
  `fixed-table-layout-002a`, `separated-border-model-004e`), no
  pass-to-fail. The `sizing-orthog-htb-in-vrl/vlr` references still fail;
  they need script or differ elsewhere. Test: `tests/table_edges.rs`.
- 2026-12-08. W2 gaps from the previous entry. A static, unfloated
  replaced leaf no longer defers its parent to Taffy: Buckram's block lane
  sizes it with its own leaf (auto inline size is its own, CSS 2.1 section
  10.3.4) and solves the margins around it, so a vertical block with a
  block-level image is as wide as the image instead of its container. The
  orthogonal admission walk counts a context-free replaced leaf by its
  definite size. Percentage padding and margins: Buckram's block lane
  already resolved them against the containing block's inline size, but
  shrink-to-fit roots and orthogonal fit-content roots refused them and
  fell back to paths that use the physical width. Those roots now resolve
  their own percentage edges against the containing block's inline size
  (`with_percentage_edges_resolved`); a replaced leaf in a vertical flow
  hands Taffy resolved edges; image paint takes its basis from the
  parent's inline axis. Map 642 to 652 (`percent-padding-vlr-007`,
  `-vrl-006`, `sizing-orthogonal-percentage-margin-001` to `-008`),
  CSS2 margin-padding-clear +5 (`padding-applies-to-001` to `-003`,
  `padding-left-applies-to-013/014`); position, floats, display, contain,
  flexbox, sizing, forms, inline, both table suites, backgrounds, images,
  visudet, normal-flow and css-box unchanged. Still physical: an
  orthogonal float, and anything a vertical BFC hands to Taffy (a vertical
  block whose children include floats). Tests: `tests/vertical_block_flow.rs`,
  `tests/replaced_image.rs`, Buckram `a_replaced_block_child_is_placed_by_the_block_lane`.
- 2026-12-23. Merged with `main` `a50379d678f` through the grid branch; the results
  are F24 and F25 of the [CSS grid plan](2026-12-08_css_grid_plan.md).
- 2026-12-23. The incremental layout on `main` (`a24a99b198a`) reuses an unchanged box only when its
  containing flow is horizontal. A box in a turned flow is laid out again on every change, with all that is
  in it. `genet-livery/src/layout/replay_tests/grids.rs` checks that the result equals a full layout. Open:
  record a turned box's answers in Buckram's `NodeReplay`, so it can stand in for its subtree too.
- 2026-12-26. Turned boxes go through [one block algorithm](2026-12-07_buckram_remaining_plan.md) with all
  others, and Livery breaks their lines itself. `css/css-writing-modes` on the M4: 717 to 830 points of 1,158
  tests against `main` of the day before.
  - The room of a turned box is the least of what its container's own size or limits leave, the nearest scroll
    box and the window (Writing Modes 4, section 7.3.1; `run/orthogonal.rs`). Items of a grid and table cells
    leave their container out, because their area has no size yet.
  - A cell with another writing mode is laid out in its own flow, keeps its paddings and is aligned along its own
    block axis.
  - Around a central baseline a run is as high as its rounded ascent and descent together, and the lower half is
    rounded down (`text/metrics.rs`), as in Chromium. Lines of vertical text with an odd height were one pixel
    too wide.
  - Controls with vertical text have their length along the line (`layout/controls.rs`).
  - Open: an inline-block in a vertical line sits by its middle instead of its last line (`available-size-003`,
    `-005`, `-013` and `-014`, one pixel off); vertical tables and captions
    ([Buckram B5](2026-12-07_buckram_remaining_plan.md), item 2).
