# WebGL conformance census and gap map (2026-12-10)

**Latest full hardware comparison:** [2026-12-13 matched results](#matched-linux-hardware-2026-12-13).
The opening headline and failure buckets below are the historical disk run.

First full run of the Khronos WebGL conformance suite against Genet's WebGL.
A measurement, not a plan: the plan it feeds is
`netrender/netrender-notes/2026-05-06_webgl_over_wgpu_plan.md` (G1 to G6), and
the buckets below are the ones its G6 asks for.

## Headline

| Suite | Pages | Pages fully passing | Subtests passed (Bole) |
| --- | --- | --- | --- |
| WebGL 1 (`conformance/`) | 935 | 174 (18.6%) | 6,971 of 11,603 reported |
| WebGL 2 (`conformance2/`) | 1,180 | 4, all vacuous | 1,288 of 3,070 reported |
| dEQP (`deqp/`) | 824 | 0 | 824 of 1,584 reported |

The dEQP manifest is split by version: `data/gles2/shaders` (31 pages) applies
to WebGL 1.0.4 to 1.x, the other 793 to WebGL 2. The WebGL 1 denominator is
therefore 966 pages, of which 174 pass (18.0%). All 31 GLES2 pages stop on an
unbound method. A release denominator comes from the manifest's version rules,
not from the directory names (corrected 2026-12-10).

Subtest totals undercount the gap: a page that throws stops reporting, so its
remaining subtests never enter the denominator. Page counts are the honest
figure. The four WebGL 2 passes are pages that check something other than a
WebGL 2 context (`no-experimental-webgl2`, two preprocessor pages, a
drawing-buffer page).

Bole and Vano agree on 2,935 of 2,939 page verdicts. The four differences are
all `conformance/glsl` pages that fail on one engine and hang or crash on the
other.

## What was run

- Suite: the import under `tests/wpt/webgl/tests`, upstream commit
  `eeeb0204fc38` (`tests/wpt/webgl/tools/COMMIT`), every page reachable from
  `00_test_list.txt`: 2,939 pages.
- Genet `c1d4e56e68b`, release test build, `--features webgl-tests`. The tree
  also held another lane's uncommitted DOM edits under
  `script-runtime-api/dom`; none touch WebGL.
- Runner: `ports/genet-wpt/src/webgl_census.rs` (ignored test
  `webgl_conformance_census`), which drives a list of pages through
  `run_test_with_webgl` and writes one JSON line per page. The driver,
  summarizer and raw lines are in
  `Code/testing/genet/webgl-census-c1d4e56e68b/` on O-PC (`driver.py`,
  `summarize.py`, `gaps.py`, `boa-*.jsonl`, `nova-*.jsonl`).
- Host: O-PC, RTX 4060 laptop GPU, wgpu `LowPower` adapter,
  `Limits::downlevel_defaults()`, 10 s drive deadline per page.

Limits of this instrument:

- Disk mode, no server. Pages that fetch shader files by XHR, load images or
  video, or start workers cannot pass here (about 108 WebGL 1 pages: 40 fail on
  the load, 68 time out). They are harness gaps until rerun in server mode.
- The context under test is the harness bridge `WgpuWebGl` in
  `webgl_conformance.rs`, not the production handler in
  `genet-render-host/src/webgl/handler.rs`. Both sit behind the same
  `WebGlHandler` trait, so the binding ceiling is shared, but the bridge drops
  `viewport` and every primitive mode except `TRIANGLES`. The production
  handler was not measured.
- Nothing was compared against a reference browser run of the same import.
- A page records where it first stopped. A fix that moves a page to a later
  failure does not show up in these counts.
- The production handler keeps `DEPTH_TEST`, `BLEND` and `CULL_FACE` in a set
  that never reaches the draw, so `isEnabled` can pass over a rendering
  defect. State-query pages need a paired draw whose pixels depend on the
  state.

## The three layers and where each stops

| Layer | Where | WebGL 1 coverage |
| --- | --- | --- |
| JS surface | `script-runtime-api/webgl/bootstrap.js` | 53 of 137 methods, 54 of 297 constants, no extensions (`getSupportedExtensions()` is `[]`) |
| Host seam | `WebGlHandler` trait, 37 methods | float buffers, RGBA8 2D textures, `drawArrays`, `uniform4f`, `uniform1i`, `uniformMatrix4fv` |
| Backend | `webgl-wgpu` `WebGlContext` | wider than the seam: framebuffers, renderbuffers, `draw_elements`, `u16` index buffers, depth test and func, scissor, viewport, cube faces, `uniform1f/2f/3f`, `uniform2fv/3fv/4fv`, `uniform_matrix3fv` |

`getContext('webgl2')` returns null. There is no `WebGL2RenderingContext`
interface object. ESSL 3.00 parsing is partly present in `webgl-essl`.

## WebGL 1 pages by failure bucket (Bole, 935 pages)

| Pages | Bucket | Note |
| --- | --- | --- |
| 174 | pass | 121 of them in `conformance/glsl` |
| 190 | API: method not bound | `TypeError: not a callable function` on the first unbound call |
| 127 | API: missing object or attribute | 117 in `conformance/ogles`, where `gl.canvas.width` reads through an undefined `gl.canvas` |
| 120 | API: binding rejects valid arguments | `Invalid WebGL resource` (91), `Finite WebGL number required` (11), `vertexAttribPointer: only FLOAT` (10), `texImage2D` nine-argument RGBA8 form only (8) |
| 101 | shader translation or validation | wrong compile or link verdict |
| 72 | other assertion | 38 in `conformance/more`; includes `getParameter` returning null for limits and the missing `getContextAttributes` |
| 68 | timeout or hang | mostly image, video and async loads; see instrument limits |
| 40 | harness | XHR shader loads, worker cancellation |
| 24 | rendering mismatch | wrong pixels |
| 15 | API validation | wrong or missing GL error |
| 4 | backend panic or crash | listed below |

By area, pages passing: glsl 121 of 314, extensions 16 of 52 (all
"unsupported extension behaves" pages), textures 10 of 163, typedarrays 6 of 7,
more 6 of 53, attribs 3 of 15, context 3 of 21, rendering 3 of 44, programs 2
of 12, buffers, canvas, limits and misc 1 each, and 0 in ogles (141),
uniforms (29), offscreencanvas (12), state (9), renderbuffers (7) and
reading (3).

## Gap map, ranked by pages blocked

Counts for unbound methods are non-passing WebGL 1 pages whose own source
calls the method (the shared `webgl-test-utils.js` excluded). A page usually
needs several, so the counts overlap.

1. **Bind what the backend already has.** `uniform1f` (327 pages) and the rest
   of the float uniform family, `drawElements` (76), the framebuffer and
   renderbuffer family (`bindFramebuffer` 108, `createFramebuffer` 106,
   `framebufferTexture2D` 98, `checkFramebufferStatus` 89, renderbuffers about
   78), `scissor` (36), `depthFunc`, cube map targets. `webgl-test-utils.js`
   itself calls `drawElements`, `uniform4fv`, `checkFramebufferStatus` and
   `texSubImage2D`, so its helpers fail on most pages until these exist.
   Work is in `bootstrap.js`, `commands.rs`, the `WebGlHandler` trait and both
   handler implementations; no backend work.
2. **Introspection.** `getActiveUniform` (159), `getActiveAttrib` (155),
   `getUniform` (34), `getVertexAttrib`, `getAttachedShaders`,
   `getShaderSource`, `getTexParameter`, `getBufferParameter`,
   `getContextAttributes`, and `getParameter` for the implementation limits.
   Needs reflection data out of `webgl-essl` linking.
3. **Depth and texture updates.** `depthRange` (151), `clearDepth` (123),
   `texSubImage2D` (138), `generateMipmap` (67), `bufferSubData` (25),
   `copyTexImage2D` and `copyTexSubImage2D` (24, 19). Backend and seam work.
4. **Stop throwing where the spec does not.** 120 pages. Null and deleted
   objects, null uniform locations, non-finite numbers and non-`FLOAT` attrib
   types must be accepted or turned into a GL error, never a `TypeError`.
   `texImage2D` needs its other formats, types and source overloads.
5. **Disk-mode shader loading.** 117 `ogles` pages stopped during image
   comparison. The served control below showed that shader fetches failed
   in disk mode, leaving the comparison image undefined. The earlier
   `gl.canvas` check had already succeeded.
6. **Remaining uniform and attrib setters.** Integer and array forms
   (`uniform2i` to `uniform4iv`, `uniform1fv`, `uniformMatrix2fv`, about 57
   pages each), `vertexAttrib1f` to `4fv`, `disableVertexAttribArray` (60),
   `detachShader` (59), `validateProgram` (53).
7. **Shader translator.** 101 pages with a wrong compile or link verdict, on
   top of the 190 glsl pages that fail for API reasons. `ivec`/`bvec`
   constructor and return forms, reserved words, uniform packing limits. Four
   "should-not-crash" pages (`long-expressions`, `temp-expressions`,
   `nested-functions`, `shader-uniform-packing-restrictions`) hang or crash
   one or both engines.
8. **Fixed-function state with no backend yet.** Blend (`blendFunc` 20 and
   five siblings), stencil (seven methods, about 12 pages each), `cullFace`,
   `frontFace`, `polygonOffset`, `depthMask`, `lineWidth`, `sampleCoverage`,
   `hint`, non-triangle primitive modes, compressed textures.
9. **Extensions.** None are exposed. The `conformance/extensions` passes are
   the "absent extension" paths.
10. **Backend robustness.** Three wgpu validation panics:
    `rendering/texture-switch-performance` (bind group with zero entries
    against a layout expecting more), `reading/read-pixels-test` (negative
    `x` cast to `u32` in the harness bridge), and
    `rendering/preservedrawingbuffer-leak` (4096 canvas against the
    downlevel 2048 limit; should be a lost or failed context, not a panic).
11. **Harness.** Server mode for the census so XHR, image, video and worker
    pages can be scored; about 108 WebGL 1 pages.
12. **WebGL 2 (plan G5).** Not started: no context, no interface. All 1,180
    `conformance2` pages and the 793 GLES3 dEQP pages are blocked on it. 925 of the
    `conformance2` pages are the generated texture-format matrix. The plan's
    own gate (W5) holds WebGL 2 until the WebGL 1 ladder above is further
    along; that ordering is Mark's to change.

## Production-host controls (2026-12-10)

The historical counts above were recorded with the disk bridge. The served
runner now uses the production `WebGlHost` and the Ortet device setup.
The pinned `conformance/rendering/gl-clear.html` passed on Bole and Vano
both on disk and served, including after the shared dispatch migration.
The served controls fetched the original shader by XHR and fetch, and
observed a 404 for the deliberately missing shader.

The old `ogles` comparison built no reference image when the shader loads
failed, then read the missing result's width. On the served production
baseline, `ogles/GL/abs/abs_001_to_006.html` loaded both shader pairs and
advanced to a WebGL resource validation failure on both engines. This
checks the serving diagnosis, not the page's rendering.

The same pinned clear page passed headed Chromium and Firefox on the
RTX 4060. The full Chromium run (Chrome 158.0.8127.108, ANGLE D3D11)
recorded 961 all-pass pages of 966 WebGL 1.0.4 cases and 2,802 of 2,857
WebGL 2.0.1 cases. Two WebGL 1 and 43 WebGL 2 pages stopped without a
completed result. An interrupted journal write was recovered by resuming
the same shard; all 3,823 manifest keys are present exactly once. These
are raw Chromium counts. Headed Firefox 162 on the same RTX 4060
(D3D11) completed 940 all-pass, 3 failed and 23 stopped WebGL 1.0.4
cases, and 2,606 all-pass, 49 failed and 202 stopped WebGL 2.0.1 cases.
Both sealed journals contain all 3,823 manifest keys once and in order.

| Profile | Both pass | Both fail (excluded) | Suspect | Unscored |
| --- | ---: | ---: | ---: | ---: |
| WebGL 1.0.4 | 937 | 0 | 6 | 23 |
| WebGL 2.0.1 | 2,594 | 8 | 44 | 211 |

A suspect has opposing completed verdicts, and a stopped or missing
result leaves the case unscored. The agreement and disagreement ledgers
retain the individual cases. The matched exact-pin Genet results are below.

The first matched Genet pair uses pre-dispatch `2d831ad2493` and
post-dispatch `9a7e86910fb`, with identical serving and reporting code.
Both release builds use Netrender 0.3.1 at `d1ef7b4c` and match all 924
external package name, version, source, and checksum entries. The
published stack can continue changing without altering these frozen
journals; later source revisions have separate runs.

Both pre-dispatch Genet journals are sealed at all 3,823 keys. Each
engine records 194 raw all-pass pages out of 966 in WebGL 1.0.4, and
13 out of 2,857 in WebGL 2.0.1. Within the joint reference passes, the
WebGL 1.0.4 baseline has 171 ordinary passes, one empty extension
catalog, 21 shorter but unresolved assertion counts, and 744 gaps.
The WebGL 2.0.1 baseline has 13 ordinary passes and 2,581 gaps.

Comparison keeps raw page outcomes separate from assertion coverage.
An explicit fixture report that an extension was absent is not an
ordinary full-coverage pass. The pinned extension enumerator can cover
an empty or shorter advertised catalog. Other shorter assertion counts
are reported as unresolved coverage differences, not inferred extension
skips. `compare --baseline-out <sealed-directory>` also identifies
regressions against joint browser passes and separates stop classes
such as invalid resources and noncallable methods. The old frozen runs
are read without rewriting their journals.

Both frozen after journals are sealed: Bole at 23:56:51 ET on December 10
and Vano at 03:29:20 ET on December 11. Each contains all 3,823 profile-page
keys once and in manifest order. From the joint reference column onward,
counts include only the cases that both reference browsers passed.

| Engine | Profile | Raw passes | Joint reference passes reached | Ordinary | Explicit extension absence | Empty catalog | Unresolved shorter |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Bole | WebGL 1.0.4 | 412/966 | 410/937 | 378 | 1 | 1 | 30 |
| Vano | WebGL 1.0.4 | 407/966 | 406/937 | 374 | 1 | 1 | 30 |
| Bole | WebGL 2.0.1 | 861/2,857 | 846/2,594 | 809 | 0 | 1 | 36 |
| Vano | WebGL 2.0.1 | 904/2,857 | 889/2,594 | 852 | 0 | 1 | 36 |

Against the matched baseline and the joint browser passes, Bole gained
224 WebGL 1 pages and 833 WebGL 2 pages; Vano gained 220 and 876.
Both engines have the same seven regressions, all in WebGL 1. Those seven
pass on both engines at `af71df0fd8c`: the five shader
pages finish two checks each, the WebGL 1 context prototype page finishes
six, and the texture-size page finishes 205 in each profile. These later
focused results do not change the frozen counts. The sealed per-case ledger
and provenance audit are `matched-after/reviewer-comparison.jsonl` and
`matched-after/reviewer-audit.json` in the evidence directory.

The frozen comparison records the main stop classes separately. The
noncallable counts include anonymous JS failures, not a count of missing
WebGL methods. The frozen journals contain zero literal `unbound method`
messages in this stop classification.

| Engine | Profile | Invalid WebGL resource | Noncallable value |
| --- | --- | ---: | ---: |
| Bole | WebGL 1.0.4 | 170 | 95 |
| Vano | WebGL 1.0.4 | 169 | 95 |
| Bole | WebGL 2.0.1 | 181 | 983 |
| Vano | WebGL 2.0.1 | 181 | 983 |

The frozen WebGL 2 texture subtree contains all 925 required cases. Bole
records 417 raw passes, including three shorter paths, and Vano records
459, also including three shorter paths. This is not the later ImageBitmap
or other focused retest: the frozen subtree includes 61 watchdog hangs on
Bole and 34 on Vano. Neither completes the D4 texture gate.

In the later `af71df0fd8c` run both engines complete 50 checks on the extension
enumerator, compared with Chromium's 246. This is still an extension-catalog
shortfall. The ANGLE instancing page takes its enabled path and records 112
checks on each debug engine before the harness deadline, without a Khronos
failure or finish. The earlier successful 168-check focused run remains
separate from this stopped result.

An optimized refresh at `f2366f6f068` reran all 124 shared OGLES pages
that had stopped with `Invalid WebGL resource` on frozen Bole. Each
engine/profile pair recorded 77 passes and 47 stops, with zero watchdogs.
All 188 remaining stops across that 496-case refresh coincide with the
first shader compile or link mismatch, not evidence of 188 incorrect
object checks. Explicit ESSL `in` support at `7956b59c676` then converts
11 of those stopped pages per engine/profile to 44 complete passes.
The independent resource control still distinguishes a WebIDL `TypeError`
for `null` from a GL error for a real foreign shader. The broader refresh
and the targeted fix have separate journals under
`Code/testing/genet/webgl-ogles-review-2026-12-11/`.

At `3652b4c25a5`, prototypes, array parameters and composite comparisons
finish nine further OGLES pages in both profiles on both engines (36 runs,
596 checks). A separate eight-page group finishes another 32 runs and
528 checks. All 68 runs had stopped on the earlier refresh. These targeted
results do not rescore the full manifest at the later commit.

The anonymous noncallable stops cannot all be assigned to missing GL
methods. In targeted runs of unchanged dEQP `conditionals.html` on the
frozen build, both engines stop before an assertion. A trace found that
contiguous parser-inserted scripts skipped evaluations before the fixture
called an undefined startup function. The parser queue fix in `a40d023ac20`
lets both engines finish the same page with 704 passes and 13 shader compile
failures. The Vano diagnostic used a longer outer deadline after the stock
debug run hit its watchdog. This verifies the startup cause and fix for
that page, not a passing dEQP verdict or a count of all affected pages.

## Later D4 texture sweep (2026-12-11)

The optimized production run at `6c867fb9839` retains the same pinned corpus,
device and full resolved dependency set. Both engines finish the unchanged
eight-check WebGL 2 context control. The texture sweep records all 924
selected cases, excluding the one named PBO crash case from both sides of
the comparison. The vendor manifest still contains all 925.

| Engine | Raw frozen to later / 924 | Joint-reference frozen to later / 758 | Authored integer sampling frozen to later / 104 |
| --- | ---: | ---: | ---: |
| Bole | 417 to 701 | 404 to 680 | 48 to 80 |
| Vano | 459 to 649 | 445 to 629 | 52 to 70 |

Both engines now pass all 68 canvas-subrectangle pages. Bole passes 68
ordinary Canvas pages and 67 WebGL Canvas pages; Vano passes 41 and 43.
SVG, video and ImageBitmap-from-video yield no passes on either engine.
The later raw pass totals include one extension-absence path and one
unresolved shorter count per engine. There is one joint-reference loss
on Bole and 27 on Vano. The shared loss is a 3D texture size assertion;
Vano's additional losses are Canvas-family panics or timeouts. The later
run records 48 Nova element-array panics across Canvas and WebGL Canvas
and a shared fragment-pipeline validation panic. These were not rerun.

The paired ledger and per-family audit are `d4-paired-cases.jsonl` and
`d4-paired-audit.json` under `Code/testing/genet/webgl-d4-latest-6c867fb9839/`.
This is a separate coverage measurement, not a revision of frozen W8 or
a passing D4 release gate.

## Focused mip and SVG follow-up (2026-12-11)

Separate optimized production-host checks on the RTX 4060 Laptop GPU
(Vulkan), with Netrender 0.3.1, Bole `bc65d59c`, Vano `e9d80a8a` and
wgpu 30.0.2. The server returned the unchanged pinned HTML for every
entry. These counts do not replace the frozen W8 or 924-case D4 results.
The journals, lists and score comparison are under
`Code/testing/genet/webgl-mip-2026-12-11/`.

| SVG source | Previous raw passes per engine | Bole | Vano | Checks per engine | Both references pass |
| --- | ---: | ---: | ---: | ---: | ---: |
| D4 generated 2D and 3D | 0/68 | 68/68 | 68/68 | 2,312 | 66/68 |
| Eight shared URLs at each profile | 0/16 | 16/16 | 16/16 | 928 | 16/16 |

The D4 comparison uses the later texture sweep and the shared URLs use
the matched dispatch run. All 84 entries on both engines match Chromium's
assertion counts, with one finish each, zero skips and zero failures.
The two RGB10_A2 cases disagree between Chromium and Firefox. All eight
authored integer SVG cases pass on each engine. The `svg` and `sharedsvg`
journals measure static images, not video or ImageBitmap-from-video.

The earlier `final` mip list recorded 23/23 raw passes on Bole and 22/23
on Vano. Eighteen passes on each reached at least Chromium's count; five
on Bole and four on Vano were shorter. Vano stopped in Nova's element-array
heap on the WebGL 2 run of the shared `texture-size` page. That result
remains a failure. WebGL 1 finished 205 checks on both engines (213 in
Chromium). The later `verified` list omits that WebGL 2 run on both sides
and adds the original uniform-buffers page to check block accounting.

On that second list both engines finished all 23 entries with 4,638
passing assertions each. Nineteen reached at least the Chromium count,
including all 25 checks for enabled `OES_fbo_render_mipmap` and 49 for
uniform buffers. The four shorter paths were `tex-mipmap-levels` (38 vs
40), WebGL 1 `texture-size` (205 vs 213), float (32 vs 119) and half-float
(74 vs 135). These are raw passes, not equivalent coverage. The mip page
previously had six failing assertions after the size-query fix; its
optional float branches still depend on extensions. The immutable
feedback page moved from 2,389 passes and 876 failures in the later D4
sweep to 3,265 passes on each engine.

## Vertex attributes and location lengths (2026-12-11)

A focused comparison against `ffb9bafeb14` on the same RTX 4060 Laptop GPU
(Vulkan) and dependency set as the mip follow-up. Both release builds ran
the unchanged served pages through the production host. The selection
covers 37 attribute entries across both profiles, six extension and
vertex-array entries, four program binding entries and four attribute
or uniform location-length entries. Counts are identical on Bole and Vano.

| Profile | Before | After | Passing checks before | Passing checks after |
| --- | ---: | ---: | ---: | ---: |
| WebGL 1 | 19/23 | 23/23 | 5,363 | 7,164 |
| WebGL 2 | 23/28 | 28/28 | 8,778 | 10,838 |

Each engine gained nine passes. The matrix assignment page had stopped
on an invalid resource after program creation failed. It now completes
1,760 checks in each profile. The matrix binding page passes all 156
checks per profile. The inactive-input aliasing page passes 545 checks,
and all four name-length pages finish. The 42 prior passes remain passes.
All 51 entries reach at least Chromium's count, with one Khronos finish,
zero skips and zero failures. Both references pass 50. The remaining
instanced-array bounds page passes 176 checks here and in Firefox;
Chromium passes 162 and fails 14.

Local evidence: `Code/testing/genet/webgl-attributes-2026-12-11/`.
The baseline journals are `before` plus `lengths`, compared with `final`.
The separate `controls` journal exercises real draws at 16 locations,
including the rejection of a short matrix column and reuse of a capture
buffer as vertex input. These are authored WPT controls, not additional
Khronos passes. This comparison leaves the frozen W8 and D4 counts intact.

An independent `feedback` regression check of the nine core transform
feedback pages recorded 459 passing assertions per engine. Eight pages
reached Chromium's counts. The ninth, `transform_feedback.html`, passed
118 checks versus Chromium's 124: it calls `finishTest()` before six
context-loss checks when `WEBGL_lose_context` is absent. That is a shorter
pass despite an empty absent-extension list in the raw callback record.
Firefox stopped after 123. The generated transform feedback suite is
outside this check.

## Context loss and restoration (2026-12-11)

W7 comparison against `30424fb1c68` on the RTX 4060 Laptop GPU (Vulkan),
with Netrender 0.3.1 and matching release worker helpers. The 26 cases
include the same nine core transform feedback pages as the vertex check.
The 12 loss cases are six shared URLs in both profiles: loss and restoration
on an HTML canvas, an OffscreenCanvas and a dedicated worker. The pinned
offscreen pages request WebGL 1 explicitly even on their second manifest
entry. The two profile counts are not two independent worker implementations.

Both engines recorded the same results on the full focused repeat
(`repeat`). A full pass here requires one clean finish, no reported
extension skip and at least Chromium's assertion count.

| Cases | Full passes before | Full passes after | Passing checks before | Passing checks after |
| --- | ---: | ---: | ---: | ---: |
| Loss and restoration | 0/12 | 12/12 | 34 | 517 |
| Core transform feedback | 8/9 | 9/9 | 459 | 465 |
| WebGL 2 sampler objects | 0/3 | 3/3 | 4 | 169 |
| Extension enumeration | 0/2 | 0/2 | 135 | 149 |
| Total per engine | 8/26 | 24/26 | 632 | 1,300 |

All 26 completed with zero failures on the repeat. The 12 loss and
restoration entries match both reference counts. The active transform
feedback page now reaches 124 checks, up from 118. Firefox stopped at 123.
Both `get-extension` entries still pass short because they iterate over
the advertised catalog. WebGL 1 reaches 113 checks versus Chromium's 246
and Firefox's 218. WebGL 2 reaches 36 versus 232 and 134 respectively.

The first run of these binaries (`final`) reached 1,300 passing checks on Bole.
Vano reached 1,286 but recorded five harness timeouts under concurrent
build load: the four worker entries and the main transform feedback page.
The latter reported all 124 passing checks but did not finish cleanly.
These five stops remain in the journal. The repeat used the same executable
and helper hashes, case order and deadlines with less build contention.

Local evidence: `Code/testing/genet/webgl-loss-2026-12-11/`. Baseline:
`baseline` plus `sampler-before`. The initial `before` probe lacked the
worker helper and is excluded. The worker frame-route and Rust binding
controls are separate from Khronos counts. This is a focused comparison,
not a new frozen W8 result or a generated transform feedback sweep.

## Draw-state review (2026-12-11)

The 31-entry served repeat used the production host on the RTX 4060
Laptop GPU (Vulkan), Netrender 0.3.1 and unchanged Khronos sources.
Each engine finished with 1,758 passing assertions, zero failed assertions
and zero skips. Full means a clean finish, no reported absent extension
and at least the Chromium count on that page.

| Cases | Full per engine | Short per engine | Passing checks per engine |
| --- | ---: | ---: | ---: |
| Core transform feedback | 9 | 0 | 465 |
| Sampler objects | 3 | 0 | 169 |
| Buffer updates, instancing, mip and copy controls | 15 | 0 | 565 |
| Extension enumeration | 0 | 2 | 149 |
| Texture size | 0 | 2 | 410 |

The first 31-entry run (`final`) hit the previously observed Vano
element-array heap panic on WebGL 2 `texture-size`. Bole finished all
31. The repeat after narrowing unaligned buffer reads to the preserved
edge bytes used the same list with backtraces enabled. Both engines
reached 205 of Chromium's 213 size checks in each profile. The earlier
panic remains a separate failure. Enumeration still reaches 113/246
and 36/232. This run does not rescore the full corpus or dEQP.

Native tests compare handles and pixels across uniform changes, texture
uploads, sampler changes and framebuffer writes. The gather control uses a
storage-only source, a 1 KiB binding limit and one workgroup per dimension.
The client-buffer control checks borrowed bytes, GPU invalidation and
failed store replacement. Both JS engines chain capture into another draw
before reading the output and check the GL allocation error. The failure
control exceeds the device limit without exhausting physical VRAM.

Two unrestricted native test runs hit a Windows access violation with
per-test device creation. Sharing the default device while keeping each
context separate gave four consecutive 121/121 passes at default
parallelism. Tests requesting specific features or limits still create
their own devices. All 80 binding and two device-recovery tests passed.
Local evidence: `Code/testing/genet/webgl-draw-state-2026-12-11/`.

## Draw-state follow-up (2026-12-12)

The production-host repeat adds both profiles of buffer binding, object
lifetime, null and live uniform locations, plus three WebGL 2 clear pages
to the previous 31 cases. All eleven added cases finished on both engines.
The discard/implicit-clear page passed 19 checks. The explicit-clear native
control separately checks the preserved pixel and invalid mask.

On the first run Bole finished 42/42 with 2,013 passing checks. Vano
finished 41/42 with 1,808 passing checks and a WebGL 1 `texture-size`
panic in Vano `e9d80a8`, `nova_vm/src/heap/element_array.rs:2943`.
The backtrace goes through object shape growth and key copying. This
is a failed page even though the test binary exited successfully.

On the same release binaries the repeat finished 42/42 on each engine.
Each recorded 2,013 passing checks, zero failed checks and zero skips.
37 cases reached at least the Chromium count. Five ran short. The repeat
does not resolve the intermittent Vano panic.

| Page | Genet checks on completion | Chromium |
| --- | ---: | ---: |
| WebGL 1 extension enumeration | 113 | 246 |
| WebGL 2 extension enumeration | 36 | 232 |
| Texture size (each profile) | 205 | 213 |
| WebGL 2 clearbuffer-sub-source | 19 | 27 |

The last page conditionally omits the `RGBA32F` branch when
`EXT_color_buffer_float` is absent. Count these short results separately
from pages that reach the Chromium count.

Native checks: four consecutive default-parallel runs of 127 WebGL tests,
11 production-host tests, 60 targeted ESSL tests, 80 binding tests and
two device-recovery tests passed. Controls include a real wgpu validation
error, a constrained shared store budget, recovery on deletion, alternate
uniform values in a pending draw batch, 512 lookups then relink, and
16 vertex plus 16 fragment samplers. The budget test does not exhaust
physical memory. Parallel testing caught a cross-instance device-ID
collision in the initial accounting implementation. The host now owns
the allocation domain. The query checkpoint test uses its own device
to isolate callbacks. A partial 3D clear now loads the mip before
writing one slice to preserve the other slices.

Local evidence: `Code/testing/genet/webgl-review2-2026-12-11/`.
The full served run uses the same 3,823-case manifest, 90-second page
deadline and 105-second watchdog as the frozen `9a7e86910fb` run, with
Netrender 0.3.1. Its journals and comparison are separate from these
focused counts. This check makes no dEQP or full-corpus pass claim.

## Adapter extensions 2026-12-12

Focused served comparison on the RTX 4060 Laptop GPU (Vulkan). The
production host gets capabilities from the same adapter on creation and
recovery. The separate release test binary uses `webgl-tests` without
image decoding. It runs both JS engines on the same byte-checked URLs,
apart from the full `9a669e222b0` census. Netrender stays at 0.3.1.

The pinned `get-extension` page checks each name seven times and adds
one final assertion. Counts below are checks, with names in parentheses.
The names need not be identical between implementations.

| Profile | Frozen Genet | Genet, both engines | Chromium | Firefox |
| --- | ---: | ---: | ---: | ---: |
| WebGL 1 | 113 (16) | 176 (25) | 246 (35) | 218 (31) |
| WebGL 2 | 36 (5) | 99 (14) | 232 (33) | 134 (19) |

Both profiles now exercise `EXT_depth_clamp` (31 checks),
`EXT_polygon_offset_clamp` (23), `WEBGL_polygon_mode` (39),
`EXT_texture_filter_anisotropic` (23, plus 29 on the WebGL 2 sampler
page), `WEBGL_debug_shaders` (32) and `EXT_texture_compression_bptc`
(93 and 99). The compressed texture utility assigns to the global
`name` in strict mode. Providing the missing writable Window attribute
lets Vano enter the test without changing Khronos code.

The other three names per profile are half-float color, float color and
float blending. The WebGL 2 `clearbuffer-sub-source` page now runs all 27
checks instead of 19. Float coverage is still short: for example,
`ext-color-buffer-float` runs 196 checks against 265 in each reference.
Count short results separately even when all executed checks pass.

| 32 profile/page pairs | At least Chromium count | Short | Extension absent | Failed |
| --- | ---: | ---: | ---: | ---: |
| Bole | 17 | 11 | 2 | 2 |
| Vano | 19 | 11 | 2 | 0 |

These are the batch results, not a stability claim. The two absent
paths are renderer identity under the default policy. Bole still fails
`s3tc-and-rgtc` with the same 116 and 232 failed checks as the frozen
build; Vano passes both. All 32 pairs pass in both reference browsers.

**Unstable:** Vano passed WebGL 1 `ext-color-buffer-half-float` in this
batch but panicked in two of three additional fresh-process runs of
that page alone. The other repeat completed 91 checks. Both backtraces
reach the Vano `e9d80a8` GC mark bitmap (`heap_bits.rs:101`) while
constructing a Float32Array via the iterator path. The cause remains
unresolved. Keep this out of stable coverage.

Native checks cover missing device features, enablement and reset,
all 16 BC format entries, activation after allocation, unclamped
clears, typed read offsets, copy channel restrictions, and invalidation
of debug objects across context loss. A negative control caught a
WebGL 2 read-format query bypassing the incomplete framebuffer check;
both profiles now use the same query, including integer read targets.

Local evidence: `Code/testing/genet/webgl-w7-2026-12-12/`, especially
`verified-score.log`, the two `*-verified.jsonl` journals and
`vano-repeat{1,2,3}.log`. The frozen release runner, worker, manifest
and lock hashes were checked separately and remained unchanged.

## Legacy draw buffers and explicit LOD 2026-12-12

Same adapter, served host and release configuration as the adapter run
above. The runner compared each response with the pinned page before
execution. Bole and Vano each passed all 16 profile/page pairs, 697
checks per engine. Twelve pairs matched both reference counts. The four
short passes are below. There were zero extension-absent paths or skips.

| Page | Genet, both engines | Chromium | Firefox |
| --- | ---: | ---: | ---: |
| WebGL 1 get-extension | 190 (27 names) | 246 (35) | 218 (31) |
| WebGL 2 get-extension | 99 (14 names) | 232 (33) | 134 (19) |
| WebGL 1 webgl-draw-buffers | 215 | 311 | 311 |
| WebGL 1 webgl-draw-buffers-broadcast-return | 14 | 22 | 22 |

Genet exposes four draw buffers on this device. The negotiated 32-byte
per-sample budget allows four RGBA8 targets at wgpu's eight-byte cost.
The two draw-buffer pages scale their work with the exposed limit.
The unsupported-framebuffer and maximum-buffer pages matched the
references (12 and 10). WebGL 1 float blending now runs 23 checks
instead of 15. Explicit texture LOD runs all 43. Both profiles now pass
the invariant-declaration and conflicting-write pages (two checks each).

An earlier batch hit the draw-buffer page's timeout after 200 checks
in both engines. The same binary in isolation finished 215 each. The
final batch above includes the invariant parser fix and ran with the
same deadline. Negative controls also cover disabled selectors, invalid
receivers, pre-activation shaders, out-of-range indices, mixed writes
and the distinction between enabling a context and a shader directive.

**Separate Bole failure:** the signed RGTC1 decoder from `s3tc-and-rgtc`
reproduces a bad expected value without WebGL. With a Uint8Array
containing `7f 80 88 16 8d 1a 3b d6` (hex), `new Int8Array(src)`
converts the second byte to 127 on Bole (`bc65d59`) and -128 on Vano
(`e9d80a8`). The first four expected red values are then 254,254,254,254
versus 254,0,182,108. This isolates a problem in the JS reference
calculation, not every failure on the page. Neither engine was changed.

Local evidence under `Code/testing/genet/webgl-w7-2026-12-12/`:
`outputs-cases.list`, `outputs-score.log`, `*-outputs.jsonl`,
`mrt-only.log` and `decoder-probe.{rs,log}`. The separate frozen
`9a669e222b0` binary, worker, manifest and lock retain their original
hashes. These focused results do not update the full census totals.

## Matched Linux hardware 2026-12-13

**Question:** did the newer implementation improve the same cases?
Yes. Both builds ran the same 3,823 profile/path pairs on each engine.
This compares the served **9a7e86910fb** baseline with **9a669e222b0**,
not the original disk survey, pre-dispatch build, or current main.
The same case stayed on the same adapter: T-PC (Renoir) ran even
manifest indices, S-PC (Raven) odd. Both used Vulkan. The original
Chromium and Firefox references are headed Windows runs of the same
import, not a claim of identical adapter capabilities.

| Engine and scope | Cases | Clean before | Clean after | Gained | Lost | Hangs before / after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Bole WebGL 1 | 966 | 373 | 805 | 439 | 7 | 1 / 1 |
| Bole WebGL 2 | 2,857 | 786 | 1,818 | 1,041 | 9 | 54 / 280 |
| Bole total | 3,823 | 1,159 | 2,623 | 1,480 | 16 | 55 / 281 |
| Vano WebGL 1 | 966 | 370 | 792 | 431 | 9 | 1 / 1 |
| Vano WebGL 2 | 2,857 | 794 | 1,697 | 913 | 10 | 46 / 445 |
| Vano total | 3,823 | 1,164 | 2,489 | 1,344 | 19 | 47 / 446 |

Clean means the pinned scorer's `all-pass` classification, applied to
**both** builds. Shorter assertion counts, short or empty catalogs and
reported absent branches are separate. These flags remove 148 apparent
candidate passes on Bole and 113 on Vano. An equal assertion count is
not proof that every branch executed.

Both browsers pass 3,531 cases. On that set Bole improved from 1,142
to 2,581 clean, Vano from 1,148 to 2,453. Both engines are clean on
2,448. Another 133 are clean on Bole only, five on Vano only and 945
on neither. The other references comprise 50 disagreements, eight joint
failures and 234 unscored cases. Do not charge these to the joint gap.

**Losses:** the pinned comparator reports 15 Bole and 18 Vano outright
regressions on joint passes. One additional case on each engine,
WebGL 2's run of `conformance/extensions/ext-disjoint-timer-query.html`,
now takes the absent path. All 16 Bole clean losses are among Vano's
19. Vano alone lost WebGL 1 `gl-uniform-arrays` and `readPixelsBadArgs`
and WebGL 2 `texture-active-bind-2`. Count each case once across owners.

**dEQP:** all 793 WebGL 2 cases stopped early in the baseline. Now
195 pass cleanly on Bole, 100 on Vano. Of the 278 Bole and 443 Vano
watchdog hangs, 268 hang on both. Another 116 return a page verdict on
Bole but hang on Vano. This is a change in how far execution gets, not
proof of a GPU deadlock. On this runner a hang means no journal growth
within the watchdog window. The 31 WebGL 1 dEQP cases are separate.

**Triage evidence.** Of 91 Vano panics, 84 report unreachable code,
six an index error and one a missing key. Both Bole panics report a
missing key. These messages are symptoms, not fault ownership.
On the 925-case D4 matrix, 708 Bole and 686 Vano results were clean.
All 68 Bole Canvas cases and the 43 non-panicking Vano Canvas cases
reported only “font missing” in their retained failure samples. The
other 25 Vano Canvas cases panicked. Each engine stopped on 68 video
and 68 ImageBitmap-from-video pages. These 136 are outside the joint
pass set but still matter to D4.

**Limits:** repeated S-PC host OOM kills left nine Vano Wasm cases
unscored. The supervisor was allowed to survive a runner kill, retaining
the first 1,902 results byte for byte. A temporary 2,794 MiB service
limit during recovery produced five passes and four recorded crashes.
Treat those crashes as resource-limited, not established engine faults.
The limit was lifted. Y-PC's llvmpipe comparison and the interrupted
Windows RTX run are separate. Later extension, host and runtime work
requires a fresh base replay; see [focused checks](#legacy-draw-buffers-and-explicit-lod-2026-12-12).

### Case routing

The [review queue](2026-12-10_webgl_conformance_plan.md#review-queue-2026-12-13)
uses first match below for any case not clean on both engines. The
letters are **intake owners**. Cross-check lists can overlap; intake
totals cannot. A is diagnostic only. “Other” is the open subset outside
the browser joint-pass set. Losses are a subset of joint, not additive.

| Letter | Selector, in order | Joint | Other | Losses |
| --- | --- | ---: | ---: | ---: |
| V | Vano panic except the exact missing-key message `no entry found for key` | 84 | 6 | 2 |
| D | `deqp/` in either profile | 621 | 51 | 0 |
| E | `conformance/glsl/`, `conformance/ogles/`, `conformance2/glsl3/` | 94 | 2 | 11 |
| M | Both context directories, `conformance2/wasm/`, rendering-stencil-large-viewport, multisample-corruption, uninitialized-test-2 | 26 | 1 | 4 |
| X | `/extensions/` | 77 | 3 | 1 |
| T | `/textures/`, `/canvas/`, `/offscreencanvas/` | 111 | 185 | 0 |
| J | Either engine stopped with invalid-webgl-resource, noncallable-value, harness-error or harness-timeout | 24 | 6 | 1 |
| G | Remaining API and rendering cases | 46 | 2 | 0 |
| Total | Distinct (profile, relative URL) | 1,083 | 256 | 19 |

Under `Code/testing/genet/webgl-linux-2026-12-12/`,
`linux-combined/` holds the sealed inputs, per-page journals, coverage
ledger, comparison, clean summary and losses. `review-20261213/` holds
the derived lists, case map and generator. The generator checks manifest
order, engine outcomes, partition membership and loss coverage. Preserve
the frozen selection for review even if a newer base has already fixed
some of its cases.

**Pre-dispatch audit notes (2026-12-13, W11 to W14):** the frozen `.list`
files remain intact as historical triage inputs, with four verified code-owner
adjustments in the [review queue](2026-12-10_webgl_conformance_plan.md#review-queue-2026-12-13):
(1) all 90 Vano panics in `V` carry `nova_vm` signatures (`element_array.rs`
`unreachable!()` x84 and `0x2000_0000` 29-bit tagged-index bounds x6), placing
`Code/crates/vano` in scope for `V`; (2) all 68 Bole `conformance2/textures/canvas/`
pages pass 366/366 non-text checks and fail only the 28 `'20pt Arial'`
`fillText` checks on Linux, widening `T` to `genet-fonts`, `genet-canvas2d`
and `support/patches/fontique`; (3) all 4 `M` losses trace to `budget.rs`'s
256 MiB `max_buffer_size` host cap and uncollected 50-context loops; and (4) 6
`X-joint.list` pages (including WebGL 2 `ext-disjoint-timer-query.html` at 3/3
checks) already match Chromium's absent-branch check count while
`1:readPixelsBadArgs.html` timed out on S-PC fetching external
`https://get.webgl.org/...` during S-PC's network outage, while 18 of 24
`J-joint.list` stops route to `E`, `G` or `D`.

## First review wave (2026-12-13)

The A, V and E lanes opened at `57c6158186c`. Their unmodified runners use
the same Genet lock (SHA-256
`7da381d7dccf65c00a6bac896b53b9ba63d487fec09b68174a7984791a34440d`).
These are focused replays, separate from the matched Linux census. Keep
`cases.csv` and all 28 original selection lists frozen.

- **A and J.** Before changes, both engines completed the 20-page short
  selection with 212 passing assertions each on the RTX 4060 Laptop GPU
  (Vulkan, 610.88), including all 11 cross-origin image cases. At
  `web-platform.test`, `loadCrossOriginImage` throws after a failed external
  request; only literal localhost selects its local path upfront. Use
  Khronos's `imgUrl` option on the alternate WPT origin for the four HTML
  files using `opengl_logo.jpg` and two using `thunderbird-logo-64x64.png`.
  With the W14 changes, the same 20 cases had identical terminal records.
  An independent selection including the extension catalogs gave identical
  pre/post records for 21 cases (493 checks) per engine. Headed Chromium
  passed all 69 image checks. Firefox passed 65; the four failures match
  the sealed `texImage2DHTML` and `texSubImage2DHTML` disagreement in both
  profiles. The cross-origin assertions themselves passed.
- **A and X.** The frozen journals have seven reference-matched absence
  cases per engine, six in X's joint list and WebGL 2
  `tex-storage-compressed-formats.html` (20/20). Report parity separately
  from exercised extensions. WebGL 1 timer query (3/73) remains a shortfall.
- **A and D.** The unmodified five-page sequence at 90 s drive / 105 s
  watchdog passed `conditionals` (1,505 checks each). Bole's
  `referencecontext` hit the drive deadline after 206,390 passing checks;
  Vano hit the watchdog. Both hit the watchdog on `draw/random` and
  `buffercopy`. Both panicked in Naga 30.0.2
  `back/spv/block.rs:641` on `uniformapi/random`. The failed lookup is
  for a uniform matrix's SPIR-V layout, not a Genet program handle.
  This identifies the crash site, not yet its cause. Record
  `uniformapi/value_initial` independently.
- **V.** In the 11-case served control set, both frozen losses passed
  unchanged on both engines (`gl-uniform-arrays` 115 and
  `texture-active-bind-2` 7 checks). Do not claim these as fixes. Vano
  panicked copying property keys at `element_array.rs:2962` on both
  `tex-image-with-format-and-type` profiles and at `:2952` on
  `multisample/fbo_4_samples`. Bole passed the two texture pages and
  stopped after 246 passing checks on the dEQP page. This run does not
  establish the cause of the six historical bounds panics.
  With Vano `9258c680`, the two texture cases pass 73/73 each and Vano
  reaches the same 246-check harness timeout as Bole on `fbo_4_samples`.
  Count two clean transitions and one recovered execution, not three
  passes. The other eight Vano controls retained their verdicts.
- **E.** On both engines the 30-page served replay reproduced all 11
  losses (16 failing assertions) and retained all 19 controls. In the OGLES
  groups, `attribute1_vert.vert` (integer), `attribute2_vert.vert` (array)
  and `struct6_frag.frag` (struct varying) all incorrectly compiled and
  linked with their paired default shaders. With the compiler fixes,
  Bole and Vano each passed 127/127 assertions, up from 111/127, across
  the same 30 cases. An additional 91 cases on each engine had identical
  outcomes and assertion counts before and after. These include 16
  harness stops on each engine and Vano's two watchdog hangs on
  `shader-with-reserved-words.html`. Those stops remain open. The
  independent 35-case replay on top of W14 went from 131/147 to 147/147
  on each engine, preserving the 24 passing control records exactly.

**Combined replay.** Genet `14a4640da15` with the published Vano
`9258c68064a26dcd142f703bca1350b6b8692d39` changes only the three Vano
source revisions in the resolved lock (SHA-256
`446083c6f115d0701da01ea1b6b091f154b58768d78d9db3e2499a7cd632ee1f`).
On the RTX the 21 A, 35 E and 11 V selections are disjoint. Each engine
returned 66 native page passes and one `fbo_4_samples` drive timeout;
both retained all A and E terminal records exactly. Native passes include
absent extensions, including the 3/73 timer-query shortfall. This is
neither a full rerun nor an update to the matched Linux totals.

Local evidence under `Code/testing/genet/`: `webgl-wave-A-20261213/{pre,w14}/`,
`webgl-wave-review-20261213/{A-pre,A-branch,A-main,E-main-pre,E-main}/`,
`webgl-wave-review-20261213/{V-main-pre,V-main,E-joined,A-joined}/`,
`webgl-wave-V-20261213/{pre-served,post-served}/` and `webgl-wave-E-20261213/`
(`pre-probe.txt`, `pre/`, `post-v2/`, `pre-remaining/`, `post-v2-remaining/`).

## Second review wave (2026-12-14)

Served Genet `95730592c30`, Vano `9258c680`, same resolved SHA-256 as the
first combined replay. Page deadline 90 seconds, external watchdog 105.
These selections overlap. Keep them out of the matched totals.

**M, RTX 4060 Laptop Vulkan 610.88.** Both engines reproduced the four
profile-page losses. The enabled device allows 8,192² and a 256 MiB
individual buffer. Seven 36 MiB contexts left 252 MiB charged. The old
aggregate limit refused the eighth. With W12, both profiles on both
engines passed context creation and destruction (51/51) and the stencil
viewport (8/8). The latter charged 536,871,008 bytes with the two quad
buffers, zero after loss. Replacing a presented 4×4 surface by 8×8
succeeded under an exact 512-byte cap. At 256 bytes the replacement
failed, lost the context and returned the charge to zero.

In the first 32-case non-Wasm replay per engine, 27 retained identical
terminal records. The fifth change was the WebGL 2 buffer sub-source case: 138 passes and
48 failures became 178/178, matching Chromium. Its `verifyBufferData`
reports each mismatched element but just one check per successful array.
Both multisample-corruption profiles and `uninitialized-test-2` still hit
the watchdog. Four reload/worker cases timed out in the harness.

Independent review added the ordinary buffer page. It caught a Vano
regression in both profiles: the native decoder rejected a shared view
after 47 checks. Recognizing shared views by intrinsic brand and copying
only the selected shared bytes into an ordinary view restored 74/74
checks and also fixed the four SharedArrayBuffer texture checks per
profile (8,086/4 to 8,090/0). Both engines passed all six client-window
controls. Keep the failed `M-joinedM` run separate from the correction.
In the final independent 17-page selection plus eight bounded Wasm
cases, 13 Bole and 15 Vano results became full passes. The other 12
and 10 records respectively were identical to baseline. Each engine
passed 22/25 and hit the same three watchdogs.

Each of the eight 2 GiB/4 GiB Wasm cases ran in a separate Windows job
limited to 5,632 MiB. Both engines allocated the fixture and failed while
copying a large source for a four-byte transfer. Selecting the requested
window before copying gave 26/26 checks per engine across buffer and
texture uploads. These are actual transfer checks, not passes through
the fixture's allocation-failure branch.

**V, T-PC, AMD Radeon Graphics (RADV Renoir), Vulkan, Mesa 26.2.8.**
The 90 historical Vano panics and five adjacent controls produced one
terminal each per engine. Only the 49 T-PC cases are hardware matched.
S-PC was unreachable. Its 41 cases ran on T-PC as cross-adapter checks.
The table excludes the five controls.

| Engine | Origin | Clean | Failed | Harness timeout | Watchdog | Panic |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Vano | T-PC | 21 | 13 | 4 | 10 | 1 |
| Vano | S-PC | 17 | 13 | 3 | 6 | 2 |
| Bole | T-PC | 26 | 15 | 3 | 5 | 0 |
| Bole | S-PC | 23 | 13 | 1 | 4 | 0 |

Both losses passed again (115 and 7 checks). Of Vano's 38 clean pages,
35 had joint reference passes. All 25 canvas overlaps now reported font
failures. Three GC panics reached `heap_bits.rs:101` during typed-array
iterator construction. In an independent ten-case replay,
`uniform-samplers-test` panicked again, `cube_linear_never` passed
2,713 checks and `cube_nearest_less_or_equal` hung. Retain the first
outcomes. The three half-float controls ran 91/177/177 checks against
Chromium's 104/204/204, so they remain shorter paths.

**A, RTX 4060 Laptop.** Ran the five frozen cases alone and in sequence
on both engines, with `uniformapi/value_initial` appended. Separate
diagnostic runs used the same deadlines. The clean shader control
reported 1,505 checks on both. These samples are from the last complete
progress records before the watchdog, not scored assertion totals:

| Isolated diagnostic | Engine | Checks observed | Process CPU seconds | Seconds inside dispatch |
| --- | --- | ---: | ---: | ---: |
| `draw/random` | Bole | 2,022,960 | 98.4 | 0.147 |
| `draw/random` | Vano | 852,284 | 125.1 | 0.063 |
| `buffercopy` | Bole | 56,616 | 97.5 | 0.721 |
| `buffercopy` | Vano | 34,833 | 115.7 | 0.382 |

All four were still reporting assertions in the final five samples,
outside a WebGL call at the last sample. CPU is summed across threads;
it can exceed wall time. This points to CPU-side test work, not a
sustained GPU wait. It does not measure pure interpreter time. The
independent Bole replay of `draw/random` also reached a drive deadline
after 2,178,282 checks. It did not pass.

- `referencecontext` varied with run conditions. The isolated diagnostic
  reached 206,390 checks on both, with just 50 dispatches per engine and
  under 0.1 ms cumulative dispatch time. Bole passed; Vano timed out in
  WPT. The earlier Vano run hit the outer watchdog.
- `uniformapi/random` and `uniformapi/value_initial` both reached the
  Naga 30.0.2 SPIR-V layout lookup at `block.rs:641` on both engines.
  The first Vano `value_initial` sequence instead stopped at 16,330/64
  with shader failures and a WPT timeout. Keep both failure paths.
- `multisample/fbo_4_samples` reached a WPT timeout after 246 checks on
  each engine. Both isolated Vano `shader-with-reserved-words` profiles
  completed with 745 passes and 16 failures, starting with `invariant`.

To inspect an individual case, add `--diagnose` to the served `run`
command with `--deadline 90 --watchdog 105`. Each invocation gets a fresh
`diagnostics/<id>/` below the output directory. Match the two NDJSON
streams by attempt, PID and profile-page, ignoring a torn last line. Each
stream is capped at 256 KiB per page. Neither is a heartbeat for scoring.
An explicit host allocation abort is `host-oom`; a generic kill does not
establish OOM. A WebGL `OUT_OF_MEMORY` remains a page-level result.

Comparing `ad37fa8b549` with the integrated diagnostics change, 11 of
12 scored sequence records were identical. Bole `buffercopy` went from
watchdog to drive deadline at 79,667 checks, still a stop. A separate
`--diagnose` replay reached that same deadline with 0.853 s in dispatch
and 99.14 process CPU seconds. The scored reader saw only the original
six results per engine. Both engines reproduced both Naga panics.

Local evidence under `Code/testing/genet/`: `webgl-wave-M-20261214/`,
`webgl-wave-A-20261214/`,
`webgl-wave-review-20261214/` and `webgl-V-20261214/` (including
`independent10/`). The frozen lists and journals are unchanged.

## Linux Canvas text (2026-12-14)

T-PC, RADV RENOIR Vulkan, served production host, 90 s drive and 105 s
watchdog. Paired against `6899c11e84a` with the same lock and suite.
Each row is **per engine**; Bole and Vano had identical page counts.

| Selection | Before | With W13 |
|---|---:|---:|
| WebGL 2 `T-font.list` | 0/68 | 68/68 |
| WebGL 1 adjacent Canvas | 1/8 | 8/8 |
| WebGL 2 adjacent Canvas | 1/8 | 8/8 |

Of 168 initial baseline attempts, 21 stopped during concurrent builds.
All 21 reached the font failure when replayed in isolation with the frozen
baseline; the table uses those completed repeats. The candidate completed
all 168 without retries. Across both engines, 53,564 passing and 4,448
failing checks became 58,012 passing checks. Every page reached Chromium's
assertion count, with zero absent-extension paths. This is a targeted
replay, not a new full hardware comparison.

Native `20pt Arial` went from zero ink to the same pixels as Liberation
Sans. An unknown family and a later installed family still select the
installed face. Explicit emoji, author-supplied faces and disabled system
fonts kept their controls. The separate Canvas 2D text selection stayed
at 12/22: eight checks need FontFace or document.fonts and two concern
variation-selector widths. Local evidence: `Code/testing/genet/fleet-fonts-1214/`.

## O-PC dEQP replays (2026-12-14)

Windows, RTX Vulkan, release runner, served production host. Same lock as
`bc3d86871e7`, same 90 s deadline and 105 s watchdog. These local replays
do not replace any fleet results. On the pre-change build, Bole panicked
in Naga 30.0.2 at `back/spv/block.rs:641` on both uniform pages. Vano
panicked on `random` and hit the harness timeout on `value_initial`.

| WebGL 2, uniformapi | Bole after, pass/fail | Vano after, pass/fail |
|---|---:|---:|
| random, ran | 9,713/51 | 9,713/51 |
| value_initial, harness timeout | 20,214/96 | 16,330/64 |

Neither is a page pass. The first reported compile failures include sampler
arrays and sampler-valued struct fields. A standalone nested-struct shader
reproduced the panic before the fix. Its SPIR-V write, reflected offsets
and a separate nonzero Vulkan draw now pass.

The separate unscored runs sample the first check and every 1,024th
thereafter. A sample identifies reached code, not the time spent in a
particular function. For example, “Pixel is in the edge” is the assertion
*label*, not evidence that the assertion failed.

| Page | Engine | Wall s | Process CPU s | GL dispatch ms (readback ms) | Checks reached |
|---|---|---:|---:|---:|---:|
| draw/random | Bole | 105.1 | 103.1 | 141 (34) | 1,592,685 |
| draw/random | Vano | 105.1 | 123.2 | 68 (18) | 567,798 |
| buffercopy | Bole | 105.1 | 103.3 | 660 (394) | 43,362 |
| buffercopy | Vano | 105.1 | 117.2 | 322 (192) | 20,939 |
| referencecontext | Bole | 49.5 | 47.4 | 0.10 (0) | 206,390 |
| referencecontext | Vano | 105.1 | 121.7 | 0.12 (0) | 199,550 |

Only Bole's reference context completed (all checks passed). Process CPU
sums threads. Builds ran concurrently; absolute throughput varies. All six
last samples had no GL operation in flight. Even the longest observed
command took under 6.5 ms. Readback is part of dispatch, not additional.

- `draw/random` advances through numbered cases. The repeated checks are
  edge guards in `modules/shared/glsDrawTests.js`'s pixel-neighborhood
  comparisons, not a single draw waiting for completion.
- `buffercopy` advances through binding pairs. Its recurring 16-bit index
  check is in `modules/shared/glsBufferTestUtil.js:computeIndices`, which
  generates the verification grid in JS.
- `framework/opengl/simplereference/referencecontext` reaches DrawElements
  on both engines. The sample is in the software rasterizer's
  `framework/referencerenderer/rrRenderer.js:getCoverageBit`. An earlier
  counter-only Vano run reached 206,388 checks by the same watchdog.
  This is a throughput difference on these runs. The traces do not assign
  every other dEQP timeout to the same cause.

## Aggregate uniform replay (2026-12-14)

O-PC, RTX 4060 Vulkan, served release runner. The earlier runner
(Netrender `47aacf5`) reproduced 9,713/51 on both engines. The candidate
uses `b453e591c6b`'s resolution (`3dc3961`), not an identical lock.
A separate, unscored capture found 43 failed
program checks (61 stage errors) and eight missing JS matrix enum checks.
All 99 captured pairs compile and link in the compiler probe. Only runs of
the untouched pages below count. Counts are Khronos passes/failures;
a WPT wrapper timeout is a stop even when every reported check passed.

| Page | Bole | Vano |
|---|---|---|
| random | 12,618/0, finished | 12,618/0, finished |
| value_initial | 20,978/0, timeout | 16,834/0, timeout |

The table uses the final replay without a competing build. Each random run
called finish once. During compilation an earlier Vano run stopped after
all 12,618 checks but before finish. Both value_initial runs still hit the
wrapper deadline. Timed-out counts are progress, not comparable coverage
denominators. The frozen fleet census is unchanged.
Local controls and logs: `Code/testing/genet/shaders-focus-1214/`.

## Radeon replay (2026-12-14)

T-PC, RADV Renoir Vulkan, served release build at `ee46e27a04a` with
the same resolution as the RTX replay. At 90/105 seconds Bole finished
`uniformapi/random` with 12,618/0. Vano reached the same count but
never called finish before the wrapper timeout. Both `value_initial`
runs timed out with zero Khronos failures: 20,978 Bole checks and
16,834 Vano checks. The separate instrumented Vano random run finished;
that does not replace the scored stop.

The `draw/random` diagnostics spent 198 ms (Bole) and 39 ms (Vano)
in GL dispatch over 97 and 105 seconds of wall time. Neither finished.
Both `buffercopy` watchdogs fired after 105 s with under 700 ms in
dispatch. The cgroup recorded no OOM kills. This points outside GL
dispatch, but does not by itself identify the expensive call sites.
Local journals: `Code/testing/genet/fleet-queue-1214/t/replay/`.

## ESSL invariance and reserved words (2026-12-14)

O-PC, RTX 4060 Laptop Vulkan, release production host, same worker,
manifest and resolution as the local control. The selection is all 12
profile-page cases containing `invarian` or `shader-with-reserved-words`.
At 90/105 seconds, Bole moved from 4 passes and 8 failures to 10 passes
and 2 failures. Vano moved from 4 passes, 6 failures and 2 watchdog stops
to the same 10 passes and 2 failures. This is a targeted replay; the
frozen census and its stops stand.

Khronos checks (pass/fail), per profile where shared:

| Page | Previous | Candidate on both engines |
| --- | ---: | ---: |
| shader-with-reserved-words | 745/16 Bole; Vano stopped | 761/0 |
| invariant-does-not-leak-across-shaders | 1/3 | 3/0 |
| shaders-with-invariance | 7/21 | 16/3 |
| invalid-invariant (WebGL 2) | 3/2 | 3/0 |
| valid-invariant (WebGL 2) | 2/4 | 4/0 |

The global-invariance and fragment-output controls held at 3/0 and
2/0 respectively. Failures can generate multiple diagnostics per shader;
the two remaining profile-page failures are the same three programs
using `gl_PointCoord` in each profile. A compiler-only replay identified
unsupported lowering, not a link mismatch. Keep point expansion with G.
All 640 compiler tests passed. Local journals and compiler checks:
`Code/testing/genet/opc-review-1214/{before,links-before,served,essl}`.

## Point rasterization (2026-12-14)

O-PC, RTX 4060 Laptop Vulkan, Bole and Vano, production WebGlHost.
The release control at `7722eb615b1` and candidate held the resolution,
worker, served fixtures and 90/105 second limits. The selection covers
invariance, point coordinates, size, wide clipping, fragment coordinates,
front facing and array bounds. It excludes the reserved-word pair.

| Per engine | Control | Candidate |
| --- | ---: | ---: |
| WebGL 1 completed passes | 6/11 | 11/11 |
| WebGL 2 completed passes | 8/13 | 13/13 |
| Harness stops | 8 | 0 |
| Khronos passing checks including partial pages | 337 | 529 |

Eight cases stopped when the size range query returned null. Each profile
now completes `gl-pointcoord` (72 checks), `point-size` (20), the fragment
shader point sprite case (2) and wide clipping (10). The two previously
completed `shaders-with-invariance` failures moved from 16/3 to 19/0.
All candidate pages called finish once. These are targeted results, not
a revision of the frozen census. Journals: `Code/testing/genet/opc-points-1214/`.

## Framebuffer and sampler replay (2026-12-15)

O-PC, served production host, same worker, resolution, fixtures and
90/105 second limits as the targeted control at `842faad4c3b`. These
results do not revise the frozen census. Both engines completed all
four WebGL 2 targets twice, each with one finish and zero failures,
skips or absent-extension paths.

| Page | Before (per engine) | Passing checks per replay |
| --- | --- | ---: |
| methods-2 | 2 passed, 2 failed | 3 |
| framebuffer-texture-layer | 19 passed, 1 failed | 20 |
| invalidate-framebuffer | stopped after 2 passes | 41 |
| incompatible-texture-type-for-sampler | stopped after 56 passes | 5,468 |

The methods page no longer reports missing functions. The sampler
total is 231 texture setups (59 formats across four targets except
five depth formats on 3D), 15 program links, 5,220 draws across six
texture/sampler state combinations and two harness checks. Restoring
invalidation alone exposed an RGB clear returning transparent black.
The negative control failed on both engines before the attachment fix.
The binding regression also checks destination-alpha blending and
resampling after draw, which a readback-only conversion cannot fix.

| All 13 selected profile/page pairs | Control | Candidate | Repeat |
| --- | ---: | ---: | ---: |
| Bole | 8 | 13 | 12 |
| Vano | 9 | 11 | 12 |

All seven other non-mask controls passed throughout. Keep both
`color-mask-preserved-during-implicit-clears` profiles separate: Vano
timed out at 77 and 78 passes on the first run. On repeat Bole WebGL 1
and Vano WebGL 2 reached 81 but timed out without a successful finish.
The control also had a Bole WebGL 1 timeout; a separate pre-change
Vano WebGL 1 replay timed out at 51. Do not merge the best attempts.
Local journals: `Code/testing/genet/fleet-review-1215/{opc,color-control}`
and `Code/testing/genet/opc-conformance-1215/{served,repeat}`.

## Manifest and runner

The release manifest selects 966 WebGL 1.0.4 cases and 2,857 WebGL 2.0.1
cases. There are 884 shared URLs, for 2,939 unique URLs and 3,823
profile-page cases. Do not compare the WebGL-2-only URL count of 1,973
with a WebGL 2.0.1 run of the full applicable manifest.

Tools: `ports/genet-wpt/upstream/webgl_census.py` (manifest, Genet runs and
comparison) and `ports/genet-wpt/upstream/webgl_reference.mjs` (headed
references). Local results and controls:
`Code/testing/genet/webgl-production-2026-12-10/`.

## Replaying the historical disk run

These commands apply to the original census checkout, not the served runner.

```text
cargo test --release -p genet-wpt --features webgl-tests --no-run
python driver.py <test binary> boa|nova <shard> <shards>
python summarize.py boa nova
```

Three shards per engine took about an hour per engine on O-PC. The driver
resumes from its output and records a page that kills or stalls the process
as `crash` or `hang`.
