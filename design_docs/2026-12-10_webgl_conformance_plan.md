# WebGL conformance plan (2026-12-10)

**Status (2026-12-14): in progress.** The D1 matched production census is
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
- **W11. Lane V covers `crates/vano` alongside `script-engine-nova` (2026-12-13).**
  `vano` (`C:/Users/mark_/Code/crates/vano`) is our fork and is in scope when
  Vano panics originate inside `nova_vm` (including `element_array.rs`
  `unreachable!()` and `0x2000_0000` 29-bit tagged-index panics). Lane V
  verifies VM fixes in an isolated `vano` worktree (`Code/worktrees/vano-webgl`,
  target `C:/t/cargo-targets/vano-webgl`) against Genet before landing on
  `vano` `main` and `genet` `main`.
- **W12. Multi-attachment host store budget, resize drop-before-allocate and LRU context eviction (2026-12-13).**
  Replace `WebGlDevice`'s single-buffer (`max_buffer_size`, 256 MiB) default
  cap with a separate configurable host WebGL store budget sized to fit
  multiple max-dimension attachments on desktop (at least 1 to 2 GiB, tunable
  via `WebGlHost::set_webgl_memory_limit`). Drop old default-framebuffer
  attachments before allocating replacements on resize, and evict (lose) the
  oldest live context(s) LRU when live contexts on a host exceed a configurable
  cap (default 16).
- **W13. Linux fontconfig alias and scalable-outline fallback in Lane T (2026-12-13).**
  Lane T owns `components/genet-fonts`, `components/genet-canvas2d` and
  `support/patches/fontique` alongside
  `components/script-runtime-api/{canvas,webgl/texture-sources.js}` and
  `components/webgl-wgpu/webgl/texture_images` to resolve un-installed
  fontconfig family aliases (such as `'20pt Arial'`) and select scalable
  outline fallback faces on Linux. `<video>` and `HTMLMediaElement` decoding
  stay out of scope for Lane T as an open media dependency.
- **W14. Hermetic served census and reference-matched absent-extension scoring (2026-12-13).**
  Served conformance runs block or fail fast on outbound non-WPT internet
  fetches (such as `https://get.webgl.org/...` in `readPixelsBadArgs.html`)
  rather than hanging on external network timeouts. In `webgl_census.py`,
  `pass_coverage` treats an `absent_extensions` page whose passing check count
  reaches at least Chromium's count as a reference-matched absent pass rather
  than a Genet gap. Frozen `review-20261213/*.list` triage files stay intact as
  historical audit inputs while the briefs route misclassified cases to their
  code owners.

Added 2026-12-28: WebGL 1 and 2 later run in the page GPU helper beside WebGPU
([page processes](2026-12-28_page_processes_plan.md) D4, P4). W1 to W14 stand, and
the conformance work here carries over. Keep new commands plain data (W2), and
keep `webgl-wgpu` free of assumptions that its device is the host's.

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

