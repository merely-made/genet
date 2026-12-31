# Page processes plan: pages and the GPU outside the browser's process

**Status (2026-12-31): plan, nothing built.** Every document moves into a sandboxed process, shared only by pages of one
site in one subgraph. People see which nodes are running, what they cost, and can put them to sleep. The wgpu device that draws pages and
interface moves into a drawing process. The browser's process keeps files, keys, the network, storage, windows and input.

Written from Genet `ff99fbb`, Netrender `5296b44` and Turnstone `9856259`; the changes of 2026-12-31 from Genet `03e0c9c`,
Turnstone `89e4ca8`, Vano `98a627d` and Graphshell `ae46ace`. Facts are **measured** (run), **read** (seen in code or a
source) or **inferred**.

**Where the device is today:** in the browser's process. One `RenderCore` in the host owns it, and Netrender,
WebGL, GPU canvases, the Map and imported frames share it (**read**). Pages run in that process too. Only
dedicated workers can have a process, and it has no OS sandbox (`script-runtime-api/worker_process.rs`, **read**).
In Turnstone pages also run on the window's thread: the shell holds their sessions (`src/shell/content_pool.rs`),
`DocumentSession` isn't `Send`, and no thread or `catch_unwind` around them was found (**read**, not run). A page that
hangs or panics takes the window with it.

## 1. The processes

| Process | How many | Holds | Never holds |
|---|---|---|---|
| Browser | one | windows, input, files, keys, network, cookies, storage, Cambium's own panels, which site and subgraph each page is in | page code; in the end, a wgpu device |
| Page | one per profile, subgraph and site | script engine, DOM, style, layout, its dedicated workers | device handles, files, sockets, another site's data |
| Drawing | one | the shared wgpu device, Netrender, page fonts and images, the finished window | cookies, keys, page script |
| Page GPU (`genet-gpu-process`) | one, started on first use | everything that runs a page's shaders: WebGL 1, WebGL 2 and WebGPU, each on devices of its own | the device that draws the interface |

A page sends its `Scene` straight to the drawing process over a channel the browser made for it. The browser
sends its own scene the same way, with a place for each page. The browser never reads a page's scene, so page
fonts and images aren't parsed beside files and keys.

**What shares a page process (D6).** Pages of one profile, one site and one subgraph. Nothing else shares, whatever the
limit says.

- A **site** is the scheme and the registrable domain, or the host where there is none. The public suffix list decides, as
  it does in netfetcher today, so `alice.github.io` and `bob.github.io` are two sites.
- A **subgraph** is the host's to name. Each page arrives with an opaque key: Turnstone fills it, and a host without
  subgraphs gives one per tab. Mark also said "graphlet", which Mere's `TERMINOLOGY.md` retired for this word.

**Pages that can reach each other stay together (proposed).** A window group is the windows that can reach each other
through `opener` and frames. Its pages of one site need one runtime (D2), so this comes before the subgraph:

- In a page A that frames B that frames A, both As share one process and reach each other, and B has its own.
- A popup of the opener's site stays in the opener's process, even if its node lands in another subgraph.
- A running page never changes process. A node moved to another subgraph changes at its next load or wake, once no
  running page can reach it.

| Document | Process |
|---|---|
| Web page, capsule, note, reader view, scripted or not | by the rules above |
| `about:blank`, `srcdoc`, `blob:` | that of the origin it inherits or was made by |
| Opaque origin: sandboxed frame, `data:` | its own |
| `file:` | its own per file |
| The same site in two subgraphs | two, unless the pages can reach each other |
| Two users of one host, `/~alice/` and `/~bob/` | two, as far as they can be split (D7) |
| Different sites | always separate. At the limit a page is put to sleep, or the limit is exceeded (P7) |

**How far users can be split.** A capsule has no scripts, so the split by path is complete there. On the web an origin has
no path: `~alice` and `~bob` share cookies and storage and may script each other's frames. Pages that do reach each other
stay together. For the rest, two processes keep their memory apart, and their storage stays shared.

**In-process pages become a developer switch (proposed),** for debugging and as the baseline to time against. No kind of
document gets it by default.

