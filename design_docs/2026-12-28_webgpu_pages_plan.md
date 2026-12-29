# WebGPU pages plan: `navigator.gpu` in documents and workers

**Status (2026-12-28): plan, nothing built.** Brings page-facing WebGPU back to Genet, measured
against the W3C spec and its conformance suite (the CTS). Written from Genet `215e5bfb6f`, Netrender
`5296b447`, Graft `aca9574`, Turnstone `main`, wgpu trunk `a0c9d51` and 31.0.1, Servo `470b878`, the
WebGPU spec `865201d` and the CTS `4bb3570`, all read on 2026-12-28. Nothing in Genet was compiled for it.

Facts are marked **measured** (run), **read** (seen in code or a spec) or **inferred**. Decisions are
in section 3.

**Not here:** WebXR, a WebNN implementation, HDR output, and Genet's own use of wgpu.

## 1. The shape in one page

1. **Page code never touches a wgpu type.** Script turns calls into plain messages. A *page GPU
   service* owns every page device and answers with messages.
2. **The message types and the service core already exist upstream.** wgpu 31 ships
   `wgpu-core-remote-types` (ids, descriptors and encoder commands, all serde) and `wgpu-core-remote`
   (the `Global` that executes them). Both are written for browsers, and Servo runs on them today.
   They do not exist in wgpu 30.
3. **The service runs in a helper process, `genet-gpu-process`, one for all pages, with many devices
   in it.** A thread inside the host runs the same service for tests and for hosts that choose it.
4. **Frames cross as shared textures.** The service copies a canvas into exportable storage and the
   host imports it. Graft has both ends for DX12, Metal and Vulkan, and Cue has run them between two
   processes. Nothing here needs a new sharing mechanism, only more texture formats.
5. **Servo's script layer is a source to translate, not to import.** Its logic and descriptor
   conversions carry over. Its bindings are tied to SpiderMonkey.

```text
page script (Vano, Bole)
  generated WebIDL layer: brand checks, dictionaries, enums, TypeErrors
  content-timeline state: labels, mapping state, canvas configuration, ids
        |  messages, batched per task, no call waits for a reply
        v
page GPU service: one client per page agent, one Global per client
  wgpu-core: validation, error scopes, invalid objects, WGSL through naga
        |                                   |
        v replies, as tasks                 v exportable canvas frames
page script                            host device: Graft import, Netrender stage
```

### Correction to the advice given in chat

Mark was told that pages should get their own devices so that a page can't take the UI's device down.
Own devices are right. **In the same process they are not enough on Windows.**

- `D3D12CreateDevice` returns the existing device when the process already has one for that adapter, and
  fails while that device is in a removed state (**read**,
  [Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-d3d12createdevice)).
- Turnstone asks for DX12 on Windows whenever `weld`, `scry` or `servo` is on
  (`src/shell/events/impl_application_handler_for_shell.rs`, **read**).
- So two wgpu devices there share one `ID3D12Device`. A page shader that removes it removes the UI's.

wgpu 31 can create independent devices, but only when the app ships Microsoft's Agility SDK
(`wgpu-hal/src/auxil/dxgi/device_factory.rs`). That would not contain a crash in a driver's shader
compiler or a panic in wgpu either, and wgpu's own CTS list records two crashes. The helper process
contains all three. It is a condition for the default, not an improvement for later.

## 2. What exists

| Piece | State | Where |
|---|---|---|
| `navigator.gpu`, WebGPU interfaces | none | `script-runtime-api/window/navigator.js` |
| `getContext('webgpu')` on `<canvas>` | null, no branch for it | `script-runtime-api/dom/bootstrap.js` |
| The same on `OffscreenCanvas` | a legal id that answers null | `canvas/offscreen.js:80` |
| Test for it | weak: `html_canvas_get_context_returns_null_without_webgl_factory` has no graphics host at all, so it shows only that nothing answers | `tests/webgl_binding.rs` |
| Servo's old components | removed, no seam left behind | `archive_docs/2026-11-03/2026-09-07_servo_cone_retirement_plan.md` |
| A command seam to copy | one plain-data command, one dispatch | `components/shared/webgl-api`, `script-runtime-api/webgl/` |
| Canvas to page picture | texture key, then `stage_external_image` | `genet-render-host/src/webgl.rs`, Netrender `renderer/mod.rs` |
| Secure-context exposure | `idl.secureOnly`, already follows navigation | `script-runtime-api/secure_context.js` |
| Process separation | dedicated workers can run in `genet-worker-process`; documents run in the host | `script-runtime-api/worker_process.rs` |
| Host-owned `ArrayBuffer`s that a page can't detach | both engines have them, inside their WebAssembly modules only | `script-engine-boa/wasm/memory_natives.rs`, `script-engine-nova/native/wasm/memory_natives.rs` |
| WebIDL parser | reads interfaces and attributes for the DOM table | `support/idl-interface-table` |
| The CTS | in paredros, `wpt/webgpu`, from 2025-10-08, `run_by = []` | paredros `suites.toml` |