**Status: reviewed changes from A, V, E, M and T.** W14 landed in Genet
`3527c4e6d5f`, the 11 shader losses in `14a4640da15` and the shared key
prefix fix in Vano `9258c680`. These do not close the entire lanes.
Use the [served checkpoint corrections](2026-12-10_webgl_conformance_census.md#first-review-wave-2026-12-13)
with the frozen briefs, especially for A, J and D. These apply W1 to W14 and
D1 to D6. The [matched census](2026-12-10_webgl_conformance_census.md#matched-linux-hardware-2026-12-13)
is a frozen triage work list (`9a669e222b0` versus `9a7e86910fb`), not a verdict
on current `main`. Send one heading below **together with the shared brief**. A
owns measurement and hermetic scoring. The other letters start from frozen
intake lists and route cross-boundary cases to the proven code owner.

### Dispatch and review

Apply the [second review findings](2026-12-10_webgl_conformance_census.md#second-review-wave-2026-12-14)
to the original briefs below. Keep the existing priority and file ownership:

- A's diagnostic replay separates CPU-bound assertion loops from time
  in the production handler. D can take `draw/random`, `buffercopy`
  and `referencecontext` as CPU work. Track the two uniform API panics
  at Naga's SPIR-V layout lookup separately from JS execution speed.
  Preserve the independent WPT timeout on `fbo_4_samples`.
- M recovered the four host losses and the eight Wasm upload cases.
  Release and worker timeouts, multisample and uninitialized rendering
  watchdogs, context attributes and API gaps remain separate findings.
- V's 90-page inventory on T-PC still has three GC panics. Keep the 41
  cross-adapter cases separate until S-PC repeats them. Route the 25
  exposed font failures to T and the `fbo_4_samples` timeout to A/D.
- E's remaining 91-case selection includes valid shaders that fail in
  lowering. Coordinate `gl_PointCoord` with G's point expansion before
  modifying that interface. The isolated Vano control had 16 failures per
  reserved-word page. E now validates reserved identifiers, standalone
  and qualified invariance, pragma scope and ESSL 1.00 link agreement.
  The [O-PC replay](2026-12-10_webgl_conformance_census.md#essl-invariance-and-reserved-words-2026-12-14)
  passed 10/12 cases per engine, including both reserved-word profiles.
  G's [point raster replay](2026-12-10_webgl_conformance_census.md#point-rasterization-2026-12-14)
  subsequently closed the two remaining invariance cases on O-PC.
  The initial shader changes do not grant a shared compiler claim to D or G.

| Priority | Send | Why now | Conflict or release condition |
| --- | --- | --- | --- |
| 1 | A. Account for lost time | Separate blocked calls from JS-bound work; fix W14 hermeticity and `pass_coverage` | Owns runner, served fetch boundary, watchdog and scorer only. D, J and X consume its changes. |
| 2 | V. Vano failures | 90 `nova_vm` panics contaminate graphics comparisons | Owns `components/script-engine-nova/` and `Code/crates/vano` (W11). Route JS WebIDL faults to J. |
| 3 | E. Shader legality | 11 repeatable regressions across ESSL 100 and 300 | Owns `components/webgl-essl/`. Serialize shared compiler edits with D, G and X. |
| 4 | M. Resource lifetime | 4 losses from the 256 MiB host cap, resize overlap and 50-context loop | First available slot. Exclusive on host registry and `webgl/{allocation,lifetime,presentation}` (W12). |
| 5 | D. dEQP execution | 621 joint gaps plus `no entry found for key` panics | Release by measured cause after A; serialize `webgl-wgpu` root/submodule splits with M, T, X and G. |
| 6 | T. Texture sources | 68 Linux `'20pt Arial'` Canvas failures share one fontconfig/outline path | Can run while D is blocked. Owns `genet-fonts`, `genet-canvas2d`, `support/patches/fontique` and texture sources (W13). |
| 7 | J. JS binding errors | Worker `DataView` clone and true WebIDL vs GL error checks | Owns `script-runtime-api/webgl/` and `{structured_clone,worker_wire}.rs`. Route non-binding `J-joint` cases to E, G or D. |
| 8 | X. Adapter coverage | Rebaseline after `57966237500`, `350b1af3bab` and W14 scorer parity | Start read-only inventory independently. Serialize catalog, query and shader changes with G, J and E. |
| 9 | G. Remaining GL behavior | Finish state-dependent pixels, point sprites, `invalidateFramebuffer` and API checks | Own remaining `webgl-wgpu` modules by explicit claim. Queue behind D or M on overlap. |

Open A, V and E together **only with three free slots**. Queue the rest;
count active subagents, background builds and test runs together, maximum three
per agent (a coordinator running three active lanes has zero free background
build slots until a lane pauses at a checkpoint). Never stop a running job to
free a slot. One owner per file and one timed GPU run per adapter at a time.
The reviewer owns integration, the shared `webgl-api` command contract, the
capability matrix, this plan and the census record. A requested shared edit
returns with a failing command or page, the proposed contract change and the
current file owner. Reassign it once.

### Shared brief to send with every lane

> Implement only the named lane, under review. Apply W1 to W14 (W1: "One
> implementation, state in the backend." W2: "One command type across the
> seam." W3: "One context, two profiles." W8: "Two reference browsers.").
> Keep the production `WebGlHost`, the dependency-free W5 types and one
> dispatch path. Work in an isolated collision worktree at
> `Code/worktrees/genet-<letter>` with its own dedicated target directory
> `CARGO_TARGET_DIR=C:/t/cargo-targets/genet-<letter>` (or per-worktree
> equivalent on Linux peers; for Lane V's VM work, `Code/worktrees/vano-webgl`
> and `C:/t/cargo-targets/vano-webgl`). Never share `CARGO_TARGET_DIR` across
> worktrees. Return a tested diff for review rather than pushing unreviewed
> changes to `main`. Cap active tasks plus background jobs at three.
>
> **Locks and 600-line ceiling:** `Cargo.lock` is untracked and gitignored
> (D139). Build your unmodified `pre` runner before the first edit and your
> `post` runner against the same local `Cargo.lock`, reporting its SHA-256;
> never commit `Cargo.lock` or add `--locked` to tracked scripts. Owned source
> files have a hard **600-line ceiling** (`line-ceiling.toml`). Many WebGL
> files sit right below 600 lines (`webgl-api/src/lib.rs` 600,
> `webgl-wgpu/webgl.rs` 599, `webgl/commands.rs` 598, `webgl/formats.rs` 598,
> `webgl/bootstrap.js` 597, `webgl/texture_images.rs` 597, `webgl/dispatch.rs`
> 595, `webgl-essl/reflect.rs` 595, `shader/tests.rs` 592,
> `canvas2d_context.js` 588, `webgl/uniforms.rs` 585, `webgl-essl/parse/expr.rs`
> 584, `webgl-essl/lib.rs` 581). Extract submodules under your owned module
> rather than exceeding 600 lines or colliding on `webgl.rs` and `dispatch.rs`.
>
> **Checkpoint 1, before edits:** identify the integration base and any
> simultaneous owners. Rerun the assigned losses, a representative failing case
> per distinct signature and adjacent passing controls on that base. Report the
> first divergent value or stage and the exact files claimed. Several frozen
> `9a669e222b0` cases moved in later `main` commits (`57966237500`,
> `350b1af3bab`); if a failure is already resolved on `HEAD`, retain the
> control and move on. Return multi-option forks involving semantics, an
> unowned repository, device limits or settings to Mark with concrete numbers
> before choosing. Stop on an ownership collision.
>
> **Checkpoint 2, before integration:** submit one causal change at a time.
> Include a failing-before test, an invalid or negative control that still
> fails as expected, and passing owner crate tests. Replay the affected slice
> on both engines, list remaining open cases in that slice and distinguish a
> newly exposed downstream failure from a regression. Include a screenshot
> when a visible rendering path changes. State adapter, base commit, local
> `Cargo.lock` SHA-256 and commands run, omitting ceremonial manifests. Never
> inflate a timeout, suppress a panic, fake extension support or edit a
> vendored conformance page to get green.

Inputs: from `Code/testing/genet/webgl-linux-2026-12-12/review-20261213/`,
for each intake lane take `<letter>-joint.list`, `<letter>-losses.list` and
`<letter>-other.list` (kept frozen as historical triage inputs under W14).
A uses `A-crosscheck.list` instead. Losses are a priority subset. The `other`
list is diagnostic outside the two-browser joint-pass set. `cases.csv` maps
all 3,823 manifest entries to hosts and outcomes.

Build the [served runner](../ports/genet-wpt/upstream/webgl_census.py) inputs
with `cargo test --release -p genet-wpt --no-default-features --features webgl-tests,image-decode --no-run`
and `cargo build --release -p genet-worker` (note: package `genet-worker` in
`components/genet-worker-process` produces binary `genet-worker-process` /
`genet-worker-process.exe` for `--worker-helper` and `GENET_WORKER_HELPER`).
`webgl_census.py run --match` filters by substring rather than list file. For
an exact list batch, run the ignored Rust test `webgl_census::webgl_conformance_census`
with `GENET_WEBGL_CENSUS_LIST` (`profile<TAB>relative_path`),
`GENET_WEBGL_CENSUS_OUT`, `GENET_WEBGL_CENSUS_ENGINE`,
`GENET_WEBGL_CENSUS_SERVER_BASE`, `GENET_WEBGL_CENSUS_DEADLINE` (90 for scored
comparisons, 105 external watchdog) and `GENET_WORKER_HELPER`. Without
`GENET_WEBGL_CENSUS_SERVER_BASE` the Rust test falls back to disk mode and
cannot qualify a lane. Use fresh output paths per build, engine and selection;
never append diagnostics into a sealed journal.

### A. Account for lost time

**Owner:** `ports/genet-wpt/src/webgl_census.rs`, `ports/genet-wpt/src/webgl_census/`,
`ports/genet-wpt/src/net.rs` (served WPT outbound boundary only) and
`ports/genet-wpt/upstream/webgl_census.py`. W1, W8, W14, D1, D6.
`run_worker` currently watches journal byte size while the worker emits only
`start` and a terminal record, so a 105-second watchdog kill cannot separate a
blocked GPU/worker call from a slow JS page.

- Replay `A-crosscheck.list`: under `deqp/`, run
  `functional/gles3/buffercopy` (both hang),
  `framework/opengl/simplereference/referencecontext` (Bole returns, Vano hangs),
  `functional/gles3/draw/random` (stop versus hang),
  `functional/gles3/uniformapi/random` (panic) and
  `data/gles3/shaders/conditionals` (clean), alone and in sequence.
- Implement W14 in the runner and scorer:
  1. In `webgl_census.py` `pass_coverage`, when `absent_extensions` is
     non-empty and `ref_verdict(chromium) == "pass"` with
     `report["pass"] >= chromium["pass"]`, classify the result as
     reference-matched absent parity rather than a Genet gap (fixing the 6
     false `X-joint.list` gaps, including WebGL 2
     `ext-disjoint-timer-query.html` at 3/3 checks, ASTC, PVRTC and
     `webgl-render-shared-exponent`). Keep genuine capability shortfalls (such
     as WebGL 1 `ext-disjoint-timer-query.html` at 3 vs 73) flagged as
     `extension-absent`.
  2. In served census runs, reject outbound non-WPT internet fetches
     immediately (such as `https://get.webgl.org/...` in
     `readPixelsBadArgs.html`, which hung during S-PC's network outage).
     On `web-platform.test` there is **no** local fallback after rejection.
     For all six affected HTML files (11 profile-page pairs), give both
     Genet and the headed references the fixture's own `imgUrl` option,
     pointing to its matching image on the alternate WPT origin. Preserve
     the literal localhost path. Verify image taint, deliberate local 404s,
     redirect rejection and configured WPT origins/subdomains.
- Add opt-in bounded diagnostics outside the scored journal: engine, profile,
  path, attempt, elapsed monotonic time, last completed stage, scheduled work
  and Khronos assertion count. Sample an unresponsive worker externally.
  Separate pure JS-interpreter time (such as the 2026-12-11 JS pixel-comparator
  loop taking 97.5% on Bole and 99.3% on Vano) from `webgl-wgpu` submit/poll/map
  waits. Diagnostic writes must never reset the page watchdog.
- Exercise a stalled worker, progressing callback storm, missing reporter,
  late WPT failure, outbound external URL rejection and child kill after start.
  Prove one terminal outcome on resume and keep host OOM distinct from GL
  errors. **Done:** land W14 scorer and hermetic-fetch fixes with unit tests,
  classify every hang family in `A-crosscheck.list` (and representative dEQP
  hangs) as GPU stall, worker stall or JS/CPU-bound execution, and hand D
  reproducible boundaries.

### V. Vano failures

**Owner:** `components/script-engine-nova/` (Genet's `genet-vano` adapter) and
`C:/Users/mark_/Code/crates/vano` (`nova_vm`), plus their tests. W2, W3, W11,
D3 to D5. All 90 Vano panics in `V-joint.list` and `V-other.list` carry two
`nova_vm` signatures: 84 hit `"internal error: entered unreachable code"`
(zero non-module parameterless `unreachable!()` calls exist in
`script-engine-nova`, versus the `ElementArrayKey` growth/descriptor arms in
`crates/vano/nova_vm/src/heap/element_array.rs`, previously seen at line 2943)
and 6 (including both V losses, `1:conformance/uniforms/gl-uniform-arrays.html`
and `2:conformance/textures/misc/texture-active-bind-2.html`) hit
`"index out of bounds: the len is ... but the index is 536875..."`
(`0x2000_0000 + offset`, an unmasked 29-bit tag bit in `nova_vm` heap/key
indexing). Also include the intermittent GC mark-bitmap panic at
`heap_bits.rs:101` (`ext-color-buffer-half-float` `Float32Array` iterator
construction).

- Work in isolated checkouts (`Code/worktrees/vano-webgl` with
  `C:/t/cargo-targets/vano-webgl`, tested from `Code/worktrees/genet-V` via a
  temporary local Cargo patch that is removed before committing `genet` once
  `vano` `main` is pushed).
- Capture backtraces on `gl-uniform-arrays.html`, `texture-active-bind-2.html`
  and representative `unreachable!()` pages (`tex-image-with-format-and-type`,
  `multisample/fbo_4_samples`, `textures/canvas/*`), fresh and under GC
  pressure. Check both `nova_vm` internal descriptor/element-array transitions
  and `script-engine-nova` scoped handle rooting across callbacks, typed-array
  view offsets and re-entry.
- Route shared `no entry found for key` panics (`uniformapi/*`) to D and JS
  WebIDL conversion bugs to J. **Done:** land standalone regression tests in
  `vano` (and `genet-vano` where adapter rooting participates), recover both V
  losses, eliminate all 90 panics across `V-joint.list` and `V-other.list`, and
  replay the 25 panicking `T-font.list` Canvas pages and D overlaps so residual
  graphics verdicts are recorded cleanly.

### E. Shader legality

**Owner:** `components/webgl-essl/` (`lex`, `preprocess`, `parse`, `check`,
`validate`, `lower`, `reflect` and `tests`). W1, W3, D3, D5. Watch the 600-line
ceiling on `webgl-essl/lib.rs` (581), `parse/expr.rs` (584) and `reflect.rs`
(595). Work from `E-losses.list` (11 regressions) first, then classify and fix
`E-joint.list` (94 cases, plus the 6 `gl_PointSize` / `gl_PointCoord` cases
misrouted into `J-joint.list` if their front-end lowering is missing).

- Fix all four regression families in `E-losses.list`:
  1. Unexpanded `#define` token-length validation at ESSL 100 and 300 limits
     (`shader-with-257-character-define.html` at 256/257 and
     `shader-with-1025-character-define.html` at 1024/1025), covering macro
     names, unreferenced macro bodies and expanded tokens alike.
  2. Reject `attribute` arrays in ESSL 100 (`shader-with-attrib-array.vert.html`,
     Appendix A section 5) while keeping `varying`, `uniform` and local arrays
     legal.
  3. Reject ESSL 100 ternary `?:` operands whose type is an array or a struct
     containing an array, directly or nested (`ternary-operator-on-arrays.html`).
  4. Reject all four ESSL 300 `conformance2/glsl3/forbidden-operators.html`
     cases: ternary `?:` on structs containing arrays, sequence `,` operator on
     arrays, sequence `,` operator on structs containing arrays, and sequence
     `,` operator with `void` operands (verify whether ESSL 300 sequence `,`
     forbids array/void operands at compile/link per the spec and fixture).
  5. Extract and fix the 2 expected-fail shader pairs in
     `ogles/GL/build/build_041_to_048.html` and 1 in `build_145_to_152.html`.
- Add paired positive/negative compiler tests and link through production;
  retain legacy loop, scoping, conflicting-output, `invariant`, draw-buffer and
  LOD controls from `350b1af3bab`. **Done:** restore all 11 E losses on both
  engines, classify remaining `E-joint.list` cases by compiler stage and land
  verified front-end fixes without breaking reflection or draw pixels.

### M. Context, surface and memory lifetime

**Owner:** `components/genet-render-host/src/webgl.rs` and `src/webgl/`,
`components/webgl-wgpu/lib.rs` (`WebGlCanvas::resize`),
`components/webgl-wgpu/webgl/{allocation, allocation/budget.rs, lifetime.rs, presentation.rs}`
and their tests. W1, W3, W12, D2 to D5. Watch `webgl-wgpu/webgl.rs` (599 lines)
and `webgl/dispatch.rs` (595 lines).

- Apply W12 to recover all 4 M losses (`1` and `2`
  `context-creation-and-destruction.html` stopping after 7 contexts, and `1`
  and `2` `rendering-stencil-large-viewport.html` failing with `OUT_OF_MEMORY`):
  1. `WebGlDevice::from(wgpu::Device)` currently sets the host-wide aggregate
     texture+buffer cap to `device.limits().max_buffer_size` (256 MiB), which
     cannot hold even one `max_texture_dimension_2d` color+stencil pair
     (`8192x8192` = 512 MiB; `16384x16384` = 2 GiB). Replace that default with
     a configurable multi-attachment host WebGL store budget (sized to admit
     multiple max-dimension surfaces on desktop, while preserving
     `WebGlHost::set_webgl_memory_limit(bytes)` for constrained-budget tests).
  2. In `WebGlCanvas::resize`, release old default-framebuffer color, depth and
     presented textures before allocating large replacements (while keeping a
     valid fallback or context loss if replacement allocation genuinely fails).
  3. Add configurable LRU oldest-context eviction (`lose_context` and backing
     store release) in `WebGlHost` when live contexts exceed the per-host cap
     (default 16), and ensure page teardown in `webgl_census` drops dead
     document contexts rather than leaking leases across a shard.
- Separate JS/Wasm backing memory from GPU leases. Check offset plus size
  before view materialization and command copies. Bound the 2 GiB / 4 GiB Wasm
  reproducers (`bufferdata-2gb-in-4gb`, `buffersubdata-4gb`,
  `teximage2d-2gb-in-4gb`, `texsubimage2d-4gb`) in a child/limited process so a
  reproducer never OOM-kills the desktop host.
- **Done:** restore all 4 M losses on both profiles and engines, preserve
  `WebGlDevice::live_bytes` accounting and constrained-limit unit tests, replay
  `multisample-corruption`, `uninitialized-test-2` and reduced/full Wasm cases,
  and coordinate any `vano` Wasm heap faults with V.

### D. dEQP execution

**Owner:** `components/webgl-wgpu/webgl/` at the boundary A identifies
(`uniforms.rs`, `programs.rs`, `programs/`, `lifetime.rs`, `queue.rs`,
`draw.rs`, `readback*`, `sync.rs`, `queries.rs`, `feedback*`, `samplers*`,
`framebuffers/blit*`). W1, W6, W9, W10, D2, D5. Watch the 600-line ceiling on
`webgl.rs` (599), `formats.rs` (598), `texture_images.rs` (597), `dispatch.rs`
(595), `uniforms.rs` (585) and `programs.rs` (552); serialize root module edits
with M, T, X and G.

- Fix the `no entry found for key` panics on `deqp/functional/gles3/uniformapi/value_initial.html`
  and `uniformapi/random.html` (shared across Bole and Vano). On the RTX
  Vulkan replay, both engines' `random` panic is in Naga 30.0.2's SPIR-V writer,
  `back/spv/block.rs:641`, indexing `std140_compat_uniform_types` during
  matrix loading. Trace the emitted uniform type, layout and access path
  with E; establish the other sites from their own backtraces. Audit unchecked
  `HashMap` indexing (`self.programs[&...]`, `self.shaders[&...]`) in
  `uniforms.rs:79`, `lifetime.rs:11`, `programs/commands.rs:41,57,65,97` and
  `feedback*.rs` across deleted, relinked, inactive and array uniform locations
  without silently inventing default values where GL specifies
  `INVALID_OPERATION`.
- Using A's classification of the 278 Bole and 443 Vano dEQP hangs, separate:
  1. True `webgl-wgpu` stalls or quadratic command/submit/readback patterns
     around `queue.rs`, `draw.rs`, `readback`, `sync.rs` and `queries.rs` (fix
     batching, redundant GPU polls or readback copies directly).
  2. Engine-only Vano divergence (116 pages where Bole returns a verdict and
     Vano hangs: coordinate with V).
  3. Pure JS-interpreter throughput limits on massive generated pages (such as
     the 2026-12-11 JS pixel comparator taking 97.5% on Bole and 99.3% on
     Vano): record measured phase times honestly without inflating the 90s/105s
     scored deadline.
- Replay texture filtering/shadow, matrix/operator, framebuffer blit and
  generated transform-feedback groups as independent slices. **Done:** eliminate
  all backend panics and `webgl-wgpu`-caused stalls on the unchanged 90s/105s
  budget, report remaining JS-throughput timeouts explicitly with A's phase
  evidence, and verify ordered read-after-write, GL row zero, exact integer
  sampling and four-output GPU transform feedback.

### T. Canvas, media and texture sources

**Owner:** `components/genet-fonts/`, `components/genet-canvas2d/`,
`support/patches/fontique/`,
`components/script-runtime-api/{canvas,webgl/texture-sources.js}` and
`components/webgl-wgpu/webgl/texture_images*`. W9, W10, W13, D4. Watch
`webgl/texture_images.rs` (597 lines), `texture_images/tests.rs` (580 lines)
and `canvas/canvas2d_context.js` (588 lines).

- The [W13 replay](2026-12-10_webgl_conformance_census.md#linux-canvas-text-2026-12-14)
  closes the Linux font subset on T-PC. Windows DirectWrite revalidation,
  other texture sources and the D4 matrix remain open. The diagnosis below
  describes the frozen intake, before changes to Fontique, Parley and Genet.
- Start with `T-font.list` (68 `conformance2/textures/canvas/` cases, plus the
  WebGL 1 `conformance/textures/canvas/` equivalents): on Linux (`T-PC` and
  `S-PC`), every Bole page passes all 366/366 non-text upload checks and fails
  only the 28 `font: true` checks (`"font missing"`), whereas Windows (`O-PC`,
  2026-12-11 D4 sweep) passed 68/68 (`394/394`). `drawTextInCanvas` sets
  `ctx.font = '20pt Arial'` (without `, sans-serif`) and calls
  `ctx.fillText("1234567890", width / 2, height / 4)`.
- Original W13 Linux investigation:
  1. `support/patches/fontique/src/backend/fontconfig.rs` populates `name_map`
     only from physical installed family names (ignoring fontconfig aliases
     mapping `Arial` to installed sans-serif faces, and `family_uncached` at
     line 788 stops when `family_name != name.name()`).
  2. `SystemFonts::fallback` (`fontconfig.rs:735-762`) omits
     `FcDefaultSubstitute` and `FC_SCALABLE`; if it returns a bitmap-only X11
     or color-emoji font, `genet-fonts/src/outline.rs:90`
     (`font_ref.outline_glyphs().get(...)`) returns `None` and `TextEngine`
     draws an empty `BezPath` onto the white canvas.
  3. Fix Linux fontconfig alias substitution and scalable-outline fallback so
     un-installed named families like `Arial` resolve cleanly to a scalable
     system substitute on Linux without regressing explicit `@font-face`,
     `FontSet::without_system_fonts()` determinism or Windows DirectWrite T1.
     Verify on a Linux peer (`T-PC` or `S-PC`) as well as Windows.
- Check remaining non-video `T-joint.list` cases (WebGL canvas sources,
  `OffscreenCanvas`, `ImageBitmap` premultiplication/flip/crop, taint and
  closed-bitmap rejection). Keep `<video>` / `HTMLMediaElement` decoding (the
  136 video and `image_bitmap_from_video` stops in `T-other.list`) out of scope
  under W13; record them cleanly as open media-stack dependencies rather than
  building video decode in this lane.
- **Done:** turn all 68 `T-font.list` Canvas cases green on Linux (Bole, and
  Vano once V lands), score `D4-matrix.list` by source family on both engines,
  and retain all integer, cube, mip, SVG, PBO and FBO controls.

### J. JS binding errors

**Owner:** `components/script-runtime-api/webgl/` (`bootstrap.js` at 597 lines,
`commands.rs` at 598 lines, `commands/` and sibling `.js` modules) plus
`components/script-runtime-api/{structured_clone.rs,worker_wire.rs}` for worker
TypedArray/DataView transfer. W1 to W3, W5, W14, D2 to D5.

- Account for `J-losses.list` and `J-joint.list` (24 cases) by true cause
  rather than treating every JS stop as a `bootstrap.js` defect:
  1. `1:conformance/more/functions/readPixelsBadArgs.html` (J's sole loss):
     relied on `https://get.webgl.org/conformance-resources/opengl_logo.jpg`
     at the matched origin and hit
     `harness-timeout` on Vano during S-PC's network outage (`Bole` passed 3/3
     earlier). Retest with A's W14 local cross-origin image and verify the
     `SecurityError` throw leaves GL error state at `NO_ERROR` on both engines.
  2. `1` and `2` `conformance/typedarrays/typed-arrays-in-workers.html`
     (`DataView is out of bounds`): fix `DataView` / `TypedArray` byteOffset and
     byteLength preservation across worker structured clone.
  3. True binding/WebIDL checks across `J-other.list` and `J-resources.list`:
     pair wrong-interface receivers and malformed arguments (must throw WebIDL
     `TypeError`) against deleted objects, wrong-context objects, `null`
     nullable arguments and stale generations (must reach the backend and record
     ordered GL errors or `null` returns). Never swallow `TypeError` when a page
     passes `null` for a non-nullable `WebGLProgram` or `WebGLShader` after an
     earlier compile/link failure!
  4. Re-route non-binding `J-joint.list` cases at Checkpoint 1 to their code
     owners: `point-size`, `point-with-gl-pointcoord-in-fragment-shader` and
     `clipping-wide-points` to E/G; `gl-get-active-attribute`,
     `gl-get-active-uniform`, `gl-min-textures`,
     `out-of-bounds-uniform-array-access`, `uniform-default-values` and
     `incompatible-texture-type-for-sampler` to E/G/D;
     `many-draw-calls` and `color-mask-preserved-during-implicit-clears` to
     A/D/G; and coordinate the `webgl-api` wire addition for
     `2:conformance2/renderbuffers/invalidate-framebuffer.html` with G and the
     reviewer.
- **Done:** restore `readPixelsBadArgs.html` on both engines, fix
  `typed-arrays-in-workers.html` on both engines, cover every genuine WebIDL vs
  GL-error boundary fault with positive/negative tests, and hand the verified
  compiler/backend reproducers from `J-joint.list` to E, G and D.

### X. Extension admission and exercised coverage

**Owner:** `components/webgl-wgpu/webgl/extensions.rs` (557 lines),
`webgl/extensions/`, `webgl/queries.rs` and
`components/script-runtime-api/webgl/extensions.js` (after J releases adjacent
binding files). W7, W8, W14, D3, D5.

- Rebaseline `X-losses.list` and `X-joint.list` (77 cases) on `HEAD` **with A's
  W14 `pass_coverage` fix** before writing code:
  1. Six `X-joint.list` cases, including X's **only** loss
     (`2:conformance/extensions/ext-disjoint-timer-query.html` at 3/3 checks,
     where `EXT_disjoint_timer_query` is a WebGL 1-only name and Chromium also
     runs 3 checks) plus `1` and `2` `webgl-compressed-texture-astc.html`
     (32/32, 60/60), `1` and `2` `webgl-compressed-texture-pvrtc.html` (5/5,
     5/5) and `2:conformance2/extensions/webgl-render-shared-exponent.html`
     (7/7), already match Chromium's absent-branch counts and close under W14
     without extension changes.
  2. Commits `57966237500` (nine adapter-backed extensions per profile plus
     `Window.name`) and `350b1af3bab` (`WEBGL_draw_buffers` and
     `EXT_shader_texture_lod`) landed after `9a669e222b0`. Reprobe `X-joint.list`
     on `HEAD` at Checkpoint 1 so already-landed extensions are verified rather
     than re-implemented.
- For remaining genuine `X-joint.list` gaps (such as Bole's `Int8Array`
  conversion bug in `s3tc-and-rgtc` noted on 2026-12-12, short assertion counts
  on `ext-color-buffer-float`, or withheld catalog entries wgpu can back cleanly
  on the running adapter), track adapter support, device enablement, profile,
  JS exposure and executed assertions separately. Route Bole engine conversion
  defects (`components/script-engine-boa`) to a dedicated fork question for Mark
  rather than editing Bole silently. Never expose timer queries solely for
  coverage or weaken `WEBGL_debug_renderer_info` privacy policy.
- **Done:** reconcile every `X-joint.list` entry against the W7 capability
  matrix on `HEAD`, close remaining adapter-backed discrepancies with
  disabled-before, enable, object-identity, wrong-receiver, loss/restore and
  pixel tests, and retain feature-off and absent-branch controls.

### G. Remaining GL behavior

**Owner:** remaining backend cases in `components/webgl-wgpu/webgl/`
(`dispatch.rs` at 595 lines, `state.rs`, `framebuffers.rs`, `framebuffers/`,
`readback.rs`, `readback/`, `blend.rs`, `renderbuffers.rs`, `parameters.rs` and
specific command modules). W1 to W3, W6, W10, D2 to D5. Queue behind D or M on
overlapping files and respect the 600-line ceiling on `webgl.rs` (599) and
`dispatch.rs` (595).

Point rasterization (2026-12-14): the linked vertex epilogue expands
points in clip space using the viewport, point size and clip W. The
fragment stage takes an upper-left-origin coordinate after user varying
locations. Keep this interface out of GL reflection and feedback capture.
Ordinary arrays step the original inputs once per quad; indexed and
instanced paths replicate vertex-rate columns and preserve GL instance
divisors. The raster size clamp and `ALIASED_POINT_SIZE_RANGE` share the
device's maximum 2D texture dimension. Native one-pixel points remain
available when neither shader needs the adapter.

WebGL 2 framebuffer and sampling follow-up (2026-12-15):
both invalidation entry points pass the target, attachment sequence and
optional signed rectangle through the same command. Validate dimensions,
the read/draw binding and attachment enums in order. A successful discard
hint may retain storage. Query depth/stencil object identity separately
from completeness: different layers of one texture share a name but
cannot form a renderable depth/stencil pair. Pass the logical RGB
attachment's implicit alpha through the existing render target machinery,
so clears and draws preserve one even when storage has a fourth channel.
The four 8-bit SNORM formats are WebGL 2 constants. They use
floating-point samplers, not integer ones;
check actual negative channels and the implicit alpha, as well as errors.

- Cover `G-joint.list` (46 cases) plus the backend/raster cases routed from
  `J-joint.list` (`point-size`, `point-with-gl-pointcoord-in-fragment-shader`,
  `clipping-wide-points`, `invalidate-framebuffer`,
  `color-mask-preserved-during-implicit-clears`, `gl-get-active-attribute`,
  `gl-get-active-uniform` and `incompatible-texture-type-for-sampler`,
  coordinating any ESSL built-in work with E and `webgl-api` additions with the
  reviewer).
- Replay invalid arguments, state queries (`DITHER`, limits, active built-ins),
  buffer sub-sources (`INVALID_OPERATION` vs fixture `INVALID_VALUE` spec note
  from 2026-12-11), blending, `R11F_G11F_B10F` readback/blit, `RGB` format
  emulation, point rasterization, `framebufferTextureLayer`, multisample counts
  and sampling feedback loops. Reduce each to a valid/invalid pair checking
  return value, ordered GL errors, unchanged state on rejection and readback
  pixels.
- **Done:** attach a pixel-sensitive test for every `isEnabled` capability
  (closing D2), retain `tests_review.rs` controls, run transfer, query, sync
  and feedback controls after backend edits, and resolve or explicitly account
  for every remaining case against D3 and D5.

### Independent review and integration

**Per-lane landing gate (run before each integration onto `main`):**
- Rerun the lane's reproducers, assigned losses, a neighboring passing control
  slice and the negative/invalid controls on the proposed base and on the
  integrated `main` head.
- Run crate owner tests (`genet-essl`, `genet-webgl`, `genet-runtime`,
  `genet-vano` / `nova_vm`, `genet-fonts`, `genet-canvas2d` or
  `genet-presenter` as applicable) plus `line-ceiling`, `clippy` and
  `house convergence` using `CARGO_TARGET_DIR=C:/t/cargo-targets/genet`.
- Reject changes that turn a failure into a skip, a shorter assertion path or
  an unreported timeout, or that violate the 600-line ceiling. Keep separate
  counts for recovered execution, clean transitions and newly exposed
  downstream failures. A lane may land a reviewed causal fix without closing
  its entire intake list; clean up merged collision worktrees and isolated
  targets immediately after landing.

**Wave rebaseline gate (run after a wave lands, particularly once A, V and D clear watchdog hangs):**
- Check the import diff, resolved `Cargo.lock` SHA-256 (`house resolved`) and
  adapter identity.
- Run `all-losses.list` and `both-clean.list` controls, then the complete
  3,823-case served hardware matrix on both engines against the browser
  references on matched adapters (avoiding 20+ hour full-matrix sweeps on every
  single lane commit while 446 watchdog hangs remain open). Require one
  terminal result per `(engine, profile, path)`. Keep software and interrupted
  runs separate.
- Only the reviewer updates aggregate counts and D2 to D6 status. Release still
  requires D1 to D6; an unsupported feature requires the actual wgpu/device
  limit or a Mark ruling, never a waiver inferred from this queue.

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

- 2026-12-14, D. On O-PC the two uniform pages reach the same missing
  entry in Naga 30.0.2's SPIR-V writer. A uniform field that is itself a
  struct can contain a matrix with two rows. The writer loads it as an
  adapted matrix but never registered the enclosing struct for adaptation.
  Genet now emits adjacent vec2 columns in that case, reconstructs the
  logical matrix and reflects its original span and stride. Keeping a
  scalar immediately after mat3x2 in the test catches accidental padding.
  Both engines now finish `random` with compile failures. `value_initial`
  remains a harness timeout. See the [O-PC replays](2026-12-10_webgl_conformance_census.md#o-pc-deqp-replays-2026-12-14).

- 2026-12-14: A. `webgl_census.py run --diagnose` creates a separate
  unscored invocation. The observer samples child CPU externally while
  `webgl_census/diagnostics.rs` records assertion progress, scheduler
  state and time inside production dispatch. Only primary journal growth
  resets the watchdog. The two long assertion loops were still reporting
  near 105 seconds with less than one second spent in WebGL dispatch.
  Both uniform API failures reached Naga 30.0.2 `back/spv/block.rs:641`;
  `value_initial` can also stop earlier on Vano.

- 2026-12-14: W12. `webgl/allocation/budget.rs` separates the host's
  aggregate limit from the enabled single-buffer limit. The default is
  the larger of 2 GiB and 16 bytes per maximum-size 2D pixel. Embedders
  can call `WebGlHost::set_webgl_memory_limit` and
  `set_webgl_context_limit` (16 live contexts by default; zero blocks
  admission). A staged image stays charged until the renderer retires it.
  Loss probes and completion polling do not promote idle canvases.
  `WebGlCanvas::resize` drops old attachments before replacement. Failure
  after release loses the context. The canvas loss pump retires the handler
  before notifying its listener. `webgl/compressed.js` selects the client
  byte window before the synchronous upload copy; an invalid range reaches
  backend validation without materializing the source.
- 2026-12-14: W11. The Vano key-copy panic did not recur in the Linux
  replay. Three cases still hit `nova_vm/src/heap/heap_bits.rs:101` during
  GC. One later passed and another hit the watchdog. A clean retry cannot
  clear the original failure. The stack identifies the stop, not its cause.

- 2026-12-13: Pre-dispatch review audit against the live codebase and
  `linux-combined` journals established four corrections (ruled as W11 to W14):
  1. All 90 Vano panics routed to V carry `nova_vm` signatures: 84 hit
     `entered unreachable code` (zero non-module sites in `script-engine-nova`
     versus `crates/vano/nova_vm/src/heap/element_array.rs`) and 6, including
     both V losses, hit `0x2000_0000 + offset` 29-bit tagged-index bounds errors.
  2. All 68 Bole `conformance2/textures/canvas/` cases on Linux pass 366/366
     non-text checks and fail only the 28 `ctx.font = '20pt Arial'`
     `fillText("1234567890")` checks (which passed 68/68 on Windows `O-PC`),
     tracing to `fontconfig.rs` skipping un-installed `Arial` aliases and
     `outline.rs` dropping bitmap-only fallback faces rather than texture
     upload or sampling.
  3. Both M losses (4 profile-page cases) regressed after `budget.rs` set
     `WebGlDevice`'s host-wide store cap to `max_buffer_size` (256 MiB),
     which is smaller than a single `max_texture_dimension_2d` color+stencil
     surface (`8192x8192` = 512 MiB; `16384x16384` = 2 GiB) and fills on the
     8th context of `context-creation-and-destruction.html`'s 50-context loop.
  4. In `webgl_census.py`, `pass_coverage` flagged 6 `X-joint.list` cases
     (including X's sole loss, WebGL 2 `ext-disjoint-timer-query.html` at 3/3
     checks, plus ASTC, PVRTC and `webgl-render-shared-exponent`) as gaps
     even though Chromium ran the identical absent-branch check count, while
     J's sole loss (`1:readPixelsBadArgs.html`) timed out on S-PC during
     S-PC's network outage attempting to fetch external
     `https://get.webgl.org/conformance-resources/opengl_logo.jpg`.
- 2026-12-13: In `ports/genet-wpt/upstream/webgl_census.py`,
  `run_worker` watches file size. In `ports/genet-wpt/src/webgl_census.rs`
  the worker emits a start and a terminal result, not a heartbeat.
  A watchdog hang cannot distinguish a long page from a blocked process.
  WebGL 2 dEQP previously stopped before reaching these waits.
- 2026-12-13: The production census now calls `WebGlHost::from_core`; do not
  assume the frozen `9a669e222b0` device path and current `HEAD` extension
  admission (after `57966237500` and `350b1af3bab`) are identical.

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
- 2026-12-14. The Linux Canvas texture failures were upstream of
  upload. The same missing ink reproduced in native Canvas 2D. See the
  [Canvas findings](2026-12-07_canvas_2d_offscreen_plan.md#findings) for
  family selection and variation-selector coverage.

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
- 2026-12-13: Audited the nine lane briefs and reviewer gate against `HEAD`,
  `crates/vano` and `linux-combined`, recording rulings W11 to W14 (Vano fork
  scope, multi-attachment host budget and LRU context eviction, Linux
  fontconfig alias/outline fallback in T, and hermetic served fetch plus
  reference-matched absent-extension scoring in A) and separating per-lane
  landing checks from post-wave full-matrix hardware sweeps.
- 2026-12-14: Applied W12 to host budgets, resize, eviction, compositor
  leases and client upload windows. Replayed the V inventory on T-PC
  under W11. The matched hardware totals and release gates are unchanged.
- 2026-12-14: Added A's isolated watchdog diagnostics, host allocation
  failure classification and interruption controls. Routed the measured
  CPU and compiler stops to D and the reserved-word failures to E.
- 2026-12-14. T resolved fontconfig aliases and implicit text fallback on
  Linux. Texture formats, media decoding and the vendored suite are unchanged.
- 2026-12-14. D repaired the nested matrix layout, checked program and
  shader lookups through deletion and relinking, and added a bounded
  assertion sample to the unscored watchdog trace. The uniform replays
  are controls, not new passes in the sealed census.
- 2026-12-14. D/E traced the 51 failures on `uniformapi/random` to 43
  failed program checks and eight unrecognized matrix enums. After ESSL
  validation, default uniforms with opaque leaves or nested arrays are
  projected by declaration and constant access path. Numeric leaf arrays
  keep their indexing and stride. Sampler elements have individual bindings
  but one active array and bounded bulk updates. Linking checks the original
  cross-stage signatures. Dynamic selection of entire struct values and
  whole-aggregate copies remain outside this lowering. See the
  [RTX replays](2026-12-10_webgl_conformance_census.md#aggregate-uniform-replay-2026-12-14).
