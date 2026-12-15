# Page defaults: a host's paper and ink for unstyled pages

**Status (2026-12-14): plan, nothing built.** Every design question is answered (Decisions). The
phases are written to be executed without further questions. Where a phase could meet a fact this
plan did not verify, it names a stop condition that returns to Mark.

This is the Genet half of two plans. The other is Cambium's
`design_docs/cambium_docs/implementation_strategy/2026-12-10_paper_fallback_plan.md`, which holds
the sixteen rulings in the order Mark gave them, the Tabard, Reader and Turnstone work, and depends
on this plan landing first. This plan names no Tabard type and can land and be tested alone.

## Outcome

A host can give a top-level Livery document a paper colour and an ink colour for each colour
scheme. A page that sets no colour of its own on its root or body is drawn on that paper in that
ink, in light and in dark. Every other page looks as it does today: its own colours where it set
them, Genet's white and black where it did not, and light unless it declares `color-scheme`.
`prefers-color-scheme` reports the host's real mode to every page. A host that sets none of this
gets today's behaviour, byte for byte.

## Decisions

Each was answered by Mark on 2026-12-14 as a Cambium `paper-fallback` ruling. The full entries, with
what was offered, are in the Cambium plan. They are restated here as they bind Genet.

- **D1. `color-scheme: normal` gets its own input (Mark, 2026-12-14).** Asked how light or dark
  reaches an ordinary web page, Mark chose "A separate Genet input". The document's preferred scheme
  follows the host's mode, so `prefers-color-scheme` is truthful, and Genet gains an input, separate
  from that preference, for what `color-scheme: normal` resolves to. Outcome: *new*.
  Links: area color · draws on cambium:paper-fallback D4 · summary what color-scheme normal resolves to is a host input separate from the preferred scheme
- **D2. The host sets the pair on each session (Mark, 2026-12-14).** Asked how a host hands the
  pair to the page engine, Mark chose "Set it on each session". There is no engine option at
  registration. A host sets the pair on a session after spawn and again on every change. Outcome:
  *new*.
  Links: area hosts · draws on cambium:paper-fallback D5 · summary page defaults are session setters, with no engine registration option
- **D3. Unstyled means no colour on root or body (Mark, 2026-12-14).** Asked which pages take the
  pair, Mark chose "No colour on root or body". Only a page whose root and body set no colour of
  their own takes the pair, and only such a page resolves `color-scheme: normal` to the dark pair in
  a dark mode. A partly styled page keeps Genet's white and black. Outcome: *new*.
  Links: area color · draws on cambium:paper-fallback D6 · summary only a page with no author colour on its root or body takes the host pair
- **D4. Link colours stay Genet's (Mark, 2026-12-14).** Asked about link colours on unstyled web
  pages, Mark chose "Leave Genet's blue and purple". `LinkText`, `VisitedText` and `ActiveText` keep
  their defaults in both schemes. The pair is two colours. Outcome: *applies* the contextual colour
  plan's palette.
  Links: area color · draws on cambium:paper-fallback D11 · summary the host pair replaces Canvas and CanvasText only

### Readings Mark has not ruled

These are choices this plan makes so that it can be executed. Build them as written. They are listed
so Mark can overrule one without reading the phases.

1. **What counts as an author colour (D3).** A declaration of `color`, `background-color` or
   `background-image`, from the `Author` or `AuthorPresentationalHint` origin, among the declarations
   matched for the root element or for the HTML `body` element. Matched, whether or not it wins. An
   inline `style` attribute and `<body bgcolor>` or `<body text>` count. A `color-scheme`
   declaration does not count. Sheets a host injects through `with_author_css` or a host layer are
   author-origin and count like any other.
2. **An unstyled page under page defaults follows the host preference for `normal`**, whatever the
   D1 input says. That is D3's second clause.
3. **Child frames** follow the CSS Color Adjust rule and never take the pair (Phase 4).
4. **The residual hazard is accepted.** A page that leaves root and body bare and paints a light
   box over the whole viewport from a descendant, with no text colour, gets light ink on its light
   box in a dark mode. D3's definition does not see it. A test pins this behaviour (Phase 2) so it
   is a known limit and not a surprise.
