// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn active_info_uses_the_linked_program() {
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = document.createElement('canvas').getContext('webgl');
        function shader(stage, source) {
            var shader = gl.createShader(stage);
            gl.shaderSource(shader, source);
            gl.compileShader(shader);
            if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
            return shader;
        }
        var program = gl.createProgram();
        gl.attachShader(program, shader(gl.VERTEX_SHADER,
            'attribute vec2 position; attribute vec4 unusedAttribute; void main(){gl_Position=vec4(position,0.0,1.0);}'));
        gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
            'precision mediump float; uniform vec4 color; uniform float unusedUniform; void main(){gl_FragColor=color;}'));
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
        if (gl.getProgramParameter(program, gl.ATTACHED_SHADERS) !== 2 ||
            gl.getProgramParameter(program, gl.ACTIVE_ATTRIBUTES) !== 1 ||
            gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS) !== 1) throw new Error('wrong active counts');
        var attrib = gl.getActiveAttrib(program, 0);
        var uniform = gl.getActiveUniform(program, 0);
        if (!(attrib instanceof WebGLActiveInfo) || attrib.name !== 'position' || attrib.type !== gl.FLOAT_VEC2 || attrib.size !== 1)
            throw new Error('wrong active attribute');
        if (!(uniform instanceof WebGLActiveInfo) || uniform.name !== 'color' || uniform.type !== gl.FLOAT_VEC4 || uniform.size !== 1)
            throw new Error('wrong active uniform');
        if (gl.getUniformLocation(program, 'unusedUniform') !== null)
            throw new Error('inactive uniform returned a location');
        if (gl.getActiveUniform(program, 1) !== null || gl.getError() !== gl.INVALID_VALUE)
            throw new Error('out-of-range active index accepted');

        var gl1 = gl;
        gl = document.createElement('canvas').getContext('webgl2');
        if (gl1.getFragDataLocation !== undefined) throw new Error('WebGL 2 query leaked onto WebGL 1');
        var program2 = gl.createProgram();
        gl.attachShader(program2, shader(gl.VERTEX_SHADER,
            '#version 300 es\nvoid main(){gl_Position=vec4(0.0,0.0,0.0,1.0);}'));
        gl.attachShader(program2, shader(gl.FRAGMENT_SHADER,
            '#version 300 es\nprecision mediump float; out vec4 surfaceColor; void main(){surfaceColor=vec4(1.0);}'));
        gl.linkProgram(program2);
        if (!gl.getProgramParameter(program2, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program2));
        if (gl.getFragDataLocation(program2, 'surfaceColor') !== 0 ||
            gl.getFragDataLocation(program2, 'missing') !== -1) throw new Error('wrong fragment output location');
    "#,
    );
}

#[test]
fn linked_uniform_locations_address_distinct_array_elements_and_struct_leaves() {
    array_and_struct_uniform_pixels::<BoaEngine>();
    array_and_struct_uniform_pixels::<NovaEngine>();
}

