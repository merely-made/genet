# Canvas 2D and OffscreenCanvas

**Status 2026-12-07** Rulings recorded. No code yet.

The 2026-12-06 census (Genet `afb0f59e54e`, vendored WPT) found 3,699 files under `html/canvas`: 252 pass, 2,930 fail, 34 error and 483 skip. Bole and Vano fail identically, so the whole gap is on the host side. Per-file results are in `Code/testing/genet/canvas-lane/canvas_files_vano.tsv`. The raster research behind the rulings is in `Code/testing/genet/canvas-lane/2026-12-07_canvas_raster_research.md`.

## Rulings (Mark, 2026-12-07)

- **R1. Backend.** Every canvas rasterizes on the CPU by default, and the CPU output is the reference. The GPU is an opt-in promotion governed by a policy whose thresholds are all settings. `willReadFrequently`, worker realms and wasm builds always use the CPU.
- **R2. GPU renderer.** netrender's sparse-strips GPU renderer (`netrender-gpu`). Classic vello does not rasterize canvases.
- **R3. Raster lives in netrender.** netrender's sparse sessions gain persistent targets and the full Porter-Duff and blend set, so other consumers get them too. Genet keeps the canvas spec semantics and lowers them to netrender.
- **R4. Device loss.** A GPU-backed canvas follows the spec: fire `contextlost`; unless it is cancelled, reset the context and fire `contextrestored` on the replacement core. A CPU-backed canvas never loses content.
- **R5. Destructive composite ops on GPU.** The first destructive op (`copy`, `source-in`, `destination-in`, `source-out`, `destination-atop`, and `clear` in effect) demotes that canvas to the CPU.
- **R6. Worker frames.** Committed OffscreenCanvas frames cross the worker wire as binary frames, not JSON or base64.
- **R7. Crate and bindings.** A new engine-agnostic crate, `genet-canvas2d`, used by window and worker realms. Script records drawing into a batched numeric command buffer that Rust decodes at flush points. Canvas JS lives in its own bootstrap file shared by window and worker, not in `dom/bootstrap.js`.

## Done-conditions

- None of the census failure kinds caused by missing surface remain under `html/canvas` on either engine: "Not a callable object", undeclared `OffscreenCanvas`, `ImageData`, `DOMPoint`/`DOMMatrix`, `Path2D`, `createImageBitmap`, `FontFace` or `CanvasFilter`. Every file still failing is listed in Findings with its cause.
- `html/canvas` results are identical on Vano and Bole, and worker files run with `genet-worker-process` built.
- With the policy forced to GPU, the canvas subset runs on the sparse GPU renderer and its pixel differences from the CPU run are recorded. Any edge-antialiasing gap is fixed on the GPU side, not hidden by sending tests to the CPU.
- A forced device loss with a GPU canvas live fires `contextlost` and `contextrestored` under R4, and a CPU canvas on the same page keeps its pixels.
- A diagnostic counter asserts that no synchronous GPU wait happens outside a demotion readback.
- A draw to one canvas invalidates only that canvas's paint item; the global `canvas_2d_generation` counter (`genet-scripted/livery.rs:857`) is gone.
- netrender's own tests cover persistent CPU and GPU targets, every Porter-Duff and blend mode against a persistent target, and clip-bounded unbounded ops.
- All owned Rust files stay under the 600-line ceiling.

## Ownership and boundaries

| Unit | Owns | Depends on |
|---|---|---|
| netrender `vello_backends::surface` (new) | Persistent sparse targets, compositing onto existing pixels, readback and upload | netrender-cpu, netrender-gpu, wgpu |
| `components/genet-canvas2d` (new) | Canvas spec state, paths, command decoding, lowering to netrender surface batches, text metrics, pixel conversion, backend policy | netrender (surface only), kurbo, peniko, livery colour/font parsing, genet-text |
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

- `ClipId` points into an append-only clip table: each entry is a parent, a path in device space and a fill rule. Save and restore copy one id, not a path stack.
- `ResourceTable` holds gradients, patterns, filters and image sources in slot maps. Script objects (`CanvasGradient`, `CanvasPattern`) carry a generation-checked `ResourceId`, and a gradient's colour stops can still change after it is created.
- `Rgba` keeps straight alpha as `f32`. Colour serialization (`#rrggbb` when opaque, `rgba(r, g, b, a)` otherwise) lives here; it accounts for the 89 `assert_equals` failures.

### Paths (`genet-canvas2d::path`)

`Path` stores a kurbo `BezPath` in device space, the current point and a needs-new-subpath flag. Canvas transforms points when they are added, so the current default path is device-space and `Path2D` is user-space. `arc`, `arcTo`, `ellipse` and `roundRect` follow the HTML algorithms, including the `IndexSizeError` and non-finite no-op rules. `isPointInPath` and `isPointInStroke` are pure geometry on kurbo and need no raster.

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

### Lowering to netrender (`genet-canvas2d::lower`)

