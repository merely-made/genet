# Page processes plan: pages and the GPU outside the browser's process

**Status (2026-12-28): plan, nothing built.** Web pages move into sandboxed processes of their own, split by
site. The wgpu device that draws pages and interface moves into a drawing process. The browser's process keeps
files, keys, the network, storage, windows and input.

Written from Genet `ff99fbb`, Netrender `5296b44` and Turnstone `9856259`. Facts are **measured** (run), **read**
(seen in code or a source) or **inferred**.

**Where the device is today:** in the browser's process. One `RenderCore` in the host owns it, and Netrender,
WebGL, GPU canvases, the Map and imported frames share it (**read**). Pages run in that process too. Only
dedicated workers can have a process, and it has no OS sandbox (`script-runtime-api/worker_process.rs`, **read**).

## 1. The processes

| Process | How many | Holds | Never holds |
|---|---|---|---|
| Browser | one | windows, input, files, keys, network, cookies, storage, which site each page is | page code; in the end, a wgpu device |
| Page | one per profile, window group and site | script engine, DOM, style, layout, its dedicated workers | device handles, files, sockets, another site's data |
| Drawing | one | the shared wgpu device, Netrender, page fonts and images, the finished window | cookies, keys, page script |
| Page GPU (`genet-gpu-process`) | one, started on first use | everything that runs a page's shaders: WebGL 1, WebGL 2 and WebGPU, each on devices of its own | the device that draws the interface |

A page sends its `Scene` straight to the drawing process over a channel the browser made for it. The browser
sends its own scene the same way, with a place for each page. The browser never reads a page's scene, so page
fonts and images aren't parsed beside files and keys.

**What shares a page process.** A site is the scheme and the registrable domain, or the host where there is none. A window
group is the windows that can reach each other through `opener` and frames. So in a page A that frames B that frames A,
both As share one process and reach each other, and B has its own.

| Document | Process |
|---|---|
| `about:blank`, `srcdoc`, `blob:` | that of the origin it inherits or was made by |
| Opaque origin: sandboxed frame, `data:` | its own |
| `file:` | its own per file, unless local documents are set to run in-process |
| The same site in unrelated tabs | separate, until the process limit is reached; then they share |
| Different sites at the limit | still separate. The limit is exceeded, or a background page is unloaded |

Shared and service workers need a process for their profile and site that outlives one window. Their plans own that.

### Next to the WebGPU plan

The [WebGPU plan](2026-12-28_webgpu_pages_plan.md) puts page WebGPU in a helper and leaves the interface's device
in the host. The two fit. Its helper stays separate from the drawing process, because its reason still holds: on
Windows, two devices for one adapter in one process share one `ID3D12Device`, so a page shader that removes it
would remove the drawing device too. These parts of it change once P6 here lands:

- Where it says "host device", read "drawing process". Frames from the helper are imported there.
- Page and helper talk directly. The browser makes the channel, says which page it belongs to, sets its limits, and hears
  of lost devices from the helper.
- Replies arrive over the page's channel instead of the host's wake.
- Thread mode is for tests and for hosts that run everything in one process. It never runs inside the drawing process.
- WebGL 1 and 2 join WebGPU in the helper (D4, P4).

## 2. Decisions

The quotes are Mark's. The choices of mechanism, the wording by site, the order of work and the gates are this plan's
proposals.

- **D1. Pages don't run in the browser's process (Mark, 2026-12-28).** "I don't think that pages should run in process.
  I think that pages should run in their own processes or threads. Or they should be sandboxed in some way." Threads
  can't keep a hijacked engine from the rest of the process's memory, so this plan takes processes with an OS
  sandbox. Outcome: new.

  Links: area web platform · plans page-processes P1, page-processes P3 · summary Web pages don't run in the browser's process; this plan proposes sandboxed processes.

- **D2. The opened windows and iframes plans change (Mark, 2026-12-28).** Told that both share a runtime across sites
  and would have to change, he answered: "I'm good with changing those 2 plans." One runtime per agent
  stands, and frames of one site keep direct access to each other. Outcome: refines, by this plan's reading, the runtime ruling in the [Realms plan](2026-11-03_realms_frontier_plan.md).

  Links: area web platform · draws on page-processes D1 · plans page-processes P5 · summary One runtime per agent stands, and pages of different sites never share one.

