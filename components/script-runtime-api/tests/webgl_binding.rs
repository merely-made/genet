// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! End-to-end smoke for the JS `WebGLRenderingContext` surface against a real
//! `webgl-wgpu` context. The test handler is a thin GLenum-decoding wrapper
//! over `WebGlContext`; the smoke draws a uniform-colored triangle through the
//! JS WebGL API and reads pixels back through `gl.readPixels`. Proves that
//! every sink in `webgl::install_webgl_surface` rounds-trips id / data /
//! pixel values correctly.

use script_engine_api::ScriptEngine;
use script_engine_boa::BoaEngine;
use script_engine_nova::NovaEngine;
use script_runtime_api::{NoScriptLoader, Runtime, WebGlHandler};
use webgl_api::{Command, ContextRequest, Reply};
use webgl_wgpu::WebGlContext;

const GL_CONTEXT_LOST_WEBGL: u32 = 0x9242;
const TEST_EXTERNAL_TEXTURE_KEY: u64 = 9001;

struct WgpuWebGl {
    context: WebGlContext,
}
/// One shared wgpu device/queue for every test context. Creating a fresh
/// adapter+device per `WgpuWebGl` raced the driver under the default
/// multi-threaded `cargo test` (a STATUS_ACCESS_VIOLATION on Windows); wgpu's
/// `Device`/`Queue` are `Send + Sync + Clone`, so caching one pair and cloning
/// it per context removes the device-creation storm while keeping each context
/// an independent `WebGlCanvas` framebuffer.
fn shared_device() -> (wgpu::Device, wgpu::Queue) {
    static DEVICE: std::sync::OnceLock<(wgpu::Device, wgpu::Queue)> = std::sync::OnceLock::new();
    DEVICE
        .get_or_init(|| {
            let instance = wgpu::Instance::default();
            let adapter =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    force_fallback_adapter: false,
                    compatible_surface: None,
                    apply_limit_buckets: false,
                }))
                .expect("wgpu adapter");
            eprintln!("WebGL binding test adapter: {:?}", adapter.get_info());
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("script-runtime-api webgl test device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
            }))
            .expect("wgpu device")
        })
        .clone()
}

impl WgpuWebGl {
    fn new(request: ContextRequest) -> Self {
        let (device, queue) = shared_device();
        let context = WebGlContext::create(device, queue, request).expect("context");
        Self { context }
    }
}

impl WebGlHandler for WgpuWebGl {
    fn dispatch(&mut self, command: Command) -> Reply {
        let mut reply = self.context.dispatch(command);
        if let Reply::DrawingBuffer {
            external_texture_key,
            ..
        } = &mut reply
        {
            *external_texture_key = Some(TEST_EXTERNAL_TEXTURE_KEY);
        }
        reply
    }
}
fn read(rt: &mut Runtime<BoaEngine>, expr: &str) -> String {
    let v = rt.eval(expr).expect("eval");
    rt.engine_mut()
        .value_to_string(&v)
        .expect("value_to_string")
}

fn run_in_top<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) {
    let top = rt.top_realm();
    rt.engine_mut()
        .eval_in_realm(top, source)
        .unwrap_or_else(|error| panic!("WebGL script failed: {error:?}"));
}

#[path = "webgl_binding/context_loss.rs"]
mod context_loss;
#[path = "webgl_binding/blend.rs"]
mod blend;
#[path = "webgl_binding/bitmap_sources.rs"]
mod bitmap_sources;
#[path = "webgl_binding/client_windows.rs"]
mod client_windows;
#[path = "webgl_binding/float_color.rs"]
mod float_color;
#[path = "webgl_binding/framebuffer_blit.rs"]
mod framebuffer_blit;
#[path = "webgl_binding/depth_state.rs"]
mod depth_state;
#[path = "webgl_binding/depth_textures.rs"]
mod depth_textures;
#[path = "webgl_binding/framebuffers.rs"]
mod framebuffers;
#[path = "webgl_binding/line_width.rs"]
mod line_width;
#[path = "webgl_binding/points.rs"]
mod points;
#[path = "webgl_binding/multiple_color.rs"]
mod multiple_color;
#[path = "webgl_binding/multisample.rs"]
mod multisample;
#[path = "webgl_binding/queries.rs"]
mod queries;
#[path = "webgl_binding/realms.rs"]
mod realms;
#[path = "webgl_binding/shader_lifecycle.rs"]
mod shader_lifecycle;
#[path = "webgl_binding/stage_locations.rs"]
mod stage_locations;
#[path = "webgl_binding/stencil.rs"]
mod stencil;
#[path = "webgl_binding/textures.rs"]
mod textures;
#[path = "webgl_binding/texture_mip_sizes.rs"]
mod texture_mip_sizes;
#[path = "webgl_binding/uniform_blocks.rs"]
mod uniform_blocks;
#[path = "webgl_binding/uniform_limits.rs"]
mod uniform_limits;

