# Observers and timing: High Resolution Time, Performance Timeline, the MutationObserver residue and IntersectionObserver

**Status (2026-12-23).** The clock, Performance Timeline, geometry and
IntersectionObserver phases (H, T, G and I) merged into main (`3a8c5794e2b`).
Timers run on the page's own clock; the contract is the last entry under
[Progress](#progress).
The empty-inline line-box repair (`ba7e5287153`, merged in `e34455287fe`)
recovered the 15 F5 rows. The October repair comparison recorded 581/1933
CSSOM View subtests and 213/309 IntersectionObserver subtests on each engine.
Since 2026-12-25 one computation says what a page or a box can scroll to (F6).

[Phase M](#mutationobserver-archival-carry-2026-11-16) still needs current
both-engine checks for parser-driven mutation records, CDATA `textContent`
and cross-realm callback exceptions. The historical ResizeObserver case
also awaits [verification](#census-ownership-carry-2026-11-03).

Ledger rows 4, 5 and 6 of the [standards-to-features ledger](2026-09-07_standards_to_features_ledger.md): Intersection Observer unlocks dwell and attention receipts for the trail pane; High Resolution Time and the Performance Timeline unlock an honest `dwell_ms` and page-load receipts; Mutation Observer unlocks re-extraction on SPA navigation. Mark, 2026-10-20, asked whether the four are briefed as one small lane: "Yes, one bundled lane (Recommended)".

Evidence lives under `Code/testing/genet/observers-timing/`. Baseline counts are from the 2026-09-29 Vano census (`Code/testing/genet/wpt-ledger/2026-09-29_vano_platform_census/disk-fixed/`): disk mode, dev build, four workers. They are a starting picture, not this lane's before map. The before map is a frozen runner built from `16b971188f3` on this box.

## Rulings (Mark's words, unnumbered)

Round 1, 2026-10-20:

| Question | Answer |
|---|---|
| How far the lane goes for IntersectionObserver's geometry | "Build the seam here (Recommended)": one host geometry seam backed by Livery (`getBoundingClientRect`/`getClientRects`, `client*`, `scrollTop`/`scrollLeft` get and set, element `scrollTo`/`scrollBy`, `scrollingElement`). IO computes from the same seam. `css/cssom-view` is measured before and after. |
| Order | "Clock first, IO last (Recommended)": hr-time, then performance-timeline, then the MO residue, then IO. |
| Coarsening | "Spec values, host-configurable (Recommended)": 100 µs, or 5 µs when `crossOriginIsolated`, with no jitter; a host profile may set a coarser resolution. |
| IO timing | "Spec timing (Recommended)": compute after rAF and relayout in each rendering turn, deliver as a queued task, and skip hidden documents. |

Round 2, 2026-10-20:

| Question | Answer |
|---|---|
| Clock owner | "One host clock per process (Recommended)": one shared clock with one epoch anchor, held by the host and handed to every runtime, worker and frame. Each realm's `timeOrigin` is a coarsened reading at navigation start or worker start. |
| Harness `Date` | "Date follows the clock, both engines (Recommended)": the virtual clock is epoch-anchored and drives `Date`. Boa uses its `Clock`. Vano gets an additive `HostHooks` clock hook on its own branch, shown to Mark before anything is pinned. |
| Sleep | "Excludes sleep (Recommended)": the host clock pauses during system suspend on every platform. |

Round 3, 2026-10-20. This was raised because the virtual clock moves only when a timer fires, so a spin on `performance.now()` or `Date.now()` never ends:

| Question | Answer |
|---|---|
| The harness clock | "Real time plus skipped waits (Recommended)": harness time is the shared host clock plus the total of the waits it skipped. Timers still fire in delay order without sleeping, and each fire adds the skip needed to reach its due time. |
| Vano base for the `Date` hook | "Branch from Genet's pin fd9db00 (Recommended)": the repin moves Genet by exactly the hook commit; the branch reaches Vano main separately. |

Empty-inline line boxes (F5 follow-up), 2026-10-21, branch `empty-inline-boxes`:

| Question | Answer |
|---|---|
| How an empty inline gets its line box | "Post-break marker (Recommended)": after line breaking, an inline that ended with no fragment gets a zero-width fragment at its text offset's position on its line, with its own font's content-area height; no Parley atom, so line breaking, line heights and paint cannot move; the explicit-line-height atom, where it exists, is recorded instead of dropped. |
| Whitespace-only inlines | "Same as empty (Recommended)": a whitespace-only span whose spaces collapse away is an empty inline; a preserved-space run is unchanged. |

## Assessment (2026-10-20)

### Where each piece's prerequisites live

- **Timers and the timeline.** `components/script-runtime-api/timing.rs` installs `performance` as a JS bootstrap over two natives: `__performanceClockMode` and `__performanceHostElapsed`. `ElapsedClock` is a per-`Runtime` `Instant`. `timeOrigin` is `Date.now()` sampled when the surface is installed. Nothing is coarsened. Observer delivery is a zero-delay `setTimeout`. The WPT harness selects `PerformanceClockProfile::Virtual` (`ports/genet-wpt/src/harness.rs`, three sites), so `performance.now()` follows the timer queue while `Date.now()` reads wall time.
- **`Date`.** Boa (bole `aef1134`) owns `Rc<dyn Clock>` on its `Context` (`core/engine/src/context/time.rs`), which a host can supply. Vano (`fd9db00`) calls `SystemTime::now()` in `builtins/date/data.rs`; its `HostHooks` trait (`execution/agent.rs`) has no clock.
- **The rendering turn.** Both scripted hosts already run rAF and then relayout in one turn. In the harness this is `RenderSession::turn` (`ports/genet-wpt/src/harness.rs`). In product it is `LiveryScriptedDocument::pump` and `ScriptedDocument::pump` (`components/genet-scripted/document.rs`), and hidden documents skip rAF there. IntersectionObserver's "run the update intersection observations steps" belongs right after the relayout, in both.
- **Geometry.** Livery has what IO needs: `LiveryLayout::fragment_rect` and `content_rect` (`genet-livery/src/document.rs`), `rect_of` / `fragments_for_node` (`layout/query.rs`), and per-element scroll offsets (`document/scrolling.rs`, `element_scroll`). `engine-observables-api`'s `BoxModel` names the border box as `getBoundingClientRect`'s. **Script reaches none of it.** No `Element.getBoundingClientRect`, `getClientRects`, `clientWidth`/`clientHeight`, `scrollTop`/`scrollLeft` or element `scrollTo` exists. Only `window.scrollX`/`scrollY` and the `Range` rects reach script, through `SelectionHandler`, which `genet-scripted/livery.rs` implements over `frame.fragments` minus document scroll. That seam is the model for the geometry seam. `css/cssom-view` is not in the 2026-09-29 census scope.
- **MutationObserver.** Landed 2026-09-07 ([plan](archive_docs/2026-11-16/2026-09-07_mutation_observer_plan.md)). The global exists on both engines, so ledger row 6's "9 files fail on the missing global" is stale.

### Failing files by cause (census 2026-09-29, Vano)

**hr-time, 17 files, 13/26.**

| Cause | Files | In lane? |
|---|---|---|
| Virtual `performance` against wall `Date` | `basic.any` ×2 (one subtest each) | yes, H |
| No coarsening | `clamped-time-origin`, `timing-attack` | yes, H |
| Coarsening plus cross-origin isolation (https, headers) | `clamped-time-origin-isolated.https`, `cross-origin-isolated-timing-attack.https`, `raf-coarsened-time.https` (no results) | clock yes; needs server mode to measure |
| Shared clock between window and worker | `timeOrigin.html` (3), `window-worker-timeOrigin` (1) | clock yes; the tests also build workers from `URL.createObjectURL(new Blob(...))`, which does not exist (File API) |
| Child-frame and navigation origin | `test_cross_frame_start`, `navigation-start-post-before-unload` | partly; the origin must come from the navigating host |
| IDL shape | `idlharness.any` ×2 | yes, H/T |

**performance-timeline, 72 files, 70/115.**

| Cause | Files | In lane? |
|---|---|---|
| Resource Timing entries absent (another spec) | `case-sensitivity.any` ×2 (2 of 3 each), `droppedentriescount.any` ×2 (0/5 each), `po-resource`, probably `po-observe.html` | no; residual |
| Coarsening | `webtiming-resolution.any` ×2 (0/2 each) | yes, H |
| `supportedEntryTypes` is not `[SameObject]` | `supportedEntryTypes.any` ×2 (1/2 each) | yes, T |
| Entries are cloneable; they must throw `DataCloneError` | `not-clonable` | yes, T |
| IDL shape | `idlharness.any` ×2 | yes, T |
| `navigationId`, bfcache, not-restored reasons, element/long-task timing (tentative, other specs) | 21 files | no; residual |

**intersection-observer, 119 files, 0/118.** 104 files fail with no `IntersectionObserver` global. 14 report no results: 12 SVG targets, `zoom-scaled-target`, `grow-height-and-scrolled`, and `root-is-table-with-overflow-scroll`. One is skipped (a reftest). 19 files use iframes. Across the tests and their helper, `scrollTop` appears 134 times, `clientWidth`/`clientHeight` 86, `getBoundingClientRect` 23 and `scrollTo` 13.

**The MutationObserver residue.** All the core `MutationObserver-*` files pass. These still fail: `MutationObserver-document` 1/4 (parser-inserted records; residual 7 of the 2026-09-07 plan), `-cross-realm-callback-report-exception` 0/1, `-textContent` 3/4, `ParentNode-replaceChildren` 17/29, `Element-classlist` (errors), and `insertion-removing-steps-iframe` 1/4. Phase M attributes each from a verbose run before changing anything.

## Phases

### Phase H: one host clock (High Resolution Time)

Done when:
- one process-wide `SharedClock` (one epoch anchor taken at startup; a monotonic source that excludes suspend on Windows, Linux and macOS) is owned by the host and handed to every `Runtime`, worker and child realm;
- `timeOrigin` is the coarsened clock reading at navigation start (supplied by the navigating host) or at worker start, and `performance.now()` is the coarsened difference;
- coarsening defaults to 100 µs, or 5 µs when `crossOriginIsolated`, with no jitter, and a host profile can choose a coarser resolution;
- the harness's virtual clock is epoch-anchored, and `Date` reads the same clock on Boa (its `Clock`) and on Vano (a new additive `HostHooks` clock hook, on a Vano branch shown to Mark before any pin moves);
- regressions at the clock layer: monotonicity, coarsening at both resolutions, window and worker origins on one timeline, and `Date` agreeing with the virtual clock, on both engines;
- hr-time and performance-timeline are mapped before and after on both engines, with zero lost passes and every movement attributed.

### Phase T: the Performance Timeline residue

Done when `supportedEntryTypes` returns one frozen array per realm, entries refuse structured cloning with `DataCloneError`, `PerformanceEntry` and friends have IDL shape (`idlharness` gets past setup), and performance-timeline's map moves only by attributed gains.

### Phase M: the MutationObserver residue

Done when each of the six files is attributed from a verbose run on both engines, the causes that sit in the observer are fixed, the rest are named here with their owning spec, and `dom`'s map has zero lost passes.

### Phase G: the element geometry seam (CSSOM View subset)

Done when a `GeometryHandler` host seam (modelled on `SelectionHandler`) is installed by the harness `RenderSession` and by `LiveryScriptedDocument`, backed by Livery's fragment and scroll state. Through it, script gets `Element.getBoundingClientRect`/`getClientRects`, `clientTop`/`Left`/`Width`/`Height`, `HTMLElement.offsetParent`/`offsetTop`/`Left`/`Width`/`Height` (IO's test helper computes root bounds from them), `scrollTop`/`scrollLeft` (get and set), element `scrollTo`/`scrollBy`/`scrollWidth`/`scrollHeight`, `document.scrollingElement`, and `window.scrollTo`/`scrollBy` reaching Livery. Done also requires regressions at the seam on both engines, and `css/cssom-view` mapped before and after with zero lost passes.

### Phase I: IntersectionObserver

Done when `IntersectionObserver` and `IntersectionObserverEntry` exist per the IDL. The init must be validated: `rootMargin`/`scrollMargin` parsing and `threshold` range checks with their `TypeError`/`RangeError`. Intersections must be computed per spec over the containing-block chain with clips, the implicit root (the top-level viewport) and an explicit root, using thresholds, `isIntersecting` and the edge-inclusive rule. The update step must run after rAF and relayout in both rendering hosts and skip hidden documents, with delivery as a queued task and `entry.time` from the shared clock. Done also requires regressions at the computation layer (pure geometry, no script) and at the script layer on both engines, and intersection-observer mapped before and after with every movement attributed.

## Findings

- **F1 (2026-10-20).** Main's ignored `Cargo.lock`, copied into this worktree, passes `cargo metadata --locked --offline` at `16b971188f3`. The out-of-step state reported earlier on 2026-10-20 is no longer present.
- **F2 (2026-10-20).** The hr-time text, read at w3c.github.io/hr-time, says three things: the time origin of a Window is when navigation started, a worker's is when it runs, and time origins that can exchange messages share one monotonic clock. Coarsening is "100 microseconds, or a higher implementation-defined value" (5 µs when cross-origin isolated), so a coarser host profile conforms. The spec says nothing about system sleep. Only the WebIDL is here to read (`wpt/tests/interfaces/{hr-time,performance-timeline,intersection-observer}.idl` in paredros).
- **F3 (2026-10-20).** The scripted tier has no element geometry API (see Assessment). This is the largest prerequisite for IntersectionObserver, and it is ruled into this lane as phase G.

## Progress

- **2026-10-20.** Worktree and branch created from main `16b971188f3`. Assessment done from the census maps, the WPT sources and the code. Two rounds of rulings recorded above. No code changed yet.
- **2026-10-20, phase H code.** `SharedClock` (`script-runtime-api/timing.rs`) replaces the per-runtime `Instant` and the `PerformanceClockProfile`: one process clock from `QueryUnbiasedInterruptTimePrecise` (Windows) or `CLOCK_MONOTONIC`/`CLOCK_UPTIME_RAW` (Unix), anchored once to the epoch; coarsening at 100 µs (5 µs isolated) with a host-raisable floor; thread workers take the page's clock in `WorkerBoot`, process workers rebuild it from an anchor in `Hello` (protocol version 2). `ScriptEngine::set_date_source` points `Date` at it: Boa through its `Clock`, Vano through a new `HostHooks::system_time_millis` (Vano branch `genet-date-clock`, commit `b1f3d25d`, from the pin `fd9db00`, not pushed or pinned; the lane builds against it with a local `--config patch`). The harness's two drive loops use `SharedClock::skipping()` instead of a private `skipped_ms`. `crossOriginIsolated` is defined as `false`. Two new dependency edges in `Cargo.lock` (`libc`, `windows-sys 0.61.2`), no version moves.
- **2026-10-20, phase H accounting** (frozen before-runner `16b971188f3`, candidate `runners/after-h.freeze.txt`, `--release` without netfetch, disk mode, `--jobs 1`): hr-time subtests 5/19 -> 10/19 and performance-timeline 35/70 -> 38/73 on **both** engines, with **0 lost** and every gain attributed (`Code/testing/genet/observers-timing/accounting-after-h.json`; accountant `account_observers_timing.py`). Gains: coarsening 2+3, now() positive 2, Date and performance on one clock 1, shared-clock time origin 1, real time in the harness clock 2, spins ending on the harness clock 2. Still failing in hr-time: worker origins need `Blob`/`URL.createObjectURL` workers, `crossOriginIsolated` tests need server-mode headers, frame and unload origins need the navigating host's start (those are navigation work), and the idlharness setup fetches WebIDL.
- Passed: 28 `cheap_globals` tests and 4 `SharedClock` tests on both engines under the local Vano patch.
- **2026-10-20, phase T code.** `PerformanceObserver.supportedEntryTypes` is one frozen array per realm; `PerformanceEntry` is registered with a new `__sc_registerUncloneable` hook in the structured-clone walker, so cloning an entry throws `DataCloneError`. Two both-engine regressions added (32 `cheap_globals` tests pass). `not-clonable.html` still needs a `navigation` entry (`getEntriesByType('navigation')[0]`), which is Navigation Timing and stays a residual; `idlharness` needs the harness to fetch WebIDL, which disk mode cannot do. Accounting for T waits on the shared after-map run with M.
- **2026-10-20, phase M findings** (verbose runs of the frozen before-runner, Boa). `MutationObserver-document` 1/4: a both-engine regression (`parser_insertions_reach_a_document_observer`, in `tests/mutation_observer.rs`) shows an observer registered by a script during parsing **does** receive the parser's later insertions at the runtime layer, so the WPT failure is not the observer; it sits in how the harness runs the test's parse and delivery, and stays a residual with that cause named. `MutationObserver-textContent` 3/4: a CDATASection's same-value `textContent` read gives `""` where the test expects `"foo"`: a DOM-node-model defect (CDATA data), not the observer. `-cross-realm-callback-report-exception` 0/1: needs the callback's own realm to report the exception into the frame (cross-realm reporting). `ParentNode-replaceChildren` times out under the harness (not an observer cause).
- **F4 (2026-10-20, found starting phase G).** The scripted tier has no element scrolling at all, not only no script API for it. `LiveryState` (`genet-scripted/livery.rs`) holds one document scroll offset; the per-element offsets (`element_scroll`, `ancestor_scroll`, `nested_scroll`) exist only on the static-document `LiveryDocument` (`genet-livery/src/document/scrolling.rs`), and the retained scripted frame places fragments with no element scroll applied. So `scrollTop`, `scrollTo` and a root that scrolls cannot be served by a query seam alone. Of IntersectionObserver's 99 test files, 64 use no scrolling and 48 use neither scrolling, iframes nor SVG; 26 use `scrollTop` and 34 use some scroll call. This is a design fork, brought to Mark rather than chosen here (see the report).
- **2026-10-20, stopping point.** Phases H and T are implemented and committed; M is attributed (no observer defect found, three causes named); G and I are not started in code. Phase G's ruling ("Build the seam here") assumed a query seam; F4 says the seam needs element scroll state in the scripted layout first.
- **2026-10-20, dom accounting for phase H** (`dom`, 698 files, disk mode, `--jobs 1`, frozen before-runner against `runners/after-h`): **Boa** 46,991 -> 46,992 subtest passes, 0 lost, one gain (`abort-signal-any`, an `AbortSignal.timeout` case, on the real-time clock). **Vano** 45,826 -> 45,280 with 565 lost, **all in one file**, `dom/ranges/Range-mutations-deleteData.html` (564 subtests plus the file). That file takes about 87 s alone against the runner's 120 s file timeout; the after-run shared the machine with the crate gates and was killed. Run alone, **both** runners pass it 564/564 on Vano (86 s after, 89 s before). So the 565 are a load timeout of the external per-file limit, not a clock regression; the isolated re-measurement is the accounting of record, and the loss is not attributed to H. The `dom` after-map is from `after-h`, built before phase T (T touches only `performance` entries and the clone walker).
- **2026-10-20, crate gates** (`--offline`, local Vano patch, debug): script-runtime-api, script-engine-boa, script-engine-api, genet-scripted and genet-wpt, 1,393 passed and 12 failed. Ten are the failures that already fail on main's own sources (`atomic_refusal` ×2, `associated_subtree_boundary` ×2, forms implicit submission ×6, as the WebCrypto lane recorded). **Two are this lane's:** `test_driver_action_sequence_synthesizes_a_click` and `test_driver_get_computed_label_reads_the_projection` time out inside the full parallel run and pass alone (8.4 s and 8.9 s). Cause: Mark's ruling that harness time is real time plus skipped waits makes testharness's own timeouts depend on machine load, where the old virtual clock was immune. This is a fork for Mark (see the report); nothing is changed meanwhile.
- **2026-10-20, harness timer fix** (Mark: "1, 2, I'll take fixes here"). In `drive_virtual` timers go back to the virtual queue clock; the shared clock still reads real time plus every skipped wait, so `performance`, `Date` and spins behave as ruled but testharness's own timeouts no longer depend on load. The full `genet-wpt` bin suite under parallel load: **85 passed, 0 failed**, 2 ignored (the two load failures are gone). Final runner `runners/after-ht.freeze.txt` (phases H, T and this fix, clean tree), disk mode: hr-time 5/19 -> 10/19 and performance-timeline 35/70 -> **39/73** on both engines, **0 lost**, the four extra performance-timeline gains over the earlier run being `supportedEntryTypes` (T). `Range-mutations-deleteData` passes 564/564 alone on Vano with the final runner.
- **Hand-off.** Element scrolling, the geometry seam (G) and IntersectionObserver (I) go to a separate lane, proposed as a session card with a brief from this plan; M's residuals stay named above.
- **2026-10-21, phase G.** F4 was not a fork: `paint` and `hit_test_with_scroll` already take a per-node scroll map, so element scrolling reaches paint and hit testing as well as queries for one line each (`LiveryState::element_scroll`; `LiveFrame::shifts` for queries). Mark's "1, 2" read as paint plus hit test. New: `genet-livery` `scroll_geometry` (client box, scrollable overflow, `inline_boxes`), `ElementGeometry::border_bounds`, `FragmentEdges`; `GeometryHandler` in `script-runtime-api/dom/geometry.rs` with `LiveryGeometry` installed wherever the selection seam is (harness `RenderSession`, `LiveryScriptedDocument`, child realms). The handler brings layout up to the script's DOM on demand (`refresh_layout`, split out of `frame_host`), so a read after a mutation is current without a frame. Window scroll is immediate through the same seam. `DOMRect` is now `DOMRectReadOnly`/`DOMRect`. Regressions: `genet-scripted/tests/element_geometry.rs`, both engines.
- **2026-10-21, phase I.** `genet-livery/src/intersection.rs` computes over the containing-block chain with clips, rootMargin/scrollMargin, the edge-inclusive rule, `<body>` overflow propagation (7 pure tests, `tests/intersection_geometry.rs`). `script-runtime-api/intersection_observer.js` holds the surface, validation and queue; `Runtime::update_intersection_observations` runs after rAF in `RenderSession::turn` and both `pump`s (hidden documents skipped), entries delivered by a zero-delay task, `entry.time` from `performance.now()`. 19 script tests on both engines, including the hidden-pump test. A Vano defect found on the way: `Object.prototype.toString` on an embedder object is `todo!()` (`object_prototype.rs:197`); the seam no longer stringifies references.
- **2026-10-21, accounting** (before = branch runner `after-ht`, release, disk mode, `--jobs 1`; candidate `runners/after-gi2`, clean tree `f039978667b`; `accounting-after-gi2.json`). **intersection-observer** 0/117 -> 213/309 subtests, files all-pass 0 -> 60, **0 lost**, identical on Boa and Vano. **css/cssom-view** 331/1840 -> 569/1933, files 18 -> 42, identical on both engines, **15 lost** (F5). hr-time and performance-timeline unchanged from phase H/T, 0 lost. dom Boa 46,991 -> 49,327, 0 lost; the gains are `Range-mutations-dataChange` finishing inside its file timeout (load), plus a few scroll-event tests. dom Vano 45,826 -> 44,888 with 948 lost, **all in two Range-mutations files** (`deleteData` 565, `insertData` 383) that hit the 120 s per-file limit in the full run; run alone on the same runner both pass in full (564/564 and 382/382). Same cause as the phase H entry, so the isolated runs are the accounting of record and the loss is not attributed to G or I.
- **F5 (2026-10-21).** Three cssom-view files (`offsetTopLeft-empty-inline`, `-empty-inline-offset`, `-leading-space-inline`, 15 subtests) passed before only because `offsetTop` was `undefined === undefined`. Livery records no line box for an empty inline, so the span reads at its container origin. **Ruled by Mark, 2026-10-21: record them as lost.** The 15 are vacuous passes turned honest fails; nothing in the seam is changed for them. Empty-inline line boxes in `text.rs` go to the coordinator to take up as their own piece of work.
- **2026-10-22, F5 follow-up: empty-inline line boxes** (branch `empty-inline-boxes`, worktree `Code/worktrees/genet-empty-inline`, from main `d00361b7c6f`; not merged; rulings above). Where they fell out: the box walker in `genet-livery/src/text.rs` gave an inline with no text and no atoms an atom only under an explicit `line-height` (`push_empty_line_box`), and `place()` records an atom's fragment only when it paints, so an unpositioned empty span never reached `inline_fragments` and every geometry read fell back to the container origin (offsetTop 16 against the reference's 34). Change: such an inline becomes a marker kept out of Parley (`empty_inline_atom`); after line breaking, each marker and each non-retaining explicit-line-height atom gets a `ShapedItem::Empty` at Parley's cluster position for its byte offset plus the line shift, on its own font's content area. Both placement paths record it into `inline_fragments` only: outside line bounds, `prepared_sources`, owners and `InlinePlacement`, and a line holding nothing but markers stays phantom (CSS 2.1 9.4.2). Paint's DOM collector places no markers, because there a span whose text is already prepared only looks empty. Two candidates were superseded on the way, one per guard: paint reshaping retained text (`retained_inline_format_is_not_shaped_again_for_paint`) and margins no longer collapsing through a span-only line (`css/CSS2/floats/new-fc-separates-from-float-4`). Regressions: `genet-livery/tests/empty_inline_boxes.rs`, 8 tests, the 7 geometry ones failing on main. Known residual, by the ruling: the box adds no line height of its own, though 10.8 says it should. **Accounting** (frozen before-runner `d00361b7c6f` against candidate, release, `--jobs 1`; `Code/testing/genet/empty-inline/results.md`): css/cssom-view 569/1933 -> 581/1933 subtests and 42 -> 45 files on **both** engines, the 15 F5 rows recovered honestly, **0 lost**; Nova's only other movement is two smooth-scroll files flipping between drive-deadline error and fail on both runners (load). intersection-observer 213/309, unchanged on both engines. Paint: all 16 reftest-guard subsets, 2731 files, **0 moved**; genet-livery 734 passed, 0 failed, 8 ignored.
- **Residuals (I).** Targets inside iframes (implicit root is the top-level viewport through the frame chain); SVG targets; `position: fixed` (Livery lays it out in scrolling space); transforms and zoom on clipping containers; v2 (`trackVisibility`, occlusion); `idlharness` (fetches WebIDL). Crate gates: script-runtime-api, genet-scripted, genet-livery lib and the paint/hit/geometry targets pass; the same 10 main-side failures as before (`atomic_refusal` x2, `associated_subtree_boundary` x2, forms implicit submission x6); `genet-livery/tests/host_ch_lengths.rs` does not compile (`&Default::default()` ambiguity), not touched by this lane.
- **2026-12-23, timers on the page's own clock.** Timers in a new page counted from zero until the host's first turn. A host that counts from its own start, as Ortet does, then moved them ahead by its whole running time: once it had been open for ten seconds, a ten-second timer set while a page loads fired on the next turn. Timers now live in `script-runtime-api/timers.js` and follow the HTML standard's steps, with extra arguments, source strings, and the 4 ms floor above nesting level 5. **Contract:** `Runtime::run_timers(budget, now_ms)` counts from the runtime's creation, and the later of `now_ms` and the shared clock counts. `pump(now_ms)` on a session or document may count from anywhere. Its first call ties the host's clock to the page's, also when the page is hidden or frozen, so a host that simulates time pumps once at its starting time. A frame callback's timestamp is the host's time for that turn, relative to the callback's own realm's time origin. The disk runner keeps the harness timer ruling above: `Runtime::hold_timers()` leaves the timers to the runner's queue clock in `drive_virtual`, and `resume_timers()` returns them to the shared clock for served pages. The runner's frames use the same queue clock. **Genet's own tasks are not timers.** Messages, frame loads, navigations, image loads and the like go through `__queueTask(callback, delay)` and `__cancelTask(id)`. `timers.js` offers both to the bootstraps, and they are deleted before a page runs. Through the page's `setTimeout`, those tasks fell under the 4 ms floor, so a chain of 30 `MessageChannel` hops took 373 ms instead of 51, and a page that replaced `setTimeout` could swallow its own navigations. Tests: `script-runtime-api/tests/timers.rs`, and `timers_ignore_how_long_the_host_has_run` with its live twin in `genet-scripted/document.rs`.
- **F6 (2026-12-25). What can be scrolled to has one definition.** There were three: `scroll_metrics` for boxes, one walk for pages without scripts and one for pages with them, and the last ignored clipping. `genet-livery/src/scroll_geometry/extent.rs` now serves all three (`scroll_metrics`, `page_extent`). It follows the containing blocks of Buckram's boxes, since the DOM can't say whose overflow a positioned box is:
  - A fixed box that belongs to the window never counts. A positioned box counts for its containing block and the scrollers around that, even when a box in between clips.
  - An axis passes its overflow on only while it is `visible`. A box with layout or paint containment passes nothing on, but only where containment applies, so not on inline boxes or table rows.
  - End padding counts after in-flow content only, in boxes that don't scroll too (`cssom-view/scrollWidthHeightWhenNotScrollable.xht`, `scrollWidthHeight-contain-layout.html`).
  - On lines the line boxes count with the end padding, the letters and inline boxes only by themselves, because letters may reach below their line (2026-12-26, `css-overflow/scrollable-overflow-padding.html`).
  - The end margins of the children count along an axis that scrolls. Along any other axis only negative ones do, by pulling the end in (`css-overflow/scrollable-overflow-with-flex-item-margin-inline-end.html`, `cssom-view/scrollWidthHeight-overflow-visible-negative-margins.html`). The margins are the specified ones, because Buckram's used margin of an over-constrained box also holds the leftover space.
  - An `input` never has more height to scroll to than its own, because its text sits in an editor that clips it (`css-overflow/scrollable-overflow-padding-input.html`).
  - `tests/scroll_sizes.rs` holds the sizes Chromium gives for each of these. For boxes that don't scroll it follows WPT instead: Chromium 160 leaves out their padding too and fails 24 of 128 subtests of `cssom-view/scrollWidthHeight-contain-layout.html` and 2 of 12 of `scrollWidthHeightWhenNotScrollable.xht`.

  *Not covered yet:* a grid's empty tracks, the margin of a last grandchild that collapses through its parent, content scrolled to the left or up (`rtl`, `vertical-rl`), and transforms. Buckram's `Fragment.overflow` could carry all of this once the block, flex and grid code records where its in-flow content ends.
- **F7 (2026-12-25). Scrolling is decided per axis.** WPT's `css-overflow/single-axis-*` and `parsing/overflow-computed.html` keep `clip` beside a scrolling axis, where Livery used to turn it into `hidden`. `Overflow::scrolls()` answers for one axis, `ScrollMetrics.axes` for a box, and an axis that clips has no scroll offset. A box that only clips makes no formatting context, so its floats hang out of it and margins collapse through it.
- **F8 (2026-12-25). Only the first `body` gives its overflow to the window, and only with a box** (`css-overflow/overflow-body-propagation-016.html`). Livery used to go on to the next `body` when the first had `display: none`.
- **Residuals (timers, 2026-12-23).** Uncaught exceptions reach `window.onerror` as a plain `Event`, because there is no `ErrorEvent`, and are reported in the timer's realm instead of the callback's. `document.hidden` is undefined. Workers have no `requestAnimationFrame`.

## MutationObserver archival carry (2026-11-16)

Phase M retains the remaining observer-test attribution. Recheck the document
case against the current [parser/script frontier](2026-11-03_parser_script_frontier_plan.md)
using both engines. The October harness attribution describes that earlier
source. Recheck the `textContent` CDATA case and cross-realm callback exception
reporting against current sources and maps. Route confirmed defects to the DOM
node model and [realms frontier](2026-11-03_realms_frontier_plan.md), respectively. The
checked-in Boa expectation map records failures from its recorded run.
Check observation within each tree using the target's ordinary ancestors.

## Census ownership carry (2026-11-03)

The completed census panic-repair record assigns the historical ResizeObserver
case to observers/timing. Reconcile its exact case and current behavior before
calling it an outstanding defect or closed feature. R1/R2 and the separate
Vano repin establish their recorded bounded source/results, not fresh
ResizeObserver, rendering-timeline, frame or whole-WPT acceptance here.