fn array_and_struct_uniform_pixels<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas'); canvas.width = canvas.height = 4;
        var gl = canvas.getContext('webgl');
        function shader(stage, source) {
            var shader = gl.createShader(stage);
            gl.shaderSource(shader, source);
            gl.compileShader(shader);
            if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
            return shader;
        }
        var program = gl.createProgram();
        gl.attachShader(program, shader(gl.VERTEX_SHADER,
            'attribute vec2 position; void main(){ gl_Position=vec4(position,0.0,1.0); }'));
        gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
            'precision mediump float; uniform vec4 colors[2]; uniform int selected;' +
            'struct Light { float gain; }; struct Settings { Light light; }; uniform Settings settings;' +
            'void main(){ if(selected<0){gl_FragColor=colors[1]*settings.light.gain;}' +
            'else{gl_FragColor=colors[0]*settings.light.gain;} }'));
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
        gl.useProgram(program);
        var loc0 = gl.getUniformLocation(program, 'colors');
        var loc1 = gl.getUniformLocation(program, 'colors[1]');
        var selected = gl.getUniformLocation(program, 'selected');
        var gain = gl.getUniformLocation(program, 'settings.light.gain');
        if (loc0 === null || loc1 === null || selected === null || gain === null ||
            gl.getUniformLocation(program, 'colors[2]') !== null || gl.getUniformLocation(program, 'settings') !== null)
            throw new Error('incorrect array or struct locations');
        gl.uniform1f(gain, 1);
        gl.uniform4f(loc0, 1, 0, 0, 1);
        gl.uniform4f(loc1, 0, 1, 0, 1);
        var buffer = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        var position = gl.getAttribLocation(program, 'position');
        gl.enableVertexAttribArray(position);
        gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
        function pixel(index) {
            gl.uniform1i(selected, index);
            gl.drawArrays(gl.TRIANGLES, 0, 3);
            var dst = new Uint8Array(4);
            gl.readPixels(1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, dst);
            return dst.join(',');
        }
        if (pixel(-1) !== '0,255,0,255' || pixel(0) !== '255,0,0,255' || gl.getError() !== gl.NO_ERROR)
            throw new Error('array elements or signed scalar uniform share the wrong storage');
        gl.uniform4fv(loc0, new Float32Array([0,0,1,1, 1,1,0,1]));
        gl.uniform4fv(loc1, [1,0,1,1, 0,0,0,0]);
        if (pixel(-1) !== '255,0,255,255' || pixel(0) !== '0,0,255,255' || gl.getError() !== gl.NO_ERROR)
            throw new Error('bulk writes did not use the reflected slot bounds and stride');
        gl.uniform4fv(loc1, new Float32Array([1,0,1]));
        if (gl.getError() !== gl.INVALID_VALUE) throw new Error('partial float vector accepted');
        gl.uniform1f(gain, 0.5);
        if (pixel(0) !== '0,0,128,128') throw new Error('struct leaf offset did not reach storage');
        var firstColor = gl.getUniform(program, loc0);
        if (!(firstColor instanceof Float32Array) || firstColor.join(',') !== '0,0,1,1')
            throw new Error('wrong float vector return type or storage');
        gl.uniform1f(gain, -0);
        if (!Object.is(gl.getUniform(program, gain), -0)) throw new Error('negative zero lost');
        gl.uniform1f(gain, Infinity);
        if (gl.getUniform(program, gain) !== Infinity) throw new Error('Infinity lost');
        gl.useProgram(null);
        if (gl.getUniform(program, selected) !== 0) throw new Error('getUniform requires a current program');
        gl.linkProgram(program);
        if (gl.getUniform(program, selected) !== null || gl.getError() !== gl.INVALID_OPERATION)
            throw new Error('getUniform accepted a stale link revision');
    "#,
    );
}

#[test]
fn signed_integer_and_boolean_uniform_slots_reach_the_draw() {
    signed_integer_and_boolean_uniform_pixels::<BoaEngine>();
    signed_integer_and_boolean_uniform_pixels::<NovaEngine>();
}