#[path = "webgl_binding/integer_sampling.rs"]
mod integer_sampling;
#[path = "webgl_binding/normalized_sampling.rs"]
mod normalized_sampling;
#[path = "webgl_binding/pixel_pack.rs"]
mod pixel_pack;

#[path = "webgl_binding/sync.rs"]
mod sync;
#[path = "webgl_binding/transform_feedback.rs"]
mod transform_feedback;

#[path = "webgl_binding/vertex_arrays.rs"]
mod vertex_arrays;
#[path = "webgl_binding/vertex_extensions.rs"]
mod vertex_extensions;
#[path = "webgl_binding/vertex_streams.rs"]
mod vertex_streams;

#[test]
fn webgl_js_surface_draws_uniform_color_triangle_end_to_end() {
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));

    // The bare-context helper mints a context at the given size through
    // the factory (the getContext path is exercised separately below).
    let setup = r#"
        var gl = __createWebGLContext(32, 32);
        gl.viewport(0, 0, 32, 32);
        gl.clearColor(0, 0, 0, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);

        var vsrc =
          "attribute vec2 a_position; void main() {" +
          "  gl_Position = vec4(a_position, 0.0, 1.0); }";
        var fsrc =
          "precision mediump float; uniform vec4 u_color;" +
          "void main() { gl_FragColor = u_color; }";

        var vs = gl.createShader(gl.VERTEX_SHADER);
        gl.shaderSource(vs, vsrc);
        gl.compileShader(vs);
        var vsOk = gl.getShaderParameter(vs, gl.COMPILE_STATUS);

        var fs = gl.createShader(gl.FRAGMENT_SHADER);
        gl.shaderSource(fs, fsrc);
        gl.compileShader(fs);
        var fsOk = gl.getShaderParameter(fs, gl.COMPILE_STATUS);

        var prog = gl.createProgram();
        gl.attachShader(prog, vs);
        gl.attachShader(prog, fs);
        gl.linkProgram(prog);
        var linkOk = gl.getProgramParameter(prog, gl.LINK_STATUS);
        gl.useProgram(prog);

        var posLoc = gl.getAttribLocation(prog, "a_position");
        var colorLoc = gl.getUniformLocation(prog, "u_color");
        gl.uniform4f(colorLoc, 0.0, 1.0, 0.0, 1.0);

        var buf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, buf);
        gl.bufferData(gl.ARRAY_BUFFER,
                      new Float32Array([-0.8, -0.8, 0.8, -0.8, 0.0, 0.8]),
                      gl.STATIC_DRAW);
        gl.enableVertexAttribArray(posLoc);
        gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, 0, 0);
        gl.drawArrays(gl.TRIANGLES, 0, 3);

        var err = gl.getError();
        var backing = new Uint8Array(12).fill(173);
        var center = new Uint8ClampedArray(backing.buffer, 4, 4);
        var indexOf = String.prototype.indexOf;
        try {
          String.prototype.indexOf = function() { throw Error('dense pixels must use the native view'); };
          gl.readPixels(16, 16, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, center);
        } finally {
          String.prototype.indexOf = indexOf;
        }
        var clipped = new Uint8Array(8).fill(173);
        gl.readPixels(-1, 16, 2, 1, gl.RGBA, gl.UNSIGNED_BYTE, clipped);
        var bag = {
          vsOk: vsOk,
          fsOk: fsOk,
          linkOk: linkOk,
          posLoc: posLoc,
          gotColorLoc: (colorLoc !== null),
          err: err,
          r: center[0],
          g: center[1],
          b: center[2],
          a: center[3],
          edges: backing[0] === 173 && backing[3] === 173 && backing[8] === 173 && backing[11] === 173,
          clipped: clipped.join(','),
        };
    "#;
    rt.eval(setup).expect("setup");

    assert_eq!(read(&mut rt, "String(bag.vsOk)"), "true");
    assert_eq!(read(&mut rt, "String(bag.fsOk)"), "true");
    assert_eq!(read(&mut rt, "String(bag.linkOk)"), "true");
    assert_eq!(read(&mut rt, "String(bag.posLoc)"), "0");
    assert_eq!(read(&mut rt, "String(bag.gotColorLoc)"), "true");
    assert_eq!(read(&mut rt, "String(bag.err)"), "0");
    assert_eq!(read(&mut rt, "String(bag.edges)"), "true");
    assert_eq!(read(&mut rt, "bag.clipped"), "173,173,173,173,0,0,0,255");
    assert_eq!(read(&mut rt, "String(bag.r)"), "0");
    assert_eq!(read(&mut rt, "String(bag.g)"), "255");
    assert_eq!(read(&mut rt, "String(bag.b)"), "0");
    assert_eq!(read(&mut rt, "String(bag.a)"), "255");
}

