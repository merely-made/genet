// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn lines_and_attribute_bindings<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function check(value, label) { if (!value) throw new Error(label); }
        function error(gl, expected, label) {
          var actual = gl.getError();
          check(actual === expected, label + ': ' + actual + ' != ' + expected);
        }
        function makeLineContext(profile) {
          var canvas = document.createElement('canvas');
          canvas.width = 8;
          canvas.height = 5;
          canvas.addEventListener('webglcontextlost', function(event) { event.preventDefault(); });
          var gl = canvas.getContext(profile);
          check(gl.getParameter(gl.LINE_WIDTH) === 1, profile + ': default width');
          var range = gl.getParameter(gl.ALIASED_LINE_WIDTH_RANGE);
          check(range instanceof Float32Array && range.join(',') === '1,1', 'native width range');
          range[0] = 2;
          check(gl.getParameter(gl.ALIASED_LINE_WIDTH_RANGE)[0] === 1, 'range is a fresh query value');
          return gl;
        }
        function lineProgram(gl) {
          var modern = gl instanceof WebGL2RenderingContext;
          var prefix = modern ? '#version 300 es\n' : '';
          var program = gl.createProgram();
          function add(kind, source) {
            var shader = gl.createShader(kind);
            gl.shaderSource(shader, prefix + source);
            gl.compileShader(shader);
            check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
            gl.attachShader(program, shader);
          }
          add(gl.VERTEX_SHADER, (modern ? 'in' : 'attribute') +
            ' vec2 line_webgl_position; void main(){ gl_Position=vec4(line_webgl_position,0.0,1.0); }');
          add(gl.FRAGMENT_SHADER, 'precision mediump float; ' + (modern ?
            'out vec4 color; void main(){ color=vec4(0.0,1.0,0.0,1.0); }' :
            'void main(){ gl_FragColor=vec4(0.0,1.0,0.0,1.0); }'));
          gl.bindAttribLocation(program, 3, 'line_webgl_position');
          error(gl, gl.NO_ERROR, 'non-prefix match is a legal name');
          ['webgl_x', '_webgl_x', 'gl_x'].forEach(function(name) {
            gl.bindAttribLocation(program, 3, name);
            error(gl, gl.INVALID_OPERATION, 'reserved prefix ' + name);
          });
          gl.linkProgram(program);
          check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
          check(gl.getAttribLocation(program, 'line_webgl_position') === 3, 'legal binding survives');
          gl.useProgram(program);
          var buffer = gl.createBuffer();
          gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-0.75,0,0.75,0]), gl.STATIC_DRAW);
          gl.enableVertexAttribArray(3);
          gl.vertexAttribPointer(3, 2, gl.FLOAT, false, 0, 0);
        }
        function linePixels(gl) {
          gl.clearColor(0,0,0,1);
          gl.clear(gl.COLOR_BUFFER_BIT);
          gl.drawArrays(gl.LINES,0,2);
          var pixels = new Uint8Array(8*5*4);
          gl.readPixels(0,0,8,5,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
          error(gl, gl.NO_ERROR, 'read native line');
          return pixels;
        }
        function checkOneRow(pixels) {
          for (var y = 0; y < 5; y++) {
            for (var x = 0; x < 8; x++) {
              var green = pixels[(y*8+x)*4+1];
              if (y !== 2) check(green === 0, 'line leaks onto row ' + y);
              else if (x >= 2 && x <= 5) check(green === 255, 'missing line pixel ' + x);
            }
          }
        }
        function exercise(gl) {
          lineProgram(gl);
          var original = linePixels(gl);
          checkOneRow(original);
          [32, 0.625, 2.1, Infinity].forEach(function(width) {
            gl.lineWidth(width);
            error(gl, gl.NO_ERROR, 'positive width ' + width);
            check(gl.getParameter(gl.LINE_WIDTH) === new Float32Array([width])[0], 'stored float ' + width);
            check(linePixels(gl).join(',') === original.join(','), 'width changed native coverage ' + width);
          });
          [NaN, undefined, 0, -0, -1, -Infinity, Number.MIN_VALUE].forEach(function(width) {
            gl.lineWidth(width);
            error(gl, gl.INVALID_VALUE, 'invalid width ' + width);
            check(gl.getParameter(gl.LINE_WIDTH) === Infinity, 'did not preserve old width');
          });
          var threw = false;
          try { gl.lineWidth(); } catch (e) { threw = e instanceof TypeError; }
          check(threw, 'missing required argument');
          error(gl, gl.NO_ERROR, 'IDL error did not reach GL');
        }
        var lineContexts = [makeLineContext('webgl'), makeLineContext('webgl2')];
        lineContexts.forEach(exercise);
        "#,
    );
    rt.webgl_device_lost().expect("device loss transition");
    rt.webgl_device_restored()
        .expect("device restored transition");
    run_in_top(
        &mut rt,
        r#"
        lineContexts.forEach(function(gl) {
          check(!gl.isContextLost(), 'context restored');
          check(gl.getParameter(gl.LINE_WIDTH) === 1, 'line width reset');
          lineProgram(gl);
          checkOneRow(linePixels(gl));
        });
        "#,
    );
}

#[test]
fn line_width_and_attribute_bindings_bole() {
    lines_and_attribute_bindings::<BoaEngine>();
}

#[test]
fn line_width_and_attribute_bindings_vano() {
    lines_and_attribute_bindings::<NovaEngine>();
}
