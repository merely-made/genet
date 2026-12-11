// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn indexed_uniform_buffers_feed_raster_and_capture<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        const gl = __createWebGLContext(4, 4, 2);
        const gl1 = __createWebGLContext(1, 1, 1);
        function check(ok, message) { if (!ok) throw new Error(message); }
        function error(expected, label) {
            const actual = gl.getError();
            check(actual === expected, label + ': expected ' + expected + ', got ' + actual);
        }
        function compile(stage, source) {
            const s = gl.createShader(stage);
            gl.shaderSource(s, source);
            gl.compileShader(s);
            check(gl.getShaderParameter(s, gl.COMPILE_STATUS), gl.getShaderInfoLog(s));
            return s;
        }
        const vs = compile(gl.VERTEX_SHADER, `#version 300 es
            in vec2 position;
            layout(std140, row_major) uniform Scene {
                mat2x3 transform;
                vec4 tint[2];
            } scene;
            out vec4 captured;
            void main() {
                gl_Position = vec4(position, 0., 1.);
                captured = scene.tint[1] * scene.transform[1][2];
            }`);
        const fs = compile(gl.FRAGMENT_SHADER, `#version 300 es
            precision highp float;
            layout(std140) uniform Palette { vec4 shade; };
            in vec4 captured;
            out vec4 result;
            void main() { result = captured * shade; }`);
        const program = gl.createProgram();
        gl.attachShader(program, vs);
        gl.attachShader(program, fs);
        gl.transformFeedbackVaryings(program, ['captured'], gl.INTERLEAVED_ATTRIBS);
        gl.linkProgram(program);
        check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
        gl.detachShader(program, vs);
        gl.detachShader(program, fs);
        check(gl.getProgramParameter(program, gl.ACTIVE_UNIFORM_BLOCKS) === 2, 'active blocks after detach');
        check(gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS) === 3, 'named uniforms count');
        check(gl1.UNIFORM_BUFFER === undefined && gl1.getUniformIndices === undefined, 'WebGL 1 profile');
        const scene = gl.getUniformBlockIndex(program, 'Scene');
        const palette = gl.getUniformBlockIndex(program, 'Palette');
        check(scene !== gl.INVALID_INDEX && palette !== gl.INVALID_INDEX, 'block indices');
        check(gl.getUniformBlockIndex(program, 'absent') === gl.INVALID_INDEX, 'invalid block index');
        check(gl.getActiveUniformBlockName(program, scene) === 'Scene', 'block name');
        function blockValue(block, key) { return gl.getActiveUniformBlockParameter(program, block, key); }
        check(blockValue(scene, gl.UNIFORM_BLOCK_DATA_SIZE) === 80, 'std140 byte size');
        check(blockValue(scene, gl.UNIFORM_BLOCK_REFERENCED_BY_VERTEX_SHADER), 'vertex block');
        check(!blockValue(scene, gl.UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER), 'not a fragment block');
        check(blockValue(palette, gl.UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER), 'fragment block');
        check(blockValue(scene, gl.UNIFORM_BLOCK_BINDING) === 0, 'initial binding');
        const indices = gl.getUniformIndices(program, ['Scene.transform', 'Scene.tint', 'shade']);
        check(Array.isArray(indices) && indices.every(x => x !== gl.INVALID_INDEX), 'uniform indices');
        check(gl.getUniformIndices(program, ['scene.tint', 'absent']).every(x => x === gl.INVALID_INDEX), 'not instance names');
        const active = gl.getActiveUniform(program, indices[1]);
        check(active.name === 'Scene.tint[0]' && active.type === gl.FLOAT_VEC4 && active.size === 2, 'active array');
        const sceneIndices = blockValue(scene, gl.UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES);
        check(sceneIndices instanceof Uint32Array && String(sceneIndices) === String(indices.slice(0, 2)), 'typed block index list');
        function fields(key) { return gl.getActiveUniforms(program, indices, key); }
        check(String(fields(gl.UNIFORM_OFFSET)) === '0,48,0', 'uniform byte offsets');
        check(String(fields(gl.UNIFORM_ARRAY_STRIDE)) === '0,16,0', 'array strides');
        check(String(fields(gl.UNIFORM_MATRIX_STRIDE)) === '16,0,0', 'matrix strides');
        check(String(fields(gl.UNIFORM_IS_ROW_MAJOR)) === 'true,false,false', 'matrix order');
        check(gl.getUniformLocation(program, 'Scene.tint[0]') === null, 'blocks are not setters');
        check(gl.getActiveUniforms(program, [gl.INVALID_INDEX], gl.UNIFORM_OFFSET) === null, 'inactive uniform index');
        error(gl.INVALID_VALUE, 'invalid active uniform index');
        gl.uniformBlockBinding(program, scene, gl.getParameter(gl.MAX_UNIFORM_BUFFER_BINDINGS));
        error(gl.INVALID_VALUE, 'invalid indexed binding point');
        check(blockValue(scene, gl.UNIFORM_BLOCK_BINDING) === 0, 'failed remap is atomic');
        gl.uniformBlockBinding(program, scene, 2);
        gl.uniformBlockBinding(program, palette, 1);
        gl.useProgram(program);
        gl.viewport(0, 0, 4, 4);
        const vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
        const location = gl.getAttribLocation(program, 'position');
        gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(location);
        function draw() { gl.drawArrays(gl.TRIANGLES, 0, 3); }
        draw();
        error(gl.INVALID_OPERATION, 'missing backing');

        const offset = gl.getParameter(gl.UNIFORM_BUFFER_OFFSET_ALIGNMENT);
        const buffer = gl.createBuffer();
        gl.bindBufferRange(gl.UNIFORM_BUFFER, 2, buffer, offset, 96);
        error(gl.NO_ERROR, 'range binding before backing allocation');
        draw();
        error(gl.INVALID_OPERATION, 'unbacked indexed range cannot feed a draw');
        const words = new Float32Array((offset + 80) / 4);
        words[offset / 4 + 9] = 2;
        words.set([.5, 0, .5, .5], offset / 4 + 16);
        gl.bufferData(gl.UNIFORM_BUFFER, words, gl.STATIC_DRAW);
        gl.bindBufferRange(gl.UNIFORM_BUFFER, 2, buffer, offset + 1, 80);
        error(gl.INVALID_VALUE, 'misaligned binding');
        check(gl.getIndexedParameter(gl.UNIFORM_BUFFER_BINDING, 2) === buffer &&
              gl.getIndexedParameter(gl.UNIFORM_BUFFER_START, 2) === offset &&
              gl.getIndexedParameter(gl.UNIFORM_BUFFER_SIZE, 2) === 96, 'range survives allocation and rejection');
        const other = __createWebGLContext(1, 1, 2);
        gl.bindBufferBase(gl.UNIFORM_BUFFER, 2, other.createBuffer());
        error(gl.INVALID_OPERATION, 'foreign backing');
        const shade = gl.createBuffer();
        gl.bindBufferBase(gl.UNIFORM_BUFFER, 1, shade);
        gl.bufferData(gl.UNIFORM_BUFFER, new Float32Array([1, 1, 0, 1]), gl.STATIC_DRAW);
        check(gl.getParameter(gl.UNIFORM_BUFFER_BINDING) === shade, 'indexed bind sets generic');

        function pixel() {
            const rgba = new Uint8Array(4);
            gl.readPixels(2, 2, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
            return String(rgba);
        }
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array([0, 1, 2]), gl.STATIC_DRAW);
        const conversions = [];
        function arg(name, value) { return { valueOf() { conversions.push(name); return value; } }; }
        check(gl1.drawRangeElements === undefined, 'range draw is WebGL 2');
        gl.drawRangeElements(arg('mode', gl.TRIANGLES), arg('start', 0), arg('end', 0),
                             arg('count', 3), arg('type', gl.UNSIGNED_SHORT), arg('offset', 0));
        check(String(conversions) === 'mode,start,end,count,type,offset', 'range draw WebIDL conversion order');
        check(pixel() === '255,0,0,255', 'indexed range draw reads both blocks despite hints');
        gl.bindBuffer(gl.UNIFORM_BUFFER, buffer);
        const tint = new Float32Array([0, .5, .5, .5]);
        gl.bufferSubData(gl.UNIFORM_BUFFER, offset + 64, tint.buffer);
        try {
            gl.bufferSubData(gl.UNIFORM_BUFFER, offset + 64, tint.buffer, 0);
            throw new Error('raw buffer accepted by the sub-range overload');
        } catch (err) {
            check(err instanceof TypeError, 'sub-range overload still requires a view');
        }
        gl.bindBuffer(gl.UNIFORM_BUFFER, null);
        draw();
        check(pixel() === '0,255,0,255', 'draw reads updated backing through same range');
        error(gl.NO_ERROR, 'raster read');

        const feedback = gl.createTransformFeedback();
        gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK, feedback);
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, buffer);
        draw();
        error(gl.INVALID_OPERATION, 'inactive transform feedback aliases indexed uniform range');
        const output = gl.createBuffer();
        gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, output);
        gl.bufferData(gl.TRANSFORM_FEEDBACK_BUFFER, 48, gl.STREAM_READ);
        gl.enable(gl.RASTERIZER_DISCARD);
        gl.beginTransformFeedback(gl.TRIANGLES);
        draw();
        error(gl.NO_ERROR, 'compute reads vertex block but not fragment-only block');
        gl.endTransformFeedback();
        const captured = new Float32Array(12);
        gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER, 0, captured);
        check(String(captured) === '0,1,1,1,0,1,1,1,0,1,1,1', 'physical captured floats ' + captured);
        gl.disable(gl.RASTERIZER_DISCARD);
        gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK, null);

        gl.bindBuffer(gl.UNIFORM_BUFFER, buffer);
        gl.bufferData(gl.UNIFORM_BUFFER, offset + 76, gl.STATIC_DRAW);
        draw();
        error(gl.INVALID_OPERATION, 'reallocation invalidates insufficient backing');
        gl.deleteBuffer(buffer);
        check(gl.getParameter(gl.UNIFORM_BUFFER_BINDING) === null &&
              gl.getIndexedParameter(gl.UNIFORM_BUFFER_BINDING, 2) === null, 'delete detaches both bindings');
        error(gl.NO_ERROR, 'cleanup');
        "#,
    );
}