#[test]
fn html_canvas_get_context_webgl_returns_a_rendering_context() {
    // The standard Web API path: createElement('canvas') ->
    // HTMLCanvasElement, .getContext('webgl') -> WebGLRenderingContext.
    // Same draw shape as the bare-helper smoke above, but the JS now
    // matches what a conformance test will write verbatim.
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));

    let setup = r#"
        var c = document.createElement('canvas');
        // Size the canvas so the factory mints a 32x32 drawing buffer and
        // the center pixel (16,16) lands inside the clip-space triangle.
        c.setAttribute('width', '32');
        c.setAttribute('height', '32');
        var isCanvas = (c instanceof HTMLCanvasElement);
        var ctx = c.getContext('webgl');
        var isCtx = (ctx instanceof WebGLRenderingContext);
        // Per spec: getContext returns the same instance on repeat calls.
        var sameTwice = (ctx === c.getContext('webgl'));
        // experimental-webgl alias resolves to the same constructor too.
        var alias = c.getContext('experimental-webgl');
        var aliasMatches = (alias === ctx);
        // Unknown contextType returns null.
        var unknown = c.getContext('webgl2');
        var secondCanvas = document.createElement('canvas');
        var profile2 = secondCanvas.getContext('webgl2', {depth: false, antialias: false});
        if (!(profile2 instanceof WebGL2RenderingContext) || profile2.canvas !== secondCanvas ||
            secondCanvas.getContext('webgl') !== null || profile2.getContextAttributes().depth) {
            throw new Error('WebGL 2 profile or canvas identity');
        }

        ctx.clearColor(0, 0, 0, 1);
        ctx.clear(ctx.COLOR_BUFFER_BIT);
        var vs = ctx.createShader(ctx.VERTEX_SHADER);
        ctx.shaderSource(vs,
          "attribute vec2 a; void main() { gl_Position = vec4(a, 0.0, 1.0); }");
        ctx.compileShader(vs);
        var fs = ctx.createShader(ctx.FRAGMENT_SHADER);
        ctx.shaderSource(fs,
          "precision mediump float; uniform vec4 u;" +
          " void main() { gl_FragColor = u; }");
        ctx.compileShader(fs);
        var prog = ctx.createProgram();
        ctx.attachShader(prog, vs);
        ctx.attachShader(prog, fs);
        ctx.linkProgram(prog);
        ctx.useProgram(prog);
        var loc = ctx.getAttribLocation(prog, 'a');
        var uloc = ctx.getUniformLocation(prog, 'u');
        ctx.uniform4f(uloc, 1.0, 0.5, 0.0, 1.0);
        var buf = ctx.createBuffer();
        ctx.bindBuffer(ctx.ARRAY_BUFFER, buf);
        ctx.bufferData(ctx.ARRAY_BUFFER, new Float32Array([-0.8, -0.8, 0.8, -0.8, 0.0, 0.8]), ctx.STATIC_DRAW);
        ctx.enableVertexAttribArray(loc);
        ctx.vertexAttribPointer(loc, 2, ctx.FLOAT, false, 0, 0);
        ctx.drawArrays(ctx.TRIANGLES, 0, 3);
        var px = (p => (ctx.readPixels(16, 16, 1, 1, ctx.RGBA, ctx.UNSIGNED_BYTE, p), p))(new Uint8Array(4));
        var bag = {
          isCanvas: isCanvas,
          isCtx: isCtx,
          sameTwice: sameTwice,
          aliasMatches: aliasMatches,
          unknown: (unknown === null),
          noError: (ctx.getError() === ctx.NO_ERROR),
          textureKey: c.getAttribute('data-genet-external-texture-key'),
          r: px[0], g: px[1], b: px[2], a: px[3],
        };
    "#;
    rt.eval(setup).expect("setup");

    assert_eq!(read(&mut rt, "String(bag.isCanvas)"), "true");
    assert_eq!(read(&mut rt, "String(bag.isCtx)"), "true");
    assert_eq!(read(&mut rt, "String(bag.sameTwice)"), "true");
    assert_eq!(read(&mut rt, "String(bag.aliasMatches)"), "true");
    assert_eq!(read(&mut rt, "String(bag.unknown)"), "true");
    assert_eq!(read(&mut rt, "String(bag.noError)"), "true");
    assert_eq!(
        read(&mut rt, "String(bag.textureKey)"),
        TEST_EXTERNAL_TEXTURE_KEY.to_string()
    );
    assert_eq!(read(&mut rt, "String(bag.r)"), "255");
    // 0.5 → u8 round-trip lands at 128 under wgpu's UNORM conversion.
    assert_eq!(read(&mut rt, "String(bag.g)"), "128");
    assert_eq!(read(&mut rt, "String(bag.b)"), "0");
    assert_eq!(read(&mut rt, "String(bag.a)"), "255");
}

