# Canvas 2D and OffscreenCanvas

**Status 2026-12-14** Window and worker canvases, native surfaces, ordered filters and isolated layers are live. See Progress and Findings for coverage and limits.

The 2026-12-06 census (Genet `afb0f59e54e`, vendored WPT) found 3,699 files under `html/canvas`: 252 pass, 2,930 fail, 34 error and 483 skip. Bole and Vano fail identically, so the whole gap is on the host side. Per-file results are in `Code/testing/genet/canvas-lane/canvas_files_vano.tsv`. The raster research behind the rulings is in `Code/testing/genet/canvas-lane/2026-12-07_canvas_raster_research.md`.

## Rulings (Mark, 2026-12-07)

- **R1. Backend.** Every canvas rasterizes on the CPU by default, and the CPU output is the reference. The GPU is an opt-in promotion governed by a policy whose thresholds are all settings. `willReadFrequently`, worker realms and wasm builds always use the CPU.
- **R2. GPU renderer.** netrender's sparse-strips GPU renderer (`netrender-gpu`). Classic vello does not rasterize canvases.
- **R3. Raster lives in netrender.** netrender's sparse sessions gain persistent targets and the full Porter-Duff and blend set, so other consumers get them too. Genet keeps the canvas spec semantics and lowers them to netrender.
- **R4. Device loss.** A GPU-backed canvas follows the spec: fire `contextlost`; unless it is cancelled, reset the context and fire `contextrestored` on the replacement core. A CPU-backed canvas never loses content.
- **R5. Destructive composite ops on GPU.** Superseded by R10.
- **R6. Worker frames.** Committed OffscreenCanvas frames cross the worker wire as binary frames, not JSON or base64.
- **R7. Crate and bindings.** A new engine-agnostic crate, `genet-canvas2d`, used by window and worker realms. Script records drawing into a batched numeric command buffer that Rust decodes at flush points. Canvas JS lives in its own bootstrap file shared by window and worker, not in `dom/bootstrap.js`.

## Rulings from the review (Mark, 2026-12-07)

- **R8 (F1). netrender features.** `wgpu` and classic vello become optional, default-on features of netrender: `wgpu` (default) and `classic-vello` (default, requires `wgpu`). The sparse CPU renderer and the scene types build with neither. Scene types take peniko and kurbo directly instead of through `vello::`, and the two `netrender_device` types they use (`GradientKind`, `SurfaceKey`) move to a module that does not need wgpu. The subtractive `without-classic-vello` feature is removed. The CPU `SparseSurface` lives in netrender proper. Cargo unifies features across a workspace build, so the worker-process check is per package (`cargo tree -p genet-worker-process`), and the worker binary is built on its own.
- **R9 (F2). Fonts.** A new crate, `genet-fonts`, owns the font collection: system fonts plus per-scope (document or worker) registered web fonts and `FontFace` objects. It also owns single-run shaping and metrics on parley. Livery takes its `FontContext` from it instead of owning one (`genet-livery/src/text/shaping.rs`), and Livery's host-supplied font ledger (`document/resources.rs`) moves into it. Canvas text and the worker process link `genet-fonts` without Livery or wgpu.
- **R10 (F3, replaces R5).** Destructive composite ops lower as isolated layers on the GPU surface, which the sparse GPU scheduler implements. A canvas demotes to the CPU only for masks and for filters the GPU surface lacks. `clearRect` never demotes.
- **R11 (F4).** Script only records. The render host rasterizes GPU canvas batches when it pulls the frame, under checked admission. Script-thread readback of a GPU canvas is a demotion, the only synchronous GPU wait script can cause.

## Done-conditions

- None of the census failure kinds caused by missing surface remain under `html/canvas` on either engine: "Not a callable object", undeclared `OffscreenCanvas`, `ImageData`, `DOMPoint`/`DOMMatrix`, `Path2D`, `createImageBitmap`, `FontFace` or `CanvasFilter`.
- A fresh `html/canvas` census is recorded against the 2026-12-06 baseline (252 files, 254 of 5,280 subtests) with zero files regressed. Every file still failing is listed in Findings by cause: missing filter primitive, text and font, pixel tolerance, harness, or spec bug.
- `html/canvas` results are identical on Vano and Bole, and worker files run with `genet-worker-process` built.
- With the policy forced to GPU, the canvas subset runs on the sparse GPU renderer. Files that pass on CPU and fail on GPU are listed with the maximum per-channel difference. Edge-antialiasing gaps are fixed on the GPU side, not hidden by sending tests to the CPU.
- A forced device loss with a GPU canvas live fires `contextlost` and `contextrestored` under R4, and a CPU canvas on the same page keeps its pixels.
- A diagnostic counter asserts that no synchronous GPU wait happens on the script thread except a demotion readback.
- A diagnostic counter asserts that a draw to one canvas causes zero layout work and re-emits no paint item but that canvas's. The global `canvas_2d_generation` counter (`genet-scripted/livery.rs:857`) is gone.
- Unit tests show: a nearest-sampled identity blit of a premultiplied backdrop is bit-exact on CPU and GPU; a promote and demote round trip keeps pixels; mutating a gradient, pattern, `Path2D`, `ImageData` or source canvas after a draw does not change that draw; origin-clean taint makes `getImageData` and `toDataURL` throw `SecurityError`; a slow page makes the worker drop frames, not die.
- `cargo tree` for `genet-worker-process` and the wasm target contains neither `wgpu` nor classic `vello`.
- netrender's own tests cover persistent CPU and GPU targets, every Porter-Duff and blend mode against a persistent target, and clip-bounded unbounded ops.
- All owned Rust files stay under the 600-line ceiling.

## Ownership and boundaries