Shared and service workers need a process for their profile and site that outlives one window. Their plans own that.
One site can now run in several processes, so the browser carries `storage` events and `BroadcastChannel` between them.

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

The quotes are Mark's. The choices of mechanism, the wording by site, the order of work, the gates and whatever is marked
proposed are this plan's.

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

- **D5. Everything is sandboxed by default (Mark, 2026-12-31).** Offered an in-process tier for a person's own pages, he
  asked: "Why wouldn't we just sandbox it all? By default?" So local files, notes and capsules get a sandboxed process as
  web pages do, and the setting that kept `file:` documents in-process goes. Outcome: refines D1.

  Links: area web platform · amends page-processes D1 · plans page-processes P1, page-processes P3 · summary Every document runs in a sandboxed process by default, whatever its kind or origin.

- **D6. One domain in one subgraph shares a process (Mark, 2026-12-31).** "What if domains within a graphlet or domains
  within a subgraph, right? What if those share a process?" And, when the answer mixed up two domains: "things that share a
  domain within the subgraph, right?" Outcome: refines D1. It replaces this plan's grouping by window group and site,
  which let unrelated tabs of one site share at the limit.

  Links: area web platform · amends page-processes D1 · draws on page-processes D2 · plans page-processes P2, page-processes P5 · summary Pages share a process only when they share both a domain and a subgraph.

- **D7. Users of one host are split where they can be (Mark, 2026-12-31).** Asked about splitting `~alice` and `~bob` on one
  tilde by path: "Yeah, to the extent that we can split." Outcome: refines D6.

  Links: area web platform · amends page-processes D6 · plans page-processes P2 · summary Users on one host are split by path as far as the web's origin rules allow.

- **D8. People see which nodes are active, and wake or sleep them (Mark, 2026-12-31).** "definitely we should communicate to
  people like what nodes are active and what nodes are not active, and allow people to make nodes active or make them
  inactive in order to manage processes." On a limit: "maybe like 10 or whatever", so it is a setting. Outcome: new.

  Links: area web platform · draws on page-processes D6 · plans page-processes P7 · summary Hosts show which nodes are running, let people wake and sleep them, and set a process limit.

- **D9. The limit is a setting, and its memory cost is shown (Mark, 2026-12-31).** Asked whether his limit of 10 means page
  processes in total or pages in one process: "That's configurable but the memory costs should be communicated clearly".
  So this plan makes both numbers settings. The total starts at 10, and pages in one process start without a limit.
  Outcome: refines D8.

  Links: area web platform · amends page-processes D8 · plans page-processes P7 · summary Process limits are settings, and hosts show clearly what memory they cost.