#[test]
fn canvas_dimensions_resize_the_same_webgl_context_and_clear_its_buffer() {
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    rt.eval(
        r#"
        var c = document.createElement('canvas');
        c.style.width = '40px'; c.style.height = '20px';
        c.width = 4; c.height = 4;
        var gl = c.getContext('webgl');
        var identity = gl;
        gl.clearColor(1, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT);
        c.width = 4;
        var redundant = (p => (gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, p), p))(new Uint8Array(4));
        c.setAttribute('height', '6');
        var resized = [gl.drawingBufferWidth, gl.drawingBufferHeight];
        c.removeAttribute('width');
        var restored = [gl.drawingBufferWidth, gl.drawingBufferHeight];
        c.setAttribute('width', '-1');
        var invalid = gl.drawingBufferWidth;
        c.width = -7;
        var negative = [c.width, gl.drawingBufferWidth];
        var bag = {
          same: gl === identity && gl === c.getContext('webgl'),
          cleared: redundant[0] === 0 && redundant[1] === 0 &&
                   redundant[2] === 0 && redundant[3] === 0,
          resized: resized.join('x'), restored: restored.join('x'),
          invalid: invalid, negative: negative.join('x'),
          css: c.style.width + 'x' + c.style.height
        };
        "#,
    )
    .expect("canvas resize script");
    assert_eq!(read(&mut rt, "String(bag.same)"), "true");
    assert_eq!(read(&mut rt, "String(bag.cleared)"), "true");
    assert_eq!(read(&mut rt, "bag.resized"), "4x6");
    assert_eq!(read(&mut rt, "bag.restored"), "300x6");
    assert_eq!(read(&mut rt, "String(bag.invalid)"), "300");
    assert_eq!(read(&mut rt, "bag.negative"), "0x1");
    assert_eq!(read(&mut rt, "bag.css"), "40pxx20px");
}

#[test]
fn html_canvas_get_context_returns_null_without_webgl_factory() {
    // The WebGL JS bootstrap exists in the standard runtime, but an unwired
    // graphics host must not appear to support WebGL.
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.eval(
        r#"
        var c = document.createElement('canvas');
        var first = c.getContext('webgl');
        var alias = c.getContext('experimental-webgl');
        var bare = __createWebGLContext(4, 4);
        var webgpu = c.getContext('webgpu');
        var twod = c.getContext('2d');
        var directConstructed = false;
        try { new WebGLRenderingContext(); directConstructed = true; }
        catch (error) { if (!(error instanceof TypeError)) throw error; }
        var bag = {
          first: first, alias: alias, bare: bare, webgpu: webgpu, twod: twod,
          cached: Object.prototype.hasOwnProperty.call(c, '__webglContext'),
          textureKey: c.getAttribute('data-genet-external-texture-key'),
          directConstructed: directConstructed
        };
        "#,
    )
    .expect("eval");
    assert_eq!(read(&mut rt, "String(bag.first)"), "null");
    assert_eq!(read(&mut rt, "String(bag.alias)"), "null");
    assert_eq!(read(&mut rt, "String(bag.bare)"), "null");
    assert_eq!(read(&mut rt, "String(bag.webgpu)"), "null");
    // A refused WebGL context sets no context mode, so 2D is still free.
    assert_eq!(
        read(&mut rt, "String(bag.twod)"),
        "[object CanvasRenderingContext2D]"
    );
    assert_eq!(read(&mut rt, "String(bag.cached)"), "false");
    assert_eq!(read(&mut rt, "String(bag.textureKey)"), "null");
    assert_eq!(read(&mut rt, "String(bag.directConstructed)"), "false");
}