5. **Names.** Every name in Contract is illustrative.

## Findings

Read on 2026-12-14 at Genet `b3577a1697d`. `G` is `components`. Re-read each line before editing.

- **F1. Both default colours are palette entries.** The UA sheet sets no `html` or `body` background
  and no root `color`. The initial `color` is the system colour `CanvasText`, resolved through
  `palette.get(scheme, SystemColor::CanvasText)` in `G/livery/src/cascade.rs:1724-1740`
  (`resolve_computed_colors`) and `G/genet-livery/src/style.rs:1368-1380`
  (`used_color_context_for`).
- **F2. The canvas is `Canvas` under the root's used scheme.**
  `G/genet-livery/src/document/frame.rs:447-449` fills the pixels a page left transparent, when
  `opaque_canvas` is set, with `canvas_base_color` (459 to 471): the root element's used `Canvas`
  (`StylePlane::used_canvas_color`, `style.rs:1030-1038`), else
  `device.system_palette.get(device.preferred_color_scheme(), Canvas)`. An author background on
  `html` or `body` paints over it.
- **F3. `normal` resolves to the host preference.** `G/livery/src/values/color_scheme.rs:61-70`:
  `ColorSchemeList::used_scheme(host_preference)` returns `host_preference` for `Normal`. In CSS,
  `normal` means light. Callers outside tests: `cascade.rs:1731` and `style.rs:1371`.
- **F4. The device holds the preference and the palette.** `G/livery/src/media.rs:258-280`: `Device`
  is `Copy`, with `color_scheme` (the media preference) and `system_palette`. `Device::screen` starts
  at `Light` and `SystemPalette::default()` (282 to 303). `SystemPalette::get` and `set` are at 32 to
  39. `ColorComputeContext` (`cascade.rs:29-61`) copies both from the device, and `StylePlane` holds
  one (`style.rs:739`), built by `ColorComputeContext::from_device` at `style.rs:859`, `1432`, `1481`,
  `2123` and `2222`, and at `style/explanation.rs:88`.
- **F5. Document setters exist and invalidate fully.** `G/genet-livery/src/document.rs:428-435`
  `set_preferred_color_scheme`, `440-447` `set_opaque_canvas`, `452-459` `set_system_palette`. The
  first and third call `invalidate()`. There is no getter for the device.
- **F6. A Livery session is always light with the default palette.**
  `G/genet-documents/src/engines/livery.rs:503-509` builds the document with `Device::screen` and
  calls `set_opaque_canvas(true)`. Nothing in `genet-documents` calls the other two setters. The
  session's `doc` field is `pub(crate)` (674) and `document()` returns `&` only (749), so a host
  cannot reach the setters on a live session.
- **F7. Matched declarations carry their origin where an element is resolved.**
  `style.rs:1964` `resolve_element` builds `matched: Vec<MatchedDeclaration>` (the struct is at
  `cascade.rs:1433-1443`, with `origin: Origin`; `Origin` at `cascade.rs:1398-1406` has `UserAgent`,
  `User`, `AuthorPresentationalHint`, `Author`) and passes it to
  `cascade_reporting_logical_properties` at about `style.rs:2118` with
  `ColorComputeContext::from_device(device)`. The root is resolved first
  (`resolve_root_element`, `style.rs:1602`), before its children are matched.
- **F8. Child frames get a default device.** `G/genet-documents/src/engines/frames.rs:329-332`
  builds each child document with `Device::screen(300.0, 150.0)`: light, default palette, and a
  transparent canvas.
- **F9. One test pins today's canvas.** `G/genet-livery/tests/retained_cpu_raster.rs`,
  `an_opaque_canvas_fills_a_transparent_page_with_its_root_scheme_canvas` (from line 217): white in
  light, `[18,18,18]` under `html { color-scheme: dark }`, white under `light dark` with a light
  preference, and `[244,239,227]` under `body { background:#f4efe3 }`.
- **F10. Other hosts.** `ports/ortet` and `components/genet-cue-host` build
  `LiverySessionEngine::new(...)`; `ports/genet-wpt` builds `LiveryDocument::new(.., Device::screen(..))`
  directly. None sets a scheme or a palette (read 2026-12-10, not re-read on 2026-12-14).
