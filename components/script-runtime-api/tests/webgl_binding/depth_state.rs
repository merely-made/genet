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

fn verify_polygon_offset<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function check(value, label) { if (!value) throw new Error(label); }
        function checkDefaultOffset(gl) {
          check(!gl.isEnabled(gl.POLYGON_OFFSET_FILL) && !gl.getParameter(gl.POLYGON_OFFSET_FILL),
            'polygon offset fill defaults to disabled');
          check(gl.getParameter(gl.POLYGON_OFFSET_FACTOR) === 0 &&
            gl.getParameter(gl.POLYGON_OFFSET_UNITS) === 0, 'polygon offset values default to zero');
        }
        function exerciseOffset(gl) {
          const program = gl.createProgram();
          function addShader(type, source) {
            const shader = gl.createShader(type);
            gl.shaderSource(shader, source);
            gl.compileShader(shader);
            check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
            gl.attachShader(program, shader);
          }
          addShader(gl.VERTEX_SHADER,
            'attribute vec3 pos; void main(){ gl_Position=vec4(pos,1.0); gl_PointSize=1.0; }');
          addShader(gl.FRAGMENT_SHADER,
            'precision mediump float; uniform vec4 paint; void main(){ gl_FragColor=paint; }');
          gl.linkProgram(program);
          check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
          gl.useProgram(program);
          const pos = gl.getAttribLocation(program, 'pos');
          const paint = gl.getUniformLocation(program, 'paint');
          gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
          gl.enableVertexAttribArray(pos);
          gl.vertexAttribPointer(pos, 3, gl.FLOAT, false, 0, 0);
          gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
          gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array([0,1,2]), gl.STATIC_DRAW);
          gl.enable(gl.DEPTH_TEST);
          gl.depthFunc(gl.LEQUAL);

          function triangle(z, climb = 0) { return [-1,-1,z, 3,-1,z+climb, -1,3,z]; }
          function draw(vertices, green, mode = gl.TRIANGLES, indexed = false) {
            gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(vertices), gl.STATIC_DRAW);
            gl.uniform4f(paint, green ? 0 : 1, green ? 1 : 0, 0, 1);
            if (indexed) gl.drawElements(mode, 3, gl.UNSIGNED_SHORT, 0);
            else gl.drawArrays(mode, 0, vertices.length / 3);
          }
          function seed(vertices) {
            gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
            gl.polygonOffset(0,0);
            draw(vertices, false);
          }
          function pixel(green, label) {
            const rgba = new Uint8Array(4);
            gl.readPixels(8,8,1,1,gl.RGBA,gl.UNSIGNED_BYTE,rgba);
            check(gl.getError() === gl.NO_ERROR && rgba.join(',') ===
              (green ? '0,255,0,255' : '255,0,0,255'), label + ': ' + rgba);
          }

          checkDefaultOffset(gl);
          gl.polygonOffset(-0.25, 1.625);
          check(gl.getParameter(gl.POLYGON_OFFSET_FACTOR) === -0.25 &&
            gl.getParameter(gl.POLYGON_OFFSET_UNITS) === 1.625, 'reflect the floats, not native units');

          seed(triangle(0));
          gl.polygonOffset(0,32);
          draw(triangle(-0.000001), true);
          pixel(true, 'disabled offset did not reject a slightly nearer triangle');
          gl.enable(gl.POLYGON_OFFSET_FILL);
          check(gl.isEnabled(gl.POLYGON_OFFSET_FILL) && gl.getParameter(gl.POLYGON_OFFSET_FILL),
            'enabled offset is queryable');

          seed(triangle(0));
          gl.polygonOffset(0,32);
          draw(triangle(-0.000001), true, gl.TRIANGLES, true);
          pixel(false, 'constant bias moved a slightly nearer indexed triangle behind');
          gl.polygonOffset(0,-32);
          draw(triangle(0.000001), true);
          pixel(true, 'negative bias moved a slightly farther triangle in front');

          const sloped = triangle(-0.25, 0.5);
          seed(sloped);
          gl.polygonOffset(1,0);
          draw(sloped, true);
          pixel(false, 'slope bias moved a sloped polygon behind');

          seed(triangle(0));
          gl.polygonOffset(0,32);
          draw([-0.75,0.0625,0, 0.75,0.0625,0], true, gl.LINES);
          pixel(true, 'polygon offset did not affect lines');
          seed(triangle(0));
          gl.polygonOffset(0,32);
          draw([0.0625,0.0625,0], true, gl.POINTS);
          pixel(true, 'polygon offset did not affect points');

          gl.disable(gl.POLYGON_OFFSET_FILL);
          check(!gl.isEnabled(gl.POLYGON_OFFSET_FILL) &&
            gl.getParameter(gl.POLYGON_OFFSET_UNITS) === 32, 'disable does not discard offset values');
          seed(triangle(0));
          gl.polygonOffset(1,32);
          draw(triangle(0), true);
          pixel(true, 'disabled offset again leaves equal depth unchanged');

          gl.enable(gl.POLYGON_OFFSET_FILL);
          if (gl instanceof WebGL2RenderingContext) {
            gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
            const color = gl.createRenderbuffer();
            gl.bindRenderbuffer(gl.RENDERBUFFER, color);
            gl.renderbufferStorage(gl.RENDERBUFFER, gl.RGBA8, 16, 16);
            gl.framebufferRenderbuffer(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.RENDERBUFFER,color);
            const depth = gl.createRenderbuffer();
            gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
            gl.framebufferRenderbuffer(gl.FRAMEBUFFER,gl.DEPTH_ATTACHMENT,gl.RENDERBUFFER,depth);
            for (const format of [gl.DEPTH_COMPONENT16, gl.DEPTH_COMPONENT32F]) {
              gl.renderbufferStorage(gl.RENDERBUFFER, format, 16, 16);
              check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
                'test depth attachment ' + format);
              seed(triangle(0));
              gl.polygonOffset(0,2);
              draw(triangle(0), true);
              pixel(false, 'two native units disambiguate equal depth in attachment ' + format);
            }
            gl.bindFramebuffer(gl.FRAMEBUFFER, null);
          }
          // Leave nondefault state behind for the real host restoration check.
        }
        var offsetContexts = ['webgl','webgl2'].map(function(profile) {
          const canvas = document.createElement('canvas');
          canvas.width = canvas.height = 16;
          canvas.addEventListener('webglcontextlost', event => event.preventDefault());
          const gl = canvas.getContext(profile);
          exerciseOffset(gl);
          return gl;
        });
        "#,
    );
    rt.webgl_device_lost().expect("device loss transition");
    rt.webgl_device_restored()
        .expect("device restored transition");
    run_in_top(
        &mut rt,
        "offsetContexts.forEach(gl => { check(!gl.isContextLost(), 'restored'); checkDefaultOffset(gl); });",
    );
}

#[test]
fn polygon_offset_reaches_triangle_depth_bole() {
    verify_polygon_offset::<BoaEngine>();
}

#[test]
fn polygon_offset_reaches_triangle_depth_vano() {
    verify_polygon_offset::<NovaEngine>();
}
