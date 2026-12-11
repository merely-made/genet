// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::time::{Duration, Instant};

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime, ScriptResourceLoader};

use super::webgl_factory;

struct Probe;

impl ScriptResourceLoader for Probe {
    fn load(&self, url: &str) -> Option<String> {
        url.ends_with("/probe.js").then(|| WORKER.to_owned())
    }
}

const WORKER: &str = r#"
function check(ok, message) { if (!ok) throw Error(message); }
function pixel(gl) {
  var data = new Uint8Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, data);
  return data.join(',');
}
onmessage = function(e) {
  if (e.data === 'denied') {
    const candidate = new OffscreenCanvas(4, 4);
    check(candidate.getContext('webgl') === null && candidate.getContext('webgl2') === null &&
          candidate.getContext('2d') !== null, 'owner refusal must not claim the context mode');
    postMessage('denied');
    return;
  }
  function clear(gl, r, g, b) {
    gl.clearColor(r, g, b, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
  }
  const a = e.data, b = new OffscreenCanvas(5, 5);
  const gl = a.getContext('webgl'), gl2 = b.getContext('webgl2');
  check(gl instanceof WebGLRenderingContext && gl2 instanceof WebGL2RenderingContext, 'profiles');
  check(gl.canvas === a && gl2.canvas === b && a.getContext('webgl') === gl &&
        a.getContext('webgl2') === null && b.getContext('2d') === null, 'canvas identity and mode');
  a.width = 6;
  check(gl.drawingBufferWidth === 6 && gl2.drawingBufferWidth === 5, 'independent size');
  clear(gl, 1, 0, 0);
  clear(gl2, 0, 0, 1);
  check(pixel(gl) === '255,0,0,255' && pixel(gl2) === '0,0,255,255', 'independent GPU pixels');
  const rbo = gl2.createRenderbuffer(), fbo = gl2.createFramebuffer();
  gl2.bindRenderbuffer(gl2.RENDERBUFFER, rbo);
  gl2.renderbufferStorage(gl2.RENDERBUFFER, gl2.RGBA8, 2, 2);
  gl2.bindFramebuffer(gl2.FRAMEBUFFER, fbo);
  gl2.framebufferRenderbuffer(gl2.FRAMEBUFFER, gl2.COLOR_ATTACHMENT0, gl2.RENDERBUFFER, rbo);
  check(gl2.checkFramebufferStatus(gl2.FRAMEBUFFER) === gl2.FRAMEBUFFER_COMPLETE, 'renderbuffer schema');
  clear(gl2, 0, 1, 0);
  check(pixel(gl2) === '0,255,0,255', 'worker renderbuffer pixels');
  const pack = gl2.createBuffer(), copy = gl2.createBuffer();
  gl2.bindBuffer(gl2.PIXEL_PACK_BUFFER, pack);
  gl2.bufferData(gl2.PIXEL_PACK_BUFFER, 4, gl2.STATIC_READ);
  gl2.readPixels(0, 0, 1, 1, gl2.RGBA, gl2.UNSIGNED_BYTE, 0);
  gl2.bindBuffer(gl2.PIXEL_PACK_BUFFER, null);
  gl2.bindBuffer(gl2.COPY_READ_BUFFER, pack);
  gl2.bindBuffer(gl2.COPY_WRITE_BUFFER, copy);
  gl2.bufferData(gl2.COPY_WRITE_BUFFER, 4, gl2.STATIC_READ);
  gl2.copyBufferSubData(gl2.COPY_READ_BUFFER, gl2.COPY_WRITE_BUFFER, 0, 0, 4);
  const copiedPixel = new Uint8Array(4);
  gl2.getBufferSubData(gl2.COPY_WRITE_BUFFER, 0, copiedPixel);
  check(gl2.getError() === gl2.NO_ERROR && copiedPixel.join(',') === '0,255,0,255', 'worker packed pixel copy');
  gl2.bindBuffer(gl2.COPY_READ_BUFFER, null);
  gl2.bindBuffer(gl2.COPY_WRITE_BUFFER, null);
  const integerImage = gl2.createTexture();
  gl2.bindTexture(gl2.TEXTURE_2D, integerImage);
  gl2.texStorage2D(gl2.TEXTURE_2D, 1, gl2.RGBA8UI, 2, 2);
  gl2.framebufferTexture2D(gl2.FRAMEBUFFER, gl2.COLOR_ATTACHMENT1, gl2.TEXTURE_2D, integerImage, 0);
  gl2.drawBuffers([gl2.NONE, gl2.COLOR_ATTACHMENT1]);
  gl2.clearBufferuiv(gl2.COLOR, 1, new Uint32Array([7, 9, 11, 13]));
  gl2.readBuffer(gl2.COLOR_ATTACHMENT1);
  const integerPixel = new Uint32Array(4);
  gl2.readPixels(0, 0, 1, 1, gl2.RGBA_INTEGER, gl2.UNSIGNED_INT, integerPixel);
  check(gl2.getError() === gl2.NO_ERROR && integerPixel.join(',') === '7,9,11,13',
        'worker selected integer color attachment');
  const blitImage = gl2.createTexture(), blitTarget = gl2.createFramebuffer();
  gl2.bindTexture(gl2.TEXTURE_2D, blitImage);
  gl2.texStorage2D(gl2.TEXTURE_2D, 1, gl2.RGBA8UI, 2, 2);
  gl2.bindFramebuffer(gl2.DRAW_FRAMEBUFFER, blitTarget);
  gl2.framebufferTexture2D(gl2.DRAW_FRAMEBUFFER, gl2.COLOR_ATTACHMENT0, gl2.TEXTURE_2D, blitImage, 0);
  gl2.blitFramebuffer(0, 0, 1, 1, 0, 0, 2, 2, gl2.COLOR_BUFFER_BIT, gl2.NEAREST);
  gl2.bindFramebuffer(gl2.READ_FRAMEBUFFER, blitTarget);
  integerPixel.fill(0);
  gl2.readPixels(1, 1, 1, 1, gl2.RGBA_INTEGER, gl2.UNSIGNED_INT, integerPixel);
  check(gl2.getError() === gl2.NO_ERROR && integerPixel.join(',') === '7,9,11,13',
        'worker scaled blit from selected integer attachment');

  const samples = gl2.getInternalformatParameter(gl2.RENDERBUFFER, gl2.RGBA8, gl2.SAMPLES);
  check(samples instanceof Int32Array && samples.includes(4), 'worker multisample format query');
  const msColor = gl2.createRenderbuffer(), msFbo = gl2.createFramebuffer();
  gl2.bindRenderbuffer(gl2.RENDERBUFFER, msColor);
  gl2.renderbufferStorageMultisample(gl2.RENDERBUFFER, 4, gl2.RGBA8, 2, 2);
  check(gl2.getRenderbufferParameter(gl2.RENDERBUFFER, gl2.RENDERBUFFER_SAMPLES) === 4,
        'worker multisample storage');
  gl2.bindFramebuffer(gl2.FRAMEBUFFER, msFbo);
  gl2.framebufferRenderbuffer(gl2.FRAMEBUFFER, gl2.COLOR_ATTACHMENT0, gl2.RENDERBUFFER, msColor);
  check(gl2.checkFramebufferStatus(gl2.FRAMEBUFFER) === gl2.FRAMEBUFFER_COMPLETE,
        'worker multisample framebuffer completeness');
  clear(gl2, 0, 0, 1);
  const coverageProgram = gl2.createProgram();
  const stages = [[gl2.VERTEX_SHADER, '#version 300 es\nvoid main() {' +
    'gl_Position = vec4(float((gl_VertexID & 1) * 4 - 1), float((gl_VertexID >> 1) * 4 - 1), 0.0, 1.0); }'],
    [gl2.FRAGMENT_SHADER, '#version 300 es\nprecision mediump float; out vec4 color;' +
    'void main() { color = vec4(1.0, 0.0, 0.0, 1.0); }']];
  for (const [stage, shaderText] of stages) {
    const compiled = gl2.createShader(stage);
    gl2.shaderSource(compiled, shaderText);
    gl2.compileShader(compiled);
    check(gl2.getShaderParameter(compiled, gl2.COMPILE_STATUS), gl2.getShaderInfoLog(compiled));
    gl2.attachShader(coverageProgram, compiled);
  }
  gl2.linkProgram(coverageProgram);
  check(gl2.getProgramParameter(coverageProgram, gl2.LINK_STATUS), gl2.getProgramInfoLog(coverageProgram));
  gl2.useProgram(coverageProgram);
  gl2.viewport(0, 0, 2, 2);
  gl2.enable(gl2.SAMPLE_COVERAGE);
  gl2.sampleCoverage(0.5, false);
  gl2.drawArrays(gl2.TRIANGLES, 0, 3);
  gl2.disable(gl2.SAMPLE_COVERAGE);
  gl2.useProgram(null);
  gl2.viewport(0, 0, 5, 5);
  gl2.bindFramebuffer(gl2.DRAW_FRAMEBUFFER, fbo);
  gl2.drawBuffers([gl2.COLOR_ATTACHMENT0]);
  gl2.blitFramebuffer(0, 0, 2, 2, 0, 0, 2, 2, gl2.COLOR_BUFFER_BIT, gl2.NEAREST);
  gl2.bindFramebuffer(gl2.READ_FRAMEBUFFER, fbo);
  gl2.readBuffer(gl2.COLOR_ATTACHMENT0);
  const resolved = new Uint8Array(4);
  gl2.readPixels(0, 0, 1, 1, gl2.RGBA, gl2.UNSIGNED_BYTE, resolved);
  check(gl2.getError() === gl2.NO_ERROR && Math.abs(resolved[0] - 128) <= 1 &&
        resolved[1] === 0 && Math.abs(resolved[2] - 128) <= 1 && resolved[3] === 255,
        'worker multisample coverage and color resolve: ' + resolved.join(','));
  gl2.bindFramebuffer(gl2.FRAMEBUFFER, null);

  const shader = gl2.createShader(gl2.VERTEX_SHADER), program = gl2.createProgram();
  const source = 'void main() { gl_Position = vec4(0.0); }';
  gl2.shaderSource(shader, source);
  gl2.attachShader(program, shader);
  check(gl2.getShaderSource(shader) === source && gl2.getAttachedShaders(program)[0] === shader, 'shader schema');
  gl2.detachShader(program, shader);
  check(gl2.getAttachedShaders(program).length === 0, 'worker shader detach');
  const precision = gl2.getShaderPrecisionFormat(gl2.FRAGMENT_SHADER, gl2.HIGH_FLOAT);
  check(precision instanceof WebGLShaderPrecisionFormat && precision.rangeMin === 127 &&
        precision.rangeMax === 127 && precision.precision === 23, 'worker shader precision');
  check(gl2.getShaderPrecisionFormat(gl2.HIGH_FLOAT, gl2.FRAGMENT_SHADER) === null &&
        gl2.getError() === gl2.INVALID_ENUM, 'worker shader precision invalid enum');
  const derivatives = gl.getExtension('OES_standard_derivatives');
  check(derivatives !== null &&
        gl.getParameter(derivatives.FRAGMENT_SHADER_DERIVATIVE_HINT_OES) === gl.DONT_CARE,
        'worker derivative extension and default hint');
  gl.hint(derivatives.FRAGMENT_SHADER_DERIVATIVE_HINT_OES, gl.NICEST);
  gl2.hint(gl2.FRAGMENT_SHADER_DERIVATIVE_HINT, gl2.FASTEST);
  check(gl.getError() === gl.NO_ERROR && gl2.getError() === gl2.NO_ERROR &&
        gl.getParameter(derivatives.FRAGMENT_SHADER_DERIVATIVE_HINT_OES) === gl.NICEST &&
        gl2.getParameter(gl2.FRAGMENT_SHADER_DERIVATIVE_HINT) === gl2.FASTEST,
        'worker derivative hints are independent across profiles');
  const uniforms = gl2.createBuffer();
  gl2.bindBuffer(gl2.UNIFORM_BUFFER, uniforms);
  gl2.bufferData(gl2.UNIFORM_BUFFER, new Float32Array([0, 1, 0, 1]), gl2.STATIC_DRAW);
  gl2.bindBufferBase(gl2.UNIFORM_BUFFER, 0, uniforms);
  check(gl2.getIndexedParameter(gl2.UNIFORM_BUFFER_BINDING, 0) === uniforms, 'uniform buffer schema');
  gl2.blendEquationSeparate(gl2.MIN, gl2.FUNC_REVERSE_SUBTRACT);
  gl2.blendFuncSeparate(gl2.CONSTANT_ALPHA, gl2.ONE_MINUS_CONSTANT_ALPHA, gl2.ONE, gl2.ZERO);
  gl2.blendColor(0.25, 0.5, 0.75, 1);
  check(gl2.getParameter(gl2.BLEND_EQUATION_RGB) === gl2.MIN &&
        gl2.getParameter(gl2.BLEND_EQUATION_ALPHA) === gl2.FUNC_REVERSE_SUBTRACT &&
        gl2.getParameter(gl2.BLEND_SRC_RGB) === gl2.CONSTANT_ALPHA &&
        gl2.getParameter(gl2.BLEND_COLOR).join(',') === '0.25,0.5,0.75,1', 'worker blend state');
  gl2.lineWidth(2.125);
  check(gl2.getParameter(gl2.LINE_WIDTH) === 2.125, 'worker line width');
  gl2.lineWidth(NaN);
  check(gl2.getError() === gl2.INVALID_VALUE && gl2.getParameter(gl2.LINE_WIDTH) === 2.125,
        'worker invalid width leaves state unchanged');
  gl2.polygonOffset(0.5, -1.5);
  gl2.enable(gl2.POLYGON_OFFSET_FILL);
  check(gl2.getError() === gl2.NO_ERROR && gl2.isEnabled(gl2.POLYGON_OFFSET_FILL) &&
        gl2.getParameter(gl2.POLYGON_OFFSET_FACTOR) === 0.5 &&
        gl2.getParameter(gl2.POLYGON_OFFSET_UNITS) === -1.5,
        'worker polygon offset state');
  gl2.disable(gl2.POLYGON_OFFSET_FILL);
  gl.clear(0x80000000);
  check(gl.getError() === gl.INVALID_VALUE, 'backend rejection');
  const buffer = gl2.createBuffer();
  gl2.bindBuffer(gl2.ARRAY_BUFFER, buffer);
  gl2.bufferData(gl2.ARRAY_BUFFER, new Uint8Array([0, 255, 128, 1]), gl2.STATIC_DRAW);
  const restored = new Uint8Array(4);
  gl2.getBufferSubData(gl2.ARRAY_BUFFER, 0, restored);
  check(restored.join(',') === '0,255,128,1', 'binary round trip');
  check(gl2.getBufferParameter(gl2.ARRAY_BUFFER, gl2.BUFFER_SIZE) === 4 &&
        gl2.getBufferParameter(gl2.ARRAY_BUFFER, gl2.BUFFER_USAGE) === gl2.STATIC_DRAW,
        'worker buffer store metadata');
  gl2.bufferData(gl2.ARRAY_BUFFER, null, gl2.DYNAMIC_DRAW);
  check(gl2.getError() === gl2.INVALID_VALUE &&
        gl2.getBufferParameter(gl2.ARRAY_BUFFER, gl2.BUFFER_SIZE) === 4 &&
        gl2.getBufferParameter(gl2.ARRAY_BUFFER, gl2.BUFFER_USAGE) === gl2.STATIC_DRAW,
        'worker null buffer source preserves the existing store');
  gl2.vertexAttribI4ui(3, 0xf1234567, 2, 3, 4);
  const integerAttrib = gl2.getVertexAttrib(3, gl2.CURRENT_VERTEX_ATTRIB);
  gl2.vertexAttribIPointer(3, 1, gl2.UNSIGNED_INT, 4, 0);
  check(gl2.getError() === gl2.NO_ERROR && integerAttrib instanceof Uint32Array &&
        integerAttrib[0] === 0xf1234567 && integerAttrib[3] === 4 &&
        gl2.getVertexAttrib(3, gl2.VERTEX_ATTRIB_ARRAY_INTEGER) === true &&
        gl2.getVertexAttrib(3, gl2.VERTEX_ATTRIB_ARRAY_TYPE) === gl2.UNSIGNED_INT,
        'worker integer vertex value and pointer');
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  check(gl.getError() === gl.INVALID_OPERATION, 'foreign resource');
  const image = b.transferToImageBitmap(), read = new OffscreenCanvas(5, 5).getContext('2d');
  read.drawImage(image, 0, 0);
  check(read.getImageData(0, 0, 1, 1).data.join(',') === '0,0,255,255' &&
        pixel(gl2) === '0,0,0,0', 'bitmap transfer and drawing buffer replacement');
  const fence = gl2.fenceSync(gl2.SYNC_GPU_COMMANDS_COMPLETE, 0);
  gl2.finish();
  check(gl2.getSyncParameter(fence, gl2.SYNC_STATUS) === gl2.UNSIGNALED, 'same-task fence');
  setTimeout(() => {
    check(gl2.getSyncParameter(fence, gl2.SYNC_STATUS) === gl2.SIGNALED, 'next-task fence');
    postMessage('ready');
  }, 0);
  a.addEventListener('webglcontextlost', e => {
    check(e.isTrusted && e.target === a && e.cancelable && gl.isContextLost() && gl2.isContextLost() &&
          gl.getError() === gl.CONTEXT_LOST_WEBGL && gl.getError() === gl.NO_ERROR, 'device loss');
    e.preventDefault();
    postMessage('lost');
  });
  a.addEventListener('webglcontextrestored', e => {
    check(e.isTrusted && a.getContext('webgl') === gl && gl.canvas === a && !gl.isContextLost() &&
          gl2.isContextLost() && !gl2.isBuffer(buffer), 'canceled loss restored in place');
    clear(gl, 0, 1, 0);
    check(pixel(gl) === '0,255,0,255', 'restored drawing buffer');
    postMessage('restored');
  });
};
"#;

fn receive<E: ScriptEngine>(runtime: &mut Runtime<E>, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        runtime.pump_workers();
        let value = runtime.eval("error || seen").unwrap();
        let message = runtime.value_to_string(&value).unwrap();
        if message == expected && !runtime.has_worker_work() {
            return;
        }
        assert!(!message.starts_with("error:"), "{expected}: {message}");
        assert!(
            Instant::now() < deadline,
            "expected {expected}, observed {message}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn assert_placeholder<E: ScriptEngine>(runtime: &mut Runtime<E>, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        runtime.pump_workers();
        let value = eval(
            runtime,
            "reader.drawImage(element, 0, 0); reader.getImageData(0,0,1,1).data.join(',')",
        );
        let pixel = runtime.value_to_string(&value).unwrap();
        if pixel == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "expected placeholder {expected}, got {pixel}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn eval<E: ScriptEngine>(runtime: &mut Runtime<E>, code: &str) -> E::Value {
    runtime
        .eval(code)
        .unwrap_or_else(|error| panic!("{}\n{code}", runtime.describe_error(&error)))
}

fn control<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().unwrap();
    runtime.set_base_url("https://worker.test/page").unwrap();
    runtime.parse_document_interleaved(
        "<canvas id='placeholder' width='4' height='4'></canvas>",
        &NoScriptLoader,
    );
    runtime.set_script_resource_loader(Box::new(Probe));
    runtime.set_worker_process_launcher(
        crate::worker_helper::launcher::<E>()
            .expect("set GENET_WORKER_HELPER to the matching genet-worker-process binary"),
    );
    eval(
        &mut runtime,
        r#"
        var error = '', seen = '', owner = new Worker('probe.js');
        owner.onmessage = e => { seen = e.data; };
        owner.onerror = e => { error = 'error:' + e.message; };
        owner.postMessage('denied');
    "#,
    );
    receive(&mut runtime, "denied");
    runtime.set_webgl_factory(webgl_factory());
    eval(
        &mut runtime,
        r#"
        var element = document.getElementById('placeholder');
        var offscreen = element.transferControlToOffscreen();
        var reader = new OffscreenCanvas(8, 8).getContext('2d');
        owner.postMessage(offscreen, [offscreen]);
    "#,
    );
    receive(&mut runtime, "ready");
    assert_placeholder(&mut runtime, "255,0,0,255");
    runtime.webgl_device_lost().unwrap();
    receive(&mut runtime, "lost");
    runtime.webgl_device_restored().unwrap();
    receive(&mut runtime, "restored");
    assert_placeholder(&mut runtime, "0,255,0,255");
}

#[test]
#[ignore = "requires the matching native worker helper; set GENET_WORKER_HELPER"]
fn worker_webgl_uses_the_production_gpu_and_frame_route() {
    control::<script_engine_boa::BoaEngine>();
    control::<script_engine_nova::NovaEngine>();
}