WebGL runs on the host's device today, translated and validated by our own code. It moves into the same helper by
[page processes](2026-12-28_page_processes_plan.md) D4 and P4, as a second client with a device of its own. Its
translation and validation stay ours. This plan doesn't do that move.

## 3. Decisions

- **D1. WebGPU comes back, in a standards-conformant way (Mark, 2026-12-28).** Told that Servo's
  version left with the September retirement and that nothing replaced it, he answered: "I'm ok with
  bringing the capability back in a standards conformant way". What follows: this plan, with the CTS as
  its yardstick. Outcome: new.

  Links: area web platform · summary Genet exposes WebGPU to pages, and the WebGPU conformance suite measures it.

Mark was asked on 2026-12-28 whether to put this plan on Genet's main with its three recommendations recorded as his
decisions. He answered "Put it in Genet". D2 to D4 are those three.

- **D2. On by default only with the helper process (Mark, 2026-12-28).** A host that can't start
  `genet-gpu-process` gives pages no `navigator.gpu` unless it chooses thread mode itself. The other answer was
  thread mode by default. On Windows a bad page could then take Turnstone's own GPU device with it. Outcome: new.

  Links: area web platform · draws on webgpu-pages D1 · plans webgpu-pages P7, webgpu-pages P10 · summary Page WebGPU is on by default only when it runs in the helper process.

- **D3. Netrender's Vello fork moves to wgpu 31 ahead of upstream (Mark, 2026-12-28).** The work is small, because
  upstream's PR 2136 already holds the port and the fork can take its first commit. The difference ends when
  upstream merges it. The other answer was a helper built separately on wgpu 31 while the family stays on 30. That
  works, drops thread mode, and makes the helper a separate build from the start. Outcome: new.

  Links: area painting · draws on webgpu-pages D1 · plans webgpu-pages P1 · summary Netrender's Vello fork takes the wgpu 31 port before upstream Vello merges it.

- **D4. On for everyone once no conformance failure is Genet's (Mark, 2026-12-28).** Most of naga's gaps accept
  shaders that other browsers refuse, and a page that already works elsewhere won't notice. A few refuse valid
  shaders, and those pages will fail in Genet until naga is fixed. Waiting for naga puts the date in others' hands.
  Outcome: new.

  Links: area web platform · draws on webgpu-pages D1 · plans webgpu-pages P10, webgpu-pages P11 · summary Page WebGPU turns on by default when no remaining conformance failure is Genet's own.

### Choices the evidence makes (not rulings; say so if one is wrong)

- **C1. wgpu-core, not the `wgpu` crate, for page content.** The `wgpu` crate is an API for trusted
  Rust. Its default for an uncaptured error is a panic, and it hides the ids that let a page name an
  object before the service has made it. `wgpu-core-remote` adds those ids, keeps failed objects as
  invalid objects, and accepts only WebGPU's own features and usages, so native-only ones can't even
  be expressed in a message.
- **C2. Reuse by origin.**

  | Source | Licence | Take |
  |---|---|---|
  | `wgpu-core-remote`, `wgpu-core-remote-types` | MIT or Apache-2.0 | as dependencies |
  | Servo `components/webgpu/wgpu_thread.rs`, `poll_thread.rs` | MPL-2.0 | adapt: request loop, poller |
  | Servo `components/script_webgpu/` (9,645 lines) | MPL-2.0 | translate: `gpuconvert.rs`, mapping state, error order |
  | Servo `canvas_context.rs` | MPL-2.0 | the state machine only. It presents through a CPU readback |
  | `deno_webgpu` in the wgpu repository | MIT | reference for conversions, and the control in section 8 |

  Genet is MPL-2.0, so adapted Servo files keep their notice in `SOURCE-NOTICES.md` and a line in
  `LICENSES.md`, which still lists the removed `components/webgpu`.
- **C3. No call blocks on the service, except reading a canvas back.** `toDataURL`, `drawImage` of a
  WebGPU canvas and similar calls are synchronous by definition. Everything else gets its id on the
  script side and carries on.
- **C4. One presentation path.** Thread and process modes both use Graft's export and import. A second
  shortcut path for the thread would be the one the tests use and users don't.