| Unit | Owns | Depends on |
|---|---|---|
| netrender `vello_backends::surface` (new) | Persistent sparse targets, compositing onto existing pixels, readback and upload | netrender-cpu, netrender-gpu, wgpu |
| `components/genet-canvas2d` (new) | Canvas spec state, paths, command decoding, lowering to netrender surface batches, text metrics, pixel conversion, backend policy | netrender (`default-features = false`, `vello-cpu`), kurbo, peniko, livery colour/font parsing, genet-fonts |
| `genet-render-host` `canvas2d` (beside `webgl.rs`) | GPU canvas surfaces on the shared device, external texture keys, recovery subscription | genet-canvas2d, netrender |
| `script-runtime-api/canvas/` (new; replaces `dom/canvas_2d.rs`) | Natives, canvas registry in `HostState`, OffscreenCanvas transfer, worker frame commit | genet-canvas2d, script-engine-api |
| `script-runtime-api/canvas/canvas2d.js` | WebIDL surface, argument conversion, sync exceptions, command buffer | the natives |
| `genet-scripted` / Livery paint | A canvas paint item per canvas generation: CPU frames through the image path, GPU frames through the WebGL external-texture path | genet-canvas2d frame types |

`genet-canvas2d` depends on neither wgpu nor any script engine, so the worker process and wasm builds link it unchanged.

## Data structures

### State (`genet-canvas2d::state`)

```rust
pub struct CanvasState {
    transform: Affine,
    clip: ClipId,                 // interned clip chain; ClipId::NONE when unclipped
    fill: Style, stroke: Style,
    line: LineStyle,              // width, cap, join, miter_limit, dash: SmallVec<[f64; 4]>, dash_offset
    global_alpha: f32,
    composite: CompositeOp,       // the 26 canvas values: Porter-Duff plus blend modes
    shadow: Shadow,               // offset (f64, f64), blur f64, color Rgba
    smoothing: Smoothing,         // enabled, quality
    text: TextState,              // font (parsed + serialized), align, baseline, direction, spacing, kerning, stretch, variant caps, rendering
    filter: FilterId,
}
pub enum Style { Color(Rgba), Gradient(GradientId), Pattern(PatternId) }
pub struct Context2d { state: CanvasState, stack: Vec<CanvasState>, path: Path, resources: ResourceTable, surface: SurfaceHandle, settings: ContextSettings }
```

- `ClipId` points into a clip table where each entry is a parent, a path in device space and a fill rule. Save and restore copy one id, not a path stack. `restore`, `reset` and a size change truncate the table back to the restored state's entries, so save, clip, restore loops do not grow it. Clip chains lower to `push_clip_path` (`netrender-cpu-0.4.0/src/render.rs:793`), not nested layers.
- **Getter state is mirrored in JS.** Property setters (`fillStyle`, `strokeStyle`, `shadowColor`, `font`, `filter`, `letterSpacing` and the rest) parse through an immediate native that rejects invalid input silently and returns the canonical serialization. JS keeps that string and a save stack mirror, so getters, `getTransform` and `getLineDash` never flush. A JS cache keyed by the input string keeps a hot `fillStyle = c; fillRect(...)` loop from calling the native every time. Origin-clean taint flips at record time, in JS.
- `ResourceTable` holds gradients, patterns, filters and image sources in slot maps. Script objects (`CanvasGradient`, `CanvasPattern`) carry a generation-checked `ResourceId`, and a gradient's colour stops can still change after it is created.
- `Rgba` keeps straight alpha as `f32`. Colour serialization (`#rrggbb` when opaque, `rgba(r, g, b, a)` otherwise) lives here; it accounts for the 89 `assert_equals` failures.

### Paths (`genet-canvas2d::path`)

`Path` stores a kurbo `BezPath` in device space, the current point and a needs-new-subpath flag. Canvas transforms points when they are added, so the current default path is device-space and `Path2D` is user-space. Device space is right for fill, clip and `isPointInPath`. `stroke` and `isPointInStroke` map the path back through the inverse of the current transform, stroke in user space and draw under the transform; a singular transform draws nothing. `arc`, `arcTo`, `ellipse` and `roundRect` follow the HTML algorithms, including the `IndexSizeError` and non-finite no-op rules. `isPointInPath` and `isPointInStroke` are pure geometry on kurbo and need no raster.

### Command buffer (`genet-canvas2d::cmd`)

Script appends to a `Float64Array` of `[opcode, argc, args...]` records, plus a string table for fonts, colours and text that are not yet interned. The decoder produces:

```rust
pub enum CanvasCmd {
    SetState(StateDelta), Save, Restore, Reset,
    Path(PathOp), BeginPath, Fill(FillRule, PathSource), Stroke(PathSource), Clip(FillRule, PathSource),
    FillRect(Rect), StrokeRect(Rect), ClearRect(Rect),
    DrawImage { src: ImageSourceId, src_rect: Rect, dst_rect: Rect },
    PutImageData { data: PixelsId, dx: f64, dy: f64, dirty: Option<Rect> },
    FillText { text: StrId, x: f64, y: f64, max_width: Option<f64> }, StrokeText { .. },
}
```

- **Invariant: a recorded command never throws.** Everything that can throw (argument conversion, `IndexSizeError`, a detached or broken image source, the `drawImage` `InvalidStateError`) is checked in JS or by an immediate native before the command is appended.
- **Flush points.** `getImageData`, `toDataURL`, `toBlob`, `convertToBlob`, `transferToImageBitmap`, `drawImage` with a canvas source, `measureText` (font state only), `isPointInPath` (path state only), a resize or reset, an OffscreenCanvas commit, and the paint pull at frame time.
- The buffer has a size cap (a setting) and flushes when it is reached.
- **Resources are snapshotted at record time.** A recorded draw refers to an immutable snapshot id, never the live object: a gradient's stops and a pattern's transform at the time of the draw, a `Path2D`'s path, `ImageData` bytes for `putImageData`, an `ImageBitmap` before `close()`, and a source canvas's current frame for `drawImage`. Mutations bump the object's version, and an unchanged version reuses the last snapshot, so snapshots cost nothing in the common case.
- **Each command is admitted separately.** A path that exceeds the flattening budget (65,536 curve lines, `netrender-sparse-0.4.0/src/flatten_error.rs:44`) is refused on its own and drops only that draw. One bad path never fails the batch, which matters because `RenderContext::render_checked` refuses the whole render (`netrender-cpu-0.4.0/src/render.rs:905-908`).

