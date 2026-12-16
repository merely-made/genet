// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn blends_both_profiles<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function check(value, label) { if (!value) throw new Error(label); }
        function error(gl, expected, label) {
          var got = gl.getError();
          check(got === expected, label + ' error: ' + got);
        }
        function setup(gl, integerFragment) {
          var modern = gl instanceof WebGL2RenderingContext;
          var prefix = modern ? '#version 300 es\n' : '';
          var input = modern ? 'in' : 'attribute';
          var output = modern ? 'out vec4 result;' : '';
          var target = modern ? 'result' : 'gl_FragColor';
          var prog = gl.createProgram();
          function add(kind, source) {
            var s = gl.createShader(kind);
            gl.shaderSource(s, prefix + source);
            gl.compileShader(s);
            check(gl.getShaderParameter(s, gl.COMPILE_STATUS), gl.getShaderInfoLog(s));
            gl.attachShader(prog, s);
          }
          add(gl.VERTEX_SHADER, input + ' vec2 p; void main(){gl_Position=vec4(p,0.0,1.0);}');
          add(gl.FRAGMENT_SHADER, 'precision highp float; ' + (integerFragment ||
              (output + ' uniform vec4 src; void main(){' + target + '=src;}')));
          gl.bindAttribLocation(prog, 0, 'p');
          gl.linkProgram(prog);
          check(gl.getProgramParameter(prog, gl.LINK_STATUS), gl.getProgramInfoLog(prog));
          gl.useProgram(prog);
          var vertices = gl.createBuffer();
          gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1,3,-1,-1,3]), gl.STATIC_DRAW);
          gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
          gl.enableVertexAttribArray(0);
          var indices = gl.createBuffer();
          gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices);
          gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array([0,1,2]), gl.STATIC_DRAW);
          if (!integerFragment)
            gl.uniform4f(gl.getUniformLocation(prog, 'src'), 0.75, 0.25, 0.5, 0.25);
          return prog;
        }
        function pixel(gl, expected, label) {
          var pixel = new Uint8Array(4);
          gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
          error(gl, gl.NO_ERROR, label);
          check(expected.every(function(value, i) { return Math.abs(value-pixel[i]) <= 1; }),
            label + ': ' + pixel.join(',') + ' != ' + expected);
        }
        function draw(gl, expected, label, indexed) {
          gl.clearColor(0.25,0.5,0.75,0.75);
          gl.clear(gl.COLOR_BUFFER_BIT);
          if (indexed) gl.drawElements(gl.TRIANGLES,3,gl.UNSIGNED_SHORT,0);
          else gl.drawArrays(gl.TRIANGLES,0,3);
          pixel(gl, expected, label);
        }
        function defaults(gl) {
          check(gl.getParameter(gl.BLEND) === false, 'disabled by default');
          check(gl.getParameter(gl.BLEND_EQUATION) === gl.FUNC_ADD &&
            gl.getParameter(gl.BLEND_EQUATION_RGB) === gl.FUNC_ADD &&
            gl.getParameter(gl.BLEND_EQUATION_ALPHA) === gl.FUNC_ADD, 'default equations');
          check(gl.getParameter(gl.BLEND_SRC_RGB) === gl.ONE &&
            gl.getParameter(gl.BLEND_SRC_ALPHA) === gl.ONE &&
            gl.getParameter(gl.BLEND_DST_RGB) === gl.ZERO &&
            gl.getParameter(gl.BLEND_DST_ALPHA) === gl.ZERO, 'default factors');
          var color = gl.getParameter(gl.BLEND_COLOR);
          check(color instanceof Float32Array && color.join(',') === '0,0,0,0', 'typed default color');
          color[0] = 1;
          check(gl.getParameter(gl.BLEND_COLOR)[0] === 0, 'typed query is a snapshot');
        }
        function exercise(gl, modern) {
          defaults(gl);
          var min = 0x8007;
          var max = 0x8008;
          if (modern) {
            check(gl.MIN === min && gl.MAX === max && gl.getExtension('EXT_blend_minmax') === null,
              'MIN/MAX are core only');
            gl.blendEquation(min);
            error(gl, gl.NO_ERROR, 'core MIN');
          } else {
            check(gl.MIN === undefined, 'WebGL1 has only extension constants');
            gl.blendEquationSeparate(gl.FUNC_SUBTRACT, min);
            error(gl, gl.INVALID_ENUM, 'opt-in MIN only');
            defaults(gl);
            var ext = gl.getExtension('EXT_blend_minmax');
            check(ext.MIN_EXT === min && ext.MAX_EXT === max &&
              ext === gl.getExtension('EXT_blend_minmax'), 'extension constants/identity');
          }

          setup(gl);
          gl.enable(gl.BLEND);
          gl.blendFuncSeparate(gl.ZERO, gl.ZERO, gl.ONE, gl.ONE);
          gl.blendEquationSeparate(min, gl.FUNC_REVERSE_SUBTRACT);
          draw(gl, [64,64,128,128], 'MIN RGB ignores its factors; reverse subtraction uses alpha factors');
          check(gl.getParameter(gl.BLEND_SRC_RGB) === gl.ZERO &&
            gl.getParameter(gl.BLEND_DST_RGB) === gl.ZERO &&
            gl.getParameter(gl.BLEND_SRC_ALPHA) === gl.ONE &&
            gl.getParameter(gl.BLEND_DST_ALPHA) === gl.ONE, 'MIN preserves separate factors');
          gl.blendEquationSeparate(gl.FUNC_ADD, max);
          draw(gl, [0,0,0,191], 'return to arithmetic uses stored zero factors', true);
          gl.blendEquationSeparate(gl.FUNC_SUBTRACT, 0xffffffff);
          error(gl, gl.INVALID_ENUM, 'invalid alpha equation');
          check(gl.getParameter(gl.BLEND_EQUATION_RGB) === gl.FUNC_ADD &&
            gl.getParameter(gl.BLEND_EQUATION_ALPHA) === max, 'invalid equation is atomic');

          gl.blendColor(0.25,0.5,0.75,0.125);
          gl.blendEquation(gl.FUNC_ADD);
          gl.blendFuncSeparate(gl.CONSTANT_COLOR,gl.ZERO,gl.CONSTANT_ALPHA,gl.ONE_MINUS_CONSTANT_COLOR);
          draw(gl, [48,32,96,175], 'RGB constant vector and alpha-only constant factors', true);
          gl.blendFuncSeparate(gl.ONE_MINUS_CONSTANT_COLOR,gl.CONSTANT_ALPHA,gl.ZERO,gl.ZERO);
          error(gl, gl.INVALID_OPERATION, 'incompatible RGB constant factors');
          gl.blendFuncSeparate(gl.ZERO,gl.ONE,gl.ZERO,0xffffffff);
          error(gl, gl.INVALID_ENUM, 'invalid alpha factor');
          check(gl.getParameter(gl.BLEND_SRC_RGB) === gl.CONSTANT_COLOR &&
            gl.getParameter(gl.BLEND_SRC_ALPHA) === gl.CONSTANT_ALPHA &&
            gl.getParameter(gl.BLEND_DST_ALPHA) === gl.ONE_MINUS_CONSTANT_COLOR, 'failed factors are atomic');
          draw(gl, [48,32,96,175], 'rejected mutations did not affect the native state');

          gl.blendFuncSeparate(gl.ONE_MINUS_CONSTANT_ALPHA,gl.ZERO,gl.ONE_MINUS_CONSTANT_COLOR,gl.ZERO);
          draw(gl, [167,56,112,56], 'constant alpha replicated for RGB');
          gl.blendColor(0.25,0.5,0.75,0.5);
          draw(gl, [96,32,64,32], 'blend color changes without a new pipeline', true);
          gl.blendColor(10,-1,2,0.25);
          var clamped = gl.getParameter(gl.BLEND_COLOR).join(',');
          check(clamped === (modern ? '10,-1,2,0.25' : '1,0,1,0.25'), 'profile blend color state');
          gl.blendFunc(gl.CONSTANT_COLOR,gl.ZERO);
          draw(gl, [191,0,128,16], 'fixed-point draw clamps the blend color');

          gl.blendFunc(gl.ZERO, gl.SRC_ALPHA_SATURATE);
          error(gl, modern ? gl.NO_ERROR : gl.INVALID_ENUM, 'profile destination saturation');
          if (modern) draw(gl, [16,32,48,191], 'destination saturate and alpha factor one', true);
          gl.blendFunc(gl.SRC_ALPHA_SATURATE, gl.ZERO);
          draw(gl, [48,16,32,64], 'source saturation and alpha factor one');
          gl.disable(gl.BLEND);
          draw(gl, [191,64,128,64], 'disabled blending replaces regardless of saved state');
          gl.enable(gl.BLEND);
        }

        var canvas = document.createElement('canvas');
        canvas.width = canvas.height = 1;
        canvas.addEventListener('webglcontextlost', function(event) { event.preventDefault(); });
        var modern = canvas.getContext('webgl2');
        var old = __createWebGLContext(1,1,1);
        exercise(old, false);
        exercise(modern, true);

        var image = modern.createTexture();
        modern.bindTexture(modern.TEXTURE_2D, image);
        modern.texImage2D(modern.TEXTURE_2D,0,modern.RGBA8UI,1,1,0,modern.RGBA_INTEGER,modern.UNSIGNED_BYTE,
          new Uint8Array([200,199,198,197]));
        modern.texParameteri(modern.TEXTURE_2D,modern.TEXTURE_MIN_FILTER,modern.NEAREST);
        modern.texParameteri(modern.TEXTURE_2D,modern.TEXTURE_MAG_FILTER,modern.NEAREST);
        var fb = modern.createFramebuffer();
        modern.bindFramebuffer(modern.FRAMEBUFFER,fb);
        modern.framebufferTexture2D(modern.FRAMEBUFFER,modern.COLOR_ATTACHMENT0,modern.TEXTURE_2D,image,0);
        check(modern.checkFramebufferStatus(modern.FRAMEBUFFER) === modern.FRAMEBUFFER_COMPLETE, 'integer FBO');
        setup(modern, 'out highp uvec4 result; void main(){result=uvec4(4u,8u,15u,16u);}');
        modern.blendEquation(modern.MAX);
        modern.drawArrays(modern.TRIANGLES,0,3);
        error(modern, modern.NO_ERROR, 'integer draw skips native blend');
        modern.bindFramebuffer(modern.FRAMEBUFFER,null);
        modern.disable(modern.BLEND);
        setup(modern, 'uniform highp usampler2D image; out vec4 result; ' +
          'void main(){result=vec4(texelFetch(image,ivec2(0),0))/255.0;}');
        modern.drawArrays(modern.TRIANGLES,0,3);
        pixel(modern, [4,8,15,16], 'integer native values replaced rather than blended');
        "#,
    );
    rt.webgl_device_lost().expect("device loss transition");
    rt.webgl_device_restored()
        .expect("device restored transition");
    run_in_top(
        &mut rt,
        r#"
        check(!modern.isContextLost(), 'original context restored');
        defaults(modern);
        setup(modern);
        draw(modern, [191,64,128,64], 'restored context draws with reset defaults');
        "#,
    );
}

#[test]
fn mixed_blend_reaches_native_pixels_bole() {
    blends_both_profiles::<BoaEngine>();
}

#[test]
fn mixed_blend_reaches_native_pixels_vano() {
    blends_both_profiles::<NovaEngine>();
}