- **C5. Pages get bucketed limits.** The spec says a browser "must not reveal more than 32
  distinguishable configurations or buckets". wgpu's `apply_limit_buckets` does this. That answers the
  question left open in the archived wgpu 30 plan: on for pages, off for the UI. The two no longer
  conflict, because pages and the UI now ask for their adapters separately.
- **C6. Bindings are generated.** The spec has 56 dictionaries and 33 enums. `web_idl.js` has no
  `EnforceRange`, no required members, no enums and no unions. Writing those by hand 56 times is where
  binding bugs come from.

## 4. The parts

| Part | Package | Holds |
|---|---|---|
| `components/shared/webgpu-api` | `genet-webgpu-api` | requests and replies; re-exports `wgpu-core-remote-types`; no `wgpu-core`; builds for wasm |
| `components/webgpu-service` | `genet-webgpu` | clients, devices, poller, canvas pool, limits policy |
| `components/genet-gpu-process` | `genet-gpu-process` | the helper: transport, supervision by its parent, nothing else |
| `components/script-runtime-api/webgpu/` | in `genet-runtime` | natives, content-timeline state, generated and hand-written JS |
| `components/genet-render-host/src/webgpu.rs` | in `genet-presenter`, feature `native-webgpu` | starts or connects to the service, imports frames |

Illustrative, not compile-ready:

```text
enum Request {
    RequestAdapter { reply: ReplyId, options, adapter: AdapterId },
    RequestDevice  { reply: ReplyId, adapter, descriptor, device: DeviceId, queue: QueueId },
    Create(CreateObject),              // buffer, texture, view, layout, group, module, pipeline, set
    Encode { encoder, commands: Vec<..> },   // recorded in script's process, sent at finish
    WriteBuffer { queue, buffer, offset, data: Body }, WriteTexture { .. }, Submit { .. },
    MapAsync { reply, buffer, mode, offset, size }, Unmap { buffer, update: Option<Body> },
    PushErrorScope { .. }, PopErrorScope { reply, .. }, WorkDone { reply, queue },
    ConfigureCanvas { .. }, Present { canvas, texture }, ReadCanvas { reply, canvas },
    Destroy(..), Release(Vec<AnyId>),
}
enum Event { Reply(ReplyId, Answer), UncapturedError { device, .. }, DeviceLost { device, reason, message },
             Frame { canvas, slot, generation } }
```

### Rules for the service

- **One client per page agent, on its own thread, with its own `Global`.** All clients share one
  `Instance`. A page can't name another page's objects, because ids mean nothing outside their `Global`.
- **A client thread's panic ends that client.** `wgpu-core-remote` panics on an id that was already
  freed (**measured**). The service catches it, reports every device of that client lost, and goes on.
  Release messages use the same ordered channel as everything else, so an honest page can't cause it.
- **All device calls of a client happen on its thread.** wgpu-core keeps error scopes per thread
  (`wgpu-core/src/error.rs`), so work moved to another thread would report to the wrong scope.
- **An uncaptured-error handler is set as soon as a device exists.** Without one, wgpu-core panics.
- **One poller thread per instance**, woken when a map or work-done callback is waiting, parked
  otherwise. Servo's `Poller` does this. Callbacks only send replies.
- **Bodies above a set size travel in shared memory.** Below it they are inline. Script-side code
  doesn't see the difference.

### Rules for the script side

- **Batching.** Requests collect in one queue per agent and are sent after the task's microtasks, at a
  size limit, or before a canvas readback. One ordered queue keeps the spec's order without thinking
  about it.
- **Replies are tasks in the realm that owns the device.** They are delivered beside
  `deliver_indexeddb_events` in `run_timers`, one reply per task, with a microtask checkpoint after each.
  The service wakes the host the way workers do (`set_worker_wake`, renamed, since it is no longer
  only about workers).
- **Promise order.** The spec fixes two orders: `onSubmittedWorkDone` calls settle in call order, and a
  `mapAsync` issued before one settles before it. The service keeps replies in that order. Script
  doesn't sort.
- **Outstanding promises count as pending work**, in `next_wake_delay` and in genet-wpt's loop, or the
  runner will call a test finished while its GPU work runs.
- **Mapping.** `getMappedRange` returns a host-owned `ArrayBuffer` over the client's copy of the
  mapping. `unmap` detaches it and sends the bytes back if the mode was write. Page attempts to
  transfer or detach it throw a `TypeError`. This needs a new hook on `ScriptEngine` (P3).
- **Dropped wrappers** release their ids through `FinalizationRegistry`, as `ImageBitmap` does in
  `canvas/offscreen.js`. `destroy()` acts at once.

## 5. Canvas presentation