### Lowering to netrender (`genet-canvas2d::lower`)

Each drawing command becomes a netrender `SurfaceBatch` entry: shape, paint, geometry transform, paint transform, clip, compose mode, opacity and an optional shadow. Gradients and patterns take a paint transform equal to the current transform, separate from the geometry's. These canvas semantics live in Genet:

- **Shadow.** Two composites, per the HTML drawing model: first a layer holding only the shadow (`DropShadowOnly`, `netrender-sparse-0.4.0/src/filter_effects.rs:413`) composited with `globalAlpha` and the current op, then the shape composited the same way. A single shadow-plus-shape layer would give `(A over B)·α` where the spec wants `B·α` then `A·α`. The filter is pushed under an identity transform, because shadow offset and blur ignore the current transform and `FilterData::new` scales by the layer transform (`netrender-cpu-0.4.0/src/render.rs:556`).
- **Filters.** Single blur and drop shadow lower directly to netrender.
  Color operations that commute with coverage can shade solid paint once.
  Other graphs become `SurfacePaint::Filtered`: an isolated source batch
  plus earlier-result edges, clip rectangles and typed primitives. Genet
  resolves DOM, image provenance, CSS, filter units and named results.
  Netrender owns both executors, intermediate lifetimes and device access
  (see `netrender/netrender-notes/PROGRESS.md`, Surface filter graphs).
  A GPU canvas keeps the source, results and destination on the shared
  device. A plain layer uses the destination layer stack.
- **Layers.** `beginLayer` saves the outer state and starts a separate
  item list. Inner draws inherit geometry and paint. Group alpha, shadow,
  filter and composite reset until `endLayer`. The layer's own filter
  processes the group before outer global state and clipping. Saves may
  nest inside layers; neither restore nor endLayer may pop the other kind
  of entry. Open layers reject reads, exports and image-source use. Reset
  and resize discard open groups.
- **Threading.** CPU filter layers are `unimplemented!` on the multi-threaded dispatcher (`netrender-cpu-0.4.0/src/dispatch/multi_threaded.rs:557-562`), so the CPU surface uses the single-threaded dispatcher.
- **Unbounded ops.** For `copy`, `source-in` and the other unbounded modes, the canvas outside the shape but inside the clip is affected: the shape is rendered as an isolated layer that covers the clip region, then composited onto the target.
- **globalAlpha** multiplies into the layer opacity, not into the paint.
- **Patterns, smoothing and text.** Patterns map to image paints with extend modes. `imageSmoothingEnabled` and its quality map to peniko image quality. Text is shaped through parley into glyph runs.

### netrender surface (`vello_backends::surface`)

```rust
pub enum SparseSurface { Cpu(CpuSurface), Gpu(GpuSurface) }
pub struct CpuSurface { pixmap: Pixmap, scratch: Option<Pixmap>, ctx: RenderContext }
pub struct GpuSurface { front: wgpu::Texture, back: wgpu::Texture, scene: vello_hybrid::Scene, generation: u64 }
impl SparseSurface {
    pub fn apply(&mut self, batch: &SurfaceBatch, res: &mut SparseResources) -> Result<(), SurfaceError>;
    pub fn read(&mut self, rect: IntRect, out: &mut [u8]) -> Result<(), SurfaceError>;  // premultiplied RGBA8
    pub fn write(&mut self, rect: IntRect, pixels: &[u8]);
}
```

- Source-over draws onto the existing target (`TargetInit::SrcOver`). A batch that contains any other op swaps once per batch, not once per op: the previous content becomes one backdrop image paint (`ImageSource::Pixmap(Arc<Pixmap>)` on the CPU, `front` bound through `TextureBindings` on the GPU) at the bottom of a fresh scene, the batch's ops become layers above it, and the result replaces the target (`scratch` on the CPU, `back` on the GPU). The backdrop blit is nearest-sampled at identity, and a test holds it bit-exact.
- `HybridSession::render` hardcodes a clearing target (`netrender/src/vello_backends/sessions.rs:580`), so `GpuSurface` drives the sparse GPU renderer directly. Surface dimensions are `u16` throughout the sparse renderers; larger canvases are refused at creation.
- `GpuSurface` returns `SurfaceError::Unsupported(op)` for masks and for filters it lacks. Genet answers that by demoting the canvas (R10). Destructive modes lower as isolated layers.
- Only `GpuSurface::read` waits on the GPU, and it is called only for a demotion.

### Backend policy (`genet-canvas2d::policy`)

```rust
pub struct CanvasBackendPolicy {
    mode: BackendMode,                 // ForceCpu | Auto | PreferGpu
    min_gpu_area: u32, max_gpu_dimension: u32,
    demote_after_readbacks: u32,
    max_gpu_canvases: u32, max_gpu_bytes: u64,
}
pub struct BackendInputs { device_ready: bool, target: Target, area: u32, will_read_frequently: bool, readbacks: u32, gpu_canvases: u32, gpu_bytes: u64, unsupported_op_seen: bool }
```

- The host supplies the policy through the host contract. Defaults stay unset until fleet measurements exist; until then `ForceCpu` is the default mode.
- Moving a canvas to the CPU is one GPU readback into a fresh `CpuSurface`. Moving it to the GPU is one upload.

### Frames and paint

```rust
pub enum CanvasFrame { Cpu { pixels: Arc<[u8]>, size: (u32, u32), generation: u64 }, Gpu { key: ExternalTextureKey, size: (u32, u32), generation: u64 } }
```