- **F11. File sizes.** `line-ceiling.toml` sets 600. `document/frame.rs` is 599 lines.
  `genet-livery/src/document.rs` (646), `style.rs` (2691), `livery/src/media.rs` (741),
  `livery/src/cascade.rs` (1819) and `genet-documents/src/engines/livery.rs` (3108) are over it under
  existing exceptions. New logic goes in new files.
- **Not verified.** How a session tells its host that a frame is stale after a change that did not
  come from the page (Phase 3 finds this). Whether `text/plain` reaches Livery as an HTML document
  (it is assumed to, and then takes the same defaults). Whether any crate outside this workspace
  calls `ColorSchemeList::used_scheme` or `ColorComputeContext::new`.

## Contract

Names and signatures are illustrative, not compile-ready.

**Three host inputs, each independent.**

| Input | Where | Meaning | Default |
|---|---|---|---|
| preferred scheme | `Device::color_scheme` (exists) | what `prefers-color-scheme` reports, and which entry of a supported `color-scheme` list is used | `Light` |
| normal scheme (D1) | new `Device::normal_scheme: NormalScheme { HostPreference, Light, Dark }` | what `color-scheme: normal` resolves to | `HostPreference`, which is today's behaviour (F3) |
| page defaults (D2, D3) | new, on `LiveryDocument` | `Option<PageDefaults>`, where `PageDefaults { light: PageColors, dark: PageColors }` and `PageColors { paper: Color, ink: Color }` | `None` |

**The colour context a document computes style with.**

- Page defaults are `None`, or the page is not unstyled: the device's palette and the device's
  normal scheme, as set.
- Page defaults are `Some` and the page is unstyled: the device's palette with `Canvas` replaced by
  `paper` and `CanvasText` by `ink`, in both schemes, and `normal` resolving to the preferred scheme.
  No other palette entry changes (D4).

The canvas fill and the root's initial colour both read that context, so they cannot disagree.

**What a host like Turnstone sets:** the preferred scheme to its mode, the normal scheme to `Light`,
and page defaults to its pair, or `None` when the person turns the pair off. The result:

| Page | Light mode | Dark mode |
|---|---|---|
| unstyled, pair set | pair's light paper and ink | pair's dark paper and ink |
| unstyled, pair off | white, black | white, black |
| sets a colour on root or body, no `color-scheme` | its colours, Genet's light defaults for the rest | the same as in light |
| declares `color-scheme: dark`, unstyled, pair set | pair's dark | pair's dark |
| declares `color-scheme: light dark`, styled | light | Genet's dark defaults for what it left unset |
| any page | `prefers-color-scheme: light` matches | `prefers-color-scheme: dark` matches |

**Session methods** on `LiveryDocumentSession`, each returning `true` only when something changed:
`set_preferred_color_scheme(ColorScheme)`, `set_normal_scheme(NormalScheme)`,
`set_page_defaults(Option<PageDefaults>)`, and getters for all three plus `page_is_unstyled()`.

## Phases

Rules for every phase. One cargo command at a time. Every touched Rust file ends at or under 600
lines, or no longer than it started if it is under an exception; new logic goes in new files, and
`document/frame.rs` has one line of room. Do not run `cargo fmt` on existing files. No AI
attribution in any file or commit. The main checkout may hold another session's uncommitted work:
stage only the files a phase names, never `git add -A`. Append run evidence to
`design_docs/archive_docs/receipts/2026-12-14_page_defaults_plan_receipts.md`, and a dated line to
Progress when a phase lands.

### Phase 1: the normal scheme (D1)

1. `livery`: add `NormalScheme` beside `ColorScheme`, the `Device` field with its setter and getter,
   and thread it through `ColorSchemeList::used_scheme`, `ColorComputeContext` and both callers (F3,
   F4). Change the existing functions in place and fix every caller in the workspace
   (`rg "used_scheme\(|ColorComputeContext::new\("`). Keep no second copy of either function.
