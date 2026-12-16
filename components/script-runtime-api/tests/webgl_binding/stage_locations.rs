// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn authored_location_overrides_api_and_fetches_that_slot<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        const canvas = document.createElement('canvas');
        canvas.width = canvas.height = 8;
        const gl = canvas.getContext('webgl2');
        function check(condition, message) {
            if (!condition) throw new Error(message);
        }
        function compile(type, source) {
            const shader = gl.createShader(type);
            gl.shaderSource(shader, source);
            gl.compileShader(shader);
            check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
            return shader;
        }
        function attached(vertex, fragment) {
            const program = gl.createProgram();
            gl.attachShader(program, vertex);
            gl.attachShader(program, fragment);
            return program;
        }
        const vs = compile(gl.VERTEX_SHADER, `#version 300 es
            layout(location=7) in vec2 position;
            in vec2 offset;
            void main() { gl_Position = vec4(position + offset, 0., 1.); }`);
        const fs = compile(gl.FRAGMENT_SHADER, `#version 300 es
            layout(location=0) out mediump vec4 color;
            void main() { color = vec4(0., 1., 0., 1.); }`);
        const program = attached(vs, fs);
        gl.bindAttribLocation(program, 1, 'position');
        gl.bindAttribLocation(program, 10, 'offset');
        gl.linkProgram(program);
        check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
        check(gl.getAttribLocation(program, 'position') === 7, 'explicit vertex slot');
        check(gl.getAttribLocation(program, 'offset') === 10, 'API vertex slot');
        check(gl.getFragDataLocation(program, 'color') === 0, 'explicit fragment slot');

        gl.useProgram(program);
        gl.viewport(0, 0, 8, 8);
        const vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
        gl.vertexAttribPointer(7, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(7);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        const pixel = new Uint8Array(4);
        gl.readPixels(4, 4, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
        check(String(pixel) === '0,255,0,255', 'physical vertex slot: ' + pixel);

        const sparse = compile(gl.FRAGMENT_SHADER, `#version 300 es
            layout(location=2) out mediump vec4 first;
            layout(location=0) out mediump vec4 second;
            void main() { first = vec4(1.); second = vec4(0.); }`);
        const sparseProgram = attached(vs, sparse);
        gl.linkProgram(sparseProgram);
        check(gl.getProgramParameter(sparseProgram, gl.LINK_STATUS), gl.getProgramInfoLog(sparseProgram));
        check(gl.getFragDataLocation(sparseProgram, 'first') === 2, 'sparse fragment location');
        check(gl.getFragDataLocation(sparseProgram, 'second') === 0, 'explicit fragment order');

        const conflicting = attached(vs, fs);
        gl.bindAttribLocation(conflicting, 7, 'offset');
        gl.linkProgram(conflicting);
        check(!gl.getProgramParameter(conflicting, gl.LINK_STATUS), 'duplicate active slot links');
        check(gl.getError() === gl.NO_ERROR, 'unexpected WebGL error');
        "#,
    );
}

#[test]
fn stage_locations_on_boa() {
    authored_location_overrides_api_and_fetches_that_slot::<BoaEngine>();
}

#[test]
fn stage_locations_on_nova() {
    authored_location_overrides_api_and_fetches_that_slot::<NovaEngine>();
}