- Each canvas has its own generation. Today there is nothing to invalidate per canvas: `genet-scripted/livery.rs:857-861` drops the whole cached frame, and `genet-livery/src/paint.rs:1634-1641` gives each canvas a positional `ImageKey` (`list.images.len() + 1`).
- **Retained canvas items.** Each canvas gets a stable `CanvasKey` from its registry id, not from emission order. The cached frame keeps canvas items as slots that point at a `CanvasKey`. A canvas generation change replaces only that slot's pixels or texture binding, with no layout and no re-emission of the rest of the list. The paint view's image table entry for a `CanvasKey` carries `content_generation` (now `None` at `paint.rs:1650`).
- **GPU frames.** `trusted_canvas_textures` collects keys only from `host.webgl_contexts` and matches the `data-genet-external-texture-key` DOM attribute (`livery.rs:48-68`, `paint.rs:1606-1613`). 2D GPU canvases extend the allow-list from the canvas registry and bind by `CanvasKey`, not by a DOM attribute. Re-minting a texture key on promotion or restore is then host-side only: no DOM mutation, nothing script can observe.
- CPU frames use the image path, premultiplied, so paint no longer converts from straight alpha. `ImagePixels.data` is `Arc<Vec<u8>>` (`image_resources.rs:23`), and the frame type matches it.

### Device loss (R4)

- There is no precedent to copy. `WebGlHost` does not subscribe to recovery; the port rebuilds it (`ports/ortet/src/shell/presenter.rs:59,127`), and WebGL `contextlost` fires only from `loseContext` (`webgl/bootstrap.js:513-519`).
- The canvas render host is a real recovery participant: it calls `subscribe` and `acknowledge_detached` (`genet-render-host/src/recovery.rs:557,630`). A new wake path carries loss and restore from the render host to the owning realm's task queue, for window and worker realms alike.
- On loss, every GPU canvas is marked lost, and the next task fires a cancelable `contextlost` at the canvas or OffscreenCanvas.
- If the event was not cancelled, then once the core reaches `Ready` the context is reset to defaults on a fresh surface under the new `CoreGeneration`, a new key is minted, and `contextrestored` fires.
- While a canvas is lost, drawing commands are dropped and readbacks return transparent black, per spec.

## OffscreenCanvas

- **Window realm.** `new OffscreenCanvas(w, h)` with `getContext('2d')`, `'bitmaprenderer'`, `'webgl'` and `'webgl2'` (the WebGL ones use the existing WebGL host). Also `transferToImageBitmap`, `convertToBlob` (PNG, JPEG and WebP through the workspace `image` crate) and `width`/`height` resets.
- **Transfer.** `transferControlToOffscreen` gives the element a placeholder canvas id. Its paint item reads the frames the OffscreenCanvas commits. The element's own `getContext` then throws `InvalidStateError`.
- **Posting.** An OffscreenCanvas is transferable through `structured_clone.rs`, and its transferred state carries the placeholder id.
- **Worker realm.** The worker loads the same `canvas2d.js` and links `genet-canvas2d` with the CPU surface only. Readback stays local and synchronous. Committing a frame sends a binary `CanvasFrame` to the page, which forwards it to the placeholder's paint item.
- **Worker wire (R6).** Framing today is a `u32` length plus JSON with no kind byte (`worker_process.rs:128-160`), so binary frames are a framing change: `PROTOCOL_VERSION` goes from 3 to 4 and every frame gains a kind byte (JSON or canvas frame). A canvas frame is a fixed header (placeholder id, width, height, generation, byte length) followed by premultiplied RGBA8 bytes, outside the 16 MiB JSON cap.
- **Latest wins.** Committed frames do not enter the bounded `sync_channel::<FromWorker>` (`worker_process.rs:437`). Each placeholder has a latest-frame slot beside the queue, and the writer sends the newest frame when the pipe is free, so a slow page drops frames instead of killing the worker at the 32-message limit. A setting caps canvas-frame bytes per second.
- **Same path in thread mode.** `FromWorker` (`worker.rs:144`) gains a canvas-frame variant, used by both the in-process thread workers and the helper process, so the page side has one receiver.
- **ImageBitmap and ImageData clones.** Both are a listed gap in `structured_clone.rs:20`, and bytes travel as base64 in JSON (`:370-379`). They take the same binary frame kind as a payload attached to the message, so `transferToImageBitmap` followed by `postMessage` does not hit the 16 MiB JSON cap near 1750 by 1750.
- **WebGL in workers.** The worker process has no device, so `getContext('webgl')` on an OffscreenCanvas in a worker returns null, which the spec allows. This is a constraint of the one-device rule; lifting it is a separate decision.

## Neighbouring interfaces the canvas files require