fn signed_integer_and_boolean_uniform_pixels<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function checkProfile(api) {
            var canvas = document.createElement('canvas'); canvas.width = canvas.height = 4;
            var gl = canvas.getContext(api);
            function shader(stage, source) {
                var shader = gl.createShader(stage);
                gl.shaderSource(shader, source);
                gl.compileShader(shader);
                if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
                return shader;
            }
            var program = gl.createProgram();
            gl.attachShader(program, shader(gl.VERTEX_SHADER,
                'attribute vec2 position; void main(){gl_Position=vec4(position,0.0,1.0);}'));
            gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
                'precision mediump float; precision mediump int; uniform ivec2 bands[2]; uniform bvec2 gate;' +
                'void main(){ vec4 c=vec4(0.0,0.0,0.0,1.0);' +
                'if(bands[0].x == -19 && bands[1].y == -7 && gate.x && !gate.y)c.g=1.0;' +
                'if(bands[1].x == 5 && !gate.x && gate.y)c.b=1.0; gl_FragColor=c; }'));
            gl.linkProgram(program);
            if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
            gl.useProgram(program);
            var first = gl.getUniformLocation(program, 'bands');
            var second = gl.getUniformLocation(program, 'bands[1]');
            var gate = gl.getUniformLocation(program, 'gate');
            if (first === null || second === null || gate === null) throw new Error('missing linked integer or Boolean slot');
            var unset = gl.getUniform(program, gate);
            if (!Array.isArray(unset) || unset[0] !== false || unset[1] !== false)
                throw new Error('wrong default Boolean vector');
            var buffer = gl.createBuffer();
            gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
            gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
            var position = gl.getAttribLocation(program, 'position');
            gl.enableVertexAttribArray(position);
            gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
            function pixel() {
                gl.drawArrays(gl.TRIANGLES, 0, 3);
                var dst = new Uint8Array(4);
                gl.readPixels(1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, dst);
                if (gl.getError() !== gl.NO_ERROR) throw new Error('draw or uniform error');
                return dst.join(',');
            }
            if (api === 'webgl2') {
                gl.uniform2iv(first, new Int32Array([42, -19, 22, -3, -7, 42]), 1, 4);
                gl.uniform2iv(second, [1, 2], -1, 2);
                if (gl.getError() !== gl.INVALID_VALUE) throw new Error('negative source offset accepted');
            } else {
                gl.uniform2iv(first, new Int32Array([-19, 22, -3, -7]), 14, 11);
            }
            gl.uniform2i(gate, -3, 0);
            if (pixel() !== '0,255,0,255') throw new Error('integer array or Boolean int conversion');
            var stored = gl.getUniform(program, second);
            if (!(stored instanceof Int32Array) || stored.join(',') !== '-3,-7' ||
                gl.getUniform(program, gate).join(',') !== 'true,false') throw new Error('getUniform read the wrong slots');
            gl.uniform2iv(second, [99]);
            if (gl.getError() !== gl.INVALID_VALUE) throw new Error('partial integer vector accepted');
            gl.uniform2f(second, 1, 2);
            if (gl.getError() !== gl.INVALID_OPERATION || pixel() !== '0,255,0,255')
                throw new Error('integer slot changed after rejected writes');
            gl.uniform2iv(second, [5, 1, 99, 99]);
            gl.uniform2fv(gate, [-0.0, -0.5]);
            if (pixel() !== '0,0,255,255') throw new Error('Boolean float conversion or incorrect integer offset');
        }
        checkProfile('webgl');
        checkProfile('webgl2');
    "#,
    );
}

#[test]
fn webgl_read_pixels_does_not_write_outside_the_framebuffer() {
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas');
        canvas.width = canvas.height = 2;
        var gl = canvas.getContext('webgl');
        gl.clearColor(0, 1, 0, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        var dst = new Uint8Array(16);
        dst.fill(61);
        gl.readPixels(-1, -1, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, dst);
        if (dst.join(',') !== '61,61,61,61,61,61,61,61,61,61,61,61,0,255,0,255' ||
            gl.getError() !== gl.NO_ERROR) {
            throw new Error('readPixels failed to preserve out-of-bounds destination pixels');
        }
    "#,
    );
}

#[test]
fn webgl2_uniform_source_ranges_and_unsigned_values_reach_the_draw() {
    unsigned_uniform_pixels::<BoaEngine>();
    unsigned_uniform_pixels::<NovaEngine>();
}