**What it costs next to WebGL: no extra copy** (**read**). WebGL already copies its drawing buffer
into a second texture and then draws that into Netrender's staging texture. WebGPU copies the canvas
texture into an export slot and Netrender stages that. What is new is waiting: on Vulkan and Metal the
host imports a slot only after the producer's work is observed complete. A slow page therefore shows its
last finished frame and doesn't hold the page's own picture back. The GPU is still shared, so heavy
page work can delay the UI. No device or process split changes that.

1. `configure` stores the configuration and the texture descriptor, and throws what the spec throws.
2. `getCurrentTexture` creates an ordinary service texture with the page's format, usage and view
   formats, and returns the same object until it expires.
3. At the rendering step the runtime presents every canvas that has a current texture, then expires it.
4. The service copies into a free slot of the canvas's pool (three by default) and announces the frame.
   With no free slot it keeps the newest frame and drops the older waiting one.
5. The host imports the newest ready frame and stages it under the canvas's texture key with a new
   generation. After its last use it releases the slot.
6. `alphaMode: "opaque"` is applied in the copy, `premultiplied` maps to `SourceAlpha::Premultiplied`.

**What Graft lacks** (**read**):

| Need | Today |
|---|---|
| `bgra8unorm` | Metal only |
| `rgba16float` | none |
| Page side on wgpu 31 and host on 30 in one build | not possible: Graft binds one wgpu major per build, the highest enabled |

**What the host lacks.** On Linux the host's device must be made with Graft's
`create_dmabuf_host_context`. `RenderCore::boot` makes a plain one. Turnstone already does it for its
Servo lane. Netrender's staging texture is `rgba8unorm`, so a `display-p3` or `rgba16float` canvas is
converted to sRGB there, with a clamp. That is what `toneMapping: "standard"` asks for on an SDR screen.

**Same adapter.** Sharing needs both sides on one GPU. The host passes its adapter's identity to the
service, which answers `requestAdapter` with that one. `powerPreference` is a hint in the spec, so this
is conformant. If they still differ, frames go through CPU memory and the host logs it once.

**Reading back.** `toBlob`, `toDataURL`, `drawImage`, `createImageBitmap`, `transferToImageBitmap` and
WebGL uploads from the canvas use `ReadCanvas`, through the existing `sourceHooks` in the canvas code.

## 6. Workers, loss and policy

**Workers.** `navigator.gpu` exists in dedicated workers. A worker thread gets its own client. A worker
in its own process sends its messages through the parent's link, forwarded by the link's own thread and
never by the parent's script loop, so a busy page doesn't stall its worker's GPU work. GPU objects can't
be posted between agents in the current spec, except `GPUCompilationInfo`, `GPUCompilationMessage` and
`GPUPipelineError`. An `OffscreenCanvas` from `transferControlToOffscreen` presents to the placeholder's key.

**Loss.**

| What happened | Page sees | UI |
|---|---|---|
| `device.destroy()` | `lost` with reason `destroyed` | nothing |
| Page device lost | `lost` with reason `unknown`, last picture kept | nothing, in process mode |
| Helper died | the same, for every page device | nothing; next `requestAdapter` starts a new helper |
| Helper keeps dying | `requestAdapter` answers null | the host is told, and decides what to show |
| Host device lost | nothing: page devices live on | existing recovery, then frames are imported again |

**Policy, all host settings.** `Ortet` gets a flag for each.

| Setting | Default |
|---|---|
| `page_gpu` | `off` until P10, then `process` |
| `page_gpu_limit_buckets` | on |
| `page_gpu_adapter_details` (device and description strings) | off, as W7 does for WebGL |
| `page_gpu_memory_bytes`, per page | its own setting, starting from the WebGL store's default |
| `page_gpu_canvas_slots` | 3 |
| `page_gpu_submit_timeout`, then the helper is ended | on, value tuned in P7 |
| `page_gpu_restart_limit` | tuned in P7 |
| `page_gpu_inline_body_bytes` | tuned in P7 |

With `off`, `navigator.gpu` is absent, not a stub.

