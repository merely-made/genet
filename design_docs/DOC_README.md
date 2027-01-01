# genet Documentation Index

The canonical index for `genet/design_docs/`, per [`DOC_POLICY.md`](DOC_POLICY.md)
§6. If any other index disagrees with this file, this file wins. Read the root
[`README.md`](../README.md), then the policy, then the plan for the area you
are working in. Each plan's Status line and Progress log are the current
state; this index only says where to look.

Founded 2026-08-24. Re-cut 2026-12-07: the flat `docs/` plan corpus was
sorted, its finished plans archived and its live plans moved here, ending the
two-homes split. The index as it stood before the re-cut, with its dated
landing notes and the Realms status history, is archived whole as
[DOC_README before the 2026-12-07 re-cut](archive_docs/2026-12-07/2026-12-07_DOC_README_before_recut.md).

## Current facts (2026-12-07)

- **Script backends.** Vano (Genet's Nova fork) is the primary engine. Bole
  (Genet's Boa fork) serves the wasm target and acts as the conformance
  oracle. Didgeridoo (Genet's Piccolo fork, package `genet-didge` in `components/script-engine-piccolo`)
  runs Lua. Ortet selects JS engines with `--engine vano` and `--engine bole`
  and reports those names; legacy Nova/Boa spellings are input aliases.
  Historical receipts keep their original names and revisions.
- **Conformance.** The 2026-12-06 full WPT census on Vano reached 2,843
  full-pass files and 38% of subtests (September: 1,743 files). Compare
  censuses by files: the subtest total grew once large files stopped timing
  out. Largest gaps: canvas and OffscreenCanvas, server-dependent
  referrer/CSP/mixed-content, navigation and iframes, encoding, editing.
- **Web tests.** They live in [paredros](https://github.com/merely-made/paredros),
  cloned beside Genet. `genet-wpt` looks there, or in `--tests-root` or
  `GENET_WPT_TESTS_ROOT`, and prints and saves the tests' commit. Single files
  that code embeds are in [`tests/fixtures/wpt/`](../tests/fixtures/wpt/README.md).
- **GPU.** Device-loss recovery works end to end; the contract is
  [`components/genet-render-host/DEVICE_RECOVERY.md`](../components/genet-render-host/DEVICE_RECOVERY.md).
- **Boundary.** Cambium, Pelt and Genet's upper application components live
  in Mere and Graphshell since 2026-09-03. Genet keeps web-platform
  implementation, raw host contracts, WPT and the minimal Ortet host.
- **Rust policy.** Working toolchain 1.99.1, shared MSRV 1.97.1. Canonical
  policy: `mere/design_docs/2026-08-12_family_composition_thesis_brief.md`,
  "Shared Rust toolchain and minimum version".
- **Receipts.** Historical run evidence lives under `Code/testing/genet/`:
  [transfer manifest](../../../testing/genet/receipt-relocation/export-manifest.json)
  and [reader classification](../../../testing/genet/receipt-relocation/reader-classification.md).
  Each plan keeps one receipt file under `archive_docs/receipts/`.

## Active plans

### Layout and styling

- [Standards conformance, handoff](2026-12-26_standards_conformance_handoff.md): what is left after the rewrite of block layout,
  inline-blocks and line breaking, with designs, drafts, tools and the questions open for Mark.
- [Buckram remaining work](2026-12-07_buckram_remaining_plan.md): K6 fragmentation remainder, K7 one block layout (built; Taffy lays out flex containers only), Row 12 floats and shapes, tables (sizes and collapsed borders done, tables in the main layout pass and in their own flow open). Successor to the Buckram master and its lane program.
- [Writing modes](2026-12-07_writing_modes_plan.md): logical layout end to end; vertical text shaping and orientation, principal writing mode, orthogonal sizing, native lanes in logical space, bidi controls. Rulings R1 to R5.
- [Multicolumn continuation](2026-12-02_multicolumn_continuation_plan.md): live block and inline continuations, nested column sets, vertical tracks, `box-decoration-break`; spanners, tables and decoration joins open.
- [Flex and grid remaining](2026-11-03_flex_grid_remaining_plan.md): Row 18 flex: mixed-writing baselines, pseudo self-edges, shared metrics. Grid moved to the CSS grid plan.
- [CSS grid](2026-12-08_css_grid_plan.md): grid value model, resolved values, the grid formatting context, subgrid, grid-lanes, and the harness reach (`<body onload>`, `document.fonts`) that blocks 421 grid testharness files; D1 to D7 ruled, G0 to G2 landed, G3 under way.
- [CSS nesting, `:has()`, counter styles and stepped easing](2026-12-21_css_nesting_has_counters_easing_plan.md): implemented; `::marker` styling, `list-style-image` and animation iteration open.
- [Generated text](2026-09-26_generated_text_plan.md): Row 17. Inline strings, attr and counters in every predefined and author style done; `::marker` styling, quotes and pseudo boxes open.
- [Box alignment and positioned boxes](2026-12-25_box_alignment_plan.md): in progress. Every value of CSS Box Alignment 3 read and computed, used in flex, grid, blocks, columns and table cells; static-position rectangle, the solver for positioned boxes and `last baseline` open.
- [CSS values](2026-12-23_css_values_plan.md): under way. One path for every value from tokens to computed text: computed lengths, interpolation, easing and transitions written; transitions on live pages, math everywhere, refusal of unknown values and the missing properties open.
- [Shorthands and logical properties](2026-12-25_shorthands_and_logical_properties_plan.md): one table for style sheets and scripts, the logical forms of margins, borders and sizes built; `list-style` still read as one text.
- [The cascade](2026-12-24_single_cascade_plan.md): in progress. One cascade run for each element, with logical properties settled inside it, `@supports`, `all`, the keywords that roll back, `@layer`, the order of shadow trees and `@import` with layers and conditions built; the cascade over rules instead of copied declarations and `@scope` open.
- [Font faces](2026-12-23_font_faces_plan.md): under way. `@font-face` by the draft: descriptors, matching by ranges, a file per character range, loading on demand, the rule's object model and the font properties written; `document.fonts` over the same faces and drawing variable and synthesized fonts open.
- [Line box model](2026-09-25_line_box_model_plan.md): CSS 2.1 10.8 line boxes and the boxes of inline elements in Livery's line pass; Mere adoption pending.
- [Livery line breaking](2026-10-02_livery_line_breaking_plan.md): Stage 1 built: Livery breaks, orders, aligns and places its lines, Parley shapes a paragraph once. `text-overflow: ellipsis` and stages 2 and 3 open.
- [Shaping cost reduction](2026-11-01_shaping_cost_reduction_plan.md): one shaped form per paragraph for all widths and colours, built; a tolerance for the cold comparison open.
- [Common-script font fallback](2026-09-04_common_script_font_fallback_plan.md): Windows accepted; other platforms, consumer pins and upstream disposition open.
- [Contextual color](2026-07-28_livery_contextual_color_computation_plan.md): C0 to C3 and retained paint-view reuse landed; native receiving tracked in Turnstone.
- [The ordinary look of web pages](2026-12-25_page_look_plan.md): the default sheet of HTML with its selectors, the pointer on pages without scripts, text decorations, form controls and quotation marks, built; quirks mode, legends on borders, ruby and skipped ink open.
- [Media and container queries](2026-12-25_media_queries_plan.md): one grammar for both, `MediaList`, `matchMedia` and `screen` for scripts, built; what follows the system's settings, `style()` queries and `<source media>` open.
- [Style sheets for scripts](2026-12-26_style_sheets_for_scripts_plan.md): the sheets, lists and rules of CSSOM, which stay usable when the page drops them, edits of every kind of rule, `load` and `error` events of `<style>` and `<link>` and imports that scripts insert, built; sheets that scripts make (`adoptedStyleSheets`) open.
- [Background layers and gradients](2026-12-25_backgrounds_plan.md): lists of layers, all gradients, `image-set()`, `background-clip: text` and `border-area`, built; blend modes, dashed borders in `border-area` and `cross-fade()` open.
- [Shadows and round corners](2026-12-26_shadows_and_corners_plan.md): lists of box shadows, shadows of text, two radii for each corner and clips along them, built; coloured emoji, pieces over several columns and `corner-shape` open.
- [CSS animations](2026-12-25_animations_plan.md): lists of animations with count, direction, fill and play state on pages without scripts, built; their place in the cascade and pages with scripts open.
- [Page defaults](2026-12-14_page_defaults_plan.md): implemented, workspace gate open. Per-session paper and ink for unstyled top-level pages, independent `normal` resolution, and iframe colour correction for every host.
- [CSS 3D transforms and first frame](2026-09-12_css_3d_transforms_and_first_frame_plan.md): T3 seam and Bench B accepted; general 3D, first-frame scaling and planar retention open.
- [Capture style fixes](2026-12-01_capture_style_fixes_plan.md): `clip` and `@charset` fixed; hit testing and accessibility under `clip` (C2, S2) open.
- [SVG](2026-12-23_svg_plan.md): ruled, nothing built: our own on the live DOM, drawn by Netrender's page backend, before the animation engine, with SVG's animation elements as the last phase. Inline `svg`, SVG documents and SVG images through one scene, Netrender paint additions, SVG DOM and animation.
- [Absolute CSS conformance ledger](2026-07-28_absolute_css_conformance_ledger.md): how the WPT-only CSS ledger joins two result maps; tools in [`docs/tools/`](../docs/tools/).

### DOM, scripting and the event model

- [Browser standards, continuation for Codex](2026-12-27_browser_standards_continuation_plan.md): slots, console, DOM members and shadow focus qualified in paired web tests. Windows dialogs passed at 2x. Companion passed at the default frame count. See opened windows for remaining work.
- [Scripted arena](2026-06-11_gc_arena_dom_plan.md): custom mark-sweep arena; G5 semantic contract partly implemented, broader identity and browser-hosted acceptance open.
- [Native event dispatch](2026-10-17_native_event_dispatch_plan.md): one dispatch algorithm for native and scripted input; phases 0 to 2 landed, 3 in progress, 4 and 5 open; per-listener microtask checkpoint for task-dispatched events (§8); one table for all event classes (§10).
- [Shadow DOM](2026-09-07_shadow_dom_plan.md): landed; `:host-context()`, adopted stylesheets, focus delegation open.
- [Fast changes to a page from a script](2026-12-26_script_dom_speed_plan.md): one call into the host per plain move, an index of ids and names, named elements behind the window, built; `insertAdjacentHTML`, `cloneNode` and `querySelectorAll` open.
- [Members that scripts expect](2026-12-26_everyday_members_plan.md): `closest`, tables, form lists, numbers and dates, navigator, idle callbacks, `ResizeObserver`, history, dialogs, popovers, `innerText`, `ElementInternals` and the ARIA members, built; console, document creation, token lists and traversal tested on both engines. The rarer interfaces remain open.
- [Windows that pages open](2026-12-26_opened_windows_plan.md): `window.open`, links and forms with a new target, names, openers and closing, several top windows, tested on both engines. Shared site agents and live child sessions passed the sign-in tests. Children survive the opener and can open another child. See D1 for the report format and web-test mismatch and D2 for results at the drive deadline.
- [Component model](2026-10-20_component_model_plan.md): reactions, creation and upgrade by the standard, customized built-ins, `ElementInternals`, form-associated elements and scoped registries landed; `slotchange` and focus delegation tested on both engines. Declarative attachment remains open.
- [XML documents](2026-12-22_xml_documents_plan.md): one XML reader for loaded pages, frames, `DOMParser` and fragments, chosen by content type; stylesheet owners and `xml-stylesheet`. Alternate sheets, `text/plain` and image documents open.
- [Parser and scripts](2026-11-03_parser_script_frontier_plan.md): headed integration (P3) open. Async timing (P1) landed with the page modules plan; XML and foreign scripts (P2) are in the XML documents plan.
- [Page modules](2026-12-23_page_modules_plan.md): `import()`, import maps, JSON, text and WebAssembly modules, script elements in the standard's order, module workers, all landed. CSS modules, preloading and `import()` in text that timers run are open.
- [Realms and document lifetime](2026-11-03_realms_frontier_plan.md): one runtime per agent, per-context realms; history, security and navigation choices open.
- [iframes and nested browsing contexts](2026-09-08_iframes_plan.md): tree, resource route and composition landed; frames of another site in their own runtime planned.
- [Globals, clone and timing](2026-11-03_globals_clone_timing_frontier_plan.md): transfer custody, serialization, timing producers, cross-agent reach.
- [Observers and timing](2026-10-20_observers_and_timing_plan.md): clock, timeline, geometry, IntersectionObserver landed; MutationObserver phase M checks open.
- [Accessible names, roles and descriptions](2026-11-03_accessible_names_roles_plan.md): remaining name families, role hooks, dialog projection.
- [Text boundaries](2026-09-26_text_boundaries_plan.md): Unicode 17 segmentation landed; locale dictionaries and other consumers open.
- [Forms](2026-10-07_forms_value_validation_submission_plan.md): phases A and B published, checkpoint C accepted; enctype pacing and `submit-file.sub` choices open.
- [Live authoring](2026-12-07_live_authoring_plan.md): source-preserving edits, handler rebinding and projected guides in Genet. Graphshell and Inker own the foreign handlers, frames and Djot adapter.

### Network, workers and platform APIs

- [Fetch and request security](2026-10-20_fetch_request_security_plan.md): P0, P1 and P3 landed: who asks for a page load, and `Sec-Fetch-*`; P2 iframe request policy in progress.
- [Page cache](2026-12-23_page_cache_plan.md): RFC 9111 answers kept on disk per visited site, HTTP/3 offers and shared connections, and what a page's requests say about the page, landed.
- [Filter lists](2026-12-24_filter_lists_plan.md): netfetcher's seam for refusing requests, and EasyList and uBlock lists behind it, built; rules for hosted engines and hiding empty boxes open.
- [Network settings](2026-12-24_network_settings_plan.md): proxies, DNS over HTTPS, offline and the reason for a failed load, for every connection of the process, built; WebRTC open.
- [XMLHttpRequest](2026-09-07_xhr_plan.md): upload progress and a fresh worker/navigation census open.
- [IndexedDB](2026-12-08_indexeddb_plan.md): the `genet-idb` engine and the binding on both engines; P1 to P4 in the lane worktree, workers and persistence next.
- [What pages store](2026-12-26_page_storage_plan.md): `localStorage`, `sessionStorage` and `navigator.storage`, one file for them and the databases, sizes, limits and forgetting a site, built; opened windows and storage buckets open.
- [Streams](2026-11-03_streams_frontier_plan.md): byte streams and BYOB owner.
- [WebCrypto SubtleCrypto](2026-10-20_webcrypto_subtle_plan.md): P1 and P2 on main; P3 AES ciphers and wrap/unwrap next.
- [Canvas 2D and OffscreenCanvas](2026-12-07_canvas_2d_offscreen_plan.md): rulings R1 to R11 (CPU reference with policy-gated GPU promotion, raster in netrender sparse surfaces, optional wgpu and classic vello in netrender, `genet-fonts`); no code yet.
- [WebGL conformance](2026-12-10_webgl_conformance_plan.md): W1 to W10 and acceptance gates D1 to D6. Includes the ranked implementation briefs and independent review gates for remaining gaps.
- [Page processes](2026-12-28_page_processes_plan.md): D1 to D10 and phases P1 to P8: every document sandboxed by default, a process shared only by one domain in one subgraph, nodes that sleep and wake with their memory cost shown, the shared wgpu device in a drawing process, WebGL beside WebGPU in the page GPU helper, wasm as a second wall once its timings are seen; nothing built yet.
- [WebGPU in pages](2026-12-28_webgpu_pages_plan.md): D1 to D4 and phases P1 to P12, from wgpu 31 to a conformance claim: page GPU work in a helper process, measured by the WebGPU conformance suite; nothing built yet.
- [WebAssembly in pages](2026-11-25_webassembly_pages_plan.md): P1 to P10 landed on both engines: WebAssembly 3.0, promise integration, and Wasmtime as an optional second runtime; shared memory and the default runtime open.
- [WebRTC mDNS](2026-11-04_webrtc_mdns_plan.md), with the [Firefox restart investigation](2026-11-05_webrtc_firefox_mdns_restart.md) and [resolution trace](2026-11-05_webrtc_firefox_resolution_trace.md): eight Firefox direct-acceptance failures open.
- [Deferred web-platform lanes](2026-09-07_deferred_web_platform_lanes_scoping.md): research inventory of unplanned lanes and the carry-forward owner table, including the [2026-12-07 carry](2026-09-07_deferred_web_platform_lanes_scoping.md#archive-carry-2026-12-07).

### Hosts, reader and architecture

- [Ortet](2026-09-03_ortet_founding_plan.md): the raw reference host; O0 to O5 native landed; browser-hosted scripting open.
- [Host contract and document diagnostics](2026-08-14_web_platform_host_contract_plan.md#document-session-contract) covers retained session answers, link activation, Gemtext inspection and the [Gemini Pelt proof](2026-08-14_web_platform_host_contract_plan.md#3-gemini-pelt). S2 to S5 need a consumer-side refresh.
- [Fleece preservation contract](2026-09-05_fleece_preservation_contract_plan.md): Web Annotation profile and standards gates open.
- [Architecture audit follow-through](2026-11-03_architecture_audit_followthrough_plan.md) and [reduction follow-through](2026-11-03_architecture_reduction_followthrough_plan.md): remaining reduction gates and contracts.

### Conformance records

- [Web platform WPT census](2026-09-06_web_platform_wpt_census.md): census method and the September baselines.
- [WebGL conformance census](2026-12-10_webgl_conformance_census.md): matched Linux hardware results, clean regressions and case routing, plus the historical disk survey.
- [Standards-to-features ledger](2026-09-07_standards_to_features_ledger.md): standards mapped to Genet features.
- [Web tests move to paredros](2026-12-23_web_tests_move_plan.md): the web tests leave Genet for a repository shared with Mere, so cargo stops copying them for every commit; landed, one small point open.

## Outside this tree

- `docs/` now holds only non-plan material, not yet indexed here: component
  notes ([`components/`](../docs/components/): canvas, style, WebXR;
  [`media/`](../docs/media/): A/V playback, Web Audio), the CSS ledger tools
  ([`tools/`](../docs/tools/)) and TLA+ traces ([`tla/`](../docs/tla/)).
- Inker, Nematic, Verso, Cambium, Pelt and Workbench documents live in Mere
  and Graphshell.

## Archive

Retired plans sit in `archive_docs/<date>/`, whole. Each dated folder holds
the plans retired that day; open items were carried to a live plan first.

- [2026-12-07](archive_docs/2026-12-07/): the former `docs/` corpus (May to
  October 2026, plus its own old `archive/`), the Buckram master, lane program,
  K6 and K7 plans and Row 12 reconciliations, and nineteen finished
  `design_docs` plans (reflector identity, Selection and Range, WebSocket,
  Worker, WPT harness repair, cadency, out-of-flow placement, groove border,
  column rules, engineering audit repairs, nonblocking native frames, the
  October handoffs and audit work orders, Boa refresh). Also the first live
  authoring plan (2026-12-05), which holds rulings `live-authoring D1` to
  `D28`; its open work is in the 2026-12-07 successor.
- [2026-11-30](archive_docs/2026-11-30/), [2026-11-25](archive_docs/2026-11-25/),
  [2026-11-20](archive_docs/2026-11-20/), [2026-11-17](archive_docs/2026-11-17/),
  [2026-11-16](archive_docs/2026-11-16/), [2026-11-04](archive_docs/2026-11-04/),
  [2026-11-03](archive_docs/2026-11-03/), [2026-09-02](archive_docs/2026-09-02/):
  earlier retirements; the pre-re-cut index describes each.
- [receipts](archive_docs/receipts/): one receipt file per plan.

## Working principles

- For routine maintainer-owned work in this one-person company, use scoped
  commits, ordinary validation and direct main integration/push when authorized.
  Create a PR only when requested, collaboration warrants it, or an actual
  repository rule requires it. This does not waive checks or custody of active
  work. Mark reiterated this preference on 2026-10-22.


- **Bounded shared browser replacement (2026-10-14):** the stored asynchronous
  recipe waits for the same all-host detachment barrier and admits one branded,
  deadline-bound local claim. Two full Workshop mounts passed controlled owned
  device destruction and complete producer/root recovery in browser R6. Keep that
  consumer receipt separate from browser current-frame scopes/counters, final
  canvas handoff, physical driver reset and OS AT. See
  [the shared recovery contract](../components/genet-render-host/DEVICE_RECOVERY.md#browser-controlled-shared-replacement-r6).

- **Explicit retained font resources (2026-10-13):** a named family alias does
  not establish a CSS generic, and native system-font success does not supply
  browser faces. Keep host-selected generic bindings in the retained document
  ledger, validate replacements before admission, and preserve authored family
  and session authority through reconstruction. Select production faces by
  actual role/coverage; fixture delivery does not prove typography fidelity.
  See [Genet Livery's resource contract](../components/genet-livery/README.md#explicit-host-generic-resources).

- **Qualify renderer dependencies at each workspace root.** Genet's standalone
  host checks and consuming applications must each patch `netrender-vello`,
  `vello_encoding` and `vello_shaders` to the same maintained revision. Root
  patches are not inherited; verify the resolved identities before treating
  engine or application pins as a qualified rendering closure. See the
  [October 10 Ortet dependency-policy follow-up](2026-09-03_ortet_founding_plan.md#standalone-renderer-patch-policy-follow-up-2026-10-10).

- **Retained diagnostics must scale with the shaped paragraph.** A dormant
  opportunity stream still runs during real layout. Preserve semantic scans as
  test oracles, but index repeated owner/range queries in production and enforce
  a comparison-count bound. Record unchanged host fixtures separately from
  micro-timing; see the October 8 bounded lookup repair in the line-breaking plan.

- **Set the target for commands that can run Cargo indirectly.** Git hooks can
  inherit a shared `CARGO_TARGET_DIR` even when the preceding native gates used
  an explicit target. Set the approved reusable target and qualified toolchain
  in the publication command's environment too. Preserve foreign build owners.
  See the Streams engine-foundation publication receipt, 2026-10-06.

- **WPT file acceptance requires successful harness completion.** Keep the
  overall callback status separate from individual assertions. An incomplete
  worker report can contain only passing assertions and still have timed out.
  Record assertions before cancelling pending work. Callbacks triggered by
  cancellation can report both passes and failures. See [opened windows D2](2026-12-26_opened_windows_plan.md#decisions).
  Honor long-timeout metadata before evaluating testharness, or configure the
  cached timeout before tests start. Compare matched runner/settings pairs and
  retain missing subtests explicitly. See E3 in the Encoding API plan.

- **Content placement must not add an implicit compositing layer.** A scene
  image's draw rectangle already bounds its pixels. Adding an unconditional
  clip around the generic host-content slot sends existing planar retained
  leaves through the measured layer fallback. Share content-box coordinates
  while preserving ordinary CSS-requested clipping; keep a zero-layer retained
  leaf as a regression. See T3/T4 in the scene viewport plan.

- **Cross-arena runtime mutation:** validate every participating operand before detachment; preserve pending layout records while consuming observer records at the semantic boundary. Group observer mutations by the physical owner, preserve canonical wrappers and their creation prototypes, and re-register private hooks from the cloned heap after a runtime snapshot restore.
- **Cache custody is separate from object creation.** Before discarding a realm,
  transfer surviving reflector cache entries and their roots to a registered
  owner. Agent-shared weak wrapper and group maps preserve identity without
  registering the old realm forever. Template retention is directed: the host
  retains its contents, while contents alone do not retain the host. Verify both
  the last reachable member and final collection.

- **Execution registration is shorter than host lifetime.** A discarded realm
  can leave host resources reachable through retained script objects. Runtime
  teardown must cover those hosts before the engine heap is destroyed; weak
  lifetime tracking provides that coverage without rooting discarded documents.

- **Fuse the check with the decode, or the check is optional.** A native sink
  got an agent-wide reflector id and a separate `reflector_is_local` to call
  before dereferencing it in its own arena — 60 sinks, 72 call sites, and
  nothing but the doc comment holding the order together. Returning the id
  *only when* the check passes, and handing back a handle that carries the
  owning store, makes "decode now, check later" unrepresentable rather than
  discouraged. The same shape as the per-realm `HostData` decision one section
  down: put the answer where the caller cannot get it wrong. See the realms
  plan's accessor phase.
- **A serial is not an identity once storage moves.** Adoption transfers nodes
  between arenas with their ids intact, so two arenas can hold the same
  allocation serial. A capture journal that recorded only the serial replayed
  onto whichever node the replaying arena happened to have allocated at that
  index — a live, wrong node, silently. The fix is not a better remint but a
  wider record: name the origin arena, keep an import registry on the store
  that received the adoption, and refuse an origin the registry does not know.
  When identity is packed out of two fields, check whether every consumer
  carries both before trusting a round trip.
- **A removal that runs script is not a removal.** Destroying a nested browsing
  context looked like one operation and is two: HTML takes the container's
  content navigable away synchronously, then unloads the document in a queued
  task, because the removing steps are forbidden from running script.
  Dispatching `unload` inline passed every hand-written regression and lost
  three named WPT subtests that exist to check exactly that. When a spec
  algorithm says "queue a task", the queue is usually the observable part.
- **Read the test before believing the brief about it.** This lane was handed a
  premise that a discarded context reports `document` as null. WPT asserts the
  opposite, twice, a hundred milliseconds apart — a Window's document is its
  document, and it is the WindowProxy's `[[Window]]` that a discard replaces.
  Implementing the premise cost two passes. A named expectation in the tree is
  cheaper to consult than a plausible sentence about it.
- **New docs go in `design_docs/`, never `docs/`.** The two homes were merged
  on 2026-12-07; see the policy's "One doc home" section.
- **The smolweb boundary is spec versus use.** What a protocol *is* belongs to
  the smolweb workspace; what a browser *does with it* belongs here. Cite
  across the boundary by path — relative links do not survive it.
- **Prefer runtime verification to extended static tracing.** If runtime
  diagnostics are blocked, surface that blocker early rather than continuing to
  read code.
- **State the exact standards layer implemented.** Selector values are not the
  Web Annotation Protocol; JSON-LD syntax harvesting is not JSON-LD processing;
  raw URL attributes are not resolved links. Keep these boundaries visible in
  public types and receipts.
- **Trace the values the consumer actually receives.** Input normalization,
  script itemization and host projection can change the value under review.
  A diagnostic records that effective value and the selected implementation;
  an initially passing control is evidence to interpret, not a faulty test by
  definition.
- **Keep current gates synchronized after integration.** Update the parent,
  execution plan and this work map together. Preserve old receipts with their
  dates and source identities. When a dependency move retires a positive
  control, replace its exercised path or explicitly reopen that proof.
- **Separate implementation from receipts.** Report committed code, automated
  checks, native headed acceptance, and browser-hosted acceptance independently,
  with the source and feature scope each receipt actually exercised. A commit
  or a passing receipt on one host does not close the other gates.
- **Enabled discovery requires a working socket route.** A caller-driven core
  may default to multicast queries that a host's unicast adapter cannot send.
  Disable unsupported paths explicitly and preserve their refusals; otherwise
  one retained datagram can prevent unrelated usable routes from progressing.
- **Freeze dependency resolution with a measured runner.** `Cargo.lock` is
  intentionally ignored here. Retain the generated lockfile, its digest,
  target/features and local-override facts with the source and binary receipt.
- **Scope behavior separately from implementation choices.** Tree/realm,
  event, transfer and storage semantics constrain backend and host placement.
  A supported slice names required assertions and residuals; aggregate WPT
  gains alone do not close it. A hosted proof names its actual session engine
  and providers, including any scripted or persistent-host prerequisite.
- **A lane's baseline map must come from the lane's own runner build.**
  `Cargo.lock` is ignored and rewritten by builds, so two runners built at
  different times can embed different dependency revisions even from the
  same tree; the cheap-globals lane saw 14 files move under an unmodified
  tree for that reason. Another lane's `post` maps are therefore not a
  controlled baseline. Build the unmodified tree in your own target
  directory, run `pre`, then run `post`, and record both runner digests.
  Build `pre` **before** the first edit, or from `HEAD` sources restored for the
  build: a baseline build started in the background while the tree is being
  edited compiles whatever the crate looks like when the compiler reaches it,
  and the resulting binary is not a baseline. See the cheap-globals plan's
  Findings and the MutationObserver plan's Progress.
- **Compare web test pages at one device pixel per CSS pixel.** WPT's pictures
  are made for that size. On a Retina display Ortet draws two, so an enlarged
  PNG gets soft edges that a reference made of plain boxes doesn't have: 224
  tests of turned, absolutely positioned boxes failed on that fringe alone.
  Start Ortet with `--device-pixel-ratio 1` (for wptrunner
  `--binary-arg=--device-pixel-ratio --binary-arg=1`), and compare only runs
  made at the same ratio. Runs on the M4 before 2026-12-24 were made at two.
- **A per-mutation walk over a script-created population is quadratic.** The
  bootstrap's mutation funnel runs on every DOM change, so anything hung off it
  must be indexed by the node it concerns, not scanned. The Selection and Range
  lane's first live-range list turned eight `editing/run/*` files that had
  merely failed into hangs, at four times the directory's wall time; keyed by
  node, the same directory ran faster than its baseline. A `post` map that
  slows a directory down is reporting a complexity defect, not noise.
- **A subtest that compares two absent things passes.** `Node-baseURI.html`
  scored 4 of 9 for two weeks on `undefined === undefined`; defining
  `document.URL` correctly turned those four into honest failures and the
  checked baseline read it as a regression. When a directory goes *down*, look
  for a newly-defined name on one side of an equality before looking for a bug,
  and treat a pin taken over an unimplemented feature as a record of the pin,
  not of the score.
- **A directory's census can be floored by one missing name.** Two directories
  in this session reported almost nothing because their shared setup file threw
  on a node type neither lane was about, aborting every file before its first
  subtest. Probe the shared `common.js` of a directory that will not move before
  concluding anything about the feature under test. Supplying the missing name
  took `selection` from 384 reported subtests to 33,621. The same file floored
  `dom/ranges` **twice**: `CDATASection` and, behind it, a constructible
  `Document`. Re-probe after each unfloor rather than assume one name was the
  only one.
- **A global native cannot be interposed on from the bootstrap.** Boa's host
  globals are writable and Nova's are not (`defineProperty` throws there too),
  so wrapping `globalThis.__someNative` works on one backend and silently does
  nothing on the other. Wrap at the bootstrap's own call sites instead — they
  are few, because the bootstrap already funnels — and prove the behavior on
  both backends. See the MutationObserver plan's Findings.
- **A virtual clock and a second agent are incompatible.** The disk drive loop
  jumps to the next timer's due time and never sleeps, which is right while one
  agent owns all the work. The moment a worker thread is live, that jump fires
  testharness.js's own 10s timeout before the worker has fetched its script, and
  every worker test reports `Test timed out`. Run on wall time while another
  agent can still speak, and make "can still speak" a *counted* report — an idle
  flag that does not say "idle as of which message" will cross a message in
  flight and quiesce the page over live work. See the Worker plan's Findings.
- **Verify paired forks from a standalone consumer.** Cargo root patches are
  not inherited by downstream workspaces. A coupled dependency must travel with
  its caller; prove that resolution before refreshing product revisions.
- **A liveness question the host cannot answer belongs to the collector.** If
  the host takes a strong root to keep something alive, it can no longer ask
  whether anything else was keeping it alive — the root is the answer's own
  confounder, and no order of unroot, collect and query recovers it without the
  collection taking the object the question was about. Express the *relation*
  instead, as a reference cycle a tracing GC already resolves: a `WeakMap` from
  each member of a group to a shared array of all members is an ephemeron, so
  the group lives exactly while any member is reachable. See the reflector
  identity plan §1.1.
- **Make encapsulation a property of the shape, not a flag every consumer
  checks.** A shadow root and a `<template>`'s contents are both unreachable
  from the document by *construction*: neither has a parent, so no walk that
  descends `dom_children` — layout, serialization, `querySelector`, Fleece's
  extraction, the named-property scan — can enter one, and none of them had to
  be taught anything. The cost of the choice is that a copier must be told
  explicitly, and there were three (`clone_into`, `copy_fragment_node`,
  `cloneNode`); each was silently dropping the content until it was. That trade
  is the right way round: a missed copy is a visibly empty `content`, while a
  missed encapsulation check is a leak nobody notices. See the Shadow DOM plan's
  Findings.
- **A named property script has replaced must survive the next refresh.**
  `__refreshNamedProperties` deleted every name it had installed before
  reinstalling from the document. Its own comment already recorded that an
  `id="test"` element must not shadow testharness's `test()`, and its setter got
  the shadowing right — but the *next* refresh took the script's value back out.
  Nothing triggered a mid-file refresh until this lane's `setHTMLUnsafe` did, and
  then a shadow-DOM file died with `not a callable function` from calling
  `test(...)`. A guard that is correct once and re-run later is not a guard;
  check that what you are removing is still the thing you installed.
- **A container whose contents are deliberately unreachable must have every
  accessor told, one at a time, and each one is silent until exercised.** The
  Shadow DOM lane found three copiers that walked a `<template>`'s children and
  so copied nothing; this lane found `innerHTML`, which had the same shape — the
  getter serialized an always-empty child list and the setter put nodes where no
  walk reaches. Nothing caught it for a day because nothing set a template's
  `innerHTML`. When encapsulation is a property of the shape rather than a flag,
  the bug is never a wrong answer; it is an accessor nobody has pointed at the
  contents yet. Enumerate them deliberately rather than waiting for a
  reproducer.
- **A table a `&self` sink reads must be refreshed after the script, not before
  it.** The tree builder asks the script tier questions from inside a live
  tokenizer, where an engine call would re-enter it, so the answers come from a
  table the driver refreshes at each pause. Refreshing at the *top* of the pause
  is one script too early: the definition the next stretch of tokenizing asks
  about is the one the script that is about to run has not made yet. See the
  parser/script interleaving plan's Findings.
- **A model no consumer exercises is not validated by the tests that do not
  exercise it.** The parser/script lane's part one queued `document.write`
  source until the calling script returned, and passed 22 runtime cases and a
  whole WPT directory doing it — because on both routes the DOM was never read
  back inside the writing script. The first honest consumer turned 21
  `document-write/0xx` files from `pass` to `fail` in one step. When a design
  has a "we apply it later" step, find the test that reads it *now* before
  believing the green.
- **A pass can be the absence of the thing being tested.** Sixteen
  `html/dom/render-blocking/*` files passed because their `document.write`
  helper implied `document.open`, which **wiped the document** their assertion
  looks in; an empty document satisfies `assert_false(!!getElementById(...))`.
  This is the `Node-baseURI` principle at document scale: when a directory goes
  *down*, look for something that used to be absent before looking for a bug.
- **A slower runner reads as a regression at the census timeout.** One
  `shadow-dom` file takes 84.5 s on the pre runner and 90.3 s on the post one,
  against a 90 s census timeout, and its 376 subtests are the whole of that
  directory's apparent loss. Time the file on both runners before attributing a
  status move; the same directory at `--timeout 240` was a gain.
- **The tree builder holds ids the arena is free to reclaim.** While a parser is
  building into the scripted arena, `innerHTML` from a script the parser is
  running must orphan a replaced subtree rather than free it — the open-element
  stack still points at it. The flag has the same shape `observing` already had,
  and the arena's own fence caught it on the first file that could have gone
  wrong silently.
- **A headed digest is not a receipt until it repeats, and a moved digest is not
  a verdict until a control renders the same page without the feature.** An
  Ortet page built for the iframes lane produced a different digest on every
  run; two captures differed by **one pixel** at a glyph edge in 9px text, in
  the parent, outside every frame. The same page with the frames replaced by
  plain boxes was equally unstable and `article.html` was byte-stable, so the
  cause was genet's glyph rasterization at very small sizes, not the new code.
  Take a digest three times before recording it, and keep receipt pages out of
  sub-10px type.
- **A composite that happens after the scene is outside the scene.** An external
  texture is composed by the host in its own pass, so no CSS clip, transform or
  stacking order reaches it and no software rasterizer sees it. Anything that must
  be clipped by its container, travel under an ancestor transform, or appear in a
  captured frame belongs *in* the paint list. See the iframes plan §3.
- **Two resource tables, two key-minting rules, and only one fails loudly.**
  Merging a child paint list into a parent's is a dedupe for content-hashed font
  keys and a re-keying for per-list ordinal image keys. Skip the re-keying and the
  frame draws the parent's image: a plausible wrong picture, never an error. Read
  how a key is minted before merging two lists that carry them.
- **A recorded index into a command stream is a position, and positions move.**
  Livery's host-leaf slots survived for months because nothing wrapped the list
  while a slot was outstanding; `translated` and `scaled_to` both insert at index
  0, so the moment a second slot kind existed the bug was one page-zoom away.
  Every insertion has to shift every outstanding slot.
- **A default object size is not an intrinsic size.** Giving a replaced element
  with no natural dimensions a 300x150 "intrinsic size" hands it a 2:1 natural
  ratio, and `width: 600px; height: auto` then renders 600x300. Axes that never
  speak to each other need their own branch *before* every ratio rule, not a value
  threaded through them.
- **A cross-instance boundary that marshals strings cannot carry object
  identity.** The Worker lane could live with it, because the specification's
  worker boundary is a message queue. A same-origin iframe cannot, because the
  specification's boundary there is a shared object graph:
  `iframe.contentWindow.document.getElementById(x)` must return the node the
  child's own script sees. When a surface's contract is identity rather than
  transport, a marshalled proxy is not a partial implementation of it — it is a
  different thing that scores well. See the iframes plan §4.
- **A cross-instance boundary cannot carry identity, but a cross-*realm* one
  is not a boundary at all.** The Worker lane's JSON wire and the iframes lane's
  refusal to fake `contentWindow` are the same fact from two sides: two engine
  instances are two agents. One engine instance with two realms is one agent, so
  a value obtained in one realm is an ordinary reference in the other — no
  marshalling API is needed, and none was written. Before designing a proxy,
  check whether the two sides can simply share a heap. See the realms plan §1.
- **Put the key where the party that cannot get it wrong already holds it.**
  Per-realm host state looked like a job for the host: rekey `HostState` by
  realm and teach ~123 native sinks to ask which realm they are in. But the
  *engine* already knows the realm — it is the execution context — so putting
  `HostData` in the realm's own slot left every sink unchanged and made the
  wrong answer unrepresentable. When a fan-out of call sites all need the same
  contextual fact, look for the layer that already has it.
- **An engine's realm switch may or may not nest, and that decides where
  installation happens.** Boa's `enter_realm` is a call-frame field swap and
  nests freely; Nova's `GcAgent::run_in_realm` asserts an empty
  execution-context stack and cannot. A per-realm surface installed lazily from
  inside a native sink would have worked on Boa and asserted on Nova. This is
  the cross-target lesson in a new place: a green build on one backend proves
  nothing about the other's execution model.
- **A null census is only readable with a lockfile control.** A purely additive
  trait change should move nothing, and the realms lane's nine directories moved
  nothing — but "zero" is only evidence when the `pre` and `post` runners
  resolved identical dependencies. Record the `Cargo.lock` digest of both
  builds; without it, a null result and two cancelling effects look the same.
- **Worktrees sharing a target directory share path-crate artifacts.** Cargo
  keys a path package by its workspace-relative path and trusts it by mtime, so
  a tree checked out before another tree's build can link that build's
  artifacts for crates whose version did not change. A compile error is the
  lucky outcome; a crate that still compiles links silently. Before comparing binaries built from several trees in
  one `CARGO_TARGET_DIR`, prove each one: every path package in the closure was
  compiled in that build or is byte-unchanged since the other trees. See the T3
  acceptance rerun's `build/reuse_check.py`.
- **Parallel work needs commit fences as well as file fences.** Pin one base,
  give each worker a disposable detached worktree and disjoint write paths,
  inspect staged paths before committing, and remove the worktree immediately
  after integration.