Each drawing command becomes a netrender `SurfaceBatch` entry: shape, paint, transform, clip, compose mode, opacity and an optional shadow. These canvas semantics live in Genet:

- **Shadow.** The shape is drawn into an isolated layer, the shadow comes from netrender's drop-shadow filter, then the shadow and the shape are composited in that order with the current op (HTML "drawing model").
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

- Source-over draws onto the existing target (`TargetInit::SrcOver`). Any other op makes the previous content an image paint in a fresh scene and swaps the result in: `scratch` on the CPU, `front`/`back` on the GPU.
- `GpuSurface` returns `SurfaceError::Unsupported(op)` for destructive modes and masks. Genet answers that by demoting the canvas (R5).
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

- Each canvas has its own generation. Livery's canvas paint item compares only its own canvas's generation, so a draw is paint-only work for that item.
- GPU frames reuse `external_image_key`, `stage_external_image` and the `trusted_canvas_textures` allow-list from WebGL unchanged.
- CPU frames use the image path, premultiplied, so paint no longer converts from straight alpha.

### Device loss (R4)

- The canvas render host registers with the recovery owner (`DEVICE_RECOVERY.md`) as a host that acknowledges detachment.
- On loss, every GPU canvas is marked lost, and the next task fires a cancelable `contextlost` at the canvas or OffscreenCanvas.
- If the event was not cancelled, then once the core reaches `Ready` the context is reset to defaults on a fresh surface under the new `CoreGeneration`, a new key is minted, and `contextrestored` fires.
- While a canvas is lost, drawing commands are dropped and readbacks return transparent black, per spec.

## OffscreenCanvas

- **Window realm.** `new OffscreenCanvas(w, h)` with `getContext('2d')`, `'bitmaprenderer'`, `'webgl'` and `'webgl2'` (the WebGL ones use the existing WebGL host). Also `transferToImageBitmap`, `convertToBlob` (PNG, JPEG and WebP through the workspace `image` crate) and `width`/`height` resets.
- **Transfer.** `transferControlToOffscreen` gives the element a placeholder canvas id. Its paint item reads the frames the OffscreenCanvas commits. The element's own `getContext` then throws `InvalidStateError`.
- **Posting.** An OffscreenCanvas is transferable through `structured_clone.rs`, and its transferred state carries the placeholder id.
- **Worker realm.** The worker loads the same `canvas2d.js` and links `genet-canvas2d` with the CPU surface only. Readback stays local and synchronous. Committing a frame sends a binary `CanvasFrame` to the page, which forwards it to the placeholder's paint item.
- **Worker wire (R6).** `PROTOCOL_VERSION` goes from 3 to 4. A binary frame kind on the existing pipe is a fixed header (kind, placeholder id, width, height, generation, byte length) followed by premultiplied RGBA8 bytes, outside the 16 MiB JSON frame cap. A frame waiting to be sent is replaced by a newer one rather than queued, so a slow page drops frames instead of killing the worker at the 32-message queue limit.
- **WebGL in workers.** The worker process has no device, so `getContext('webgl')` on an OffscreenCanvas in a worker returns null, which the spec allows. This is a constraint of the one-device rule; lifting it is a separate decision.

## Neighbouring interfaces the canvas files require

- `ImageData` (constructor overloads, `colorSpace`, `pixelFormat`), `ImageBitmap` with `createImageBitmap` (every source type, options, crop) and `ImageBitmapRenderingContext`.
- `DOMMatrix`, `DOMMatrixReadOnly`, `DOMPoint` and `DOMRect` (geometry-1). Genet has none of these yet. They live in `script-runtime-api/geometry/`, not under canvas, because CSS and SVG use them too.
- `Path2D`, `CanvasGradient`, `CanvasPattern`, `TextMetrics` and `CanvasFilter`.
- `FontFace` is the CSS Font Loading surface. Canvas text tests need only a loaded `FontFace` to resolve through `genet-text`. The full Font Loading API belongs to text and font work, and this plan names it as a dependency.

## Findings

- 2026-12-07. The current 2D context (`dom/canvas_2d.rs`, `bootstrap.js` 3970-4063) is a stub: `fillStyle`, `fillRect` and `getImageData` over a straight-alpha bitmap.
- 2026-12-07. The netrender-gpu `Scene::set_blend_mode` asserts on destructive modes, and `push_layer` with a mask is `unimplemented!` (registry `netrender-gpu-0.4.0/src/scene.rs`). Both are the reason for R5.
- 2026-12-07. Genet's page rendering drives only classic vello. netrender's `CpuSession::render` returns a fresh pixmap each call, and `HybridSession` needs a scene-sized RGBA8 target. Neither keeps a persistent target, which is why `surface` is new.
- 2026-12-07. No performance was measured. Every policy threshold needs fleet measurement before it gets a non-`ForceCpu` default.

## Progress

- 2026-12-07. Census triage, raster research and rulings R1 to R7. Branch `canvas-2d` in Genet.