2. `genet-livery`: `LiveryDocument::set_normal_scheme`, invalidating as
   `set_preferred_color_scheme` does (F5), and getters for the preferred and normal schemes. The
   canvas fallback in `canvas_base_color` (F2) uses the normal resolution, not the bare preference.
3. Media queries keep reading the preferred scheme only.

Tests, one behaviour each, named as sentences. In `livery` beside the existing `used_scheme` tests
(`color_scheme.rs:140-156`), and in a new `G/genet-livery/tests/normal_scheme.rs`:
- With the default `HostPreference`, every case in F9's test is unchanged. Do not edit that test.
- Preferred `Dark`, normal `Light`: a page with no `color-scheme` has a white canvas and black root
  text; `@media (prefers-color-scheme: dark)` matches; `html { color-scheme: dark }` gives
  `[18,18,18]`; `html { color-scheme: light dark }` gives `[18,18,18]`.
- Preferred `Light`, normal `Dark`: a page with no `color-scheme` is dark, and
  `@media (prefers-color-scheme: dark)` does not match.
- Setting the same normal scheme twice returns `false` the second time. A change clears the cached
  frame (compare `tests/contextual_consumers.rs`).

Commands, from the repository root: `cargo test -p livery -- color_scheme`,
`cargo test -p genet-livery --test normal_scheme`,
`cargo test -p genet-livery --test retained_cpu_raster`, `cargo test -p genet-livery --test color_context`.

Done when: those pass; F9's test is unedited and green; `rg` finds no caller of the old signatures.

### Phase 2: page defaults and the unstyled check (D3, D4)

1. `genet-livery`, in a new file: `PageColors`, `PageDefaults`,
   `LiveryDocument::set_page_defaults`, `page_defaults()` and `page_is_unstyled()`.
2. The check. Factor the matching half of `resolve_element` (F7) so the root's and the body's
   matched declarations can be read without cascading them, and apply reading 1 to them. The body is
   the first `body` element child of an `html` root; a document with no such element is judged on
   its root alone. Decide the check before the root is resolved, since the root's own initial
   colour depends on it. Two shapes are acceptable: match root and body first, then resolve; or
   resolve with the last known answer and redo the document's style when the answer flips. Record
   the one built, and why, in Findings.
3. The check is live. A stylesheet that loads late, a script that sets `document.body.style.color`,
   or a removed `bgcolor` attribute changes the answer. A flip invalidates as `set_system_palette`
   does (F5), since every element's inherited colour may change. A restyle that does not touch the
   root or the body does not rerun the check.
4. Build the colour context from Contract. With page defaults `None` the check does not run and
   nothing is allocated for it.
5. Leave `SystemPalette::default()`, the UA sheet and `Device::screen` alone.

Tests, in a new `G/genet-livery/tests/page_defaults.rs`. The pair in the tests is a made-up one
(say paper `#f4efe3` / ink `#23211c` in light, `#16181c` / `#e6e3dc` in dark), with preferred scheme
and normal scheme set as the Contract table's host does:
- No page defaults: every row of F9's table holds, and `page_is_unstyled()` is not consulted.
- An empty page in light paints the light paper, and the root's used colour is the light ink. In
  dark, the dark paper and ink.
- `body { background:#fff }` in dark: white canvas, black root text, `page_is_unstyled()` false.
  This is the case D1 and D3 exist for.
- `html { color: #333 }`, `<body bgcolor="#eee">`, `<body style="background-image:...">` and
  `body { color: inherit }` each make the page styled. `html { color-scheme: dark }` alone does
  not, and takes the dark pair under a light preference.
- `Field`, `ButtonFace`, `LinkText` and `VisitedText` keep their default values on an unstyled page
  with page defaults set (D4).
- A script adds `body.style.background`: the next frame has the author background, black root text
  and `page_is_unstyled()` false. Removing it restores the pair.
- `set_page_defaults(None)` restores white and black. Setting the same pair twice returns `false`.
- Reading 4, pinned: bare root and body, a full-viewport `div` with `background:#fff` and no text
  colour, in dark, gives light ink on the white box. Name the test so that it reads as a known
  limit.
- The restyle counters in `tests/invalidation_work.rs` are unchanged for documents with no page
  defaults.

