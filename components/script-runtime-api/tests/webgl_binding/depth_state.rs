// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn verify_depth<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function check(value, message) { if (!value) throw new Error(message); }
        for (var profile of [1,2]) {
          var gl = __createWebGLContext(4, 4, profile);
          function stage(type, source) {
            var shader = gl.createShader(type);
            gl.shaderSource(shader, source);
            gl.compileShader(shader);
            check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
            return shader;
          }
          var program = gl.createProgram();
          gl.attachShader(program, stage(gl.VERTEX_SHADER,
            'attribute vec2 xy; void main(){ gl_Position=vec4(xy,0.0,1.0); }'));
          gl.attachShader(program, stage(gl.FRAGMENT_SHADER,
            'precision mediump float; uniform vec4 paint; void main(){ gl_FragColor=paint; }'));
          gl.linkProgram(program);
          check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
          gl.useProgram(program);
          gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
          var xy = gl.getAttribLocation(program, 'xy');
          gl.vertexAttribPointer(xy, 2, gl.FLOAT, false, 0, 0);
          gl.enableVertexAttribArray(xy);
          var paint = gl.getUniformLocation(program, 'paint');
          function draw(depth, r, g, b) {
            gl.depthRange(depth, depth);
            gl.uniform4f(paint, r, g, b, 1);
            gl.drawArrays(gl.TRIANGLES, 0, 3);
          }
          function pixel(x, expected) {
            var rgba = new Uint8Array(4);
            gl.readPixels(x, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
            check(rgba.join(',') === expected, 'pixel ' + x + ': ' + rgba + ', expected ' + expected);
          }
          gl.depthRange(-1, 2);
          var range = gl.getParameter(gl.DEPTH_RANGE);
          check(range instanceof Float32Array && range.join(',') === '0,1', 'clamped depth array');
          gl.depthRange(0.75, 0.25);
          check(gl.getError() === gl.INVALID_OPERATION, 'reverse depth range did not fail');
          check(gl.getParameter(gl.DEPTH_RANGE).join(',') === '0,1', 'reverse depth changed viewport');
          gl.depthFunc(0);
          check(gl.getError() === gl.INVALID_ENUM, 'invalid depth enum');
          gl.enable(gl.DEPTH_TEST);
          gl.depthFunc(gl.LESS);
          gl.clearDepth(1);
          gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
          draw(0.25, 1, 0, 0);
          gl.depthMask(false);
          check(gl.getParameter(gl.DEPTH_WRITEMASK) === false, 'write mask getter');
          gl.clearDepth(0);
          check(gl.getParameter(gl.DEPTH_CLEAR_VALUE) === 0, 'depth clear getter');
          gl.clear(gl.DEPTH_BUFFER_BIT);
          draw(0.125, 0, 1, 0);
          pixel(1, '0,255,0,255');
          draw(0.2, 0, 0, 1);
          pixel(1, '0,0,255,255');
          gl.depthMask(true);
          gl.enable(gl.SCISSOR_TEST);
          gl.scissor(0, 0, 2, 4);
          gl.clearDepth(1);
          gl.clear(gl.DEPTH_BUFFER_BIT);
          gl.disable(gl.SCISSOR_TEST);
          draw(0.5, 1, 1, 0);
          pixel(1, '255,255,0,255');
          pixel(3, '0,0,255,255');
          gl.depthFunc(gl.GREATER);
          check(gl.getParameter(gl.DEPTH_FUNC) === gl.GREATER, 'comparison getter');
          draw(0.75, 0, 1, 0);
          pixel(1, '0,255,0,255');
          pixel(3, '0,255,0,255');
          check(gl.getError() === gl.NO_ERROR, 'depth state left a GL error');
        }
        "#,
    );
}

#[test]
fn depth_state_reaches_pixels_bole() {
    verify_depth::<BoaEngine>();
}

#[test]
fn depth_state_reaches_pixels_vano() {
    verify_depth::<NovaEngine>();
}