- **D3. The device should probably get a process too (Mark, 2026-12-28).** "yeah, probably the device should have its own process
  too. I'm curious about, I guess, the costs." Taken as the direction to design for. Section 3 has the costs, and P6
  has figures to meet before it becomes the default. Outcome: new.

  Links: area painting · draws on page-processes D1 · plans page-processes P6 · summary The shared wgpu device moves to a drawing process, once its measured cost is acceptable.

- **D4. WebGL joins WebGPU in the helper process (Mark, 2026-12-28).** "Yeah, WebGL can join WebGPU in a helper process."
  Its shaders come from pages as WebGPU's do, and on Windows only another process keeps them from the device that draws
  the interface. Outcome: new.

  Links: area web platform · draws on page-processes D1 · draws on page-processes D3 · plans page-processes P4 · summary WebGL 1 and 2 run in the page GPU helper beside WebGPU, away from the device that draws the interface.

## 3. What the drawing process costs

**Measured** on a 4-core Linux cloud machine without a GPU, release build: a synthetic interface scene, encoded with
postcard, sent to a second process, decoded there and acknowledged. Fonts not included. "Paced" waits 8 ms between
frames, which lets the cores idle as they would in a real window.

| Interface scene | Size | Paced, median | Paced, 95th percentile |
|---|---|---|---|
| 120 ops, 720 glyphs | 12 KB | 0.21 ms | 0.31 ms |
| 600 ops, 6,000 glyphs | 80 KB | 0.54 ms | 0.80 ms |
| 3,000 ops, 30,000 glyphs | 400 KB | 1.8 ms | 2.6 ms |
| 12,000 ops, 120,000 glyphs | 1.6 MB | 7.8 ms | 10.2 ms |
| 1 MB of raw GPU rows, shared memory | 1 MB | 0.45 ms | 0.58 ms |

A frame at 60 Hz has 16.7 ms and at 120 Hz 8.3 ms. So:

- **A changed frame costs roughly 0.2 to 2 ms** for scenes up to 400 KB. Where real Turnstone windows fall in that range
  isn't known; P6 records some. An unchanged window sends nothing.
- **A very dense window costs too much if it is sent whole.** Shared memory saves at most about 20%, and raw bytes cross
  far faster than an encoded scene of the same size, so most of the time is encoding and decoding. Send only the parts
  that changed.
- **Large raw data is cheap** through shared memory. That is the shape of the Map's rows.
- **The GPU's own work should stay the same** (**inferred**), since the same scene is drawn.

Costs of the drawing process that are not measured:

| Cost | What is known |
|---|---|
| Presenting | None extra if the drawing process can present to the window. Otherwise one copy of the window per frame |
| Memory | One more process with its driver. The browser gives up its device in exchange. Fonts are held twice unless shared |
| Startup | One more process and its device before the first frame. It can start while the browser loads |
| Reading pixels back | Captures and synchronous canvas reads wait for a round trip, 0.15 ms paced, on top of the GPU |
| Windows, macOS, real GPUs | Everything above |

Costs of page processes, none measured yet. P1 measures them before its design is fixed:

| Cost | What decides it |
|---|---|
| Memory per page process | engine heap, style data and fonts. A page with ten frames from ten sites has ten more |
| Starting one | paid when a navigation changes site. A spare process kept ready can hide it, at the price of its memory |
| Calls that must wait | `document.cookie`, `localStorage`, synchronous XHR and canvas reads become round trips, unless a copy is kept in the page |

**The larger cost is the work.** Interface code that holds a `wgpu::Device` has to send data instead (**read**): the
Map's icon drawing (`graphshell/host/crates/canvas/cartography/src/canvas/node_tier/gpu.rs`), Turnstone's frame importers for CEF, Servo and system web
views (`src/shell/surface_frames`, `weld`, `scry`), pane rasters and captures. The Map already separates its rows from
its GPU code, so that part is small. The importers are the hard part, because each receives a platform handle.