fn unsigned_uniform_pixels<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas'); canvas.width = canvas.height = 4;
        var gl = canvas.getContext('webgl2');
        var gl1 = document.createElement('canvas').getContext('webgl');
        if (gl1.uniform1ui !== undefined || gl1.uniform4uiv !== undefined || gl1.UNSIGNED_INT_VEC2 !== undefined ||
            gl1.uniformMatrix3x2fv !== undefined || gl1.FLOAT_MAT3x2 !== undefined)
            throw new Error('WebGL 2 uniforms leaked into WebGL 1');
        function shader(stage, source) {
            var shader = gl.createShader(stage);
            gl.shaderSource(shader, '#version 300 es\n' + source);
            gl.compileShader(shader);
            if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
            return shader;
        }
        var program = gl.createProgram();
        gl.attachShader(program, shader(gl.VERTEX_SHADER,
            'in vec2 position; void main(){ gl_Position=vec4(position,0.0,1.0); }'));
        gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
            'precision mediump float; precision highp int; uniform uvec2 ids[2]; uniform uint pivot;' +
            'uniform bvec2 flags; uniform vec3 tone; uniform mat2 gain; uniform mat3x2 frame[2]; out vec4 pixel;' +
            'void main(){ pixel=vec4(0.0,0.0,0.0,1.0);' +
            'if (ids[0].x == 0x80000001u && ids[1].y == pivot && flags.x && !flags.y &&' +
            'frame[0][0].x == 0.5 && frame[1][2].y == 11.0)' +
            'pixel=vec4(tone * gain[0].x,1.0); }'));
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
        gl.useProgram(program);
        function location(name) {
            var value = gl.getUniformLocation(program, name);
            if (value === null) throw new Error('missing location ' + name);
            return value;
        }
        var ids = location('ids'), second = location('ids[1]'), pivot = location('pivot');
        var flags = location('flags'), tone = location('tone'), gain = location('gain');
        gl.uniform2uiv(ids, new Uint32Array([94, 0x80000001, 7, 5, 0xffffffff, 94]), 1, 4);
        gl.uniform1ui(pivot, 0xffffffff);
        gl.uniform2ui(flags, 0x80000000, 0);
        gl.uniform3fv(tone, [9, 0, 1, 0, 9], 1, 3);
        gl.uniformMatrix2fv(gain, false, new Float32Array([9, 0.5, 1, 2, 3, 9]), 1, 4);
        var frame = location('frame'), frame1 = location('frame[1]');
        gl.uniformMatrix3x2fv(frame, false, [90, 0.5,0, 1,2, 3,4, 0,0, 0,0, 0,0, 99], 1, 12);
        gl.uniformMatrix3x2fv(frame1, true, [6,8,10, 7,9,11]);
        var values = gl.getUniform(program, second);
        if (!(values instanceof Uint32Array) || values.join(',') !== '5,4294967295' ||
            gl.getUniform(program, pivot) !== 4294967295) throw new Error('unsigned values became signed');
        if (gl.getUniform(program, gain).join(',') !== '0.5,1,2,3') throw new Error('matrix source range');
        if (gl.getUniform(program, frame).join(',') !== '0.5,0,1,2,3,4' ||
            gl.getUniform(program, frame1).join(',') !== '6,7,8,9,10,11')
            throw new Error('rectangular transpose or reflected array stride');
        if (gl.getError() !== gl.NO_ERROR) throw new Error('valid source range rejected');
        gl.uniform2uiv(second, [1, 2, 3], 1, 3);
        if (gl.getError() !== gl.INVALID_VALUE) throw new Error('source overrun accepted');
        gl.uniform3fv(tone, [9, 1, 0, 0], 0, 4);
        if (gl.getError() !== gl.INVALID_VALUE) throw new Error('partial float vector accepted');
        var vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        var position = gl.getAttribLocation(program, 'position');
        gl.enableVertexAttribArray(position);
        gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        var dst = new Uint8Array(4);
        gl.readPixels(1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, dst);
        if (dst.join(',') !== '0,128,0,255' || gl.getError() !== gl.NO_ERROR)
            throw new Error('unsigned and float values did not reach the draw');
    "#,
    );
}

