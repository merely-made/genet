# Writing modes: logical layout end to end

**Date:** 2026-12-07

**Status (2026-12-07):** plan, forks Q1 to Q4 open. Branch `writing-modes`
in `Code/worktrees/genet-writing-modes`.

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
- `text-combine-upright: none | all | digits <integer [2,4]>?`, not
  inherited.
- Principal writing mode, computed once per document from root and body
  (F5), stored beside the viewport style and fed to the ICB `FlowAxes`.

### Text (genet-parley and genet-livery text)

- `GlyphOrientation { Upright, Sideways }` per shaped run. Itemization
  splits on it: `upright` gives Upright, `sideways` and the sideways writing
  modes give Sideways, `mixed` resolves each character from
  Vertical_Orientation: U upright, R sideways, Tu and Tr take the font's
  `vert` alternate when it has one and otherwise fall back to upright (Tu)
  or sideways (Tr).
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
  sideways (CSS Inline 3 and Writing Modes 4 section 4.2).
- `text-combine-upright` composes its run horizontally into a 1em square,
  compressing with a horizontal scale when wider (the spec permits scaling).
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

Workstreams name their files so they can run as parallel lanes without
touching the same code. Each starts from this branch, keeps its own target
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

## Open forks

- **Q1.** Where vertical shaping lives: in `genet-parley` (Recommended; it
  already owns itemization and HarfRust, and the patch log records the
  divergence) or a separate vertical line layer in genet-livery over
  HarfRust directly.
- **Q2.** Whether W2 removes the Taffy block route for vertical boxes by
  moving them onto Buckram's native block lane now (Recommended; the
  Buckram plan already rules the route a migration aid), or keeps routing
  them through Taffy with logical inputs until Buckram B2 closes.
- **Q3.** `text-combine-upright` compression: horizontal scale
  (Recommended; deterministic, any font) or OpenType half/third/quarter-width
  forms (`hwid`, `twid`, `qwid`) with scale only as fallback.
- **Q4.** Lane shape: W1, W2 and W3 as three parallel lanes (Recommended;
  disjoint files, at the three-task cap) or W1 and W2 in one lane because
  `block-flow-direction` needs both.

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