**Timestamps.** The spec requires coarsened timestamp queries. wgpu has nothing that does it
(**read**: nothing found in `wgpu-core`, `wgpu-hal` or Servo's WebGPU code). `timestamp-query` is left out of the adapter's features until
the service does.

## 7. The browser-hosted build

When Genet itself runs as wasm, `wgpu-core` isn't available. The browser's own WebGPU is the backend.
Because the seam is messages without a reply, a second service can replay them against the outer
`navigator.gpu` in the same event loop:

- The outer browser validates, compiles WGSL and buckets limits. Genet's generated WebIDL layer still
  runs, so the page sees Genet's interfaces.
- Browsers can't share textures between two `GPUDevice`s. The page device draws to an outer
  `OffscreenCanvas` and the host device takes it with `copyExternalImageToTexture`.
- Synchronous readback goes through an outer 2D canvas, since nothing may block.
- There is no helper process. The outer browser's own GPU process does that job.

Conformance there is the outer browser's plus our binding's. It is recorded separately and is not a
condition for the native claim.

## 8. The conformance suite, and what "conformant" means here

**The suite.** Generated from TypeScript into one page, `cts.https.html`, with one variant per group of
tests: 3,186 in Servo's newer import, 3,110 in paredros's. Plus 28 reftest pages. Shader execution and
validation are about two thirds of it. The copy in paredros is fourteen months old, so P4 imports a fresh one.

**Running it.** genet-wpt runs it as testharness pages over `https`, sharded by variant, on Vano and Bole.
Expectations live in `ports/genet-wpt/expectations/testharness/webgpu/`, by engine and backend. Each run
saves paredros's commit (web-tests-move D4), the wgpu version, the adapter and the driver. Counts go to
this plan's receipt file.

**An honest limit.** No WebGPU built on wgpu passes the CTS today, and Genet can't fix that from a
binding. Evidence, **read**:

- wgpu's own failure list has 132 entries, on a native JS engine with no page around it. Uniformity
  analysis passes 21%, alias analysis 2%, inter-stage checks 15%.
- Servo, on this same core, lists 37,020 failing cases on Linux, 8,531 not run and 11,650 unstable.

So "all green" is not a done-condition anyone could meet, and a claim of conformance has to say whose
gap a failure is.

**The test for whose gap it is.** wgpu keeps a runner, `cts_runner`, that runs the CTS on Deno's binding
of the same core. A case that fails in Genet and passes there on the same adapter is Genet's. A case that
fails in both is wgpu's or naga's, and gets their issue number. A case that Chromium and Firefox both fail
is a suspect test, as in W8 of the WebGL plan.

**Genet is conformant when, on each of DX12, Metal and Vulkan and on both engines:**

1. `idlharness` for `webgpu.idl` passes in full, in window and worker scopes.
2. Every variant and reftest runs to the end, with no crash of the host and none unexplained in the helper.
3. No failure is Genet's. Each remaining one names a wgpu or naga issue, or a suspect test.
4. An optional feature is listed by the adapter only if its own CTS directories meet 3.
5. The interface is on by default, in the helper process, in secure contexts only.

The wording to use in public is then: Genet's WebGPU interface conforms, and its shader language is as
complete as naga's.

## 9. Order of work

```text
P1 wgpu 31 in the family
 +- P2 service on a thread ---------+
 +- P3 engine hook and generator ---+- P4 first device, CTS running
                                          +- P5 the API without a canvas
                                          +- P6 canvas on the page
                                               +- P7 helper process
                                               +- P8 workers and OffscreenCanvas
                                               +- P9 pictures and video as sources
P5 to P9 -> P10 on by default -> P11 conformance claim
P5, P6 -> P12 browser-hosted build
```

The CTS comes before most of the API on purpose. It is the specification of each later step in a form
that runs. P2 and P3 share no files. P5 and P6 can run side by side after P4. P7 needs P6, because
the canvas is what makes the process split hard.

### P1. The family on wgpu 31

wgpu 30 has no `wgpu-core-remote`. The two majors can live in one program (**measured**: built and ran
together), so this is a choice of order and not a blocker. It goes first because Graft can't serve both
ends of a frame from one build while they differ, and because two wgpu and two naga copies in every
binary is a half step.

- Graft is ready. Scry's change is tested and held as a patch. Weld's sits in uncommitted
  files of the `wgpu-weld-wgpu31` worktree, by the Codex continuation plan's account.
- Netrender's own Vello packages still ask for wgpu 30, and so does upstream Vello `main`. **The port is already
  written**, in [linebender/vello PR 2136](https://github.com/linebender/vello/pull/2136), so the fork takes it and
  doesn't redo it. Take the commit `621e06c`, not the branch: its library edits are new descriptor fields only. With
  them, `netrender-gpu` and `netrender-vello` compile on wgpu 31.0.1 on Linux (**measured**). The conflicts are in
  manifests, the lock file, a workflow and one test, not in library source.
- The PR's last commit, `f6af6d7`, isn't needed for wgpu 31. It moves image sampling into the fragment shader,
  and conflicts with the fork's own rewrite of `render.wesl` (`8c376c69`). Take it later, for its own sake, or leave
  it for upstream's merge.
- `netrender-vello`'s optional `wgpu-profiler` feature doesn't build on 31, because the newest wgpu-profiler asks
  for 30. Nothing in Genet or Netrender turns it on (**read**). It stays off until that crate moves.
- CubeCL, and with it Burn, is on 30 upstream. Genet doesn't link it. Turnstone vendors a CubeCL
  backend, so whatever runs on Burn there keeps a device of its own until CubeCL moves.
- Known edits: the `parking_lot` feature is gone, `submit` returns an `Option`, `DeviceDescriptor` and
  `TextureViewDescriptor` have new fields, Metal's transparent surfaces are `PreMultiplied`.

**Done when** Netrender, Genet, Cambium, Seiche, Graft, Scry, Weld, Cue, Turnstone and the other apps on
the shared device build on wgpu 31 from `main`; their tests pass or a failure is shown to predate it; the WebGL census on one adapter loses
no page; and `duplicates.toml` shows one wgpu in Genet.

### P2. The service, on a thread

- `genet-webgpu-api` and `genet-webgpu`, with the rules of section 4, driven by Rust tests only.
- Requests and replies round-trip through postcard, and an unknown or truncated message is refused.

**Done when** tests on DX12, Metal and Vulkan show: a compute pass and a render pass read back right; an
invalid buffer is caught by its scope, and using it reports a second error with no panic; map, work-done
and scope replies arrive in the spec's order from a thread that nobody blocks; two clients can't reach
each other's objects; a client that sends a freed id is ended and the other goes on; `destroy` reports
`destroyed`.

### P3. The engine hook and the WebIDL generator

- **`ScriptEngine`** gains two calls with refusing defaults, as `install_webassembly` has: make an
  `ArrayBuffer` over bytes the host owns, and detach it. Vano and Bole move theirs out of the wasm modules.
- **`support/idl-interface-table`** learns dictionaries with inheritance and required members, enums,
  typedefs, unions, `EnforceRange`, `Clamp`, sequences, records, setlikes and namespaces. It writes the
  converters and interface shells for WebGPU as JS, checked in and excluded from the line ceiling like the
  DOM table, with the same `--check`.
- Input is paredros's `wpt/tests/interfaces/webgpu.idl`. It names the same interfaces as the spec's
  current text (**measured**).

**Done when** on both engines a page's `transfer`, `structuredClone` with transfer and `postMessage` of a
host-owned buffer throw `TypeError` or `DataCloneError` as the spec says and leave it attached; detaching
makes `byteLength` 0; the WebAssembly tests lose nothing; and tests written from the WebIDL standard cover
member order, required members, `EnforceRange` limits, enum errors and both arms of `GPUColor` and
`GPUExtent3D`.

### P4. The first device, and the suite running

- `navigator.gpu` through `secureOnly`, `requestAdapter`, `requestDevice`, features, limits, adapter info,
  `lost`, `destroy`, error scopes, `uncapturederror`, and labels.
- An adapter is used up by one `requestDevice`. Limits and features fail with the spec's error types.
- The refreshed CTS in paredros, `run_by = ["genet"]`, and genet-wpt running it in served mode with GPU.

**Done when** `idlharness` runs for WebGPU; the CTS directories for adapters, device loss, error scopes and
uncaptured errors have expectations on both engines; an `http` page has no `navigator.gpu`; and a first full
census of every variant is recorded, however bad, with time spent in script and in the service apart.

### P5. The whole API without a canvas

Buffers and mapping, textures, samplers, bind groups, shader modules with compilation messages, compute and
render pipelines and their async forms, all encoders, bundles, queries, queue writes. Encoder commands are
recorded beside the script and sent at `finish`.

Three places where bindings go wrong:

- Some errors throw at the call and others arrive later on the device. The spec's content and device steps
  say which. Copy that split and not the wording.
- A buffer usage outside the known bits is legal to pass and makes an invalid buffer. The remote layer has
  `create_buffer_error` for this.
- Compilation message positions are in UTF-16 units. Servo converts them.

**Done when** no failure in `api/`, `shader/`, `compat/`, `idl/` and `util/` is Genet's by the test in
section 8 on one adapter per backend, and compiling a slow pipeline with the async form doesn't delay the
same page's next submit, or the plan says why it still does.

### P6. The canvas on the page

- `GPUCanvasContext` and `getPreferredCanvasFormat`, the pool, Graft's `bgra8unorm` and `rgba16float`,
  staging by key and generation, resize, readback, the host device on Linux.
- The test that expects null is replaced by one with a graphics host, for both the off and on settings.

**Done when** the CTS `web_platform/canvas` directory and the 28 reftests meet section 8 on each backend; a
canvas that isn't drawn again keeps its picture; a page that submits long GPU work keeps scrolling with its last
frame shown; a page device that is destroyed or reported lost leaves the UI drawing; and a screenshot from
each platform has been looked at.

### P7. The helper process

- `genet-gpu-process`, started on first use, found the way `genet-worker-process` is. Transport and handle
  passing come from Cue's execution proof, which already launches a helper, matches the adapter, passes DX12
  handles, IOSurface rights and DMA-BUF descriptors, and ties releases to leases. It is proof code, so it gets
  authenticated peers and bounded queues on the way in.
- Restart, submit timeout and the loss table of section 6.
- The helper drops the rights it doesn't need. How far a sandbox can go with a GPU driver loaded differs by
  system, and is recorded per system rather than promised.

**Done when** killing the helper mid-frame costs pages their devices and the UI nothing, on each platform; a
page that removes the DX12 device leaves Turnstone's running, tested on O-PC; the CTS gives the same result in
process and thread modes or each difference is explained; and the settings that say "tuned in P7" have values
with the measurements behind them.

### P8. Workers and `OffscreenCanvas`

**Done when** the CTS's worker variants match its window ones; `web_platform/worker` meets section 8; a worker
in its own process draws to a placeholder while the page's script loop is busy; and ending a worker frees its
objects in the service.

### P9. Pictures and video as sources

- `copyExternalImageToTexture` from `ImageBitmap`, `ImageData`, `<img>`, both canvases, with origin checks,
  colour space, premultiplication and `flipY`.
- `importExternalTexture` and video sources wait for `<video>` decoding, which has no owner in Genet yet (W13).
  wgpu calls its external textures in progress and keeps them behind a feature.

**Done when** `web_platform/copyToTexture` meets section 8 for every source but video, and the video and
external-texture directories are listed against that dependency.

### P10. On by default

**Done when** `page_gpu` is `process` by default in Ortet and Turnstone; a page without a helper available has
no `navigator.gpu`; memory limits end the page's devices and not the helper; a set of real pages (samples,
three.js, a Burn demo, a compute-heavy page) works and has been looked at; and the settings are documented.

### P11. The claim

**Done when** the five points of section 8 hold and the results are recorded with versions. Failures that are
naga's are reported upstream where no issue exists, with Mark's yes for each post.

### P12. The browser-hosted build

**Done when** the second service passes P2's tests where they apply, a canvas page works in Genet inside
Chromium, and its CTS result is recorded beside the outer browser's own.

## 10. Later clients of the service: WebNN and WebAssembly components

### WebNN

Mark's plan is WebNN on Burn and wgpu. The WebNN draft of 2026-11-20
([W3C](https://www.w3.org/TR/webnn/)) ties the two APIs together (**read**): `createContext` takes a
`GPUDevice`, `createExportableTensor` names one, and `exportToGPU` hands out a tensor as a `GPUBuffer`.

- **WebNN needs WebGPU for that part, and not the other way round.** Nothing in P1 to P11 waits for WebNN.
- **WebNN should be a second kind of client in the same helper.** A tensor and a buffer can share memory without
  a copy only on one device, so in one process. It also gets the transport, shared-memory bodies, the P3 hook and
  generator, and the policy settings for free.
- **Burn has to run on the page's own wgpu-core device** for that (**inferred**). CubeCL asks for wgpu 30 today, so
  the shared part waits for CubeCL on 31. WebNN without a `GPUDevice` doesn't.
- **rustnn has no Burn backend.** It has ONNX Runtime, CoreML and TensorRT. That backend is WebNN's own work.

### WebAssembly

Mark asked on 2026-12-28 whether there is a WebAssembly approach to note. There are two, and neither is a phase here.

**WebAssembly inside a page needs nothing extra.** A module has no GPU imports of its own. It calls JavaScript glue,
which calls `navigator.gpu`. Both of Genet's engines already run WebAssembly, so P5 covers it. One thing to test
there: `writeBuffer` and `writeTexture` taking views of a module's memory, shared memory included.

**Components outside a page can be a second kind of client.** `wasi:webgpu` is a WASI proposal in phase 2, with its WIT
at `0.3.0-rc.2` ([source](https://github.com/WebAssembly/wasi-gfx)). It is the WebGPU API as WIT, so a Rust component
gets WebGPU with no JavaScript in it. It would be one more granted import for Graphshell's component hosts, under
its WebAssembly components plan
(`graphshell/design_docs/graphshell_docs/implementation_strategy/2026-12-17_wasm_components_plan.md`),
where W6 checks imports and W7 hosts WASI interfaces. The host belongs there and not in Genet.

- **What it asks of this plan: keep `genet-webgpu-api` free of script.** A client is a page agent or a component. Task
  order, promises, realms and WebIDL errors stay in `script-runtime-api/webgpu`. `wgpu-core-remote-types` already
  has no script types in it (**read**).
- **There is a host to adapt, not to depend on.** `wasi-webgpu-wasmtime` 0.8.0 is on wgpu-core 31 and accepts
  wasmtime 46 to 51, and Graphshell is on 51. Its licence is Apache-2.0 with the LLVM exception, which can sit in an
  MPL-2.0 repository with its notice kept. It holds wgpu-core objects directly and has no seam for another backend (**read**).
  - Carries over: the enum and flag conversions and the default values, each checked against the spec there.
  - Has to be rewritten: the calls themselves (`trait_impls.rs`, 4,038 lines with tests) and every conversion that
    looks up an object, to use ids and messages. Its error scopes and poller go, since the service has both.
  - Gaps: 47 calls are marked TODO and trap, among them most `label` getters and setters, `set-immediates` and the
    canvas context.
- **Used as it is, it brings back the problem of section 1.** It runs wgpu-core inside the host, where Graphshell's
  plan also says to keep the device. On Windows a bad shader in a component could then take Turnstone's
  device with it.
- **It draws to no screen.** The proposal leaves display out. A component that should show a picture in a pane needs
  the canvas pool of section 5 behind an interface of our own.

**A WebAssembly sandbox doesn't replace the helper process.** It confines the component's CPU code. Its shaders are
still compiled by the real driver and run on the real GPU, so the crash, the hang and the shared D3D12 device
remain. The two fit together: the sandbox for the code, the helper for the GPU.

**It also gives a second control for section 8.** That repository runs the CTS as a component on wgpu-core 31, with no
page around it. Its recorded result is 73,921 passed, 6,616 failed and 34,889 skipped, with two test files that
crash the host (**read**). A case that fails there and in Genet is unlikely to be Genet's.

## 11. Questions

None open. The three asked on 2026-12-28 are D2 to D4.

## 12. Risks

- **Script speed.** Shader execution tests do most of their work in JavaScript. The WebGL census measured 97% to 99% of
  a comparison loop in the engines. Expect timeouts that are not GPU faults. P4 records the two times apart, and
  the fix belongs to the engines, not to a longer timeout.
- **`wgpu-core-remote` is young.** It first shipped with 31.0.0 and follows Firefox's and Servo's needs. Its types
  stay behind `genet-webgpu-api`, so a change upstream lands in one crate.
- **Drivers.** One GPU run per adapter at a time, as in the WebGL lanes, or results move.
- **Two libraries validating.** Checks written in the binding that wgpu-core also makes will drift. The binding checks
  only what the spec puts on the content timeline.

## Findings

- 2026-12-28, **measured** on Linux with Mesa's software Vulkan driver, in a scratch crate outside Genet: wgpu
  30.0.2 and `wgpu-core-remote` 31.0.1 build into one program and both open a device. A device descriptor is
  90 bytes in postcard. A buffer with a forbidden usage is caught by an error scope, and writing to it reports
  one more error without a panic. `mapAsync` settles from another thread's poll. Destroying the page device
  reports `Destroyed`, and the other device still renders. A freed id panics the thread. The source is in the
  receipt file.
- 2026-12-28, **not measured:** anything on DX12, Metal or a hardware driver, sharing a texture between the two
  versions, and whether a real device removal spreads as Microsoft describes. P2 and P7 test these.
- 2026-12-28, **read:** Graft's shared surfaces exist for DX12, Metal and Vulkan and accept only `rgba8unorm`, plus
  `bgra8unorm` on Metal. Cue's two-process handoff is recorded as passing on an AMD 780M and an RTX 4060 (O-PC),
  T-PC, and an AMD Vega 56 Mac.
- 2026-12-28, **measured** on Linux, compile only: Vello PR 2136 merges into upstream `main` without a conflict, and
  `vello_gpu` and `vello` compile on wgpu 31.0.1. Its first commit's Rust edits compile on the fork's
  `mark-ik/all-vellos` branch too, and that branch's shader tests pass. With `wgpu-profiler` on, upstream's
  merged tree doesn't compile. No picture was drawn and no other platform was built. Commands are in the receipt file.
- 2026-12-28, **read:** `wasi:webgpu` and its wasmtime host, for the WebAssembly note in section 10. Neither was run.
- 2026-12-28, **read:** the CTS copy in paredros is `4adb7500` of 2025-10-08.

## Progress

- 2026-12-28: plan.
- 2026-12-28: P1 and D3 use upstream's written port of Vello. Section 10 has a WebAssembly note.
- 2026-12-28: D2 to D4 recorded, and the plan placed in Genet.
- 2026-12-28: WebGL will join the helper (page processes D4).
