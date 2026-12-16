// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn verify_feedback<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = __createWebGLContext(4, 4, 2);
        var old = __createWebGLContext(4, 4, 1);
        function check(condition, message) { if (!condition) throw new Error(message); }
        function error(expected, operation) {
          operation();
          var got = gl.getError();
          check(got === expected, 'GL error ' + got + ' expected ' + expected + ' in ' + operation);
        }
        function shader(stage, code) {
          var object = gl.createShader(stage);
          gl.shaderSource(object, '#version 300 es\n' + code);
          gl.compileShader(object);
          check(gl.getShaderParameter(object, gl.COMPILE_STATUS), gl.getShaderInfoLog(object));
          return object;
        }
        function program(mode, outputs) {
          var p = gl.createProgram();
          var vertex = shader(gl.VERTEX_SHADER,
            'in vec2 vec; uniform float gain; out vec2 first; flat out uvec2 second;' +
            'flat out int third; out float fourth;' +
            'void main(){ first=vec*gain; second=uvec2(gl_VertexID,gl_InstanceID); ' +
            'third=-gl_VertexID; fourth=1.75; gl_Position=vec4(vec,0.25,1.0); }');
          var fragment = shader(gl.FRAGMENT_SHADER,
            'precision mediump float; out vec4 color; void main(){ color=vec4(1.0); }');
          gl.attachShader(p, vertex);
          gl.attachShader(p, fragment);
          gl.transformFeedbackVaryings(p, outputs, mode);
          gl.linkProgram(p);
          return p;
        }
        function makeOut(size) {
          var id = gl.createBuffer();
          gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER, id);
          gl.bufferData(gl.TRANSFORM_FEEDBACK_BUFFER, size, gl.STATIC_READ);
          return id;
        }
        function read(id, Constructor, size, expected) {
          gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER, id);
          var words = new Constructor(size);
          gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER, 0, words);
          check(words.join(',') === expected, 'capture was ' + words + ', expected ' + expected);
        }
        check(old.bindTransformFeedback === undefined, 'WebGL 1 inherited WebGL 2 methods');
        check(gl.OUT_OF_MEMORY === 0x0505, 'missing OUT_OF_MEMORY');
        var object = gl.createTransformFeedback();
        check(object instanceof WebGLTransformFeedback && !gl.isTransformFeedback(object), 'initial feedback brand');
        gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK, object);
        check(gl.isTransformFeedback(object) && gl.getParameter(gl.TRANSFORM_FEEDBACK_BINDING) === object, 'bound feedback brand');
        var outNames = ['first', 'second', 'third', 'fourth'];
        var p = program(gl.SEPARATE_ATTRIBS, outNames);
        check(gl.getProgramParameter(p, gl.LINK_STATUS), gl.getProgramInfoLog(p));
        check(gl.getProgramParameter(p, gl.TRANSFORM_FEEDBACK_VARYINGS) === 4, 'varying count');
        check(gl.getProgramParameter(p, gl.TRANSFORM_FEEDBACK_BUFFER_MODE) === gl.SEPARATE_ATTRIBS, 'layout mode');
        check(gl.getTransformFeedbackVarying(p, 1).name === 'second', 'varying order');
        gl.useProgram(p);
        check(gl.getParameter(gl.CURRENT_PROGRAM) === p, 'current program wrapper identity');
        var source = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, source);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([3,4, 5,6, 7,8, 9,10]), gl.STATIC_DRAW);
        // Exceed the device limit without exhausting host or device memory.
        error(gl.OUT_OF_MEMORY, () => gl.bufferData(gl.ARRAY_BUFFER, 2 ** 40, gl.STATIC_DRAW));
        check(gl.getBufferParameter(gl.ARRAY_BUFFER, gl.BUFFER_SIZE) === 32, 'failed allocation replaced source');
        var loc = gl.getAttribLocation(p, 'vec');
        gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(loc);
        gl.uniform1f(gl.getUniformLocation(p, 'gain'), 2);
        var a = makeOut(64), b = makeOut(64), c = makeOut(32), d = makeOut(32);
        gl.bindBufferRange(gl.TRANSFORM_FEEDBACK_BUFFER, 0, a, 4, 48);
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 1, b);
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 2, c);
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 3, d);
        check(gl.getIndexedParameter(gl.TRANSFORM_FEEDBACK_BUFFER_BINDING, 0) === a, 'indexed buffer');
        check(gl.getIndexedParameter(gl.TRANSFORM_FEEDBACK_BUFFER_START, 0) === 4, 'indexed start');
        check(gl.getIndexedParameter(gl.TRANSFORM_FEEDBACK_BUFFER_SIZE, 0) === 48, 'indexed size');
        gl.enable(gl.RASTERIZER_DISCARD);
        check(gl.isEnabled(gl.RASTERIZER_DISCARD), 'discard state');
        var countQuery = gl.createQuery();
        gl.beginQuery(gl.TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN, countQuery);
        error(gl.NO_ERROR, () => gl.beginTransformFeedback(gl.POINTS));
        check(gl.getParameter(gl.TRANSFORM_FEEDBACK_ACTIVE), 'active state');
        error(gl.INVALID_OPERATION, () => gl.drawArrays(gl.LINES, 0, 2));
        error(gl.INVALID_OPERATION, () => gl.drawElements(gl.POINTS, 1, gl.UNSIGNED_SHORT, 0));
        error(gl.INVALID_OPERATION, () => gl.deleteTransformFeedback(object));
        gl.drawArrays(gl.POINTS, 1, 2);
        gl.pauseTransformFeedback();
        check(gl.getParameter(gl.TRANSFORM_FEEDBACK_PAUSED), 'paused state');
        gl.drawArrays(gl.POINTS, 0, 1);
        gl.resumeTransformFeedback();
        gl.drawArraysInstanced(gl.POINTS, 2, 1, 2);
        error(gl.NO_ERROR, () => gl.endTransformFeedback());
        gl.endQuery(gl.TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN);
        read(a, Float32Array, 9, '0,10,12,14,16,14,16,14,16');
        read(b, Uint32Array, 8, '1,0,2,0,2,0,2,1');
        read(c, Int32Array, 4, '-1,-2,-2,-2');
        read(d, Float32Array, 4, '1.75,1.75,1.75,1.75');
        gl.bindBuffer(gl.COPY_READ_BUFFER, a);
        gl.beginTransformFeedback(gl.POINTS);
        error(gl.INVALID_OPERATION, () => gl.drawArrays(gl.POINTS, 0, 1));
        gl.endTransformFeedback();
        gl.bindBuffer(gl.COPY_READ_BUFFER, null);
        read(a, Float32Array, 9, '0,10,12,14,16,14,16,14,16');
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, a);
        gl.vertexAttribDivisor(loc, 2);
        gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
        check(gl.getVertexAttrib(loc, gl.VERTEX_ATTRIB_ARRAY_DIVISOR) === 2, 'pointer reset the divisor');
        gl.beginTransformFeedback(gl.POINTS);
        gl.drawArraysInstanced(gl.POINTS, 0, 1, 4);
        gl.endTransformFeedback();
        gl.vertexAttribDivisor(loc, 0);
        // Consume GPU output as the next draw's input without a client transfer.
        var chained = makeOut(32);
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, chained);
        gl.bindBuffer(gl.ARRAY_BUFFER, a);
        gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 8, 0);
        gl.uniform1f(gl.getUniformLocation(p, 'gain'), 3);
        gl.beginTransformFeedback(gl.POINTS);
        gl.drawArrays(gl.POINTS, 1, 2);
        gl.endTransformFeedback();
        read(chained, Float32Array, 4, '18,24,30,36');
        read(a, Float32Array, 8, '6,8,6,8,10,12,10,12');
        gl.bindBuffer(gl.ARRAY_BUFFER, source);
        gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
        gl.uniform1f(gl.getUniformLocation(p, 'gain'), 2);
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, a);
        gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK, null);
        gl.deleteBuffer(a);
        check(!gl.isBuffer(a), 'deleted output buffer still has a valid name');
        gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK, object);
        check(gl.getIndexedParameter(gl.TRANSFORM_FEEDBACK_BUFFER_BINDING, 0) === a,
          'a noncurrent feedback object lost its retained buffer');
        var interleaved = program(gl.INTERLEAVED_ATTRIBS, ['gl_Position', 'second']);
        check(gl.getProgramParameter(interleaved, gl.LINK_STATUS), gl.getProgramInfoLog(interleaved));
        gl.deleteTransformFeedback(object);
        var merged = makeOut(48);
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, merged);
        gl.useProgram(interleaved);
        gl.vertexAttribPointer(gl.getAttribLocation(interleaved, 'vec'), 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(gl.getAttribLocation(interleaved, 'vec'));
        gl.beginTransformFeedback(gl.LINES);
        gl.drawArrays(gl.LINES, 0, 3); // only the two vertices of the complete primitive
        gl.endTransformFeedback();
        read(merged, Uint32Array, 12,
          '1077936128,1082130432,1048576000,1065353216,0,0,1084227584,1086324736,1048576000,1065353216,1,0');
        var sampled = gl.createProgram();
        gl.attachShader(sampled, shader(gl.VERTEX_SHADER,
          'uniform highp usampler2D tex; flat out uint word; ' +
          'void main(){ word=texture(tex,vec2(1.25,-0.5)).r; gl_Position=vec4(0.0,0.0,0.0,1.0); }'));
        gl.attachShader(sampled, shader(gl.FRAGMENT_SHADER,
          'precision mediump float; out vec4 color; void main(){ color=vec4(1.0); }'));
        gl.transformFeedbackVaryings(sampled, ['word'], gl.INTERLEAVED_ATTRIBS);
        gl.linkProgram(sampled);
        check(gl.getProgramParameter(sampled, gl.LINK_STATUS), gl.getProgramInfoLog(sampled));
        gl.useProgram(sampled);
        gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R32UI, 1, 1);
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1, 1, gl.RED_INTEGER, gl.UNSIGNED_INT,
          new Uint32Array([0xfedcba98]));
        gl.beginTransformFeedback(gl.POINTS);
        gl.drawArrays(gl.POINTS, 0, 1);
        gl.endTransformFeedback();
        read(merged, Uint32Array, 1, String(0xfedcba98));
        gl.bindBuffer(gl.PIXEL_PACK_BUFFER, merged);
        error(gl.INVALID_OPERATION, () => gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, 0));
        error(gl.INVALID_OPERATION, () => gl.bufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER, 0, new Uint8Array([0])));
        gl.bindBuffer(gl.COPY_READ_BUFFER, merged);
        gl.bindBuffer(gl.COPY_WRITE_BUFFER, gl.createBuffer());
        gl.bufferData(gl.COPY_WRITE_BUFFER, 8, gl.STATIC_READ);
        error(gl.INVALID_OPERATION, () => gl.copyBufferSubData(gl.COPY_READ_BUFFER, gl.COPY_WRITE_BUFFER, 0, 0, 4));
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, null);
        gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
        error(gl.NO_ERROR, () => gl.copyBufferSubData(gl.COPY_READ_BUFFER, gl.COPY_WRITE_BUFFER, 0, 0, 4));
        var copied = new Uint32Array(2);
        gl.getBufferSubData(gl.COPY_WRITE_BUFFER, 0, copied);
        check(copied[0] === 0xfedcba98 && copied[1] === 0, 'copied real GPU capture after alias rejection');
        check(gl.getError() === gl.NO_ERROR, 'capture left an error');
        var pixels = new Uint8Array(4);
        gl.readPixels(1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
        check(pixels.join(',') === '0,0,0,0', 'rasterizer discard wrote pixels');
        check(!gl.getQueryParameter(countQuery, gl.QUERY_RESULT_AVAILABLE), 'count visible in same task');
        var queryChecked = false;
        requestAnimationFrame(() => {
          check(gl.getQueryParameter(countQuery, gl.QUERY_RESULT_AVAILABLE), 'capture count not available');
          check(gl.getQueryParameter(countQuery, gl.QUERY_RESULT) === 4, 'wrong captured primitive count');
          queryChecked = true;
        });
        "#,
    );
    assert_eq!(rt.run_animation_frame_callbacks(16.0).unwrap(), 1);
    run_in_top(
        &mut rt,
        "check(queryChecked, 'capture query callback did not run');",
    );
}

#[test]
fn webgl_transform_feedback_scatter_bole() {
    verify_feedback::<BoaEngine>();
}

#[test]
fn webgl_transform_feedback_scatter_vano() {
    verify_feedback::<NovaEngine>();
}