#[test]
fn two_canvases_get_independent_contexts() {
    // Each getContext('webgl') invokes the factory afresh, so two canvases
    // hold distinct contexts and distinct
    // underlying wgpu framebuffers. Drawing a different color into each and
    // reading both back proves they don't alias.
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));

    let setup = r#"
        function makeCanvas() {
            var c = document.createElement('canvas');
            c.setAttribute('width', '16');
            c.setAttribute('height', '16');
            return c.getContext('webgl');
        }
        function drawColor(gl, r, g, b) {
            var vs = gl.createShader(gl.VERTEX_SHADER);
            gl.shaderSource(vs, "attribute vec2 a; void main(){ gl_Position = vec4(a,0.0,1.0); }");
            gl.compileShader(vs);
            var fs = gl.createShader(gl.FRAGMENT_SHADER);
            gl.shaderSource(fs, "precision mediump float; uniform vec4 u; void main(){ gl_FragColor = u; }");
            gl.compileShader(fs);
            var p = gl.createProgram();
            gl.attachShader(p, vs); gl.attachShader(p, fs); gl.linkProgram(p);
            gl.useProgram(p);
            var loc = gl.getAttribLocation(p, 'a');
            gl.uniform4f(gl.getUniformLocation(p, 'u'), r, g, b, 1.0);
            var buf = gl.createBuffer();
            gl.bindBuffer(gl.ARRAY_BUFFER, buf);
            gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
            gl.enableVertexAttribArray(loc);
            gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
            gl.drawArrays(gl.TRIANGLES, 0, 3);
        }
        var a = makeCanvas();
        var b = makeCanvas();
        var distinct = (a !== b);
        // Big covering triangle so the center pixel is always inside.
        drawColor(a, 1.0, 0.0, 0.0);  // red into context A
        drawColor(b, 0.0, 0.0, 1.0);  // blue into context B
        var pa = (p => (a.readPixels(8, 8, 1, 1, a.RGBA, a.UNSIGNED_BYTE, p), p))(new Uint8Array(4));
        var pb = (p => (b.readPixels(8, 8, 1, 1, b.RGBA, b.UNSIGNED_BYTE, p), p))(new Uint8Array(4));
        var bag = {
            distinct: distinct,
            ar: pa[0], ag: pa[1], ab: pa[2],
            br: pb[0], bg: pb[1], bb: pb[2],
        };
    "#;
    rt.eval(setup).expect("setup");

    assert_eq!(read(&mut rt, "String(bag.distinct)"), "true");
    // Context A is red, context B is blue — no aliasing.
    assert_eq!(read(&mut rt, "String(bag.ar)"), "255");
    assert_eq!(read(&mut rt, "String(bag.ab)"), "0");
    assert_eq!(read(&mut rt, "String(bag.br)"), "0");
    assert_eq!(read(&mut rt, "String(bag.bb)"), "255");
}

#[test]
fn refused_webgl_creation_returns_null_without_caching() {
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = calls.clone();
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(move |_| {
        counted.set(counted.get() + 1);
        None
    }));
    rt.eval(
        r#"
        var c = document.createElement('canvas');
        var first = c.getContext('webgl');
        var second = c.getContext('experimental-webgl');
        var cached = Object.prototype.hasOwnProperty.call(c, '__webglContext');
        var textureKey = c.getAttribute('data-genet-external-texture-key');
        "#,
    )
    .expect("setup");
    assert_eq!(read(&mut rt, "String(first)"), "null");
    assert_eq!(read(&mut rt, "String(second)"), "null");
    assert_eq!(read(&mut rt, "String(cached)"), "false");
    assert_eq!(read(&mut rt, "String(textureKey)"), "null");
    assert_eq!(calls.get(), 2, "failed creation must remain retryable");
}

#[test]
fn a_created_context_can_report_context_loss() {
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| {
        let mut handler = WgpuWebGl::new(request);
        handler.context.lose_context();
        Some(Box::new(handler))
    }));
    rt.eval(
        r#"
        var c = document.createElement('canvas');
        var gl = c.getContext('webgl');
        var isContext = gl instanceof WebGLRenderingContext;
        var loss = gl.getError();
        var same = gl === c.getContext('webgl');
        "#,
    )
    .expect("context loss setup");
    assert_eq!(read(&mut rt, "String(isContext)"), "true");
    assert_eq!(
        read(&mut rt, "String(loss)"),
        GL_CONTEXT_LOST_WEBGL.to_string()
    );
    assert_eq!(read(&mut rt, "String(same)"), "true");
}

#[path = "webgl_binding/pixels.rs"]
mod pixels;