**What it buys.** A driver crash, a wgpu bug or a hostile font lands in a process with no files or keys, once that
process has a sandbox of its own (P6). The interface survives it. The last scene of each page is already there, so
scrolling a busy page smoothly becomes possible later. That needs input routing this plan doesn't include.

### Getting the finished picture into the window

| System | Route | State |
|---|---|---|
| Windows | a DirectComposition child window owned by the drawing process | Chromium does this (**read**, [dcomp_presenter.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/ui/gl/dcomp_presenter.cc)) |
| macOS | `IOSurface` handed to the browser's window layer | public API. Chromium's default, `CALayerHost`, has to be declared by hand (**read**, [TeamDev](https://teamdev.com/jxbrowser/blog/cross-process-rendering-using-calayer)) |
| Linux | DMA-BUF attached to the browser's Wayland surface; X11 undecided | **inferred** |
| Web build | none. One canvas, one page, no drawing process | the outer browser's GPU process does this job |

Cue already hands frames between two processes on DX12, Metal and Vulkan, recorded in the WebGPU plan. It proves the
handles. It doesn't prove window presentation.

## 4. Rules at the boundary

- **The browser says which site a page is.** Referrer, user activation, storage and image ids are checked against the
  browser's record of the channel. The record bounds the site and not the origin: a hijacked process of `a.example.com`
  can pose as `b.example.com`. Processes by origin would close that and could be a later setting.
- **A page never receives bytes it may not read.** Netfetcher hides the status and headers of an opaque response and
  passes its body on (`netfetcher/src/fetch/finalize.rs`, **read**). The browser needs
  opaque response blocking: cross-site scripts, style sheets and images may enter without CORS, and anything that
  looks like HTML, JSON or another private document may not. HttpOnly cookies never enter a page process.
- **Cross-site images can stay out of the page,** decoded by the drawing process and named by id. A 2D canvas that draws one
  must then be drawn there too, which goes against the CPU canvas in the page. P4 decides it.
- **Every id is per channel.** WebGL texture numbers come from one shared counter today
  (`genet-render-host/src/lib.rs`, **read**).
- **Everything that arrives is checked:** sizes, counts, nesting, ids.
- **The drawing process bounds each page:** its place in the window, its memory, its scene size.
- **If the sandbox can't start, the page doesn't load.** By Mere's plan that includes Linux kernels without Landlock ABI 6.

## 5. Order of work

P1 first. P2, P4 and P6 can then run side by side. P3 needs P2, and P5 needs P2 and P3.

### P1. A page in another process

The channel, `Scene` with fonts and images sent once, input and answers as messages. The receiving end is named and
written as the drawing owner, in the browser's process at first, so P6 moves it without changing pages. Dedicated
workers are started by the browser once P3 forbids pages to start programs.

**Done when** Ortet shows a scripted page from a child process, killing the child leaves Ortet running, and web test
results match the in-process route, and memory, start time and waiting calls are recorded on O-PC and the M4 iMac.

### P2. The browser decides who the page is

**Done when** a test child that lies about its site, storage key or image ids gets nothing that belongs to another
site; the web platform tests for opaque response blocking (`fetch/orb`) pass or name what is left; and HttpOnly cookies
never reach a child.

### P3. The OS sandbox

Unscripted remote pages move out as well as scripted ones. The mechanisms to start from are in Mere's custody hardening
plan (`mere/design_docs/archive_docs/2026-10-28/2026-10-21_custody_isolation_and_security_hardening_plan.md`).

**Done when** a test child on Windows, macOS and Linux fails to open a file, open a socket or start a program.

### P4. WebGL in the helper, canvas in batches

**WebGL moves, it isn't rewritten.** WebGL 1 and 2 are one implementation with two profiles, `webgl-wgpu`, on wgpu and without
OpenGL (WebGL plan W1, W3). It takes a device from whoever runs it, and its commands carry no graphics types (W2), so
the code moves to the helper as it is. Four things are new:

- Commands go in batches. Only calls that return something wait, such as `getError`, `readPixels` and `getUniformLocation`.
- The finished picture crosses as a shared texture, by the route the WebGPU plan builds for its canvas. WebGL already
  copies its drawing buffer once to present, so that copy should become the shared one (**inferred**).
- WebGL gets a wgpu device of its own in the helper. On Windows it still shares the D3D12 device with page WebGPU, so a bad
  page can cost other pages their contexts. The interface keeps drawing, and those pages get `webglcontextlost`.
- Texture sources that live elsewhere, such as a GPU 2D canvas in the drawing process, cross as a shared texture or as bytes.

2D canvas stays with the drawing process. Pages give it no shaders.

WebGL can be the helper's first client. It has a command seam today and page WebGPU has none, so the process, its restart
and the frame route could be proven on WebGL before WebGPU exists. That order is a proposal.

The OpenGL route through Graft is something else: it brings the finished frames of the embedded Servo engine onto our device.
Genet's own WebGL never uses it, and P6 owns its move with the other frame importers.

**Done when** the WebGL 1 and 2 conformance results match the in-process route on DX12, Metal and Vulkan; killing the helper
costs pages their contexts and the interface nothing, and a page that restores its context draws again; and the frame times
of a named set of animated pages stay within 10% of the in-process route.

### P5. Sites kept apart

Cross-site frames and opened windows get their own processes, with the drawing owner placing one scene in another. This
phase owns what both plans need:

- **The remote window.** `closed`, `length`, `w[0]`, named children and `parent` answer at once, so each process keeps a
  copy of its group's window tree, updated by message. `postMessage`, `close`, `focus` and setting `location` are sent.
  `event.source` makes a remote window on demand. `MessagePort`s move between processes.
- **Input.** The browser finds the page under the pointer from the slots' places and clips, which the drawing owner reports.

**Done when** a frame and an opened window from another site each run in their own process, `postMessage` works both
ways, and frames of one site still reach each other's objects.

### P6. The drawing process

1. Measure on O-PC and the M4 iMac first, with recorded Turnstone windows: time from input to picture, memory, startup.
2. Send only changed parts of a scene.
3. Presentation per system, by section 3.
4. Move the Map's drawing, the frame importers and captures.
5. A sandbox: no files beyond the driver's, no sockets, no starting programs. How far that goes with a GPU driver loaded
   differs by system, and is recorded for each.

In-process drawing stays as a setting, `drawing_process`, and is the only mode of the web build.

**Done when** killing the drawing process loses no page state and the windows redraw, on each system; the browser's
process opens no wgpu device in this mode; a test client in the drawing process fails to open a user file or a socket; and
on both machines the recorded windows miss no more frames than in-process drawing, with the added time per changed frame
stated. Mark sees those figures before it becomes the default.

### Gates (proposed)

- **WebGL on by default for the open web:** after P4, by the same reasoning as the WebGPU plan's D2.
- **Scripts on by default for the open web in Turnstone:** after P1, P2, P3 and P6. Without P6, page fonts, images and
  shaders still reach native code beside your files and keys. Until P5, a hostile frame can still read what is typed into
  the page around it.
- **Shared cookies for scripted pages:** after P5. Until then a hostile frame shares memory with the page around it.
  Turnstone withholds them today (**read**).

## 6. Open

- **WebAssembly.** wasmi stays the default for pages until P3. Wasmtime's compiler needs executable memory, which
  the sandbox would then have to allow.
- **System fonts.** Layout needs them, so the sandbox allows the files or the browser hands them over.
- **Compute on the shared device**, such as Burn through CubeCL: which process it belongs in is not worked out.

Settings: `page_processes` (per site, per tab, off for local documents), a process limit, `drawing_process`.

## Findings

- 2026-12-28, **measured:** the table in section 3; an article page's real scene, 241 ops at 1280 by 800, took 4.5 ms with its
  three fonts (1,357 KB) and 0.62 ms without (154 KB). Method in the
  [receipts](archive_docs/receipts/2026-12-28_page_processes_plan_receipts.md).
- 2026-12-28, **read:** WebGL commands already cross from worker processes, each waiting for its reply
  (`script-runtime-api/worker/webgl.rs`). At about 0.03 ms a trip, 1,000 commands would take longer than a 60 Hz frame.

## Progress

- 2026-12-28: plan.
- 2026-12-28: WebGL goes to the helper (D4), and P4 says how.