#[test]
fn webgl_profile_formats_and_pack_alignment_reach_the_backend() {
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas'); canvas.width = canvas.height = 2;
        var gl = canvas.getContext('webgl2');
        if (gl.getParameter(gl.VERSION) !== 'WebGL 2.0') throw new Error('profile query');
        gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, 1, 1, 0, gl.RED, gl.UNSIGNED_BYTE, new Uint8Array([127]));
        if (gl.getError() !== gl.NO_ERROR) throw new Error('WebGL 2 sized color upload');
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, 1, 1, 0, gl.RED, gl.UNSIGNED_BYTE, new Uint16Array([127]));
        if (gl.getError() !== gl.INVALID_OPERATION) throw new Error('wrong view for texture type');
        gl.pixelStorei(gl.PACK_ALIGNMENT, 8);
        if (gl.getParameter(gl.PACK_ALIGNMENT) !== 8) throw new Error('pack alignment query');
        gl.clearColor(0, 1, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT);
        var dst = new Uint8ClampedArray(20); dst.fill(61);
        gl.readPixels(0, -1, 1, 3, gl.RGBA, gl.UNSIGNED_BYTE, dst);
        if (dst.join(',') !== '61,61,61,61,61,61,61,61,0,255,0,255,61,61,61,61,0,255,0,255' ||
            gl.getError() !== gl.NO_ERROR) throw new Error('pack stride or clipping');
        var gl1 = document.createElement('canvas').getContext('webgl');
        if (gl1.R8 !== undefined) throw new Error('WebGL 2 enum exposed on WebGL 1');
        gl1.bindTexture(gl1.TEXTURE_2D, gl1.createTexture());
        gl1.texImage2D(gl1.TEXTURE_2D, 0, gl.R8, 1, 1, 0, gl.RED, gl1.UNSIGNED_BYTE, new Uint8Array([127]));
        if (gl1.getError() !== gl1.INVALID_ENUM) throw new Error('WebGL 1 accepted WebGL 2 format');
    "#,
    );
}
// =====================================================================
// Conformance-shaped receipt: the clear portion of the Khronos WebGL
// conformance test `conformance/rendering/gl-clear.html`, written the
// way that test writes it (getContext, clearColor + clear + colorMask,
// read back and compare). We don't load the upstream HTML — it pulls in
// `webgl-test-utils.js` + `js-test-pre.js` (thousands of lines). This
// covers the clear-color + colorMask cases now that the backend honors
// masked clears; the remaining upstream case (drawing a sampled
// textured quad) is the next gap — JS-side texImage2D.
//
// Source: tests/wpt/webgl/tests/conformance/rendering/gl-clear.html
// =====================================================================