- `ImageData` (constructor overloads, `colorSpace`, `pixelFormat`), `ImageBitmap` with `createImageBitmap` (every source type, options, crop) and `ImageBitmapRenderingContext`.
- `DOMMatrix`, `DOMMatrixReadOnly`, `DOMPoint` and `DOMRect` (geometry-1). Genet has none of these yet. They live in `script-runtime-api/geometry/`, not under canvas, because CSS and SVG use them too.
- `Path2D`, `CanvasGradient`, `CanvasPattern`, `TextMetrics` and `CanvasFilter`.
- `HTMLImageElement` as an image source (built 2026-12-09). 274 of the 735 failing `html/canvas` files used images, and origin-clean taint needs cross-origin images. The pieces:
  - **Image request** (`canvas/image_element.js`, window realm). A per-element record in a WeakMap: state (unavailable, partial, complete, broken), current URL, registry image id, natural size and origin-clean, plus a token that retires superseded fetches. The update-the-image-data steps run on `src`, `srcset`, `crossorigin`, `referrerpolicy` and `sizes` changes (a bridge hook from the attribute paths in `dom/bootstrap.js`), and `__imgScan` starts requests for parser- and `innerHTML`-made images at each parser pause and at the end of parsing. A same-document list of available images (URL and CORS mode) completes a repeat request at once. Requests go through `__fetchRaw`, a user-agent fetch in `fetch.rs` that hands back the unfiltered outcome (body included for an opaque response, streams pulled to the end) and never reaches script. Mode is `no-cors` without `crossorigin`, `cors` with credentials `same-origin` or `include` with it. Decoding uses the existing blob decode op. `load` or `error` fires as a task. srcset selection and the pending-request split are left out until a test needs them.
  - **Load-event delay** (`canvas/image_load.rs`). The registry counts requests delaying the document's load (`__imgDelayLoad`). The end of parsing, `LoadTopDocument` and the frame load walk defer the load while any is in flight; the last to settle completes it (`frames::finish_document_load`), unless frames are still loading, in which case their walk completes it.
  - **Members.** `complete`, `naturalWidth`, `naturalHeight`, `currentSrc`, `decode()`, and `width`/`height` reflecting their attributes and falling back to the natural size without them.
  - **Source and taint.** The source hook returns the registered image once complete, null before, and throws `InvalidStateError` for a broken one. An opaque response clears origin-clean. Drawing a non-origin-clean image, canvas or bitmap with `drawImage`, or filling or stroking with a pattern made from one, sets the context record's `tainted`; `getImageData`, `toDataURL`, `toBlob` and `convertToBlob` then throw `SecurityError`, and `createImageBitmap` and `transferToImageBitmap` carry the flag to the bitmap.
  - **Opaque bodies.** netfetcher's opaque response keeps the internal body (status 0, no headers) for user-agent consumers, and the script fetch path now gives an opaque or opaqueredirect `Response` a null body and empty headers whatever the host carried.
  - **Disk-mode WPT** (`ports/genet-wpt/src/disk_fetch.rs`). A static handler over the tests root: same-origin GETs read the file (404 when missing), `.py` handlers stay network errors, the `www*` hosts are cross-origin (no-cors answers opaque; cors needs `Access-Control-Allow-Origin` from a `.headers` sidecar or `pipe=header(...)`).
- `FontFace` is the CSS Font Loading surface. Canvas text tests need only a loaded `FontFace` to resolve through `genet-fonts`. The full Font Loading API belongs to text and font work, and this plan names it as a dependency.

## Findings

- 2026-12-07. The current 2D context (`dom/canvas_2d.rs`, `bootstrap.js` 3970-4063) is a stub: `fillStyle`, `fillRect` and `getImageData` over a straight-alpha bitmap.
- 2026-12-07. Corrected after review: netrender-gpu's non-isolated `Scene::set_blend_mode` asserts on destructive modes (`scene.rs:851-856`), but destructive blends on isolated layers are implemented in its scheduler (`schedule/mod.rs:498-525`). `push_layer` with a mask is `unimplemented!` (`scene.rs:751`). R5 rested on the first fact alone; F3 puts it back to Mark.
- 2026-12-07. `genet-canvas2d` cannot be wgpu-free while it depends on netrender as it stands (F1). Canvas text has no shaping crate outside `genet-livery` (F2).
- 2026-12-07. Genet's page rendering drives only classic vello. netrender's `CpuSession::render` returns a fresh pixmap each call, and `HybridSession` needs a scene-sized RGBA8 target. Neither keeps a persistent target, which is why `surface` is new.
- 2026-12-07. No performance was measured. Every policy threshold needs fleet measurement before it gets a non-`ForceCpu` default.

- 2026-12-12. SVG graphs and GPU execution (refines R10). With Netrender
  0.3.1 at `5571771d2`, the Windows run passed 26 Canvas tests, three
  presenter tests and 16 Bole/Vano runtime tests. These cover named fan-out,
  merge, SourceAlpha, subregions, live attributes, image provenance and
  malformed lists. The presenter test checked predicted pixels through an
  SVG branch followed by CSS inversion: zero refusals, demotions or waits
  until readback, one wait and demotion at the requested read. Netrender
  passed 19 surface tests including 42 effects in two color spaces against
  the scalar backend (maximum allowed channel delta 2). These focused
  checks are distinct from the earlier M4 conformance walk.
- Same-document filter URLs resolve against the live document when drawing.
  CanvasFilter dictionaries remain snapshots. Numeric node references can
  only target SourceGraphic, SourceAlpha or an earlier result. The decoder
  validates every edge before replacing state. Missing references invalidate
  the entire list. Inspect taint even in dead branches. A filter's reference
  box is the output bitmap, independent of the current transform. Primitive
  subregions resolve against inputs and intersect the filter region.
- In addition to the CSS and dictionary effects, the graph supports offset,
  blend, composite, merge, morphology, displacement, tile, flood, diffuse
  and specular lighting, and decoded image resources. Per-node sRGB or
  linearRGB is resolved before dispatch. RGBA8 intermediates quantize
  between passes.
