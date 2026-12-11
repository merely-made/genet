// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

use super::{webgl_factory, webgl_gpu};

#[test]
fn depth32_stencil_is_enabled_when_the_adapter_supports_it() {
    let (core, _) = webgl_gpu();
    let feature = wgpu::Features::DEPTH32FLOAT_STENCIL8;
    let adapter = &core.renderer().wgpu_device.core.adapter;
    let supported = adapter.features().contains(feature);
    assert_eq!(core.device().features().contains(feature), supported);
    if supported {
        control::<script_engine_boa::BoaEngine>();
        control::<script_engine_nova::NovaEngine>();
    } else {
        eprintln!("adapter does not offer depth32float-stencil8; feature stayed disabled");
    }
}

fn control<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("script runtime");
    runtime.set_webgl_factory(webgl_factory());
    runtime
        .eval(
            r#"
const gl = new OffscreenCanvas(2, 2).getContext('webgl2');
function check(ok, message) { if (!ok) throw Error(message); }
const color = gl.createTexture();
gl.bindTexture(gl.TEXTURE_2D, color);
gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, 2, 2);
const depth = gl.createTexture();
gl.bindTexture(gl.TEXTURE_2D, depth);
gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH32F_STENCIL8, 2, 2);

const upload = gl.createBuffer();
gl.bindBuffer(gl.PIXEL_UNPACK_BUFFER, upload);
// Each pair is the IEEE f32 depth bits and a u32 with stencil in the low byte.
gl.bufferData(gl.PIXEL_UNPACK_BUFFER,
              new Uint32Array([0x3e800000, 90, 0x3f400000, 0, 0x3f400000, 90, 0x3f400000, 0]),
              gl.STATIC_DRAW);
gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 2, 2, gl.DEPTH_STENCIL,
                 gl.FLOAT_32_UNSIGNED_INT_24_8_REV, 0);
gl.bindBuffer(gl.PIXEL_UNPACK_BUFFER, null);
check(gl.getError() === gl.NO_ERROR, 'packed D32F+S8 upload');

const fbo = gl.createFramebuffer();
gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, color, 0);
gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_STENCIL_ATTACHMENT, gl.TEXTURE_2D, depth, 0);
check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
      'D32F+S8 complete');
check(gl.getFramebufferAttachmentParameter(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT,
      gl.FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE) === 32, 'native depth size');

function compile(kind, source) {
  const shader = gl.createShader(kind);
  gl.shaderSource(shader, '#version 300 es\n' + source);
  gl.compileShader(shader);
  check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
  return shader;
}
const program = gl.createProgram();
gl.attachShader(program, compile(gl.VERTEX_SHADER,
  'layout(location=0) in vec2 p; void main() { gl_Position = vec4(p,0,1); }'));
gl.attachShader(program, compile(gl.FRAGMENT_SHADER,
  'precision highp float; out vec4 color; void main() { color = vec4(1,0,0,1); }'));
gl.linkProgram(program);
check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
gl.useProgram(program);
gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
gl.enableVertexAttribArray(0);
gl.enable(gl.DEPTH_TEST);
gl.enable(gl.STENCIL_TEST);
gl.stencilFunc(gl.EQUAL, 90, 255);
gl.clearColor(0, 0, 0, 1);
gl.clear(gl.COLOR_BUFFER_BIT);
gl.drawArrays(gl.TRIANGLES, 0, 3);
check(gl.getError() === gl.NO_ERROR, 'native depth and stencil draw');
function pixel(x, y) {
  const rgba = new Uint8Array(4);
  gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
  return rgba.join(',');
}
check(pixel(0, 0) === '0,0,0,255', 'depth rejects GL row zero');
check(pixel(0, 1) === '255,0,0,255', 'depth and stencil accept GL row one');
check(pixel(1, 0) === '0,0,0,255' && pixel(1, 1) === '0,0,0,255', 'stencil rejects other column');
"#,
        )
        .unwrap_or_else(|error| panic!("{}", runtime.describe_error(&error)));
}