#[test]
fn conformance_gl_clear_color_cases() {
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));

    // gl-clear.html uses a 1x1 canvas. `checkCanvas` mirrors wtu's:
    // read the single pixel and stringify it for an exact compare.
    let setup = r#"
        var c = document.createElement('canvas');
        c.setAttribute('width', '1');
        c.setAttribute('height', '1');
        var gl = c.getContext('webgl');

        function checkCanvas() {
            var p = (p => (gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, p), p))(new Uint8Array(4));
            return p[0] + ',' + p[1] + ',' + p[2] + ',' + p[3];
        }

        var results = {};

        // gl-clear: disable depth + blend before the color work (as the
        // upstream test does). isEnabled must round-trip.
        gl.disable(gl.DEPTH_TEST);
        gl.disable(gl.BLEND);
        results.depthOff = gl.isEnabled(gl.DEPTH_TEST);   // false
        results.blendOff = gl.isEnabled(gl.BLEND);        // false
        results.ditherOn = gl.isEnabled(gl.DITHER);       // true (default)

        // clearColor(1,1,1,1) -> white.
        gl.clearColor(1, 1, 1, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        results.white = checkCanvas();

        // clearColor(0,0,0,0) -> transparent black.
        gl.clearColor(0, 0, 0, 0);
        gl.clear(gl.COLOR_BUFFER_BIT);
        results.black = checkCanvas();

        // A mid-channel clear: green only.
        gl.clearColor(0, 1, 0, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        results.green = checkCanvas();

        // gl-clear's colorMask case: from transparent black, mask to
        // alpha-only and clear to white -> [0,0,0,255] (RGB stays 0).
        gl.clearColor(0, 0, 0, 0);
        gl.clear(gl.COLOR_BUFFER_BIT);
        gl.colorMask(false, false, false, true);
        gl.clearColor(1, 1, 1, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        results.alphaOnly = checkCanvas();

        // Restore full mask, clear blue -> every channel written.
        gl.colorMask(true, true, true, true);
        gl.clearColor(0, 0, 1, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        results.restored = checkCanvas();

        results.err = gl.getError();   // no errors across the run
    "#;
    rt.eval(setup).expect("setup");

    assert_eq!(read(&mut rt, "String(results.depthOff)"), "false");
    assert_eq!(read(&mut rt, "String(results.blendOff)"), "false");
    assert_eq!(read(&mut rt, "String(results.ditherOn)"), "true");
    assert_eq!(read(&mut rt, "results.white"), "255,255,255,255");
    assert_eq!(read(&mut rt, "results.black"), "0,0,0,0");
    assert_eq!(read(&mut rt, "results.green"), "0,255,0,255");
    assert_eq!(read(&mut rt, "results.alphaOnly"), "0,0,0,255");
    assert_eq!(read(&mut rt, "results.restored"), "0,0,255,255");
    assert_eq!(read(&mut rt, "String(results.err)"), "0");
}

#[test]
fn conformance_textured_quad_samples_uploaded_pixel() {
    // The remaining gl-clear shape: upload a texture and draw a sampled
    // quad (gl-clear uses wtu.setupTexturedQuad + texImage2D). A 1x1
    // texture sampled NEAREST over a covering quad paints the whole
    // canvas its single texel color. Exercises createTexture /
    // bindTexture / texImage2D / activeTexture / uniform1i end to end.
    //
    // Cf. tests/wpt/webgl/tests/conformance/rendering/gl-clear.html and
    // the broader conformance/textures/* family this unblocks.
    let mut rt = Runtime::<BoaEngine>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));

    let setup = r#"
        var c = document.createElement('canvas');
        c.setAttribute('width', '16');
        c.setAttribute('height', '16');
        var gl = c.getContext('webgl');

        var vs = gl.createShader(gl.VERTEX_SHADER);
        gl.shaderSource(vs,
          "attribute vec2 a_pos; attribute vec2 a_uv; varying vec2 v_uv;" +
          "void main(){ v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }");
        gl.compileShader(vs);
        var fs = gl.createShader(gl.FRAGMENT_SHADER);
        gl.shaderSource(fs,
          "precision mediump float; varying vec2 v_uv; uniform sampler2D u_tex;" +
          "void main(){ gl_FragColor = texture2D(u_tex, v_uv); }");
        gl.compileShader(fs);
        var prog = gl.createProgram();
        gl.attachShader(prog, vs);
        gl.attachShader(prog, fs);
        gl.linkProgram(prog);
        gl.useProgram(prog);
        var linkOk = gl.getProgramParameter(prog, gl.LINK_STATUS);

        // 1x1 RGBA texture with a distinctive color.
        var tex = gl.createTexture();
        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, tex);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0,
                      gl.RGBA, gl.UNSIGNED_BYTE,
                      new Uint8Array([128, 64, 200, 255]));
        gl.uniform1i(gl.getUniformLocation(prog, 'u_tex'), 0);

        // Covering triangle: positions + uvs in two buffers.
        var posLoc = gl.getAttribLocation(prog, 'a_pos');
        var uvLoc = gl.getAttribLocation(prog, 'a_uv');
        var posBuf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, posBuf);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        gl.enableVertexAttribArray(posLoc);
        gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, 0, 0);
        var uvBuf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, uvBuf);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0,0, 2,0, 0,2]), gl.STATIC_DRAW);
        gl.enableVertexAttribArray(uvLoc);
        gl.vertexAttribPointer(uvLoc, 2, gl.FLOAT, false, 0, 0);

        gl.drawArrays(gl.TRIANGLES, 0, 3);
        var px = (p => (gl.readPixels(8, 8, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, p), p))(new Uint8Array(4));
        var bag = {
            linkOk: linkOk,
            isTexture: (tex instanceof WebGLTexture),
            r: px[0], g: px[1], b: px[2], a: px[3],
            err: gl.getError(),
        };
    "#;
    rt.eval(setup).expect("setup");

    assert_eq!(read(&mut rt, "String(bag.linkOk)"), "true");
    assert_eq!(read(&mut rt, "String(bag.isTexture)"), "true");
    // The 1x1 texel sampled across the quad — exact round-trip through
    // linear Rgba8Unorm.
    assert_eq!(read(&mut rt, "String(bag.r)"), "128");
    assert_eq!(read(&mut rt, "String(bag.g)"), "64");
    assert_eq!(read(&mut rt, "String(bag.b)"), "200");
    assert_eq!(read(&mut rt, "String(bag.a)"), "255");
    assert_eq!(read(&mut rt, "String(bag.err)"), "0");
}
