# WebGL conformance plan (2026-12-10)

**Status (2026-12-13): in progress.** The D1 matched production census is
sealed. The [review queue](#review-queue-2026-12-13) applies the matched
hardware comparison to the open work. D2 through D6 remain open.

Carries Genet's WebGL from the first census
([2026-12-10_webgl_conformance_census.md](2026-12-10_webgl_conformance_census.md):
174 of 966 WebGL 1 pages, no WebGL 2 context) to the Khronos suites. It is the
Genet-side continuation of
`netrender/netrender-notes/2026-05-06_webgl_over_wgpu_plan.md` phases G1, G2,
G5 and G6. Netrender keeps G4 only: where a same-device canvas texture appears,
how it clips and blends, and which generation is presented. Genet owns what
`readPixels` returns.

## Rulings (Mark, 2026-12-10)

- **W1. One implementation, state in the backend.** `webgl-wgpu` takes raw
  GLenums and owns all GL state, validation and error generation. The host
  handler in `genet-render-host` keeps the context registry, content
  generation and presentation, nothing else. The harness bridge in
  `ports/genet-wpt/src/webgl_conformance.rs` is deleted and the census runs
  through `WebGlHost`.
- **W2. One command type across the seam.** The script-to-host seam is a
  plain-data command and one `dispatch(command) -> reply`, replacing the
  one-method-per-call `WebGlHandler` trait. Commands carry no graphics
  types, so they can cross to a worker or another process.
- **W3. One context, two profiles.** A single `WebGlContext` carries a profile
  (WebGL 1 or WebGL 2) that gates methods, enums, formats and ESSL version.
  The two JS interfaces share one base mixin implementation. As in WebIDL,
  it supplies own properties on each interface prototype rather than
  appearing as an extra public prototype in either chain.
- **W4. WebGL 2 may start whenever it does not conflict.** This replaces the
  hold in the netrender plan's W5 ("Do not start WebGL 2 ... until the W1-W4
  lane is green"). A conflict is two lanes editing the same files, or WebGL 2
  work landing on a seam W1 or W2 is about to replace.

- **W5. The seam types get their own crate.** The command, reply and profile
  types live in a dependency-free crate under `components/shared/`. Neither
  `webgl-wgpu` nor `script-runtime-api` depends on the other for them.
- **W6. Transform feedback is emulated on the GPU.** The vertex shader is
  lowered a second time as a compute shader that writes the captured
  varyings to the bound feedback buffers; the draw then runs through the
  normal pipeline. Capture order, buffer offsets, `SEPARATE_ATTRIBS` and
  `INTERLEAVED_ATTRIBS` layouts, primitive counting for
  `TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN`, and `RASTERIZER_DISCARD` are the
  backend's to implement. Capture writes to a packed GPU buffer, then
  scatters on the GPU to the bound ranges. This supports four separate
  outputs without requiring five simultaneous storage bindings. 39 pages test it.
- **W7. Extensions follow the adapter.** Every extension wgpu can back on the
  running adapter is exposed, decided per adapter from its features and
  limits. One table maps each extension name to the wgpu features, limits or
  downlevel flags it requires and the profile it applies to;
  `getSupportedExtensions` and `getExtension` read that table and nothing
  else. `WEBGL_debug_renderer_info` is exposed only under a host policy
  setting, off by default, because it is a fingerprinting surface. 82 pages
  test about 50 extensions.
- **W8. Two reference browsers.** The D1 baseline compares Genet against
  Chromium and Firefox on the same pinned import, served, headed, on the
  real GPU. A page the two browsers disagree on is flagged as a suspect
  test, and a page both fail is not counted as Genet's gap.
- **W9. Exact native integer sampling.** Keep native integer textures.
  Lower normalized-coordinate integer sampling to integer loads using the
  linked sampler's wrap and mip state, with explicit cube-face addressing.
  This applies to the 104 generated D4 integer sampling cases.
- **W10. Texture-backed framebuffer origin.** Texture upload, framebuffer
  storage and sampling keep GL row zero at physical row zero. Adapt FBO
  rasterization and transfers to that storage convention. The displayed
  drawing buffer remains top-first.

## What existed at the first census

| Piece | Where | State |
| --- | --- | --- |
| JS surface | `script-runtime-api/webgl/bootstrap.js` (557 lines) | 53 of 137 WebGL 1 methods, 54 of 297 constants, resource identity and context-loss bookkeeping, no extensions |
| Native sinks | `script-runtime-api/webgl/commands.rs` | one unit struct per call, arguments parsed per sink |
| Seam | `WebGlHandler` in `script-runtime-api/webgl/mod.rs` | 37 typed methods |
| Production handler | `genet-render-host/src/webgl/handler.rs` (`NativeWebGl`) | decodes GLenums, holds `clear_color`, `enabled_caps`, `pending_error` and five id maps; `DEPTH_TEST`, `BLEND`, `CULL_FACE` recorded and never applied; negative viewport origin wrongly rejected |
| Harness bridge | `genet-wpt/src/webgl_conformance.rs` (`WgpuWebGl`) | a drifted copy of the handler; `viewport` dropped |
| Backend | `webgl-wgpu` (`WebGlContext`) | typed API wider than the seam: framebuffers, renderbuffers, indexed draws, depth, scissor, viewport, cube faces, more uniform setters |
| Shader frontend | `webgl-essl` | ESSL 1.00 parse, check, validate, lower to WGSL; ESSL 3.00 parse partly present |
| Census | `genet-wpt/src/webgl_census.rs` plus the driver in `Code/testing/genet/` | disk mode, first stop per page only |

## Shape after W1 to W3

**Command crate.** A dependency-free crate under `components/shared/` (working
name `webgl-api`) holds the seam types, so `script-runtime-api` and
`webgl-wgpu` both see them without depending on each other (W5).

```text
enum Profile { WebGl1, WebGl2 }

struct ObjectId(u64)            // 0 is null; one namespace per context
enum ObjectKind { Buffer, Shader, Program, Texture, Framebuffer,
                  Renderbuffer, UniformLocation,
                  // WebGL 2
                  VertexArray, Sampler, Query, Sync, TransformFeedback }

enum Command {                  // one variant per GL entry point, raw GLenums as u32
    Enable { cap: u32 }, Viewport { x: i32, y: i32, w: i32, h: i32 },
    BufferData { target: u32, data: Bytes, usage: u32 },
    VertexAttribPointer { index: u32, size: i32, ty: u32, normalized: bool,
                          stride: i32, offset: i64 },
    TexImage2D { target: u32, level: i32, internal_format: u32, width: i32,
                 height: i32, border: i32, format: u32, ty: u32,
                 pixels: Option<Bytes>, unpack: PixelUnpack },
    GetParameter { pname: u32 }, GetActiveUniform { program: ObjectId, index: u32 },
    ReadPixels { .. }, GetError, ...
}

enum Reply { None, Bool(bool), Int(i64), Float(f64), Floats(Vec<f32>),
             Ints(Vec<i32>), Text(String), Object(ObjectId), Bytes(Vec<u8>),
             ActiveInfo { name: String, size: i32, ty: u32 },
             PrecisionFormat { range_min: i32, range_max: i32, precision: i32 },
             Null }
```

Invariants:

- Arguments arrive as the page passed them after WebIDL conversion: signed
  where GL is signed, unclamped. Range, enum and object checks happen in the
  backend and produce GL errors. The seam never throws for a value the spec
  answers with an error. The only JS `TypeError`s are WebIDL ones (wrong
  argument count, a non-WebGL object where an interface type is required).
- `ObjectId` is allocated by the backend. The JS side keeps the wrapper
  objects, their owning context and generation; deletion status, attachment
  and binding state live in the backend.
- Every `Command` is valid input for either profile. A WebGL 2 command on a
  WebGL 1 context is unreachable from JS (the method is absent) and answers
  `INVALID_OPERATION` if dispatched anyway. Enums and formats are gated by
  profile inside the backend.
- Context loss is backend state. A lost context answers every command with
  the spec's lost-context default and `getError` reports
  `CONTEXT_LOST_WEBGL` once.

**Backend.** `WebGlContext::dispatch(&mut self, Command) -> Reply` is the one
entry point. The typed methods that exist today become its private
implementation. State moves out of `NativeWebGl` into the context: clear
color, depth and stencil clear values, capability set, blend, depth, stencil,
cull, polygon offset, pixel store, per-unit texture bindings, framebuffer and
renderbuffer bindings, vertex attribute arrays and generic attribute values.
Each piece of state is read by the pipeline or pass that draws with it, so a
query and a draw cannot disagree.

**Format table.** One table keyed by (internal format, format, type) gives
wgpu format, bytes per pixel, upload conversion, filterability,
renderability, readback format and the profile that admits it. `texImage2D`,
`texSubImage2D`, `copyTex*`, renderbuffer storage, framebuffer completeness
and `readPixels` all read it. WebGL 1 uses the unsized rows; WebGL 2's sized
and integer formats extend the same table.

**Reflection.** Linking in `webgl-wgpu` already resolves attributes and
uniforms through `webgl-essl`. The linked program keeps the active attribute
and uniform lists (name, type enum, array size, location) for
`getActiveAttrib`, `getActiveUniform`, `getUniform`, `getAttribLocation` and
`getProgramParameter`.

**Host handler.** `NativeWebGl` shrinks to: forward `dispatch` to the locked
context, bump `content_generation` on commands that can change the drawing
buffer, keep the external texture key and registry entry, resize.

**Script side.** `bootstrap.js` builds a command and calls one native sink.
`commands.rs` becomes one sink that decodes a command from engine values.
`WebGL2RenderingContext.prototype` and `WebGLRenderingContext.prototype`
are both populated from the base method table; WebGL 2 adds its own.
`getContext('webgl2')` asks the factory for a `Profile::WebGl2` context.
`WebGlFactory` gains the profile and the context attributes as arguments.

**Census.** The runner takes its factory from `WebGlHost` on a device made
the way Ortet makes it. It gains a server mode over `wpt serve` so XHR,
image, video and worker pages are scored, and records per page the last
subtest reached, so a page that moves to a later failure is visible. Release
denominators come from `00_test_list.txt` version rules.

## Edge cases to hold

- Negative viewport and scissor origins are legal; negative sizes are
  `INVALID_VALUE`.
- `readPixels` outside the framebuffer leaves those destination bytes
  untouched. The census panic at `reading/read-pixels-test` is a negative
  `x` cast to `u32`.
- A drawing buffer larger than the device limit yields a smaller buffer or a
  failed context, never a wgpu validation panic
  (`rendering/preservedrawingbuffer-leak`).
- A program whose shaders use no uniforms or samplers still needs a valid
  bind group (`rendering/texture-switch-performance`).
- Deletion clears bindings and attachments where GL requires it; surviving
  references retain the underlying storage. Deleted buffer and image names
  become invalid immediately. Attached shaders and current programs remain
  valid until their deferred deletion completes.
- `gl.canvas` must refer to the originating canvas, attached or detached,
  for each profile. Keep identity checks independent of the `ogles`
  shader-loading failures below.
- Shaders the validator must reject or survive within the page deadline:
  the four "should-not-crash" pages that hang or crash today.

## Done-conditions

- **D1. Production baseline.** The census runs through `WebGlHost` on Bole
  and Vano, in served mode, with the harness bridge deleted. Chromium and
  Firefox runs of the same import are recorded beside it (W8). The census doc is
  updated with both.
- **D2. Seam replaced.** `WebGlHandler`'s per-call methods are gone;
  `dispatch` is the only path. No GL state remains in `genet-render-host`.
  Every capability `isEnabled` reports has a draw test whose pixels depend
  on it.
- **D3. WebGL 1.** Every WebGL 1 page in the manifest (966 by version rule)
  completes on both engines through the production host, and each remaining
  failure is listed against a wgpu limit or a ruling.
- **D4. WebGL 2 context.** `getContext('webgl2')` returns a context and
  `WebGL2RenderingContext` exists. The 925 texture-format cases under
  `conformance2/textures/` run against the format table: 884 generated
  source/format cases and 41 miscellaneous texture cases.
- **D5. WebGL 2.** Every WebGL 2 page in the manifest completes on both
  engines, with transform feedback, queries and sync objects each covered by
  their own conformance directories. Features blocked by wgpu are listed as
  such (netrender plan G5's feature matrix).
- **D6. G6.** Per-case outcomes for each claimed configuration are retained
  under `Code/testing/genet/`, and the versioned Khronos suites are the
  release evidence.

## Review queue (2026-12-13)

**Status: proposed briefs, not assignments.** These apply W1 to W10 and
D1 to D6. The [matched census](2026-12-10_webgl_conformance_census.md#matched-linux-hardware-2026-12-13)
is a work list, not a verdict on today's tree. Send one heading below
**together with the shared brief**. A owns measurement. The other letters
own cases, not every defect first seen in those cases.

### Dispatch and review

| Priority | Send | Why now | Conflict or release condition |
| --- | --- | --- | --- |
| 1 | A. Account for lost time | Separate a blocked call from slow work across the largest family | Owns runner and watchdog only. D consumes its evidence. |
| 2 | V. Vano failures | Primary-engine panics contaminate graphics comparisons | Owns Genet's engine adapter. Route boundary faults to J; never edit Vano upstream in this lane. |
| 3 | E. Shader legality | Largest group of repeatable regressions | Owns ESSL front end. Serialize shared compiler edits with D and X. |
| 4 | M. Resource lifetime | Context exhaustion, large surfaces and memory kills | First available slot. Exclusive on host registry and allocation; share memory reproductions with V. |
| 5 | D. dEQP execution | Largest remaining clean-pass deficit | Release by measured cause after A; coordinate with V on engine-only divergence. |
| 6 | T. Texture sources | One common pixel assertion across the Canvas family | Can run while D is blocked. Separate source diagnosis from V's crashes. |
| 7 | J. JS binding errors | One prior pass timed out; invalid-resource throws cross families | Reserve bootstrap and conversion changes before E, T or X requests a binding change. |
| 8 | X. Adapter coverage | Rebaseline after the capability changes | Start read-only inventory independently. Serialize catalog, query and shader changes with G, J and E. |
| 9 | G. Remaining GL behavior | Finish state-dependent pixels and API validation | Own remaining backend files by explicit claim. Queue behind D or M on any overlap. |

Open A, V and E together **only with three free slots**. Queue the rest;
count background builds and runs as tasks too, maximum three per agent.
Never stop a running job to free a slot. One owner per file and one timed
GPU run per adapter at a time. The reviewer owns integration, the shared
command contract, the capability matrix, this plan and the census record.
A requested shared edit returns with a failing command or page, the
proposed contract change and the current file owner. Reassign it once.

### Shared brief to send with every lane

> Implement only the named lane in Genet, under review. W1: “One
> implementation, state in the backend.” W2: “One command type across
> the seam.” W3: “One context, two profiles.” W8: “Two reference
> browsers.” Read the applicable rulings above. Keep the production
> `WebGlHost`, the dependency-free W5 types and one dispatch path.
> Preserve the import, harness verdicts, dependency pins and host
> policy. Work in your own checkout; return a tested diff for review,
> not a change on main. Cap work at three tasks including jobs.
>
> **Checkpoint 1, before edits:** identify the base and any simultaneous
> owners. Rerun the assigned losses, a representative failing case per
> distinct signature and adjacent passing controls on that base. Report
> the first divergent value or stage and the files claimed. If a failure
> is gone, retain the control and move to the next case. Return forks
> involving semantics, another repository, device limits, settings or
> pins to Mark with evidence before choosing. Stop on an ownership
> collision. A symptom is not sufficient evidence to move the defect.
>
> **Checkpoint 2, before integration:** submit one causal change at a time.
> Include a failing-before test, a deliberately broken or invalid control
> that still fails as expected, and passing owner tests. Replay the affected
> family on both engines, list every outstanding case and distinguish a
> new downstream failure from a fix. Include before/after outcomes, checks,
> first failure and pixels where applicable. Include a screenshot for a
> visible change. State actual adapter, base, pins and commands. Hold for
> independent review; never change a timeout, suppress a panic, fake support
> or edit a vendored page to achieve green.

Inputs: from `Code/testing/genet/webgl-linux-2026-12-12/review-20261213/`,
for each intake lane take `<letter>-joint.list`, `<letter>-losses.list` and
`<letter>-other.list`. A uses `A-crosscheck.list` instead.
Losses are a priority subset. The other list is
diagnostic, not a claim against a browser consensus. `cases.csv` maps the
full manifest to hosts and outcomes. The [census](2026-12-10_webgl_conformance_census.md#case-routing)
defines the partition so an owner can regenerate it without private paths.

Use the [served runner](../ports/genet-wpt/upstream/webgl_census.py) with
the release `genet-wpt` test binary and matching `genet-worker`, WPT alias and profile selection.
Use `--no-default-features --features webgl-tests,image-decode` for the
runner. Its `run --match` filters by substring, not by list file. For an exact
diagnostic batch the Rust ignored test reads `GENET_WEBGL_CENSUS_LIST`
(profile, tab, relative path), `GENET_WEBGL_CENSUS_OUT`,
`GENET_WEBGL_CENSUS_ENGINE`, `GENET_WEBGL_CENSUS_SERVER_BASE`,
`GENET_WEBGL_CENSUS_DEADLINE` and `GENET_WORKER_HELPER`. Use a fresh
output per build, engine and selection; keep the external watchdog.
Without a server the Rust test falls back to disk and cannot qualify a
lane. Check served shader bytes, deliberate 404, worker and adapter first.
Compare the same device and page order. Never run diagnostics into a sealed journal.

### A. Account for lost time

**Owner:** `ports/genet-wpt/src/webgl_census.rs`, its tests and
`ports/genet-wpt/upstream/webgl_census.py`. W1, W8, D1, D6.
The parent currently sees journal growth, not activity within one page.
Read the reporter, `run_served` and `run_worker` before assigning blame.

- Replay `A-crosscheck.list`: under `deqp/`, use
  `functional/gles3/buffercopy` (both hang),
  `framework/opengl/simplereference/referencecontext` (Bole returns,
  Vano hangs), `functional/gles3/draw/random` (stop versus hang),
  `functional/gles3/uniformapi/random` (panic) and
  `data/gles3/shaders/conditionals` (clean). Repeat alone and in sequence.
- Add opt-in bounded diagnostics outside the scored journal. Identify
  engine, profile, path, attempt, elapsed monotonic time, last completed
  stage, scheduled work and assertion count. Sample an unresponsive worker
  externally. Request a scoped probe from the owning lane if JS, dispatch,
  submit, poll or map cannot be separated. Distinguish “unknown” from
  “blocked.” Diagnostic writes must never reset the page watchdog.
- Exercise a stalled worker, progressing callback storm, missing reporter,
  late WPT failure and death after a start. Prove one terminal outcome on
  resume, including if a service kills the child. Keep host OOM distinct
  from a GL error. Compare tracing off/on against identical controls.
  **Done:** classify every hang family with evidence or explicit unknowns;
  give D reproductions and a last-progress boundary. A diagnostic rerun
  never changes the scored deadline or overwrites a primary result.

### V. Vano failures

**Owner:** `components/script-engine-nova/` (Genet's `genet-vano`
adapter) and its tests. W2, W3, D3 to D5. Begin with the two V panic losses
`gl-uniform-arrays.html` and `texture-active-bind-2.html`. Preserve the
distinct unreachable, index and map-lookup signatures.

- Capture a release backtrace and argument types; repeat fresh, in original
  order and under allocation or GC pressure. Compare Bole on the same
  bytes. Separate JS-only typed-array and rooting probes from replay of
  captured plain commands. Check scoped handles across callbacks, view
  offsets, detached storage and unexpected re-entry before inferring GC.
- Remove invalid lifetime or conversion behavior at the proven owner.
  Shared missing-key failures go to D. If the minimal failing program is
  wholly inside the engine, return it with the frozen revision and stop
  at that repository boundary. **Done:** account for every V input,
  recover the losses, preserve exception behavior and show repeatable,
  panic-free runs for every repaired family. Replay T and D overlaps;
  record residual graphics failures separately.

### E. Shader legality

**Owner:** `components/webgl-essl/` (lex, preprocess, parse, check, validate, tests)
and their root modules. W1, W3, D3, D5. Work from `E-losses.list`.
Record compile versus link expectation, shader stage, profile and actual
log. Extract the specific shader pair from each failing OGLES build group.

- Check token length in macro definitions and expansion at the ESSL 100
  and 300 boundaries (256/257 and 1024/1025). Cover legal adjacent lengths,
  an attribute array versus an array in a legal storage class, and ternary
  operands containing arrays directly and through nested structs. Check
  `forbidden-operators` independently. Do not blanket-reject arrays.
- Add paired positive/negative compiler tests and link through production;
  retain legacy loop, scoping, conflicting-output, draw-buffer and LOD
  controls. **Done:** restore every E loss on both engines, classify all
  other E inputs by compiler stage, and retain valid reflection and draw
  pixels. Send a valid command followed by a JS exception to J, not a
  source blacklist.

### M. Context, surface and memory lifetime

**Owner:** `components/genet-render-host/src/webgl.rs`, its handler,
`components/webgl-wgpu/webgl/{allocation,lifetime,presentation}` and
their tests. W1, W3, D2 to D5. Reproduce context creation/destruction and
large-viewport stencil alone, repeated and after a full allocation.

- Trace registration, handler drop, outstanding draws, retired storage and
  `WebGlDevice::live_bytes` across resize, delete, loss and restore.
  Compare requested and actual surface sizes and sample counts. Determine
  why context creation returns null or a legal draw reports OOM.
- Separate JS/Wasm backing memory from GPU leases. Check offset plus size
  before view materialization and command copies. Bound the large-memory
  reproducer outside the desktop process; retain the first interrupted
  start and the supervisor's kill reason. A host kill is not successful
  GL validation. Do not raise the device budget or change a default.
- **Done:** restore both profile pairs, preserve live-resource accounting
  and failed-allocation rollback, and replay multisample corruption,
  uninitialized storage and Wasm cases with reduced-size counterparts.
  Prove constrained-memory recovery without a host-wide OOM. Route
  engine allocation faults to V and isolate unavailable hardware capacity.

### D. dEQP execution

**Owner:** `components/webgl-wgpu/webgl/` at the boundary A identifies.
W1, W6, W9, W10, D2, D5. Own the results even when another lane owns
the eventual fix. Include both profiles; `deqp-wgl2.list` is the WebGL 2
cross-check, not the complete dEQP inventory.

- Split shared hangs, engine divergence, stopped harnesses, panics,
  incorrect pixels and short passes. Match the last operation to bounded
  command sequences. Inspect `programs` and `uniforms.rs` for missing keys
  on `uniformapi/value_initial` and `uniformapi/random` with a backtrace;
  do not silently substitute a default. Test inactive, array and relinked
  locations.
- For proven GPU stalls measure submit, wait and readback counts per unit
  of work around `queue.rs`, `draw.rs`, `readback`, `sync.rs` and
  `queries.rs`. For JS-bound work return the reduced loop to V or J.
  Use texture filtering/shadow, matrix/operator, framebuffer blit and
  generated feedback groups as independent replay families.
- **Done:** formerly stuck cases reach a real verdict on the unchanged
  budget. Report remaining timeouts as open. Prove ordered read-after-write,
  GL row zero, exact integer sampling and packed GPU feedback with discard,
  query counts and four separate outputs. Run core and generated groups;
  more callbacks alone are not a pass.

### T. Canvas, media and texture sources

**Owner:** `components/script-runtime-api/{canvas,webgl/texture-sources.js}`
and `components/webgl-wgpu/webgl/texture_images`. W9, W10, D4.
Start with `T-font.list` including V-owned panics. Inspect the 2D and 3D
`tex-image-and-sub-image-*-with-canvas.js` predicates. “Font missing”
means the sampled region stayed white, not that a specific font is absent.

- Compare the source after `fillText`, snapshot bytes, unpack conversion,
  texture and sampled halves. Check fallback font selection, flush timing,
  origin, premultiplication, flip and subrects. Use text versus blank,
  asymmetric rows, direct versus subimage and 2D versus layered targets.
- Separate video readiness/decode from ImageBitmap creation and import.
  Capture browser disagreement or missing reference evidence before
  asserting a GL defect. Preserve taint, closed source and transparent
  pixel behavior. Escalate missing media dependencies at the owner boundary.
- **Done:** score `D4-matrix.list` in both engines by source and format;
  compare Canvas, WebGL canvas, bitmap, SVG, video and miscellaneous paths.
  Keep the integer, cube, mip, PBO and FBO controls. A video timeout or
  earlier V panic remains open until the upload was exercised.

### J. JS binding errors

**Owner:** `components/script-runtime-api/webgl/{bootstrap.js,commands.rs,commands/}`
and narrow JS call sites. W1 to W3, W5, D2 to D5. Reproduce
`readPixelsBadArgs` separately from `J-resources.list`, which crosses
E's case assignments. Find the first bad call, not just the final exception.

- Pair wrong-interface receivers and malformed arguments with valid typed
  objects from the wrong context, deleted objects, null bindings and stale
  generations. Distinguish required WebIDL throws from ordered GL errors
  and special null returns. Check state after rejection and repeated
  `getError`. Inspect JS task completion on timeouts and test worker realms.
- **Done:** restore the Vano timeout loss and cover each distinct stopped
  call with a positive and a negative test. Preserve legitimate TypeErrors;
  never swallow a whole script exception. Any wire change returns to review.

### X. Extension admission and exercised coverage

**Owner:** `components/webgl-wgpu/webgl/extensions.rs`, its modules and
`queries.rs`, plus `components/script-runtime-api/webgl/extensions.js`
after J releases adjacent files. W7, W8, D3, D5. Reprobe on today's host,
including the newer draw-buffer and LOD paths, before proposing a feature.

- Track adapter support, device enablement, profile, JS exposure, activation
  and executed assertions separately. Investigate the WebGL 2 run of the
  legacy disjoint-timer page against the WebGL 2 spelling and the profile
  actually requested. A missing branch is not a failed assertion. Never
  expose a timer solely to recover coverage or change privacy policy.
- **Done:** reconcile every discrepancy with the single capability matrix.
  For enabled paths test disabled-before, enable, identity, wrong receiver,
  loss/restore and observable output. Retain feature-off controls,
  compression-group eligibility, absent branches and shorter limit-dependent
  passes. An unsupported device does not earn a fabricated success.

### G. Remaining GL behavior

**Owner:** remaining backend cases in `components/webgl-wgpu/webgl/`,
starting at `dispatch.rs`, `state.rs`, `framebuffers.rs`, `readback.rs`
or the specific command module. W1 to W3, W6, W10, D2 to D5.

- Replay invalid arguments, queries, buffers, blending, point coordinates,
  renderbuffers and sampling feedback. Reduce to a valid/invalid pair
  with expected return, error sequence, unchanged rejected state and
  readback pixels. Hand a proven binding or compiler issue to J or E.
- **Done:** attach a pixel-sensitive test for every reported capability.
  Retain `tests_review.rs` coverage of discard, buffer targets, texture
  units, location reuse, budgets and queued uniforms. Run transfer, query,
  sync and feedback controls after any backend change. Resolve or explicitly
  account for every remaining case against D3 and D5.

### Independent review and integration

The reviewer reruns the reproducer on the proposed base and diff, a
neighboring passing family and the relevant negative controls. Check
`genet-essl`, `genet-webgl`, `genet-runtime`, `genet-vano` or
`genet-presenter` owner tests as applicable. Reject changes that turn a
failure into a skip, a shorter path or an unreported timeout. Keep separate
columns for recovered execution, clean transitions and outstanding failures.
A lane may land a reviewed fix without closing the entire family.

Retest queued changes and their overlaps on the integrated head before
landing. Check the import diff, actual resolution and device identity.
Run all losses and both-clean controls, then the complete served hardware
matrix on both engines with the same browser references. Require exactly
one terminal result per (engine, profile, path) and compare to the named
parent on matched adapters. Keep software and interrupted data separate.
Only the reviewer updates the aggregate and D2 to D6 status. Release still
requires the original done-conditions; an unsupported feature needs the
actual limit or ruling, not a waiver inferred from this queue.

## Closed questions

O1 to O4 were ruled as W5 to W8. O5 refines W6. O6 and O7 are W9 and W10.

## Implementation ownership

| Work | Owner and boundary | Acceptance |
| --- | --- | --- |
| Served production baseline and headed references | `genet-wpt` owns manifest parsing, serving, page outcomes and comparison. It creates a production `WebGlHost`, without duplicating GL behavior. | D1 and D6. Retain the pre-dispatch baseline separately from runs with feature changes. |
| Command and context path | `webgl-api` owns the wire types, `script-runtime-api` does WebIDL conversion, `webgl-wgpu` owns dispatch and GL state, `genet-render-host` owns texture registration and presentation. | D2 on actual state-dependent pixels and profile checks; both script engines. |
| Shader compiler | `webgl-essl` owns source validation and ESSL lowering. `webgl-wgpu` sets the allowed language profile and retains reflection for the linked program. | G2 behavior through D3 and D5, using compiled and linked verdicts rather than parse counts. |
| WebGL object, draw and format catalog | `webgl-wgpu` owns bindings, queries, format selection, copies, draw state and backend limits across both profiles. The runtime exposes the corresponding WebIDL surface. | D3 to D5, including the 925-case texture-format matrix. |
| WebGL 2 execution and extensions | `webgl-wgpu` owns queries, sync, capture and extension admission by actual device capabilities. `webgl-essl` supplies the capture lowering under W6. | D5 and D6. Do not count an advertised feature until its conformance coverage runs and passes. |

## W7 capability matrix (2026-12-12)

The [catalog](../components/webgl-wgpu/webgl/extensions.rs) is the
runtime authority. This is the G5 breakdown requested in
`netrender/netrender-notes/2026-05-06_webgl_over_wgpu_plan.md`.
“Backed” means an implementation exists. It is not a pass claim. A device
that lacks a prerequisite omits the name, and activation is per context.

| Profile | Backed names | Admission |
| --- | --- | --- |
| 1 | ANGLE_instanced_arrays, EXT_blend_minmax, EXT_frag_depth, EXT_shader_texture_lod, OES_element_index_uint, OES_fbo_render_mipmap, OES_standard_derivatives, OES_vertex_array_object, WEBGL_color_buffer_float | Core device operations and ESSL 100 paths |
| 1 | OES_texture_float, OES_texture_half_float, OES_texture_half_float_linear | Native RGBA storage, copy and sampling; linear additionally checks filterability |
| 1 | WEBGL_depth_texture | Float32 filtering and the depth format checks |
| 1 | WEBGL_draw_buffers | At least four RGBA8 slots within both the attachment count and per-sample byte budget |
| 2 | EXT_color_buffer_float | RG11B10UFLOAT_RENDERABLE in addition to core float targets |
| Both | EXT_color_buffer_half_float, WEBGL_debug_shaders, WEBGL_lose_context | Core float targets, compiler artifact and context lifecycle respectively |
| Both | EXT_depth_clamp, EXT_float_blend, WEBGL_polygon_mode | DEPTH_CLIP_CONTROL, FLOAT32_BLENDABLE, POLYGON_MODE_LINE respectively |
| Both | EXT_polygon_offset_clamp, EXT_texture_filter_anisotropic | Adapter flags DEPTH_BIAS_CLAMP and ANISOTROPIC_FILTERING respectively |
| Both | OES_texture_float_linear | FLOAT32_FILTERABLE and filterable storage across the profile's float formats |
| Both | EXT_texture_compression_bptc, EXT_texture_compression_rgtc, WEBGL_compressed_texture_s3tc, WEBGL_compressed_texture_s3tc_srgb | TEXTURE_COMPRESSION_BC and all required block-format usages |
| Both | WEBGL_debug_renderer_info | Host identity opt-in only, off by default |

**Withheld by implementation**, even if the device qualifies:

- Core or shader work: EXT_clip_control, EXT_sRGB, KHR_parallel_shader_compile,
  NV_shader_noperspective_interpolation, OES_sample_variables,
  OES_shader_multisample_interpolation, WEBGL_draw_instanced_base_vertex_base_instance,
  WEBGL_multi_draw, WEBGL_multi_draw_instanced_base_vertex_base_instance,
  WEBGL_stencil_texturing.
- Additional device requirements: EXT_conservative_depth (early depth),
  EXT_disjoint_timer_query and EXT_disjoint_timer_query_webgl2 (timestamps),
  EXT_render_snorm and WEBGL_render_shared_exponent (adapter format features),
  EXT_texture_norm16 (16-bit normalized formats), OES_draw_buffers_indexed
  (draw-buffer limits), OVR_multiview2 (multiview and array layers),
  WEBGL_blend_func_extended (dual-source blending), WEBGL_clip_cull_distance
  (clip distances), WEBGL_compressed_texture_astc (ASTC),
  WEBGL_compressed_texture_etc and WEBGL_compressed_texture_etc1 (ETC2).

**Without a native path in the catalog:** EXT_texture_mirror_clamp_to_edge,
WEBGL_compressed_texture_pvrtc, WEBGL_provoking_vertex and
WEBGL_shader_pixel_local_storage. These are distinct from a supported path
omitted on a particular adapter.

The census records the Khronos absent branch separately. A short pass is a
count comparison, not proof of an absent extension: the number of tested
attachments and supported sample counts can also differ by device.

## Findings

- 2026-12-13: In `ports/genet-wpt/upstream/webgl_census.py`,
  `run_worker` watches file size. In `ports/genet-wpt/src/webgl_census.rs`
  the worker emits a start and a terminal result, not a heartbeat.
  A watchdog hang cannot distinguish a long page from a blocked process.
  WebGL 2 dEQP previously stopped before reaching these waits.
- 2026-12-13: The Canvas texture tests check for non-white output after
  drawing text, not a named font. The source, snapshot and sampler need
  independent checks. The production census now calls
  `WebGlHost::from_core`; do not assume the frozen device path and
  current extension admission are identical.

- 2026-12-10: The pinned import contains 2,939 unique URLs. Inherited
  manifest rules select 966 cases at WebGL 1.0.4 and 2,857 at WebGL 2.0.1
  (884 shared URLs run in both profiles). The old 1,973 figure counts
  WebGL-2-only URLs, not all WebGL 2.0.1 cases. At 2.0.0 the count is 2,665.
- 2026-12-10: In the disk `ogles` comparison failures, `run()` has already
  checked `gl.canvas.width` and started both shader loads. When a load
  fails, `runProgram` returns no result, so `compareResults` reads
  `expected.width` on an undefined result. This is a served resource
  check, separate from the drawing-context back-reference.
- 2026-12-10: Khronos WebGL 2.0 requires ETC2/EAC or the complete
  S3TC/S3TC-sRGB/RGTC group. The pinned `required-extensions.html`
  checks that rule. An adapter missing both groups can run the suite,
  but its result cannot qualify as WebGL 2.0 conformance.
- 2026-12-10: The headed reference completed a single dEQP framebuffer
  page with 4,000,303 reported assertions. Reference aggregation is
  bounded. Genet's census now also counts the official Khronos callbacks
  directly, keeping WPT completion status as a separate signal. Bole and
  Vano each counted four million callbacks in the boundedness control.
  An authored WPT exception or timeout still fails the page after Khronos
  reports success.
- 2026-12-11: A sampler, a framebuffer attachment and an explicit size
  query need different views of the same storage. The sampler can read
  only its accessible levels. A non-base mutable WebGL 2 attachment needs
  a complete chain even with nearest minification, while immutable levels
  remain independently attachable. The query reads dimension metadata
  without widening the sampling view. See
  [GLES 3.0 section 4.4.4.1](https://registry.khronos.org/OpenGL/specs/es/3.0/es_spec_3.0.pdf).
- 2026-12-11: In the later D4 sweep, all 68 SVG image pages on each engine
  stopped before texture upload. The Canvas registry decoded only raster
  sources. Fetched image elements and Blob-backed bitmaps share that
  decoder; the response or Blob MIME type belongs there, before WebGL
  sees the pixels.

## Progress

- 2026-12-10: Numeric constructors share type and component rules between
  ESSL checking and lowering. Both shader link paths reject mixed ESSL
  versions. Focused compiler gates passed before integration; the
  production Khronos page delta remains unmeasured.
- 2026-12-10: Lazy logical operators and vector subscript reads lower
  through the real shader compiler (504 compiler tests in the lane).
- 2026-12-10: File-scope ESSL constants fold before shader emission.
  The pinned constructor generators supplied 1,275 shader-stage checks
  across 12 pages with zero compile-verdict mismatches. This did not
  measure page completion, program linking, or pixels.
- 2026-12-10: The served census now uses `WebGlHost`. The baseline gate
  passed the pinned clear page on disk and served with both engines, and
  passed served XHR and fetch with a missing-resource control. The
  served `ogles` comparison advances past shader loading. The same
  pinned clear page passed headed Chromium and Firefox on hardware.
  Full four-way counts are still owed.
- 2026-12-10: The runtime and production host use the shared command
  crate and one dispatch path. The backend owns resource IDs, errors,
  and the implemented GL state. HTML canvases create distinct WebGL 1
  and WebGL 2 contexts; WebGL 1 rejects ESSL 3.00. The focused gate
  covers both engines, cross-realm dispatch, device recovery, signed
  scissor/readback, and pixels dependent on depth, blend, and culling.
  This does not close D2's full capability gate or D4's format matrix.
- 2026-12-10: Normalized 2D texture uploads use a shared format table
  for both profiles and validate the supplied typed view. The backend
  applies byte alignment, and readback preserves padding and clips the
  requested rows. Sized formats are visible only on WebGL 2. Integer,
  floating-point, compressed, DOM-source, and layered texture paths,
  plus the 925-page matrix run, remain open.
- 2026-12-10: Linked active attributes and uniforms now drive WebGL
  introspection, separately from the physical descriptor inventory.
  WebGL 2 also reads fragment output locations from the linker. Fixed
  numeric arrays carry their emitted element stride through individual
  locations and float-vector and square-matrix setters. Fixed nested
  numeric struct leaves report and update their emitted offsets. Signed
  integer and Boolean vector setters, including WebGL 2 integer list
  subranges and float-to-Boolean conversion, passed framebuffer checks
  on both script engines. Arrays of structs and array-valued fields
  remain open.
- 2026-12-10: `getUniform` reads the linked program's stored values even
  when that program is not current. The engine binding returns the WebGL
  scalar and vector types, preserves float bit patterns, and rejects a
  location from a prior link. Both script engines passed these controls
  and four unchanged served uniform pages. `uniform-location.html` first
  stopped in shader setup at vector/scalar division, then after 19 checks
  at `stencilMask`. With both fixed, the original page passed 32/32 on
  Bole and Vano.
- 2026-12-10: ESSL 3.00 unsigned uniforms retain native `u32` values into
  draws and `getUniform`; WebGL 1 exposes neither their setters nor
  the new vector enums. WebGL 2 float, signed, unsigned, and square
  matrix setter lists validate subranges before changing storage.
- 2026-12-10: WebGL 2 exposes the six rectangular matrix setters. A
  padded `mat3x2` array and row-major transpose reached the expected
  framebuffer pixel in Bole and Vano; WebGL 1 does not expose the new
  setters, and still rejects `transpose=true` for square matrices.
  Both engines passed the unchanged matrix page (25 WebGL 1 and 73
  WebGL 2 checks) after copying shared-buffer input at the binding. Both
  also passed all 1,594 checks on the WebGL 2 source-subrange page.
- 2026-12-10: The WebGL 2 vertex-array state drives indexed draws, with
  context-wide generic values and backend-owned binding queries. The two
  unchanged served `conformance2/vertex_arrays/` pages passed 35/35 and
  7/7 through the production host on both engines. This does not qualify
  instanced draws or the full vertex type catalog.
- 2026-12-10: The default framebuffer honors stencil allocation, masks,
  separate face state, operations, and scissored/masked clears. Both
  script engines passed a pixel test that depends on writing, clearing,
  testing and disabling stencil. Renderbuffer attachments remain open.
- 2026-12-10: 2D and cube image storage, subimages, immutable storage and
  copies use the shared format table. All 34 generated format/type
  tuples uploaded from canonical DOM pixels and yielded the expected
  native texel on Radeon 780M/Vulkan. WebGL bindings for typed views,
  ImageData, Canvas 2D and WebGL canvas sources passed real draws on
  both engines. That evidence does not include full texture-FBO row
  order, compressed formats, video uploads, or the 925-case page run.
- 2026-12-10: The unchanged `tex-storage-2d.html` passed 138/138 on both
  engines. The generated pack still had a setup stop at missing
  `clearDepth`; the native clear-depth setter is now dispatched in both
  profiles. The compiler retains texture dimensions and component types.
  A real `usampler2D` `texelFetch` draw and an incompatible normalized
  texture control passed both engines. This does not cover normalized
  integer sampling (O6) or 3D/array storage.
- 2026-12-10: The 3D and 2D-array storage/transfers now use the same
  table, with per-target mip dimensions and DOM slice selection. Native
  readback verified all 34 pinned format/type tuples on each target.
  Bole and Vano sampled the expected 3D and array slices, including
  DOM flip and a framebuffer copy. The first generated 2D probes found
  flipped rows and timed out; the 442 generated 3D pages remain unscored.
- 2026-12-10: The default drawing buffer now preserves raster clip Y.
  With each engine, unchanged generated Canvas and ImageData pages pass
  all 393 and 673 assertions respectively, including the asymmetric rows.
  Their harnesses do not finish, so the pages remain unscored.
- 2026-12-10: Texture-backed FBOs use GL row order for draws, readback and
  copies; the displayed canvas stays top-first. The unchanged typed-unpack
  page completes with 766 passes on each engine, including WebGL 2 PBO
  offsets. Physical controls cover draw/read target selection, mip and
  slice attachment isolation, winding and copies across origins.
- 2026-12-10: The linked vertex body's compute-callable IR preserves
  named capture order and values before rasterization. This is verified
  compiler work, including a two-storage-binding compute entry point
  for packed output. It does not by itself qualify WebGL capture.
- 2026-12-10: Bole and Vano passed real-GPU transform feedback controls
  with downlevel device limits: four separate ranges with GPU scatter,
  interleaved capture, nonzero offsets, exact float and integer bits,
  pause/resume, instancing, dropping incomplete primitives and rasterizer
  discard. This is targeted evidence, not the full Khronos D5 result.
- 2026-12-10: Occlusion queries reduce actual GPU samples across draw passes.
  The unchanged query and cross-FBO scissor pages complete with 42 and 519
  passes respectively on each engine. Capture queries report the number of
  complete primitives submitted for GPU capture and publish at the same
  host task boundary as fences. The separate finish-loop stress page
  still needs a completed run.
- 2026-12-10: Raster clip depth maps ESSL's near and far planes to WebGPU's
  depth interval, after the vertex program returns. A native pixel test
  distinguishes the inside and outside of both planes with clip W = 2.
  Transform feedback captures the original position.
- 2026-12-10: Integer `texture()` lowers to native typed loads. The shared
  linked sampler descriptor carries wrap, base/max level and nearest mip
  parameters. Integer cubemaps bind the real faces as a 2D-array view and
  resolve the face before loading. Physical tests on both engines retain
  32-bit values above floating-point precision and cover cube directions,
  wrap boundaries, and mutable and immutable mip selection. This does not
  stand in for the 104 original generated integer cases.
- 2026-12-10: With served epilogue loading, the unchanged 3D RGBA8UI
  ImageData page finishes with 594 passes on both engines. All eight
  ImageData variants reach their last authored check on both engines
  (5,064 assertions per engine); only the representative was rerun with
  completion routing enabled.
- 2026-12-10: The unchanged culling page completes with 17 passes on each
  engine and profile through native triangle-strip rendering. Seven of
  the nine Khronos transform-feedback pages complete on both engines
  after fixing retained indexed buffers and vertex divisors. The main
  transform-feedback page reaches 118 authored passes before its harness
  timeout, and simultaneous binding stops at missing uniform-block APIs.
  These controls are separate from the 39-case D5 catalog and full run.
- 2026-12-10: Stock sync and occlusion stress pages are still timed out
  or stopped; their observed GPU assertions are not completed tests.
  The sealed references also leave those cases unscored. By contrast,
  the dEQP sync startup and worker-context cases are joint reference
  passes, so their native failures remain gaps.
- 2026-12-10: The adapter-backed extension table admits native S3TC,
  S3TC-sRGB, and RGTC when BC is enabled on the device. Native GPU tests
  cover all 12 formats, tail mips, cube faces and array layers. The pinned
  WebGL 2 required-extension gate is 4/4 on both engines. The sRGB page
  passes 476 and 897 assertions per engine in WebGL 1 and 2 respectively.
  The combined signed-RGTC page still hits Bole's signed typed-array
  conversion error in its CPU oracle; the standalone RGTC fixture hits
  Vano's missing Window.name. Other unbacked catalog families stay
  unadvertised rather than taking credit for the whole W7 gate.
- 2026-12-10: The 32-bit WebGL 1 element-index extension completes
  with 89 passes on both engines through the integrated program-binding
  query; the native control uses vertex indices above 65,535.
- 2026-12-10: The parser now retains the first blocking written script
  and resumes subsequent `document.write` calls in insertion order. Both
  engines complete the unchanged HTML timing controls and dEQP string
  query (6/6). The dEQP sync page now finishes with 101 passes and 10
  failures per engine; the remaining failures are traced to unsupported
  ESSL 3.00 `layout(location=0)`. These are later controls, not changes
  to the frozen matched census.
- 2026-12-10: `depthFunc`, `depthRange` and `depthMask` drive default
  framebuffer raster state. Depth clear respects the write mask and
  scissor independently of the depth range. Physical tests cover both
  rendering profiles on both engines. Texture-backed depth/stencil
  attachment support remains separate.
- 2026-12-10: Canvas 2D draws from the WebGL drawing buffer in DOM row
  order, through the same GPU snapshot used for WebGL texture upload.
  Both engines refresh changed pixels and convert straight alpha for
  Canvas 2D. The unchanged default-framebuffer scissor page now completes
  without failures in both profiles on both engines. The separate scissor
  and viewport pages pass 197 and 165 assertions per occurrence.
- 2026-12-10: Dedicated-worker OffscreenCanvas WebGL uses the owning
  process's production GPU device and typed commands over worker protocol
  6. Both engines finish the unchanged context-creation and ImageBitmap
  pages (twelve engine/profile occurrences, two assertions in each).
  Native controls also verify independent pixels, binary buffer replies,
  cross-context rejection, task-boundary fences, transferred frames and
  restoration on the same WebGL object. This does not close the whole
  OffscreenCanvas catalog or qualify the context-loss extension.
- 2026-12-10: ESSL 3.00 stage locations survive parse, validation, linking,
  reflection and GPU lowering. Explicit vertex slots take precedence over
  `bindAttribLocation`; overlaps fail, and matrix columns and fragment
  output arrays reserve consecutive slots. The unchanged fragment-output
  and WebGL 1 attribute-location pages complete 13/13 and 17/17 on both
  engines. The original dEQP sync shader pair now compiles and links.
  Each engine reached 162 authored passes and zero failures, but both
  stopped at the drive deadline after the large-draw batch and neither
  called finish. This does not qualify the dEQP page or multiple render
  targets.
- 2026-12-10: The WebGL 1 and 2 context type pages finish on both engines
  with the expected public prototype chain. Native GPU mip generation and
  the cube size query fix the reported WebGL 1 `texture-size.html`
  regression (205/205 on both engines on this device). Native controls
  verify averaged texels, immutable storage and independent cube faces.
  Both engines also finish the WebGL 2 occurrence 205/205. Vano's earlier
  allocator panic did not recur in the isolated rerun at `db271e8d118`.
  This does not qualify volume mipmaps.
- 2026-12-10: The five reported shader regressions now reject invalid
  WebGL 1 loops, redeclarations and mixed writes to `gl_FragColor`
  and `gl_FragData`. Both engines pass all five unchanged pages, and
  the legal conditional scope remains accepted. The compiler separately
  handles capability conditionals such as `#ifdef GL_ES` and writable
  vector subscripts. All 14 unchanged shaders used by the OGLES `abs`
  page compile and all 12 pairings link. The unchanged page now finishes
  with 13/13 on both engines. Its earlier exception came from attaching
  a null shader after compilation failed, rather than a failure of
  foreign-resource GL error handling. Other resource stops remain
  separate until diagnosed.
- 2026-12-10: Single-sample renderbuffers use live framebuffer color,
  depth and stencil attachments. Physical tests verify initialized
  storage, scissors in FBO row order and a separate default framebuffer.
  With the production host, the unchanged color, depth and stencil
  initialization pages finish 15/15, 43/43 and 43/43 on both engines
  in both profiles. Worker protocol 7 includes renderbuffer commands; older
  helpers are not compatible. This does not qualify depth textures,
  multiple render targets or multisample renderbuffers.
- 2026-12-10: Shader source and attachment queries, plus `detachShader`,
  use the native object registry. A detach changes the next link, not
  the linked executable in use. Both engines and profiles preserve the
  drawn pixel after detach and report the expected GL errors for a
  foreign or retired shader. Worker protocol 8 covers shader lists;
  the matching helper also passed native renderbuffer and shader
  handle checks through the same worker GPU route. Unchanged source,
  program-test and program-handling pages finish 3/3, 88/88 and 13/13 in
  each engine and profile.
- 2026-12-10: WebGL 1 OES vertex arrays and ANGLE instancing share the
  native VAO and draw paths, and WebGL 2 exposes indexed instancing.
  The unchanged OES pages finish 93/93 and 7/7 on both engines; the
  ANGLE bounds page and core instancing page finish 176/176 and 64/64.
  The main ANGLE page also finishes 168/168 on both engines once the
  compositor retains the visible image before discarding the default
  drawing buffer. Preserve=true and texture-backed FBOs keep their
  contents; the displayed image stays top-first. Worker protocol 10 also
  carries the host-only placeholder presentation command. One Vano batch
  hit the VM allocator panic; the isolated ANGLE retry and eight-page
  batch retry both finished with zero failures. The failed run is retained.
- 2026-12-10: ESSL std140 reflection and direct GPU binding of indexed
  uniform buffers drive both rasterization and transform feedback.
  Physical tests verify row-major rectangular matrices, array indexing,
  range and ownership rejection, buffer edits, and queries after shader
  detachment. Ten unchanged pages finish with zero failures on both engines,
  including `uniform-buffers.html` at 49/49. The selected 12-slot device
  reserves one slot for default uniforms and reports 11 named blocks
  per stage; this is below the WebGL 2 minimum. Worker protocol 11 carries
  the indexed state and reflection commands.
- 2026-12-10: WebGL 2 pixel-pack transfers and buffer copies use native
  GPU copies when the offset and layout allow them. Converted and unaligned
  transfers preserve row padding and untouched bytes; texture FBOs keep GL
  row order. Active transform-feedback aliases and overlapping self-copies
  return GL errors. Both engines complete the five unchanged pack, copy and
  simultaneous-binding pages, 1,731 assertions per engine. In particular,
  `simultaneous_binding.html` now finishes 131/131 instead of stopping at
  pixel-pack setup. Worker protocol 12 carries the packed read destination
  and copy command. The matching helper packs a green FBO pixel, copies it
  and returns its exact bytes on Bole and Vano. This does not extend the
  set of readable pixel formats.
- 2026-12-10: The ESSL preprocessor expands object and function macros,
  evaluates conditional directives, and retains authored diagnostic origins.
  The compiler passed 563 checks. On both engines the unchanged comments,
  whitespace, undefined-symbol and two negative OGLES sets complete at
  23/23, 3/3, 2/2 and 9/9 each. Three exact positive OGLES fragments also
  compile and link independently; the original group still stops earlier
  at an inline struct declarator. The stock dEQP preprocessor pages are not
  qualified: mutable globals in independent generated shaders still fail
  lowering and the pages do not complete successfully.
- 2026-12-10: `getShaderPrecisionFormat` reports the full-width scalar
  formats used by ESSL lowering. The unchanged precision page verifies
  the branded result, errors, and GPU output (61/61). The highp
  capability and preprocessor macro agree (3/3). Both pages finish in
  both engines and profiles. The matching protocol 13 worker verifies
  the query and invalid-enum result through the production GPU route.
- 2026-12-10: File-scope inline struct declarations retain their named
  instances and individual array lengths. Both engines now pass the two
  struct pairs and all three positive macro pairs in the unchanged OGLES
  build group. The group advances to 10 authored passes before a separate
  local declarator error. The compiler passes 566 checks. This does not
  qualify struct uniform arrays, struct varyings, or local type scopes.
- 2026-12-10: Local declarator lists preserve lexical scope, initializer
  order, and each name's fixed array dimensions. The compiler passes 569
  checks. Both unchanged for-scope and function-scope pages still pass
  2/2 on Bole and Vano. The OGLES build group still stops after 10 passes:
  its last two fragment shaders now reach writable swizzle and assignment
  expression lowering. Parenthesized comma expressions in initializers
  are a distinct pre-existing gap (1/37 on both engines).
- 2026-12-10: Statements and value expressions share checked GLSL write
  masks. The unchanged OGLES build group now finishes 17/17 on each engine,
  and the WebGL 2 dynamic swizzle index page finishes 2/2. Both engines
  also verify exact GPU pixels for chained and overlapping masks, matrix
  and array increments, and a dynamic write index evaluated once before
  the right-hand side. The compiler passes 572 checks.
- 2026-12-10: WebGL 2 depth and depth-stencil textures use native
  attachment storage. Typed and unpack-buffer uploads, depth and stencil
  writes, ordinary and comparison sampling, and mip/layer feedback checks
  share that storage. Native tests verify asymmetric rows, packed stencil,
  depth-only raster and subsequent sampling. Both engines finish the
  unchanged attachment, depth/stencil feedback and ordinary depth pages
  at 243/243, 10/10 and 26/26. WebGL 1 still does not advertise the depth
  texture extension. The measured production device does not yet enable
  D32F+S8, even though the RTX adapter reports that feature.
- 2026-12-10: The shared render device now requests D32F+S8 on adapters
  that support it. The production NVIDIA/Vulkan control verifies that the
  feature is enabled, and both engines attach an actual 32-bit depth image,
  upload packed depth/stencil words and read exact pixels from a draw that
  depends on both tests. The separate feature-off device still rejects
  that format rather than substituting lower precision.
- 2026-12-10: Mutable ESSL file-scope globals use shader-private storage.
  Both engines verify initialized values and invocation isolation in the
  raster output and four GPU transform-feedback captures. The compiler
  passes 575 checks. With the original dEQP preprocessor pages filtered
  to `null_directive`, Bole finishes 59/59 in both profiles. Vano reaches
  all 59 authored passes in each case but times out without a finish;
  that result is not a page pass.
- 2026-12-10: ESSL 3.00 fragment depth writes drive the real depth
  attachment. When the render pass has no active depth aspect, the pipeline
  omits the WGSL depth export without changing the shader's values. The
  unchanged fragment-depth page finishes 7/7 on both engines. Four physical
  controls per engine distinguish attached, missing, disabled and stencil-only
  depth cases, including indexed drawing. The WebGL 1 extension is not enabled.
- 2026-12-10: Active-unit and texture-binding queries return native
  state and the original JS object. Deletion detaches textures from bound
  framebuffers and clears their texture-unit slots without disturbing
  unbound framebuffer storage. Core WebGL 1 also clears deleted buffer
  bindings, and linked shaders/current programs remain queryable until
  their existing deferred lifetime ends. Both unchanged object-deletion
  pages finish 45/45 and 295/295 on both engines in both profiles.
- 2026-12-10: Native blending stores separate RGB and alpha equations and
  factors. Constant color and alpha affect draws, and rejected combinations
  leave state unchanged. The WebGL 1 minimum/maximum extension takes the
  enabled path (39/39 on both engines); WebGL 2 uses its core equations.
  Physical controls cover integer attachment bypass. The stock integer
  blend page still needs multiple render targets; float blending is unqualified.
- 2026-12-10: Native line rasterization reports its one-pixel range while
  preserving the requested width for queries. Context restoration resets the
  request, and invalid requests leave it untouched. Reserved attribute names
  fail before changing bindings. The integrated blend and raster build passes
  141 authored checks per engine across seven stock profile-page cases, with
  one finish each. The matching worker protocol 14 also verifies the new blend
  and line-width messages on both engines.
- 2026-12-10: WebGL canvas snapshots and dense `readPixels` use the engine's
  native byte writes, keeping the compatibility paths for unsupported views
  and clipped or strided writes. Physical controls verify untouched prefixes,
  offsets, canvas alpha and GL rows. Both engines finish the unchanged RG8
  2D, RGB9_E5 3D and RGBA8UI 3D subrectangle pages with 451, 513 and 513
  passes respectively under the original deadlines. A Vano RGB9_E5 watchdog
  stop is retained alongside its successful isolated retry. The matching
  protocol 14 worker still passes canvas transfer and readback checks.
- 2026-12-10: WebGL 2 uses native multiple color attachments with independent
  draw and read selections, typed clears/readback and a per-target blend
  decision. The compiler and context query use the same effective slot
  limit. Each engine finishes 479 assertions across seven stock
  cases, including all 133 checks on the draw-buffers page. Its selected
  device allows four RGBA8 slots under the 32-byte WebGPU sample budget;
  headed Chromium and Firefox each completed 229 checks with eight slots.
  Those 96 additional checks are a wider device path, not failing Genet
  assertions. Physical cases verify signed and unsigned targets, selected
  copies, distinct layers and packed offsets without altering untouched
  bytes. Protocol 15 carries color-buffer selection and typed destinations.
  The WebGL 1 draw-buffers extension remains withheld.
- 2026-12-11: Default-uniform queries and shader limits now use the real
  shared binding budget. The 64 KiB production device supports 512 vectors
  per stage even when both shaders fill the shared block with disjoint
  padded scalar arrays. Both engines render at that boundary and reject
  one vector over it; a 16 KiB test device stays at 128 vectors per stage.
  The unchanged too-many-uniforms page finishes 5/5 on both engines. The
  separate packing page finishes at 172 passes and 18 failures: required
  constructor-heavy expressions still encounter the compiler node limit.
- 2026-12-11: The expression checker and emitter handle long arithmetic
  chains in source order, with separate bounds for total work and nesting.
  Both engines now finish the unchanged uniform-packing page at 181/181
  and retain the too-many-uniforms rejection at 5/5. GPU controls verify
  floating-point grouping, side-effect order and lazy branches in both
  ESSL profiles. The compiler passes 583 checks.
- 2026-12-11: WebGL 2 framebuffer blits move selected single-sample color,
  depth and stencil images on the GPU. Color copies honor scissor, filtering
  and the read/draw buffer selections; depth and stencil copies preserve the
  unselected aspect. The three unchanged scissor, color-mask and stencil
  pages finish 55 checks per engine. Physical controls verify signed and
  unsigned color, array and volume layers, and the crossing between GL FBO
  rows and top-first Canvas2D presentation. The mixed blit page passes 17
  checks before reaching the unimplemented multisample query. A protocol 16
  worker on each engine scales a selected unsigned color attachment into a
  second framebuffer, then reads back the exact integer pixel.
- 2026-12-11: Multisample renderbuffers use native sample counts for
  completeness, clears, draws and resolves. The selected device reports
  four samples for its supported formats. Both engines finish 105 checks
  over seven unchanged blit and multisample pages, including all 23 on the
  mixed blit page. Physical controls verify coverage masks, sRGB averaging,
  depth and stencil resolve including D32F+S8, and rejection without partial
  writes. The default drawing buffer remains single-sample. Hardware
  alpha-to-coverage requires a blendable attachment with alpha at slot zero.
  Both protocol 17 workers verify the typed sample query, real 4x allocation,
  and a resolve whose color changes with sample coverage.
- 2026-12-11: WebGL 1 exposes `EXT_frag_depth` through its native depth
  pipeline. Shader admission requires both context enablement and a GLSL
  extension directive; the linked shader cache distinguishes context
  extension state at compile time. Both engines finish all 27 checks on
  the enabled extension path and all seven on the WebGL 2 core page.
  Physical controls verify depth-dependent pixels, depthless targets, and
  recompilation without reusing an incompatible cached shader.
- 2026-12-11: ImageBitmaps requested without premultiplication retain
  straight RGBA through crops, flips and structured cloning, while Canvas2D
  keeps its premultiplied view. Both engines finish all 68 ImageData-to-bitmap
  and all 68 bitmap-to-bitmap texture pages, with 13,668 checks per family.
  A separate WebGL canvas source page still passes all 706 checks. The worker
  protocol distinguishes straight byte attachments from older unmarked
  premultiplied records, which the runtime continues to decode.
- 2026-12-11: Native fragment derivatives and `gl_FragCoord` follow GL
  window coordinates for both the top-first canvas and bottom-first
  texture framebuffers. The WebGL 1 derivative extension and WebGL 2 core
  hint share the same backend state. Each engine passes 79 assertions on
  the enabled derivative page, 502 and 252 on the two hint profiles, and
  66 and 11 on the fragment-coordinate pages. Physical controls cover X/Y,
  depth, reciprocal W, derivative sign and resize without extra bindings.
  Protocol 19 workers verify independent WebGL 1 and 2 hint state. The
  separate dEQP derivative groups still hit the watchdog.
- 2026-12-11: `WEBGL_depth_texture` uses the existing native depth images
  with WebGL 1 format admission and per-context enablement. Both engines
  finish all 414 checks on the enabled extension page, instead of its
  six-check absence path. The unchanged WebGL 2 attachment and feedback
  pages still finish 243 and 10 each. Physical controls exercise min/mag
  filtering, NPOT completeness, packed stencil and asymmetric rows. The
  extension is withheld without enabled full-precision float filtering or
  the required native depth attachment formats.
- 2026-12-11: WebGL 1 float and half-float textures use native storage and
  per-sampler filtering, with separate linear-filter extension gates.
  Both engines finish the unchanged float, half-float, float-linear and
  half-float-linear pages with 32, 74, 65 and 65 checks. The WebGL 2
  float-linear page finishes 129 checks on each. The feature-off device
  retains half-float linear filtering and full-float nearest. Float color
  attachment rendering and blending remain unqualified. Separate DOM-source
  wrapper pages stop before testing textures because their declarative body
  load handler does not run.
- 2026-12-11: ESSL input parameters accept explicit `in` and `const in`.
  Mutable parameters get separate local copies, preserving caller values
  and sequential evaluation. Exactly eleven previously stopped OGLES pages
  finish in both profiles on both engines: 44 completed runs and 620
  authored checks. Independent GPU controls verify copy-in, aliasing and no
  caller writeback. Wrong WebIDL types still throw; a real resource from
  another context still reaches GL validation.
- 2026-12-11: Parsed HTML body and frameset load handlers now share the
  owning Window's IDL handler slot and obey the document's scripting and
  source-list policy. Both engines finish all six previously stopped
  float and half-float source pages, at 493 checks for Canvas, 123 for
  Image and 227 for ImageData per precision. The two video pages now reach
  the media capability check and fail because `canPlayType` is unavailable.
- 2026-12-11: ESSL `out` and `inout` use independent function temporaries
  and write back only the selected lanes after return. Both engines verify
  side-effect order, nested dynamic indices, overlapping arguments, and
  masks in real GPU output. Nine unchanged OGLES groups still stop in both
  profiles, but each engine/profile executes four new passing checks before
  the next blockers: function prototypes or whole-structure comparison.
- 2026-12-11: Buffer uploads accept the raw ArrayBuffer form of
  `bufferSubData` while keeping ranges and compressed uploads view-only.
  Uniform-buffer queries preserve the requested indexed range across
  reallocations; actual draws and capture validate live backing. `VIEWPORT`
  returns current signed coordinates as an `Int32Array`. Both engines finish
  the unchanged indexed-state and uniform-block-size pages at five and 35
  checks. The nine primary Khronos transform-feedback pages finish all 459
  checks per engine. The larger dEQP capture and occlusion tests still hit
  authored harness timeouts without reporting a finish.
- 2026-12-11: ESSL resolves prototypes and fixed-size array parameters
  against checked definitions, lowers functions that return from all branches,
  and compares supported composite values component by component. All nine
  previously stopped OGLES groups now finish on both engines in both
  profiles: 36 completed runs and 596 authored checks. Separate GPU controls
  verify array copy-back, overload selection and structure equality.
- 2026-12-11: The matched D1 production census is sealed. Chromium, Firefox,
  and both native engines have all 3,823 records on the pinned import.
  The native before and after builds use the same Netrender 0.3.1 resolution
  and enabled hardware configuration. The [census](2026-12-10_webgl_conformance_census.md)
  separates ordinary passes, extension absence and other shorter paths,
  verifies seven WebGL 1 regressions on the frozen build, and records their
  later passing original tests separately. This is comparison evidence,
  not a release conformance verdict.
- 2026-12-11: Array varyings flatten into checked consecutive stage locations
  for raster and reflect whole arrays or explicit elements for transform
  feedback. Both engines verify real raster pixels and both packed capture
  layouts, including exact output order and untouched buffer ranges. The
  original generated selected-element case advances past the old array
  compile failure; Bole reaches 167 checks without a Khronos failure and
  Vano hits the outer watchdog without a result. Neither page qualifies.
- 2026-12-11: The full pinned transform-feedback manifest was measured on
  both engines before the varying-array fix. Each finishes the nine core
  Khronos pages, with the optional multiview page on its absence path.
  Twelve generated pages finish with the same stage-array compile failures;
  the remaining 17 report zero Khronos failures but hit a harness or driver
  deadline without a finish. The later varying-array controls establish
  correct pixels and capture data, not completion of the generated suite.
- 2026-12-11: ESSL lowers scalar geometric built-ins, Boolean vector
  comparisons and logical XOR. Thirty-nine of 40 runs of ten previously
  stopped stock shader pages now finish, with 487 passing checks and no
  resource stops. The remaining Vano WebGL 2 page panics in the native JS
  heap; it is not counted as a pass. Both engines pass eight separate GPU
  and language controls.
- 2026-12-11: Buffer store size and usage now come from live native state.
  The nullable and numeric overloads preserve the existing store on invalid
  input; shared typed views keep their destination ranges. Both engines pass
  all 74 checks on the original WebGL 1 and 2 buffer-source page. The separate
  readback page still differs on source overruns: the
  [Khronos specification](https://registry.khronos.org/webgl/specs/latest/2.0/#BUFFER_OBJECTS)
  requires `INVALID_OPERATION`, while the pinned fixture and both headed
  references expect `INVALID_VALUE`. The native error remains unchanged.
  Matching protocol 20 workers verify the metadata and nullable-source error.
- 2026-12-11: WebGL 2 integer vertex inputs retain raw signed and unsigned
  values through generic attributes, VAO fetch, shader reflection, and GPU
  capture. Six unchanged vertex and readback pages finish all 2,712 checks
  on each engine. Real indexed and nonindexed draws and packed capture
  distinguish `16,777,217` from its rounded float representation. Two
  unchanged WebGL 1 float-pointer and raster controls also pass. Matching
  protocol 21 workers verify both integer pointer and generic values.
- 2026-12-11: `gl_FrontFacing` uses native face state under the selected
  framebuffer's row convention. `gl_DepthRange` uses the current clamped
  draw range in raster and transform-feedback shaders; active fields are
  queryable without writable uniform locations. Both engines pass all
  12 runs of the three unchanged OGLES pages and seven independent GPU
  controls per engine.
- 2026-12-11: An AMD Vulkan diagnostic reproduced the generated capture
  timeout and timed ten real 128-by-128 image pairs with the original JS
  pixel comparator. That comparator used 97.5% of measured phase time on
  Bole and 99.3% on Vano. Even removing all measured non-comparison phases
  would not close the observed gap. The diagnostic does not qualify the
  generated pages or measure every cause of their deadlines.
- 2026-12-11: Shader resource constants and context queries use the same
  selected attribute, varying and texture-unit capacities without changing
  valid sparse attribute locations. Two unchanged OGLES constant pages
  finish eight runs and 136 checks across both engines and profiles.
  Physical controls verify that location 15 works on the 16-location device.
  Eight simultaneous attributes draw on
  the selected renderer; nine link but fail to draw because it still uses
  one native vertex stream per attribute under an eight-buffer limit.
  That simultaneous-stream limit is addressed in the later vertex-input entry.
- 2026-12-11: `POLYGON_OFFSET_FILL` uses native depth bias on filled
  triangles without affecting lines or points. The original polygon-offset
  page finishes all ten checks in both profiles on both engines. Native
  controls cover D16 and D32F writes, depth ordering and context restore.
  Queries retain fractional units, while the native constant uses integer
  depth units. Shader-visible offset without an active depth test remains
  unqualified. Protocol 22 workers verify factor, units and enable state.
  D2 also remains open because `DITHER` is queryable but neither draw nor
  clear consumes its state.
- 2026-12-11: ESSL handles comma sequences, constant-expression array
  bounds, local nominal structs and global declaration lists. The scoped
  OGLES compile/link probe accepts 1,579 of 1,580 expected-positive pairs.
  The unchanged `CorrectFull` shader now parses and typechecks but still
  exceeds enabled stage resources and reaches an unsupported ESSL 1.00
  vertex uniform-index path. This compiler probe is not a page pass count.
- 2026-12-11: The [separate D4 sweep](2026-12-10_webgl_conformance_census.md#later-d4-texture-sweep-2026-12-11)
  records both native engines on the same 924-case intersection and splits
  the 104 authored integer cases by source. Both engines close all 68
  canvas-subrectangle pages. SVG and video source support, Canvas-family
  failures on Vano, and remaining texture regressions keep D4 open.
- 2026-12-11: Explicit `textureSize` queries read legal mip dimensions
  independently of the minification filter, without widening native sampling
  views. Both engines verify the 3D PBO-upload shape and a disjoint attached
  mip on native pixels. The unchanged mip-level page gains the immutable
  nonzero-base size check on both engines and still has six separate
  mip-generation or partial-level failures. The broad D4 journals stay frozen.
- 2026-12-11: Mip generation filters volume depth and preserves independent
  array layers. An AMD Vulkan readback of slices 0, 64, 128 and 192 yields
  32 and 160, then 96; the same array keeps four distinct values. Mutable
  chains now honor the effective base, bounds, missing levels, cube-face
  updates and WebGL 1 power-of-two rules. WebGL 1 exposes
  [OES_fbo_render_mipmap](https://registry.khronos.org/webgl/extensions/OES_fbo_render_mipmap/)
  through the catalog and validates enablement before accepting nonzero
  attachments. WebGL 2 has this behavior in core.
- 2026-12-11: The private size table previously reduced the downlevel
  stage block count from 11 to 10 even without a query. Both engines
  again draw with 11 user blocks and a default block. With the default
  block and a size table, ten user blocks link and eleven exceed the
  device budget. This is still a resource limit, not full WebGL 2 support.
- 2026-12-11: The shared Canvas decoder handles static UTF-8 SVG via
  `resvg` for SVG MIME responses and Blobs. It retains origin checks,
  caps output dimensions before allocation, uses premultiplied pixels
  directly and disables nested image resolution. Both engines now finish
  the [68 D4 SVG and 16 shared runs](2026-12-10_webgl_conformance_census.md#focused-mip-and-svg-follow-up-2026-12-11)
  with matching Chromium counts. This does not qualify SVG animation,
  text, embedded images or video sources.
- 2026-12-11: Both engines now finish all 38 reached assertions on the
  mip-level page and all 3,265 on immutable feedback. The focused
  23-entry check has 19 passes at or above Chromium's counts and four
  shorter passes on each engine. The earlier Vano WebGL 2 texture-size
  stop remains recorded separately. D4 remains open.
- 2026-12-11: Vertex inputs now honor the 16 advertised locations on the
  eight-buffer device. Interleaved attributes share native buffer slots,
  current values share a zero-stride slot, and excess independent arrays
  are packed by vertex or instance rate. At this point converted GPU-written
  inputs could require a readback. Matrix columns get consecutive VAO indices
  while the API reflects one matrix. Raster and transform feedback use
  the same source checks and conversion rules. Both engines verify
  16 simultaneous locations, indexed and instanced pixels, fragmented
  matrix placement, exact integer data, and reuse of captured columns
  on AMD and NVIDIA Vulkan devices.
- 2026-12-11: The owning profile sets the token and location-name limits
  ([WebGL 1](https://registry.khronos.org/webgl/specs/latest/1.0/): 256;
  [WebGL 2](https://registry.khronos.org/webgl/specs/latest/2.0/): 1,024),
  including ESSL 1.00 shaders in a WebGL 2 context. The compiler checks
  expanded tokens. Bind and lookup check complete names, including
  nested uniform paths. The [focused comparison](2026-12-10_webgl_conformance_census.md#vertex-attributes-and-location-lengths-2026-12-11)
  improves from 42 to 51 of 51 original entries per engine.
- 2026-12-11: W7 admits
  [WEBGL_lose_context](https://registry.khronos.org/webgl/extensions/WEBGL_lose_context/)
  for both profiles through the core catalog. `LoseContext` is the final
  dispatch to one backing handler. The worker owner retires its matching
  entry as well. The original context keeps its slot and extension object.
  Restoration requires a completed, canceled loss event and an explicit
  request. It runs as a later task, with fresh resources, creation
  attributes and the current canvas dimensions. Device recovery retries a
  suspended restoration without overriding a simulated loss.
- 2026-12-11: The loss pages also exercise WebGL 2 sampler objects and
  program validation. Per-unit sampler bindings override sampling state
  for completeness, native filtering and integer addressing. The texture
  still owns the mip range. Program validation and draw share the active
  sampler-unit conflict check. A lost canvas used as an upload source is
  distinct from an unavailable image and raises `INVALID_OPERATION`.
  The [W7 comparison](2026-12-10_webgl_conformance_census.md#context-loss-and-restoration-2026-12-11)
  reaches both browser counts on all 12 loss entries and recovers six
  transform feedback checks per engine. Extension enumeration still runs
  short in both profiles. W7 remains open.
- 2026-12-11: Draw-state review, applying W1 and W6. The backend catches
  native allocation errors before using the handle and reports
  `OUT_OF_MEMORY` through the existing GL error channel. The store-size
  limit and negative sizes have separate error paths. Client subdata and
  known buffer copies maintain the CPU mirror; GPU writes invalidate it.
  Unaligned patches preserve just the edge bytes. Explicit readback and
  validation that needs unknown index data can still wait on the GPU.
- 2026-12-11: Sampling views, including assembled mutable mip chains and
  depth projections, survive repeated draws. Uploads, copies, mip
  generation, framebuffer writes and lifetime changes invalidate them.
  Completeness and feedback checks precede lookup. Each linked program
  reuses uniform storage, sampler companions and the current raster and
  capture bind groups. Changes update bytes or replace affected bindings.
- 2026-12-11: A compute gather reads GL stores directly for capture and
  WebGL 2 vertex conversion. Each dispatch binds one source and one
  destination, with aligned windows for large stores. Capture reuses
  scratch buffers and keeps packed output and GPU scatter to four ranges.
  Discard still validates sources but skips raster packing. The
  [draw-state checks](2026-12-10_webgl_conformance_census.md#draw-state-review-2026-12-11)
  cover reuse, invalidation and chained capture. The extension catalog
  and frozen census are unchanged.
- 2026-12-12: Draw-state follow-up (W1, W3, W6). Native validation errors
  inside dispatch and allocation scopes report `INVALID_OPERATION`; allocation
  failure reports `OUT_OF_MEMORY`. The render host owns a `WebGlDevice`
  shared by its contexts. Its aggregate limit on live logical WebGL buffer
  and texture stores defaults to the device's single-buffer limit and can be
  changed with `WebGlHost::set_webgl_memory_limit(bytes)`. A failed replacement
  keeps the old store. Driver heaps, in-flight backend storage after release,
  pipelines, CPU mirrors and other renderer clients are outside this count.
  A process-wide lookup by wgpu device equality proved wrong in parallel tests:
  independently created instances reused device IDs.
- 2026-12-12: Linked shader text and reflection are shared across draws.
  A context queues up to 64 command buffers, including vertex gather and
  feedback. Uniform changes use distinct upload ranges and ordered copies.
  Queue access, observation of the canvas, fences and explicit flush/finish
  drain pending work. Render passes remain distinct. Scissored and masked
  clears reuse pipelines. Discard suppresses explicit clears after validation,
  while presentation still initializes the next drawing buffer.
- 2026-12-12: First bind types buffers in both profiles. Each link owns one
  native location ID per resolved uniform slot; relinking retires the IDs
  even on failure. JS wrappers remain distinct. Stage-specific sampler
  visibility and one shared integer state table allow 16 units per stage
  and 32 combined on the tested device. The JS constants extend through
  `TEXTURE31`. See the [follow-up checks](2026-12-10_webgl_conformance_census.md#draw-state-follow-up-2026-12-12).
- 2026-12-12: W7 adapter and enumeration follow-up. Production creation
  and recovery use the owning adapter's downlevel flags as well as the
  enabled device features. Device-only callers conservatively omit the
  flag-dependent names. Both profiles now have paths for anisotropy, depth
  clamp, polygon offset clamp, polygon mode, BPTC, translated shader source,
  half-float color and float blending. Float color is named
  `WEBGL_color_buffer_float` in WebGL 1 and `EXT_color_buffer_float`
  in WebGL 2. Only the latter requires packed R11F_G11F_B10F rendering.
  The separate debug renderer identity remains opt-in.
- Float attachment permission is checked at use, including for images
  allocated before extension activation. Typed reads, copies and clears
  preserve native float values. Extension methods use the receiver's
  context and generation. The [served comparison](2026-12-10_webgl_conformance_census.md#adapter-extensions-2026-12-12)
  distinguishes enabled checks from missing branches. W7 remains open.
- 2026-12-12: WebGL 1 `WEBGL_draw_buffers` reuses WebGL 2 framebuffer
  routing, with extension-owned selectors and limits. The ESSL 100
  compiler keeps the context capability distinct from the shader directive.
  It exports indexed colors or broadcasts `gl_FragColor` at every exit
  from main. Static writes to both remain an error. `EXT_shader_texture_lod`
  uses the existing explicit LOD and gradient operations, including
  projected coordinates. See the [G5 capability matrix](#w7-capability-matrix-2026-12-12)
  and [served checks](2026-12-10_webgl_conformance_census.md#legacy-draw-buffers-and-explicit-lod-2026-12-12).
  W7 remains open.
- 2026-12-13: Added the matched hardware comparison and review briefs.
  Queue entries describe proposed work, not merged fixes.