fn default_uniforms_coexist_with_advertised_block_limit<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        const gl = __createWebGLContext(4, 4, 2);
        function check(ok, message) { if (!ok) throw new Error(message); }
        function shader(stage, source) {
            const s = gl.createShader(stage);
            gl.shaderSource(s, '#version 300 es\n' + source);
            gl.compileShader(s);
            check(gl.getShaderParameter(s, gl.COMPILE_STATUS), gl.getShaderInfoLog(s));
            return s;
        }
        const vertex = shader(gl.VERTEX_SHADER, 'in vec2 p; void main() { gl_Position = vec4(p, 0., 1.); }');
        function link(blocks, querySize) {
            const decls = [];
            const exprs = [];
            for (let i = 0; i < blocks; ++i) {
                decls.push('layout(std140) uniform B' + i + ' { vec4 c' + i + '; };');
                exprs.push('c' + i);
            }
            const fragment = shader(gl.FRAGMENT_SHADER, 'precision highp float; uniform float gain;' +
                (querySize ? 'uniform sampler2D tex;' : '') +
                decls.join('\n') + 'out vec4 result; void main() { result = gain * (' +
                exprs.join(' + ') + ');' +
                (querySize ? 'result.x += float(textureSize(tex, 0).x);' : '') + '}');
            const program = gl.createProgram();
            gl.attachShader(program, vertex);
            gl.attachShader(program, fragment);
            gl.linkProgram(program);
            return program;
        }
        const limit = gl.getParameter(gl.MAX_FRAGMENT_UNIFORM_BLOCKS);
        check(limit === 11, 'selected 12-slot test device reserves one default slot: ' + limit);
        check(gl.getParameter(gl.MAX_COMBINED_UNIFORM_BLOCKS) === 2 * limit, 'combined block cap');
        const program = link(limit);
        check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
        const over = link(limit + 1);
        check(!gl.getProgramParameter(over, gl.LINK_STATUS), 'over advertised limit links');
        check(gl.getProgramInfoLog(over).includes('uniform blocks exceed device limits'), 'link fails at device limit');
        const withTable = link(limit - 1, true);
        check(gl.getProgramParameter(withTable, gl.LINK_STATUS), gl.getProgramInfoLog(withTable));
        const excess = link(limit, true);
        check(!gl.getProgramParameter(excess, gl.LINK_STATUS) &&
              gl.getProgramInfoLog(excess).includes('uniform blocks exceed device limits'),
              'private mip table must fit alongside default and named blocks');
        check(gl.getError() === gl.NO_ERROR, 'link failure is not an API error');

        gl.useProgram(program);
        gl.uniform1f(gl.getUniformLocation(program, 'gain'), 1 / limit);
        const lastSlot = gl.getParameter(gl.MAX_UNIFORM_BUFFER_BINDINGS) - 1;
        const buffer = gl.createBuffer();
        gl.bindBufferBase(gl.UNIFORM_BUFFER, lastSlot, buffer);
        gl.bufferData(gl.UNIFORM_BUFFER, new Float32Array([0, 1, 0, 1]), gl.STATIC_DRAW);
        for (let i = 0; i < limit; ++i) {
            gl.uniformBlockBinding(program, gl.getUniformBlockIndex(program, 'B' + i), lastSlot);
        }
        const pos = gl.getAttribLocation(program, 'p');
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
        gl.vertexAttribPointer(pos, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(pos);
        gl.viewport(0, 0, 4, 4);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        const pixel = new Uint8Array(4);
        gl.readPixels(2, 2, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
        check(String(pixel) === '0,255,0,255', 'all advertised blocks and default uniform contribute: ' + pixel);
        check(gl.getError() === gl.NO_ERROR, 'draw at advertised resource limit');
        "#,
    );
}

#[test]
fn uniform_blocks_on_boa() {
    indexed_uniform_buffers_feed_raster_and_capture::<BoaEngine>();
    default_uniforms_coexist_with_advertised_block_limit::<BoaEngine>();
}

#[test]
fn uniform_blocks_on_nova() {
    indexed_uniform_buffers_feed_raster_and_capture::<NovaEngine>();
    default_uniforms_coexist_with_advertised_block_limit::<NovaEngine>();
}