- 2026-12-12. Filter resource and raster boundaries (applies R3, refines
  R10). Check pending, failed and successful anonymous CORS loads, URL
  identity after redirects, fragment snapshots, off-bitmap input on both
  axes, and stable device coordinates. The focused tests are
  `canvas_filter_resources`, `canvas2d_gpu`, the Canvas library tests and
  Netrender's `vello_backends::surface` suite.
  - In a window, `url(effects.svg#green)` requests one SVG document per
    absolute resource URL. The private fetch path uses anonymous CORS and
    requires a successful non-opaque SVG response. Parsed XML is detached
    and inert. The response URL resolves relative images. Pending or failed
    filters disable the entire list for that draw; completion affects later
    draws, never earlier pixels. See [HTML Canvas filters](https://html.spec.whatwg.org/multipage/canvas.html#filters)
    and [Filter Effects origin restrictions](https://drafts.csswg.org/filter-effects-1/#origin-restrictions).
  - `feImage href="#shape"` snapshots the owning SVG as definitions and
    instantiates only the requested element via `use`. The static decoder
    has external and embedded image resolvers disabled. Geometry stays in
    user units or the canvas reference box. The command owns a temporary
    registry handle through flush; the graph then holds the pixmap.
    A bitmap image fits its logical primitive rectangle before cropping.
    Clipping the left half of a two-color image must not squeeze it into
    the remaining half of the canvas.
  - Genet walks live edges backwards from the destination, including
    intermediate offsets, kernel support, outer shadows and parent layers.
    Translate the source batch into a checked scratch rectangle and
    translate its image back before the final clip and composite. Netrender
    `4b669a551` takes the scratch extent independently of the destination.
    Procedural noise and light coordinates account for its origin. The
    existing 16-megapixel Canvas limit applies to scratch too; excessive
    extents are refused before allocation.
- 2026-12-12. Sparse 0.4.0 squares the standard deviation in `plan_decimated_blur`, then decimates while the variance exceeds 4. A finite `1e30px` becomes infinite variance. Lowering bounds both blur and offset to the maximum surface dimension (`u16::MAX`), including the ordinary canvas shadow. The exposed values are unchanged.
- 2026-12-14. On Linux, uninstalled Arial and an unmatched family list
  both left Parley free to prefer color emoji for ordinary digits. Scalable
  and outline flags alone did not guarantee ink: the selected color font
  had empty base paths. Fontique now resolves system aliases after registered
  and installed names. `genet-fonts/src/run.rs` supplies a text fallback for
  an otherwise unresolved list in shaping and metrics. Parley's cluster
  coverage excludes variation selectors from both counts; a selector cannot
  stand in for a missing base. CSS Font Loading remains separate.

## Progress

- 2026-12-07. Census triage, raster research and rulings R1 to R7. Branch `canvas-2d` in Genet.
- 2026-12-07. Plan reviewed against the code. Fixed: resource snapshots, immediate setters with a JS mirror, per-command admission, shadow compositing order, single-threaded CPU filters, one swap per batch, separate paint transform, clip table truncation, stroke under the inverse transform, retained canvas items, worker framing and latest-wins frames. Opened F1 to F4.
- 2026-12-07. F1 to F4 ruled as R8 to R11.
- 2026-12-08. netrender `vello_backends::surface` (branch `canvas-surface`): `CpuSurface` with backdrop swap, every Porter-Duff and blend mode against retained pixels, per-item flattening refusal inside enclosing layers, premultiplied read and write. Reviewed; a mode on a nested layer composites against its parent, so lowering puts the canvas operation on the root-level layer that carries the clip.
- 2026-12-08. `genet-fonts` (R9): `FontSet` (collection, face feature defaults, generic bindings, generation), `FontLedger` (host sources and generics, rebuild into a fresh set), `RunShaper` (one line, positioned glyphs, first-available-font metrics, ink bounds), `GlyphOutlines` (skrifa outlines as y-down kurbo paths, bounded cache). Livery's text system and document ledger now use it. After review: `RunStyle` carries direction and locale; first-available-font metrics come from a fontique query over the family list (not from whichever font shaped a space), cached per generation; non-zero letter spacing turns optional ligatures off as CSS does; ink bounds are a separate call; outlines cache in font units so every size shares an entry; the ledger iterates in key order. Still open: hanging and ideographic baselines use the 0.8-ascent and descent fallbacks until BASE support, metrics ignore variation coordinates, ink ignores synthesis and bitmap glyphs, and colour glyphs draw as their monochrome outline.
- 2026-12-08. netrender clip chains: `SurfaceLayer.clips` is a list intersected outermost first. A root-level layer with more than one clip and a backdrop-reading mode splits the batch and nests Copy layers that start from the backdrop, so the mode reaches exactly the intersection.
- 2026-12-08. `genet-canvas2d`: colours (livery parsing, CSSOM serialization), keyword enums, drawing state and save stack, device-space default path and user-space `Path2D`, arcs, `arcTo`, `roundRect`, hit testing, fonts (CSS shorthand parse and serialize), gradients and patterns, lowering to surface items (shadow layer, composite layer, clip chain), text through `genet-fonts`, pixel readback and `putImageData`, `drawImage`. `cmd` decodes the Float64Array command buffer with its UTF-16 string table; a malformed record stops decoding. A path argument is a count of path values, or -1 for the default path, so an empty `Path2D` stays distinct.
- 2026-12-08. Engine API: `CallCx::copy_float64_array`, `copy_byte_array` (Uint8Array and Uint8ClampedArray) and `write_byte_array`, on Vano and Bole.
- 2026-12-09. Script layer. `script-runtime-api/canvas/` holds the registry (`CanvasRegistry` in `HostState`: contexts by id and by canvas node, the image registry, one lazily made `FontSet` cloned per context, a generation for paint) and the natives `__canvas2dCreate`, `__canvas2dRun` (apply the buffer, then one query: image data, measure, point-in-path or stroke, resize, snapshot, release), `__canvas2dColor`, `__canvas2dFont`, `__canvas2dReleaseImage`. `canvas/canvas2d.js` is shared by window and worker realms: the JS state mirror and save stack, WebIDL conversions and exceptions, Path2D with SVG path data, CanvasGradient, CanvasPattern, ImageData, TextMetrics, and both context interfaces from one member table. The buffer flushes in a microtask, before every query, and when it passes 64K values. Paint calls `HostState::flush_canvases` before it reads bitmaps. `dom/canvas_2d.rs` and the old bootstrap context are gone; `dom/bootstrap.js` reaches the context through `canvas2dBridge`.
- 2026-12-09. `html/canvas/element` on the new script layer: 814 of 1,370 files pass on Vano and 815 on Bole (baseline 250); the engines differ by one manual test that times out on Vano. Two regressions against the baseline were fixed (`clear` is a composite operation; `getContext` takes a primitive options argument as an empty dictionary). Image-backed tests fail on `fetch('/images/...')` in disk mode, a harness cause.
- 2026-12-09. `geometry.js`: DOMPointReadOnly, DOMPoint, DOMQuad, DOMMatrixReadOnly and DOMMatrix (CSS transform-list strings with comments and `calc()`, Window-only as specified), plus a `__sc_registerSerializable` registry in `structured_clone.rs` that they, DOMRect, ImageData and ImageBitmap join. `css/geometry`: 831 of 840 subtests on Vano. Vano serializes `Number.MIN_VALUE` as `2.2250738585072014e-308` (Bole prints `5e-324`), an engine bug.
- 2026-12-09. `canvas/offscreen.js` and `canvas/images.rs`: ImageBitmap (shared registry images, reference counted), `createImageBitmap` from canvases, ImageData, ImageBitmap and Blob (decoded with `image`), crop, resize and `flipY`; OffscreenCanvas with its 2D context, `transferToImageBitmap` and `convertToBlob`; `toDataURL` and `toBlob` (PNG, JPEG, lossless WebP, behind the `canvas-codecs` feature). `canvas/clone.js` registers ImageData and ImageBitmap as serializable and ImageBitmap and OffscreenCanvas as transferable; cross-agent records still carry pixels as base64 JSON until the binary worker frames (R6).
- 2026-12-09. Worker wire protocol 4 (R6), `worker_wire.rs`: each frame is `u32 len | kind | body`. JSON (0) carries the control messages; ATTACHED (1) carries a message's JSON and its binary attachments (premultiplied images, byte arrays); CANVAS (2) carries one committed OffscreenCanvas frame for a placeholder. The hello exchange stays JSON. `attachments.rs` holds a realm's staged and held attachments; structured clone in wire mode writes an attachment index instead of base64, and history state and port queues stay base64 inline. Frames go through `FrameSlots`, one latest-frame slot per placeholder; the helper's writer drains them within `max_canvas_frame_bytes_per_sec` (0 is no cap), so a newer frame replaces one still waiting.
- 2026-12-09. `transferControlToOffscreen`: the placeholder canvas gets an id, getContext and width or height on it throw InvalidStateError, and drawing it (or painting it) shows the latest committed frame, from a window-realm OffscreenCanvas at paint or from a worker through `FrameSlots`.
- 2026-12-09. `blob_url.rs`: `URL.createObjectURL` and `revokeObjectURL` over a store shared by an agent's realms and its thread workers; fetch, XHR and worker scripts resolve `blob:` URLs (GET only, fragment ignored). A process worker has its own store, so a blob URL it makes is invisible to the page.
- 2026-12-09. Fixed on the way: a port message between two workers that share a MessageChannel is relayed by the page (it was dropped), and worker deliveries get a microtask checkpoint so their reactions run before the WPT drive loop jumps its clock (a Worker made in a message handler timed out). `html/canvas/offscreen/manual` on Vano: 56 to 97 of 131 subtests before these two fixes.
- 2026-12-09. netrender `GpuSurface` (on main): a persistent premultiplied texture on the sparse GPU renderer (R2). A segment that reads the backdrop renders into a second texture with the first bound as an image, then swaps; other segments draw source-over in place. `record.rs` holds the item walk both surfaces share. Upload, download, region read and write, clear. Tests hold the GPU within 2 levels of the CPU for composite modes, paths, gradients, images and clip chains, and within 3 for blur.
- 2026-12-09. GPU canvases in Genet (R1, R10, R11). `CanvasSurface` gains `texture_key`, `download` and `lost`; `Context2d::demote` moves a GPU bitmap to the CPU before `getImageData`, `frame` or `snapshot`, counting `demotions`. The registry offers the GPU only to element canvases without `willReadFrequently`; worker and OffscreenCanvas contexts stay on the CPU. `genet-render-host::canvas2d`: `Canvas2dGpuHost` (one `GpuSurfaceRenderer` on the shared device; each canvas's batches queue and draw at frame staging, or once on a read), `Canvas2dGpuSlot` (the host across device recovery) and `Canvas2dImages::sync` (stages the frame's canvas textures as external images). Paint emits `DrawExternalTexture` for a GPU canvas by its node, with the pixel generation, never through the DOM attribute. Texture keys come from one allocator shared with WebGL. `--canvas-gpu` in `genet-wpt` and Ortet turns it on; the default stays the CPU.
- 2026-12-09. Device loss (R4): a lost GPU canvas drops its drawing and reads transparent black; the next pump resets the context, fires a cancelable `contextlost`, and unless cancelled asks for a new bitmap, firing `contextrestored` once the device is back. Ortet loses and restores its slot with the render core. Tested on both engines with a stand-in surface, and on the GPU with the real host.
- 2026-12-09. Full `html/canvas` census on Vano: 2,481 of 3,699 files all-pass, 2,971 of 5,444 subtests (35 errored, 483 skipped).
- 2026-12-09. Forced-GPU census on Vano (`--canvas-gpu`, every element canvas on the GPU unless `willReadFrequently`): per file identical to the CPU run except `offscreen/manual/filter/offscreencanvas.filter.w.html`, which hangs in about half its runs on the CPU too (3 of 6 CPU runs, 6 of 6 GPU runs errored).
- 2026-12-09. Image element loading, origin-clean taint, opaque bodies kept for the user agent and disk-mode static files (see "Neighbouring interfaces"). `html/canvas` on Vano: 2,681 of 3,699 files all-pass (from 2,481), 3,860 of 5,570 subtests (from 2,971 of 5,444); 193 files FAIL to PASS, 7 ERROR to PASS, 11 ERROR to FAIL, none worse. Bole gives the same totals and the same status for every file. The runtime's six failing unit tests (name validation, WebSocket URL fragments, retained `baseURI`) fail on the commit before this work too; worker unit tests that `transferControlToOffscreen` left uncompiled are fixed.
- 2026-12-09. Fixes from an adversarial review of the GPU, loss, retained-item and image work:
  - User-agent fetches live in a closure-private table in `fetch.rs`, so no page-visible state (`__pending`) can hold or redirect an unfiltered outcome. Image decoding reads opaque bytes through captured built-ins only. Image tasks go through `__queueTask`, which a page's `clearTimeout` cannot name, and release their load delay in `finally`. A streamed opaque or HEAD response releases its entry and the host stream.
  - Origin-clean is host state: `Context2d::origin_clean`, cleared by a `TAINT` query, carried on `CanvasFrame` and on the worker wire (protocol 5), so a placeholder canvas reports its committed frame's flag. A non-origin-clean `ImageBitmap` throws `DataCloneError` on serialize and transfer.
  - The DOM records every `img` it allocates (parser, clone, markup insertion), and each realm's microtask checkpoint starts their requests (`__imgBirths`), replacing the top-document scan. Only the top document's load waits on its images here; nested documents belong to the frame load walk.
  - GPU canvases: a lost slot drops queued ops and the host drops its renderer; a slot draws early at a configurable queue limit (`Canvas2dGpuHost::set_queue_limit`, default 256); `failed_batches` reports refused batches; reads count `sync_waits` only on a live device; draw and stage happen under one lock. The GPU path checks `MAX_PIXELS`. Restoration keeps state set after the loss (HTML resets once, at loss); a resize while lost waits for restoration at the new size; loss events go through a captured task hook.
  - Ortet streams opaque bodies to the user agent and answers local-file image requests (`ResourceRequest::is_url_only_get`).
  - `html/canvas` after these fixes: identical per file to the run before them on Vano and Bole (2,681 of 3,699 files). Two older runtime failures are fixed on the way: the name-validation unit test now expects the relaxed DOM names WPT accepts (`f<oo`, `a:b:c`), and a WebSocket URL with an empty fragment throws. The third, `retained_base_uri`, is open: frame teardown drops a discarded document's whole store, so its nodes stop resolving after GC. Fixed 2026-12-10: removed and navigated-away documents keep their stores while script reaches them (realms frontier plan, R2 progress).
- 2026-12-12. Canvas filters (R1, R3, R7, R10). Window and worker bindings preserve accepted CSS text or the `CanvasFilter` object across save and restore. Invalid CSS leaves both the JS mirror and queued state alone. Dictionary inputs are validated and snapshotted at construction. The numeric command carries the resolved operation. The shared lowering applies global alpha before blur or drop shadow, then the canvas shadow and final clip/composite. A two-axis drop shadow uses a separate blur on the shadow pass. `clearRect` bypasses filters. Both effects use the existing netrender layers without switching backends.
- 2026-12-12. Matched M4 filter testharness runs against `350b1af3bab`
  (Netrender 0.3.1) moved from 1/12 to 7/12 on element canvases and
  2/24 to 14/24 offscreen on each of Bole and Vano. These are binding
  and input-validation gains. The 45 skipped files per engine are outside
  those counts. The 351-file shadow, state and reset comparison per engine
  kept every status. The 19 native Canvas and two runtime tests passed.
- 2026-12-12. The reftest renderer skips scripted references. In a separate
  pixel check, the two scripts from `2d.filter.drop-shadow-globalAlpha`
  and its expected file drew into separate 100 by 50 canvases. The original
  build differed in 6,650 channels. The first filter implementation rounded
  the shadow tint twice. Solid, unblurred whole-pixel shadows now paint a
  translated silhouette and foreground with alpha folded into their inks.
  All 5,000 pixels matched on each engine in CPU and GPU modes. This is a
  readback check, not a newly counted reftest.
- 2026-12-12. Added CSS brightness, contrast, grayscale, hue rotation,
  invert, opacity, saturation and sepia, length math and viewport lengths,
  ordered CSS and dictionary lists, color matrices, component transfer,
  convolution and seeded turbulence. Dictionary data is snapshotted. The
  command decoder checks lengths, numeric ranges and kernel dimensions
  before committing state. See [Filter Effects 1](https://www.w3.org/TR/filter-effects-1/)
  for the transforms, straight versus premultiplied operations, stitching
  and tainted primitive rules.
- 2026-12-12. Against `a98aa310938` (M4, Netrender 0.3.1), Bole and
  Vano each moved from 21/36 to 36/36 runnable filter files, 12/60 to
  60/60 layer files and 0/5 to 5/5 under element/manual/filters. Separately,
  those harness subsets skipped 45, 182 and 16 files respectively.
  In separate CPU and GPU readback checks on both engines, 10 of 11
  script-backed element filter pairs met their own tolerances. The linear
  layer reference calls `endLayer()` with no open layer after drawing.
  A diagnostic that verified that exception also verified the pixels.
  Keep it distinct from a clean run. Vendored files are unchanged.
  With GPU canvases requested, both engines also passed the 37 runnable
  element files. The 682-file shadow, state, reset and compositing
  comparison on each engine was unchanged before the SVG taint follow-up.
  The integrated build with the AccessKit changes at `89a0f045731` passed
  all 25 native Canvas tests and both runtime tests.
- 2026-12-13. External filter documents, SVG fragment images and off-bitmap
  inputs: 31 Canvas library tests, four shared-device GPU tests and 18
  runtime tests across Bole and Vano passed on Windows. The resource tests
  use the runtime fetch handler with controlled responses. Netrender passed
  20 surface tests. Shifting pixels in from opposite corners matched CPU
  byte for byte with zero host waits before explicit readback. These are
  focused checks, not a new WPT census.
- 2026-12-14. Linux Canvas text fallback and selector coverage landed under
  [WebGL W13](2026-12-10_webgl_conformance_plan.md).
