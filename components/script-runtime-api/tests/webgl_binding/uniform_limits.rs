// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn check_default_uniform_limits<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut runtime,
        r#"
        // The runtime unit test uses a 16 KiB downlevel device.
        const expectedVectorLimit = 128;
        function check(ok, message) { if (!ok) throw new Error(message); }
        for (const profile of [1, 2]) {
            const webgl2 = profile === 2;
            const canvas = document.createElement('canvas');
            canvas.width = canvas.height = 4;
            const gl = canvas.getContext(webgl2 ? 'webgl2' : 'webgl');
            const vertexLimit = gl.getParameter(gl.MAX_VERTEX_UNIFORM_VECTORS);
            const fragmentLimit = gl.getParameter(gl.MAX_FRAGMENT_UNIFORM_VECTORS);
            check(vertexLimit === expectedVectorLimit && fragmentLimit === expectedVectorLimit,
                  'default uniform capacity: ' + vertexLimit + ',' + fragmentLimit);
            if (webgl2) {
                check(gl.getParameter(gl.MAX_VERTEX_UNIFORM_COMPONENTS) === 4 * vertexLimit &&
                      gl.getParameter(gl.MAX_FRAGMENT_UNIFORM_COMPONENTS) === 4 * fragmentLimit,
                      'WebGL 2 component queries match vector queries');
            } else {
                check(gl.MAX_VERTEX_UNIFORM_COMPONENTS === undefined &&
                      gl.getParameter(0x8B4A) === null && gl.getError() === gl.INVALID_ENUM,
                      'component query stays WebGL 2 only');
            }
            const version = webgl2 ? '#version 300 es\n' : '';
            const vertexInput = webgl2 ? 'in' : 'attribute';
            const varyingOut = webgl2 ? 'out' : 'varying';
            const varyingIn = webgl2 ? 'in' : 'varying';
            const result = webgl2 ? 'result' : 'gl_FragColor';
            const fragmentPrefix = version + 'precision highp float; ' +
                (webgl2 ? 'out vec4 result; ' : '');
            const vertexPrefix = version + vertexInput + ' vec2 position; ' +
                varyingOut + ' float red; ';
            // ESSL 1 packs four scalar arrays side by side in its virtual
            // grid. ESSL 3 can use one contiguous array of the same number
            // of components. Both cost the same in the physical UBO.
            function arrays(prefix, limit) {
                const declarations = [], reads = [];
                const length = webgl2 ? limit * 4 : limit;
                for (let i = 0; i < (webgl2 ? 1 : 4); ++i) {
                    const name = prefix + i;
                    declarations.push('uniform float ' + name + '[' + length + '];');
                    reads.push(name + '[' + (length - 1) + ']');
                }
                return {declarations: declarations.join(' '), sum: reads.join('+'), names: reads};
            }
            function compile(stage, source, success = true) {
                const shader = gl.createShader(stage);
                gl.shaderSource(shader, source);
                gl.compileShader(shader);
                check(gl.getShaderParameter(shader, gl.COMPILE_STATUS) === success,
                      'expected compile ' + success + ': ' + gl.getShaderInfoLog(shader));
                return shader;
            }
            function link(vs, fs) {
                const program = gl.createProgram();
                gl.attachShader(program, vs);
                gl.attachShader(program, fs);
                gl.linkProgram(program);
                check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
                return program;
            }
            function vertex(arr) {
                return compile(gl.VERTEX_SHADER, vertexPrefix + arr.declarations +
                    'void main() { gl_Position = vec4(position, 0., 1.); red = ' + arr.sum + '; }');
            }
            function fragment(arr) {
                return compile(gl.FRAGMENT_SHADER, fragmentPrefix + varyingIn + ' float red; ' +
                    arr.declarations + 'void main() { ' + result +
                    ' = vec4(red, ' + arr.sum + ', (gl_MaxVertexUniformVectors == ' + vertexLimit +
                    ' && gl_MaxFragmentUniformVectors == ' + fragmentLimit + ') ? 1. : 0., 1.); }');
            }
            const buffer = gl.createBuffer();
            gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
            gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
            function draw(program, expected) {
                const location = gl.getAttribLocation(program, 'position');
                gl.enableVertexAttribArray(location);
                gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);
                gl.drawArrays(gl.TRIANGLES, 0, 3);
                const pixel = new Uint8Array(4);
                gl.readPixels(2, 2, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
                check(gl.getError() === gl.NO_ERROR && pixel.join(',') === expected,
                      'program pixel: ' + pixel.join(',') + ', expected ' + expected);
            }
            const v = arrays('vertexValue', vertexLimit);
            const f = arrays('fragmentValue', fragmentLimit);
            const vertexShader = vertex(v);
            const program = link(vertexShader, fragment(f));
            gl.useProgram(program);
            check(gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS) === v.names.length + f.names.length,
                  'independent declarations keep separate locations');
            const vertexLocation = gl.getUniformLocation(program, v.names[0]);
            gl.uniform1f(vertexLocation, 1);
            gl.uniform1f(gl.getUniformLocation(program, f.names[0]), 1);
            draw(program, '255,255,255,255');
            gl.uniform1f(vertexLocation, 0);
            draw(program, '0,255,255,255');

            const common = arrays('bothStages', Math.min(vertexLimit, fragmentLimit));
            const sharedProgram = link(vertex(common), fragment(common));
            gl.useProgram(sharedProgram);
            check(gl.getProgramParameter(sharedProgram, gl.ACTIVE_UNIFORMS) === common.names.length,
                  'same-name uniforms across stages keep one location');
            gl.uniform1f(gl.getUniformLocation(sharedProgram, common.names[0]), 1);
            draw(sharedProgram, '255,255,255,255');

            const overIndex = fragmentLimit * (webgl2 ? 4 : 1);
            const over = ' uniform float overLimit[' + (overIndex + 1) + ']; ';
            const tooLarge = compile(gl.FRAGMENT_SHADER, fragmentPrefix + over +
                'void main() { ' + result + ' = vec4(overLimit[' + overIndex + ']); }', false);
            const badProgram = gl.createProgram();
            gl.attachShader(badProgram, vertexShader);
            gl.attachShader(badProgram, tooLarge);
            gl.linkProgram(badProgram);
            check(!gl.getProgramParameter(badProgram, gl.LINK_STATUS),
                  'over-capacity shaders cannot link or allocate the default block');
        }
        "#,
    );
}

#[test]
fn default_uniform_limits_bole() {
    check_default_uniform_limits::<BoaEngine>();
}

#[test]
fn default_uniform_limits_vano() {
    check_default_uniform_limits::<NovaEngine>();
}
