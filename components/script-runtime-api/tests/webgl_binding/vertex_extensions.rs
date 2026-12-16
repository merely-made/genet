// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn draws<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
      function check(condition, message) { if (!condition) throw Error(message); }
      var old = __createWebGLContext(10, 10, 1), core = __createWebGLContext(10, 10, 2);
      check(old.drawElementsInstanced === undefined && old.drawArraysInstanced === undefined &&
            old.createVertexArray === undefined, 'no WebGL2-only methods on WebGL1');
      check(old.getVertexAttrib(0, 0x88fe) === null && old.getError() === old.INVALID_ENUM &&
            old.getParameter(0x85b5) === null && old.getError() === old.INVALID_ENUM, 'query opt-in');
      var angle = old.getExtension('angle_instanced_arrays'), oes = old.getExtension('OES_vertex_array_object');
      check(old.getExtension('ANGLE_instanced_arrays') === angle && !!oes, 'cached extensions');
      check(core.getExtension('ANGLE_instanced_arrays') === null &&
            core.getExtension('OES_vertex_array_object') === null, 'promoted extensions stay absent');
      check(angle.drawArraysInstancedANGLE.length === 4 && angle.drawElementsInstancedANGLE.length === 5 &&
            core.drawElementsInstanced.length === 5, 'method arities');
      var vao = oes.createVertexArrayOES();
      check(Object.prototype.toString.call(vao) === '[object WebGLVertexArrayObjectOES]' &&
            !(vao instanceof WebGLVertexArrayObject) && typeof WebGLVertexArrayObjectOES === 'undefined' &&
            !oes.isVertexArrayOES(vao), 'distinct OES interface brand');
      oes.bindVertexArrayOES(vao);
      check(old.getParameter(0x85b5) === vao && oes.isVertexArrayOES(vao), 'bound wrapper identity');
      var rejected = false;
      try { oes.bindVertexArrayOES(core.createVertexArray()); } catch (e) { rejected = e instanceof TypeError; }
      check(rejected, 'cannot use a core vertex array in OES');
      rejected = false;
      try { angle.vertexAttribDivisorANGLE.call({}, 0, 1); } catch (e) { rejected = e instanceof TypeError; }
      check(rejected, 'extension methods require a genuine receiver');
      function run(gl, instanced, arrays, divisor) {
        var program = gl.createProgram();
        function shader(kind, source) {
          var shader = gl.createShader(kind);
          gl.shaderSource(shader, source);
          gl.compileShader(shader);
          check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
          gl.attachShader(program, shader);
        }
        shader(gl.VERTEX_SHADER, 'attribute vec2 position; attribute vec2 placement; attribute vec4 color; varying vec4 v;' +
          'void main() { gl_Position = vec4(position + placement, 0., 1.); v = color; }');
        shader(gl.FRAGMENT_SHADER, 'precision mediump float; varying vec4 v; void main() { gl_FragColor = v; }');
        gl.bindAttribLocation(program, 2, 'position');
        gl.bindAttribLocation(program, 0, 'placement');
        gl.bindAttribLocation(program, 1, 'color');
        gl.linkProgram(program);
        check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
        gl.useProgram(program);
        function buffer(index, size, data) {
          gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(data), gl.STATIC_DRAW);
          gl.vertexAttribPointer(index, size, gl.FLOAT, false, 0, 0);
          gl.enableVertexAttribArray(index);
        }
        buffer(2, 2, [-.3, -.3, .3, -.3, .3, .3, -.3, .3]);
        buffer(0, 2, [-.5,-.5, -.5,.5, .5,-.5, .5,.5]);
        buffer(1, 4, [1,0,0,1, 0,0,1,1]);
        divisor(0, 1); divisor(1, 2);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint8Array([7,0,1,2,3]), gl.STATIC_DRAW);
        function pixel(x, y) {
          var out = new Uint8Array(4);
          gl.readPixels(x,y,1,1,gl.RGBA,gl.UNSIGNED_BYTE,out);
          return out.join(',');
        }
        instanced(gl.TRIANGLE_FAN, 4, gl.UNSIGNED_BYTE, 1, 4);
        check(gl.getError() === gl.NO_ERROR && pixel(2,2) === '255,0,0,255' &&
              pixel(2,7) === '255,0,0,255' && pixel(7,2) === '0,0,255,255' &&
              pixel(7,7) === '0,0,255,255', 'real indexed fan and divisor remainder');
        instanced(gl.TRIANGLE_FAN, 4, gl.UNSIGNED_BYTE, 1, 5);
        check(gl.getError() === gl.INVALID_OPERATION, 'out-of-range instance stream');
        instanced(gl.TRIANGLE_FAN, 4, gl.UNSIGNED_BYTE, 0, 4);
        check(gl.getError() === gl.INVALID_OPERATION, 'out-of-range vertex index');
        gl.clear(gl.COLOR_BUFFER_BIT);
        function painted() {
          var pixels = new Uint8Array(400), count = 0;
          gl.readPixels(0,0,10,10,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
          for (var j=3; j<pixels.length; j+=4) count += +(pixels[j] !== 0);
          return count;
        }
        arrays(gl.LINE_STRIP, 0, 4, 4);
        var strip = painted();
        gl.clear(gl.COLOR_BUFFER_BIT);
        arrays(gl.LINE_LOOP, 0, 4, 4);
        check(gl.getError() === gl.NO_ERROR && strip > 0 && painted() > strip, 'line loop closes each instance');
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint8Array([0,1,2,3,255,0,1,2,3]), gl.STATIC_DRAW);
        instanced(gl.TRIANGLE_FAN, 9, gl.UNSIGNED_BYTE, 0, 4);
        check(gl.getError() === (gl === old ? gl.INVALID_OPERATION : gl.NO_ERROR),
          'the all-ones index only restarts a WebGL2 fan');
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint8Array([7,0,1,2,3]), gl.STATIC_DRAW);
        buffer(7, 2, [-1,-1, 1,-1, 1,1, -1,1]); // enabled but not consumed
        divisor(2, 1);
        instanced(gl.TRIANGLE_FAN, 4, gl.UNSIGNED_BYTE, 1, 4);
        check(gl.getError() === (gl === old ? gl.INVALID_OPERATION : gl.NO_ERROR),
          'only ANGLE requires an active per-vertex stream');
      }
      run(old, angle.drawElementsInstancedANGLE.bind(angle), angle.drawArraysInstancedANGLE.bind(angle),
        angle.vertexAttribDivisorANGLE.bind(angle));
      run(core, core.drawElementsInstanced.bind(core), core.drawArraysInstanced.bind(core),
        core.vertexAttribDivisor.bind(core));
    "#,
    );
}

#[test]
fn vertex_extensions_bole() {
    draws::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn vertex_extensions_vano() {
    draws::<script_engine_nova::NovaEngine>();
}