- **D10. Whole pages may run as wasm (Mark, 2026-12-31).** Told that Graphshell's component plan keeps the DOM and JS engines
  native, and asked to allow wasm for them, as the default only after he has seen the timings: "Sure." This departs from
  one line of Graphshell's stack components plan
  (`graphshell/design_docs/graphshell_docs/implementation_strategy/2026-12-29_stack_components_plan.md`, P8's table), which
  keeps "page isolation, DOM, JS engines and paint native to the engine". For Genet's pages this decision holds. Outcome: new.

  Links: area web platform · draws on page-processes D5 · plans page-processes P1, page-processes P8 · summary Whole pages may run as wasm inside their process; it becomes the default only after Mark has seen the timings.

### Direction, not ruled

Mark, 2026-12-31, thinking aloud: "if we control the platform, then why wouldn't we just use Vano? But I don't know." He
also asked for thought on wasm64, threads, the GPU and the range of Vello renderers. The answers here are proposals.

| Subject | Direction |
|---|---|
| Engine | Vano wherever we control the platform, natively and as a wasm64 guest (P8). Bole's part is smaller: a second opinion in tests, and browsers without 64-bit memory. Safari got it in 27.3, on 2026-12-14, so that leaves older versions |
| Processor | The system spreads processes and threads over the cores. The browser adds what the system can't know: what is on screen, and so which pages come first. A wasm guest runs on one thread, so the gain comes from many pages at once, not from one page split up |
| GPU | One shared device in the drawing process. Pages send scenes and never hold a device |
| Vello | Classic draws windows, as today. Netrender already has optional `vello-cpu` and `vello-hybrid` (**read**). The CPU renderer could draw thumbnails, the last pictures of sleeping nodes, and everything on a machine without a usable GPU |
| Xilem's model | Stays with Cambium's panels in the browser's process |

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
| Memory per page process | engine heap, style data and fonts. A page with ten frames from ten sites has ten more, and a site open in two subgraphs has two. The limit in P7 answers this |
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

P1 first. P2, P4 and P6 can then run side by side. P3 needs P2, and P5 needs P2 and P3. P7 needs P2. P8 needs P3 to be a
second wall, and its guest can be timed in Ortet as soon as P1's contract stands.

### P1. A page in another process

**The contract comes first (proposed).** The unit is one whole page, with the frames and windows of its site that can
reach it. Script, DOM, style and layout stay together, because they call each other all the time. The seam is the page's
edge: input, sizes, fetched bytes and answers go in; scenes, requests and state come out. It is written in WIT, and names
the calls that must wait. Scenes cross as bytes in changed parts, since section 3 shows that encoding is the cost.
In-process, child process and wasm guest (P8) are three routes under one contract.

Then the channel, `Scene` with fonts and images sent once, input and answers as messages. The receiving end is named and
written as the drawing owner, in the browser's process at first, so P6 moves it without changing pages. Dedicated
workers are started by the browser once P3 forbids pages to start programs.

**Done when** Ortet shows a scripted page from a child process; the in-process route runs through the same WIT contract;
killing the child leaves Ortet running, and so does a page that loops forever; web test results match the in-process
route; and memory, start time and waiting calls are recorded on O-PC and the M4 iMac.

### P2. The browser decides who the page is

It also decides which process a page goes to, by D6, D7 and the rules in section 1. The path that names a user is a list in
the settings that starts with `/~name/`, since some hosts use another form.

**Done when** a test child that lies about its site, storage key or image ids gets nothing that belongs to another
site; tests show that one site in one subgraph shares a process, that two subgraphs, two sites and two users' capsules
don't, and that a node moved while it runs keeps its process and the pages it can reach; the web platform tests for
opaque response blocking (`fetch/orb`) pass or name what is left; and HttpOnly cookies never reach a child.

### P3. The OS sandbox

Every kind of document moves out, scripted or not (D5). In Turnstone that includes capsules (`SmolwebDocumentSession`, from
Inker) and notes, which implement the same `DocumentSession`. `KnotDocumentSession` opens its own file today
(`src/knot_document_surface.rs`, **read**), so reading and saving have to move to the browser's side first. Turnstone
and Inker own those moves. The mechanisms to start from are in Mere's custody hardening
plan (`mere/design_docs/archive_docs/2026-10-28/2026-10-21_custody_isolation_and_security_hardening_plan.md`).

**Done when** a test child on Windows, macOS and Linux fails to open a file, open a socket or start a program, and Ortet
runs no document in its own process, local files included, unless the developer switch is on.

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

### P7. Nodes that sleep

Genet reports each page's state and does what it is told. The host shows it and chooses. Turnstone draws the marks on its
nodes and offers wake and sleep for a node or a whole subgraph (D8). The limits are settings with their cost beside them
(D9). How both work is proposed here.

**When pages sleep:**

- **A soft limit.** `page_process_limit` counts all page processes and starts at 10. Past it the browser puts pages to sleep.
  If none can sleep, it goes over the limit rather than mixing sites or subgraphs.
- **A second, optional limit.** `pages_per_process` starts a new process for the same site and subgraph past its number.
  It is off at first, since more processes cost more memory. Pages that can reach each other are never split.
- **Which go first.** Whole subgraphs that aren't on screen, the least recently used first. A process ends only when all its
  pages sleep, so sleeping a subgraph frees memory and sleeping one page of a shared process may not.
- **Which stay.** Never a page on screen, nor one marked to stay awake. Pages with sound, a call or edits that aren't sent go
  last. Pages that can reach each other sleep together.
- **Hidden isn't asleep.** A hidden page keeps running at low priority and stops drawing.
- **One spare process** is kept started, with no site yet, so a new page or a wake needn't wait for one.
- **What a sleeping node keeps:** its last picture, address, scroll position and form entries, but no passwords.
- **Waking reloads,** then restores the scroll position and the entries. A page that came from a sent form asks before
  sending it again.

**What the memory costs, as people see it:**

| Where | What it shows |
|---|---|
| A node with a process of its own | what that process uses now |
| Nodes that share a process | one figure for the process, with the nodes that share it: "340 MB, shared by 4 pages". It is never divided among them, because the engine's heap, styles and fonts have no exact split |
| A subgraph | the sum of its processes, each counted once |
| Sleep, on a node or subgraph | what the process uses now, as what would come free. For one page of a shared process it says that little comes free until the others sleep, and offers to sleep them together |
| The limit, beside the setting | how many processes run and what they use together, the machine's memory, and what a higher limit is likely to add |

- **Only measured figures are shown as fact.** Each is the process's private memory as the system reports it, with its time
  of reading. Memory shared between processes, such as fonts, is one line of its own. What a page holds in the drawing
  process and the GPU helper is counted by its channel and added on a line of its own.
- **What a higher limit adds is a forecast and says so.** It is a range from the page processes measured on that machine,
  with their number: "likely 150 to 400 MB each, from 23 pages on this computer". Before there are enough, it says that
  nothing has been measured yet and gives no number.
- **After a sleep** the host shows what really came free, so a wrong expectation corrects itself.
- **With P8 a page's own share becomes exact:** each guest has its own memory, whose size is known. The process's figure
  stays beside it.

The figures in quotes are examples of the wording, not measurements.

Chrome and Firefox do much of this (Findings). The rules of Graphshell's `forme/pressure.rs` come along too: a budget for
active and warm nodes, a smaller one per origin, and exempt origins. Turnstone's dead code verdicts brief (2026-12-20, G1)
deletes that code and keeps its policy.

**Done when** 30 nodes over three subgraphs settle at the limit in Turnstone, and no page on screen is put to sleep; the marks
on the nodes match the processes that run; a person can wake and sleep a node and a subgraph; a woken page has its scroll
position and form text back; a page with sound outlasts one without; changing either limit takes effect without a restart;
the figure for each process matches the system's own tool within 5%, on Windows, macOS and Linux; a shared process shows
one figure and names its pages; a subgraph's sum counts no process twice; the setting shows its forecast as a forecast, and
none before there are measurements; and what sleeping a subgraph was said to free is recorded against what came free, on
O-PC and the M4 iMac.

### P8. Wasm inside the page's process

Allowed by D10, and off until Mark has seen the timings. The page's engine, compiled to wasm, runs under Wasmtime in the
sandboxed process. A bug in the engine then stays in that page's own memory, and pages that share a process no longer
share an address space. It is a second wall and never the only one where a process can be had: Wasmtime fixed two critical
sandbox escapes in April 2026 (Findings).

| Where | Walls |
|---|---|
| Windows, macOS, Linux | process with an OS sandbox, then wasm if its cost is acceptable |
| iOS with Apple's browser engine entitlement (EU, Japan) | a content process per page from the system, then wasm |
| iOS otherwise, and the web build | wasm is the main wall, because a page can't get a process of its own. Without compiled code on iOS, Wasmtime's interpreter costs 8 to 32 times as much by the stack plan's D28 |

- **The first guest is Vano on wasm64,** as a plain module with bindings written by hand. Wasmtime supports 64-bit memory, but
  its 64-bit components are unfinished and off by default, so WIT describes the seam before it can generate it.
- **What exists is smaller than a page.** `genet-scripted-worker` builds Vano for wasm64 with script and DOM only, without
  layout or scenes, over browser glue (`wasm-bindgen`). Its build script still asks for the package by an old name
  (`support/build-scripted-workers.ps1`, **read**), so it has to be mended first.
- **Compiled code needs executable memory.** Building it ahead of time keeps the compiler out of the page's process, but the
  sandbox must still allow the finished code (**inferred**).

**Done when** Ortet shows the P1 page from a Vano guest through the same contract; web test results match the native child; a
trap in the guest ends only its page; and script, layout, start time and memory are recorded for native and wasm on O-PC and
the M4 iMac. Mark sees those figures before wasm becomes the default.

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
- **Which subgraph counts.** A node can be in several subgraphs or in none, because a subgraph is a selection and not a
  container. Proposed: the one the page was opened in, else the window's.
- **A page's own WebAssembly inside a wasm guest.** wasmi inside the guest is slow twice over. The other way is a second
  instance beside the guest, which puts calls across the seam.
- **Resume instead of reload.** A wasm guest's memory could be saved whole and brought back after P8. Sockets, timers and
  GPU handles would not come with it.
- **System fonts.** Layout needs them, so the sandbox allows the files or the browser hands them over.
- **Compute on the shared device**, such as Burn through CubeCL: which process it belongs in is not worked out.

Settings: `page_processes` (shared by site and subgraph, or one per page; in-process as the developer switch),
`page_process_limit`, `pages_per_process`, `page_wasm` (off until D10's timings), sites that stay awake, the paths that
name a user, `drawing_process`.

## Findings

- 2026-12-28, **measured:** the table in section 3; an article page's real scene, 241 ops at 1280 by 800, took 4.5 ms with its
  three fonts (1,357 KB) and 0.62 ms without (154 KB). Method in the
  [receipts](archive_docs/receipts/2026-12-28_page_processes_plan_receipts.md).
- 2026-12-28, **read:** WebGL commands already cross from worker processes, each waiting for its reply
  (`script-runtime-api/worker/webgl.rs`). At about 0.03 ms a trip, 1,000 commands would take longer than a 60 Hz frame.
- 2026-12-31, **read:** the wasm64 path. `genet-scripted-worker` takes Vano on 64-bit targets only, and Vano's
  `ecmascript_atomics` has a single-threaded form for "Genet's first wasm64 content worker". Rust's
  [`wasm64-unknown-unknown`](https://doc.rust-lang.org/rustc/platform-support/wasm64-unknown-unknown.html) is tier 3 without a
  prebuilt `std`. [Wasmtime](https://docs.wasmtime.dev/stability-wasm-proposals.html) has 64-bit memory in tier 1, 64-bit
  components off by default and unfinished, and known problems with shared memory.
- 2026-12-31, **read:** 64-bit memory in browsers. Chrome 133 and Firefox 134 have it
  ([MDN](https://github.com/mdn/browser-compat-data/blob/main/webassembly/memory64.json)), and now Safari 27.3
  ([Apple](https://developer.apple.com/documentation/safari-release-notes/safari-27_3-release-notes)). The archived worker
  plan of 2026-06-24 still names Safari as the platform without it.
- 2026-12-31, **read:** Wasmtime's [advisories of 2026-04-09](https://bytecodealliance.org/articles/wasmtime-security-advisories) include two
  critical sandbox escapes, one in Winch and one in Cranelift on aarch64.
- 2026-12-31, **read:** other browsers under load. [Chromium](https://chromium.googlesource.com/chromium/src.git/+/refs/heads/main/docs/process_model_and_site_isolation.md)
  has a soft process limit, reuses processes for one site and often keeps a spare. [Firefox](https://hacks.mozilla.org/2021/10/tab-unloading-in-firefox-93/)
  unloads the least recently used tabs when memory is critically low, never the one in front, spares sound and calls where
  it can, and restores scroll position and form data.
- 2026-12-31, **read:** Apple's [BrowserEngineKit](https://developer.apple.com/documentation/browserenginekit/designing-your-browser-architecture) gives a
  browser as many sandboxed content processes as it needs, one rendering and one networking process. It takes an
  entitlement, offered for the [EU and Japan](https://developer.apple.com/documentation/browserenginekit/developing-a-browser-app-that-uses-an-alternative-browser-engine).
- 2026-12-31, **read:** `forme/pressure.rs` defaults to 100 active and warm nodes and 20 per origin, and advises instead of
  forcing.

## Progress

- 2026-12-28: plan.
- 2026-12-28: WebGL goes to the helper (D4), and P4 says how.
- 2026-12-31: everything sandboxed by default (D5), processes shared by domain and subgraph (D6, D7), active and sleeping
  nodes (D8, P7), the page contract in P1, and wasm inside the process as a proposal (P8).
- 2026-12-31: limits are settings with their memory cost shown (D9, P7), and whole pages may run as wasm (D10, P8).