Commands: `cargo test -p genet-livery --test page_defaults`, then `cargo test -p genet-livery`.

Done when: those pass; no test outside the new files changed; every touched file meets the line
rule above.

Stop and return to Mark if: the check cannot be made live without resolving the whole document's
style twice on every restyle of the root or body (say what it costs on `tests/invalidation_work.rs`
and offer the alternatives).

### Phase 3: session setters (D2)

1. `genet-documents`, feature `livery`, in a new file under `src/engines/`: the session methods in
   Contract, forwarding to the document.
2. Find how a session reports a stale frame after a change the page did not make (Findings, not
   verified). Each setter that returns `true` must cause the next `frame()` to repaint, with no
   input event and no host nudge. Record the mechanism in Findings.
3. No engine option and no change to `SessionSpawnRequest` (D2). A session starts as today.

Tests, in the crate's existing test tree (`src/engines/tests/`):
- After spawn, `set_page_defaults(Some(pair))` then `frame()` paints the paper.
- `set_preferred_color_scheme(Dark)` with the pair set flips an unstyled page to the dark pair on
  the next frame.
- Each setter returns `false` when nothing changed, and then the session reports no new frame.

Commands: `cargo test -p genet-documents --features livery -- page_defaults`, then
`cargo check -p ortet -p genet-wpt -p genet-cue`.

Done when: those pass and the three hosts in F10 build unchanged.

### Phase 4: child frames (reading 3)

A child frame is built light with a transparent canvas (F8). Before this plan a dark parent needed
`color-scheme: dark`; after it, any unstyled page in a dark mode is one. An unstyled child would
then draw black text on the parent's dark paper.

1. A child document takes its parent's preferred scheme and normal scheme when it is built and
   whenever the parent's change. It never takes page defaults.
2. The CSS Color Adjustment 1 rule for embedded documents: when the used scheme of the child's
   root differs from the used scheme of the embedding `iframe` element, the child's canvas is
   opaque, filled with the child's own `Canvas`. When they match it stays transparent, as today.

Tests, beside the existing frame tests in `genet-documents`:
- An unstyled parent in dark with page defaults, embedding an unstyled child: the child's box is
  white with black text.
- A light parent with a light child: the child stays transparent (today's behaviour).
- A parent with `html { color-scheme: dark }` embedding a child with the same declaration: the
  child stays transparent.

Done when: those pass and no existing frame test changed.

Stop and return to Mark if: child documents cannot learn the embedding element's used scheme
without a change to the frame composite path that touches more than `frames.rs` and one new file.
Say what it would take; Phases 1 to 3 stand without it.

### Phase 5: closeout

1. `cargo test --workspace` (README). Compare the WPT summary with the last recorded run. A line
   that moves fails this plan, since `genet-wpt` sets none of the three inputs.
2. `cargo clippy --all-targets` and the line-ceiling hook pass.
3. One paragraph in the contextual colour plan
   (`2026-07-28_livery_contextual_color_computation_plan.md`) pointing here for the normal scheme
   and page defaults. Update this plan's Status and the `DOC_README.md` line.

Done when: the workspace is green, WPT is unmoved, and the change is on `main`.

## What must not change

- **Every host that sets nothing.** `SystemPalette::default()`, the UA sheet, `Device::screen`,
  `LiverySessionEngine::new` and `with_author_css` behave as now. F9's test is not edited.
- **WPT results and ortet.**
- **Author colours.** A page that sets its own background or text colour on root or body is
  drawn exactly as today in a light mode, and as today's light rendering in a dark mode unless it
  declares `color-scheme`.
- **Form controls, links and every other system colour** (D4).
- **Media queries** read the preferred scheme and nothing else.

## Not in this plan

- Tabard, Reader, Gopher and Gemini pages, and Turnstone's wiring and settings. They are the Cambium
  plan.
- `prefers-contrast`, forced colours, print, and `Highlight` colours.
- Giving child frames the pair.
- `<meta name="color-scheme">`, unless it already works.

## Progress

- 2026-12-14: plan written from the rulings and a reading of the code at `b3577a1697d`. No code
  touched.
