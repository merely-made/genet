# Page defaults: a host's paper and ink for unstyled pages

**Status (2026-12-15): implemented, workspace gate open.** The session API, live
root/body decision and shared iframe rules are in the tree. See [the host
guide](../components/genet-documents/README.md#set-paper-and-ink-on-a-live-livery-session)
for the public imports and redraw contract. Closeout is tracked below.

This is the Genet half of two plans. The other is Cambium's
`design_docs/cambium_docs/implementation_strategy/2026-12-10_paper_fallback_plan.md`, which holds
the sixteen rulings in the order Mark gave them, the Tabard, Reader and Turnstone work, and depends
on this plan landing first. This plan names no Tabard type and can land and be tested alone.

## Outcome

A host can give a top-level Livery document a paper colour and an ink colour for each colour
scheme. A page that sets no colour of its own on its root or body is drawn on that paper in that
ink, in light and in dark. A partly styled page keeps its author colours and the host's
ordinary scheme and palette for the rest. Top-level `prefers-color-scheme` reports the host's
preference independently of the paper. A host setting nothing retains today's top-level
rendering. Inside an iframe, the embedding element determines the preference and a scheme
mismatch requires an opaque child canvas, even with page defaults off (D5).

## Decisions

D1 to D4 restate Mark's 2026-12-14 Cambium `paper-fallback` rulings as they bind Genet.
D5 is the Genet review decision.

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

- **D5. Correct iframe colours for every host (Mark, 2026-12-15).** Asked whether correcting
  embedded documents belongs to Genet universally or only to hosts opting into page defaults,
  Mark answered "ok, update" to the recommendation for universal correction. Outcome: *new*.
  The iframe correction is the exception to unchanged rendering for hosts setting nothing.
  D3's paper and ink remain exclusive to top-level documents.
  Links: area color · draws on page-defaults D1 · summary iframe colour correction applies independently of host page defaults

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
3. **Child frames** use the embedding element's scheme as their preference and inherit the
   configured normal policy, not the parent's effective paper override (D5, Phase 4).
4. **The residual hazard is accepted.** A page that leaves root and body bare and paints a light
   box over the whole viewport from a descendant, with no text colour, gets light ink on its light
   box in a dark mode. D3's definition does not see it. A test pins this behaviour (Phase 2) so it
   is a known limit and not a surprise.
5. **Names.** Every name in Contract is illustrative.

## Findings

### Pre-implementation state

Original inspection 2026-12-14. Review 2026-12-15 below. `G` is `components`. Recheck before editing.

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
  `ColorSchemeList::used_scheme(host_preference)` returns `host_preference` for `Normal`. This is Genet's
  current fallback, distinct from a host explicitly requesting light. Callers outside tests: `cascade.rs:1731` and `style.rs:1371`.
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
  directly. None sets a scheme or a palette (rechecked 2026-12-15).
- **F11. File sizes.** `line-ceiling.toml` sets 600. `document/frame.rs` is 599 lines.
  `genet-livery/src/document.rs` (646), `style.rs` (2691), `livery/src/media.rs` (741),
  `livery/src/cascade.rs` (1819) and `genet-documents/src/engines/livery.rs` (3108) are over it under
  existing exceptions. New logic goes in new files.

### Review findings (2026-12-15)

- **F12. Style has several entry points.** `G/genet-livery/src/document.rs:392-407` applies a
  mutation batch immediately. `invalidation.rs:154-176,267-318` separates full and subtree work.
  `document/frame.rs:159-176` updates styles and runs container queries; `layout.rs:1125-1129`
  matches again with container snapshots. `document.rs:486-505` can resolve CSSOM before layout.
  A paint-only decision would leave other consumers on the wrong palette.
- **F13. Frame freshness is observable.** A changed preference retires the cache; setting the
  same value leaves the generation unchanged on a same-size frame. See `document.rs:359-368`,
  `document/frame.rs:120-139` and `G/genet-documents/src/engines/livery.rs:1833-1841`.
  `G/shared/document-session-api/src/session_engine.rs:1229-1242` separates script work and
  settlement from layout dirtiness. Neither is a redraw notification.
- **F14. Three compositors.** `G/genet-livery/src/paint.rs:147-156` gives each slot an owner and
  geometry but not the embedding scheme. The consumers are `G/genet-documents/src/engines/livery.rs:611-657`,
  `G/genet-scripted/document.rs:1478-1527` (live CSSOM in `G/genet-scripted/livery.rs`) and
  `ports/genet-wpt/src/render.rs:193-225`. The old two-file limit excluded the actual consumers.
- **F15. Opaque canvas is insufficient for alpha.** `paint.rs:4519-4530` marks any nonzero
  canvas alpha as a fill; `paint.rs:551-555` then skips the base. CPU raster showed the same
  translucent result with opacity on and off. Phase 4 must put the child's own base behind
  translucent paint on mismatch, without changing unrelated top-level output.
- **Still unverified:** routing of `text/plain` to Livery and callers of the changed public
  signatures outside this workspace. The native Livery session uses a mutable DOM without a
  JavaScript runtime (`G/genet-documents/src/engines/livery.rs:284-289`).

### Implementation findings (2026-12-15)

- **F16. One colour context.** `genet-livery/src/style/page.rs` shares the declaration
  collector with cascade. Full and container passes pre-match just the root and first HTML
  body so the first root cascade already has the right ink. Incremental passes observe their
  existing matches; only a change of eligibility or node identity calls for a new full pass.
  The selector inputs live on the document's owned style set across author sheet changes.
  The effective palette lives on the resulting style plane, leaving the device palette intact.
  A new document clears any opt-in from cloned sheets.
- **F17. Session boundary.** `genet-documents/src/engines/livery/page_defaults.rs` forwards
  directly to `genet-livery/src/document/colors.rs`. The host consumes the boolean change
  signal and schedules the next frame. The document owns cache invalidation (F13).
- **F18. Embedded documents.** The slot carries the embedding scheme and configured normal
  policy. `genet-livery/src/paint/embedded.rs` inserts an opaque base only for mismatches,
  inside the slot clip but outside the child scroll transform. This preserves child paint
  and its alpha without changing the top-level transparent-surface contract. Native, scripted
  and WPT consumers all use it. Before paint, `script-runtime-api/frames/embedding.rs` looks
  up the immediate owner so `genet-scripted/livery/embedded.rs` can resolve that same scheme
  before the child's first script. Subsequent changes use the live media-device path.
- **F19. Reference backdrop.** WPT's fixed white backdrop allowed a missing dark base to
  match the same omission in a standalone reference. The runner now takes the root's own
  `Canvas` for both sides. The standalone CPU test independently checks the blend and clip.
  The two `color-scheme-iframe-preferred` cases (ordinary and cross-origin fixture)
  now select the media colours of the individual iframe elements. The local fixture result
  is not a network-origin isolation test.

- **F20. D4 is a palette guarantee.** The minimal `CAMBIUM_UA_DEFAULTS` in
  `genet-livery/src/lib.rs` does not assign `LinkText` to bare anchors. They can inherit
  the page ink. Explicit link and control system colours retain their scheme values.
  The UA sheet is unchanged. *2026-12-25:* web pages now have a sheet of their own that gives
  links `LinkText` ([page look](2026-12-25_page_look_plan.md)).
- **F21 (2026-12-25). Every page paints its own canvas.** Pages with scripts left the window
  unpainted wherever the root had no background, and hosts clear with white, so a dark page
  stood on white. A translucent root background showed the host's surface through (F15).
  `LiveryPaintList::fill_canvas` puts a base below everything, or blends the root's colour
  with it into the first rectangle, which keeps the canvas out of scrolling. The base is the
  root's own `Canvas` for its colour scheme, else the one for `color-scheme: normal`. Pages
  without scripts use it when the host asks for an opaque canvas, top-level pages with scripts
  always. Frames keep the rule in F18.

## Contract

Public types: `genet_livery::{Color, ColorScheme, NormalScheme, PageColors, PageDefaults}`.
Session: `genet_documents::LiveryDocumentSession` with the `livery` feature. Signatures below
omit receivers and return types where stated in prose.

**Three host inputs, each independent.**

| Input | Where | Meaning | Default |
|---|---|---|---|
| preferred scheme | `Device::color_scheme` (exists) | what `prefers-color-scheme` reports, and which entry of a supported `color-scheme` list is used | `Light` |
| normal scheme (D1) | `Device::normal_scheme: NormalScheme { HostPreference, Light, Dark }` | what `color-scheme: normal` resolves to | `HostPreference`, which is today's behaviour (F3) |
| page defaults (D2, D3) | on `LiveryDocument` | `Option<PageDefaults>`, where `PageDefaults { light: PageColors, dark: PageColors }` and `PageColors { paper: Color, ink: Color }` | `None` |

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
| any top-level page | `prefers-color-scheme: light` matches | `prefers-color-scheme: dark` matches |

**Session methods** on `LiveryDocumentSession`, each returning `true` only when something changed:
`set_preferred_color_scheme(ColorScheme)`, `set_normal_scheme(NormalScheme)`,
`set_page_defaults(Option<PageDefaults>)`, and getters for all three plus `page_is_unstyled()`.
The latter reports eligibility for the current pair: false when disabled, otherwise the result for the current style inputs. A dirty
read must not expose a stale decision. The setter's change bit tells the host whether to draw;
it does not schedule a host event. See Phase 3.

## Phases

Before the first code change capture the Phase 5 WPT baseline on the unmodified engine.
Rules for every phase. One cargo command at a time. Every touched Rust file ends at or under 600
lines, or no longer than it started if it is under an exception; new logic goes in new files, and
`document/frame.rs` has one line of room. Do not run `cargo fmt` on existing files. No AI
attribution in any file or commit. The main checkout may hold another session's uncommitted work:
stage only the files a phase names, never `git add -A`. Append run evidence to
`Code/testing/genet/design_docs/archive_docs/receipts/2026-12-14_page_defaults_plan_receipts.md`
per Genet's external receipt rule. Append a dated line to Progress when a phase lands.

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
5. Leave `SystemPalette::default()`, the UA sheet and `Device::screen` behaviour alone.
6. Keep configured inputs separate from the effective colour context. Use the same matching
   inputs and effective context for full and incremental cascade, container-query passes,
   generated styles, CSSOM (including before first paint), style explanations and canvas fill.
   Re-evaluate eligibility when a container pass changes root/body matches. On a flip, discard
   inherited colours and retained layout shortcuts based on the previous answer. Removing or
   replacing the first body must retire its eligibility result even if the old node is dead.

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
- Through `mutate_dom`, apply the attribute change produced by setting `body.style.background`:
  the next frame has the author background, black root text and `page_is_unstyled()` false.
  Removing it restores the pair. This tests DOM invalidation, not script execution.
- Compare CSSOM and painted colours before and after a late sheet, removing `bgcolor`, replacing
  the first body and a container query matching the body. Include a descendant-only edit that
  cannot affect root/body matching: assert the eligibility check count stays fixed.
- Read the root colour before first paint and after changing preferences. Verify it agrees with
  the next frame at the same viewport. Clearing the pair restores a custom device palette too.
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
2. Use document invalidation (F13). A changed setter makes `document().has_current_frame()`
   false immediately. The next ordinary `frame()` must repaint without input, pumping or a second
   invalidation. The caller owns scheduling that call. Leave `pending_work()` and `settled()`
   about script work.
3. No engine option and no change to `SessionSpawnRequest` (D2). A session starts as today.

Tests, in the crate's existing test tree (`src/engines/tests/`):
- After spawn, `set_page_defaults(Some(pair))` then `frame()` paints the paper.
- `set_preferred_color_scheme(Dark)` with the pair set flips an unstyled page to the dark pair on
  the next frame.
- For each setter, start with a rendered, idle session. Verify invalidation and a generation
  advance on change. Repeat the value: expect `false`, a current frame and unchanged document
  generation after a same-size `frame()`. The session still returns a scene.

Commands: `cargo test -p genet-documents --features livery -- page_defaults`, then
`cargo check -p ortet -p genet-wpt -p genet-cue`.

Done when: those pass and the three hosts in F10 build unchanged.

### Phase 4: child frames (D5)

[CSS Color Adjustment 1, preferred colour schemes and their effects](https://drafts.csswg.org/css-color-adjust-1/)
distinguishes the embedding element's negotiated scheme from the child root's own scheme.
Apply this rule at every embedding boundary, including hosts that never call a setter.

1. In `genet-livery`, carry the iframe element's used scheme with its paint slot, from the
   same style plane that paints it. Carry the configured normal policy separately. For each
   child, set its preference to that slot's scheme before matching CSS, retain the configured
   normal policy and never copy page defaults. `HostPreference` now refers to the child's
   preference. Recompute on changes to the embedding style or host settings, including nested
   frames. Never infer either scheme from the colour of a pixel.
2. Compare the slot scheme with the child root's used scheme from the resulting style plane.
   On mismatch put an opaque child `Canvas` behind author paint, including partially transparent
   backgrounds (F15). Keep the base fixed to the child's viewport under scrolling and clipping.
   On match preserve normal transparency and any author background. Do not change top-level
   alpha handling as a side effect. Invalidate cached child paint when the comparison flips.
3. Share the rule in `genet-livery` across the three paths in F14. The permitted boundary
   includes style, document, paint and slot code there, native `frames.rs` and `livery.rs`,
   scripted `document.rs` and `livery.rs`, WPT `render.rs`, their focused modules and tests.
   Update the scripted realm's media device and use its existing media-query change delivery.
   Keep host page-default setters on the native session as specified in Phase 3.

Tests: exercise the real native compositor, scripted child realms and WPT renderer separately.
Check backing pixels inside the child, not just its standalone paint list.

- Dark unstyled parent with the pair and configured normal `Light`, bare child: the child
  prefers dark but uses light, with black text on opaque white. Clearing the pair or switching
  the embedding element to light restores transparency when the schemes match.
- With **all host inputs unset**, a light page with a dark iframe element and a child declaring
  `color-scheme: light` must give the child a dark preference and a white base. Invert both
  schemes. Equal light/light and dark/dark stay transparent over a distinctive parent colour.
- On mismatch, the half-transparent green root in WPT's
  `color-scheme-iframe-background-mismatch-alpha.html` blends over the child's dark canvas,
  not the parent. Check opaque and transparent controls and a scrolled child. Assert the
  resulting pixel independently: the previous white reference backdrop could hide a
  missing base on both sides (F19).
- Change only the iframe's scheme, then only the child's root scheme, without resizing.
  Check CSS media queries, scripted `matchMedia` changes, repaint and a nested iframe whose
  immediate embedding scheme differs from the top-level preference. A bare child with
  `HostPreference` must follow its own preference rather than the top-level one.

Commands: `cargo test -p genet-documents --features livery`, `cargo test -p genet-scripted`,
`cargo test -p genet-wpt` and the Phase 5 reftests. Done when all three paths agree on the
applicable cases and existing frame tests still pass. A static reftest skip is not evidence
of dynamic behaviour.

Stop and return to Mark if the shared rule requires changing host registration, the public
session trait or a repository outside Genet. Report the missing contract and affected callers.

### Phase 5: closeout

1. Compare exact WPT results for both `css/css-color-adjust` and `css/css-color`. Use the same
   machine, GPU, corpus, manifest, renderer and scale before Phase 1 and after Phase 4.
   For each subset run the following command template twice, substituting the subset and a
   distinct absolute JSON path under `Code/testing/genet/` for each baseline and candidate:

   ```text
   cargo run -p genet-wpt -- reftest <subset> --renderer livery --device-scale 1 --write-expectations <file>
   ```

   Compare by test ID, status and skip reason, not totals alone. Record the revisions and paths
   in the receipt. Require identical coverage and results except for demonstrated D5 corrections
   in iframe tests. Explain each changed case against its reference; reject regressions, new
   skips, missing cases and unrelated changes. Do not overwrite the baseline. Match any broader
   recorded WPT run against the same inputs before claiming broader parity.
2. Run `cargo test --workspace`, `cargo clippy --all-targets` and the line-ceiling hook.
3. Update this plan's Status, the [contextual colour plan](2026-07-28_livery_contextual_color_computation_plan.md)
   cross-reference and the `DOC_README.md` entry to describe what actually landed.

Done when all gates pass, only verified D5 changes remain in the WPT comparison, and the
change is on `main`.

## What must not change

- **Top-level rendering for hosts that set nothing.** `SystemPalette::default()`, the UA sheet, `Device::screen`,
  `LiverySessionEngine::new` and `with_author_css` behave as now. F9's test is not edited.
- **WPT results and Ortet rendering outside D5.** The universal iframe rule is the sole exception.
- **Author colours.** A matched author colour on root or body excludes the pair. Honour
  the author's own media queries and scheme declarations; the light fallback in the table
  applies to missing colours under the example host's configured `Light` policy.
- **Form controls and links** keep the device's values for the used scheme. Only the pair's
  two palette entries change (D4).
- **Media queries** read the document's preference: the host's at top level, the embedding
  element's used scheme in an iframe. The normal policy does not directly set a media preference.

## Not in this plan

- Tabard, Reader, Gopher and Gemini pages, and Turnstone's wiring and settings. They are the Cambium
  plan.
- `prefers-contrast`, forced colours, print, and `Highlight` colours.
- Giving child frames the pair.
- `<meta name="color-scheme">`, unless it already works.

## Progress

- 2026-12-14: plan written from the rulings and a reading of the code. No code touched.
- 2026-12-15: reviewed against the live tree. Recorded D5, corrected the compositor boundary,
  and specified style, freshness, alpha and WPT checks.
- 2026-12-15: implemented D1 to D5 across cascade, document, session and all three compositors.
  Added the [host guide](../components/genet-documents/README.md#set-paper-and-ink-on-a-live-livery-session).
  The paired WPT comparison found only the intended iframe preference improvements (F19).
- 2026-12-15: the full Genet Livery suite, host and frame checks, Clippy and line ceiling
  passed. Phase 5 remains open: the workspace retry stopped at Nova's opaque-root timing
  bound, which passed in isolation. The separate debug session run missed worker deadlines;
  the hidden-worker wake still failed alone. The unchanged worker suites passed in release.
  Close after a passing workspace run and a passing debug worker recheck.
