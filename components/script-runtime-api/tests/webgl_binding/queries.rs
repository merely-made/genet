// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn bole_webgl_queries_measure_draws_and_publish_between_tasks() {
    verify_queries::<BoaEngine>();
}

#[test]
fn vano_webgl_queries_measure_draws_and_publish_between_tasks() {
    verify_queries::<NovaEngine>();
}

fn verify_queries<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = __createWebGLContext(4, 4, 2);
        var old = __createWebGLContext(4, 4, 1);
        var other = __createWebGLContext(4, 4, 2);
        function check(result, note) { if (!result) throw new Error(note); }
        function error(expected, note) { check(gl.getError() === expected, note); }
        for (const name of ['webgl', 'webgl2']) {
          const canvas = document.createElement('canvas');
          canvas.width = 4;
          canvas.height = 3;
          const ctx = canvas.getContext(name);
          const initial = ctx.getParameter(ctx.VIEWPORT);
          check(initial instanceof Int32Array && String(initial) === '0,0,4,3', 'typed initial viewport');
          ctx.viewport(-2, -3, 4, 3);
          canvas.width = 6;
          ctx.viewport(0, 0, -1, 3);
          check(ctx.getError() === ctx.INVALID_VALUE, 'negative viewport width');
          check(ctx.drawingBufferWidth === 6 && String(ctx.getParameter(ctx.VIEWPORT)) === '-2,-3,4,3',
            'signed viewport survives resize and invalid state update');
        }
        function shader(stage, text) {
          var shader = gl.createShader(stage);
          gl.shaderSource(shader, text);
          gl.compileShader(shader);
          check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
          return shader;
        }
        var program = gl.createProgram();
        gl.attachShader(program, shader(gl.VERTEX_SHADER,
          'attribute vec2 position; void main() { gl_Position = vec4(position, 0.0, 1.0); }'));
        gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
          'precision mediump float; void main() { gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }'));
        gl.linkProgram(program);
        check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
        gl.useProgram(program);
        var loc = gl.getAttribLocation(program, 'position');
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(loc);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array([0,1,2]), gl.STATIC_DRAW);

        var visible = gl.createQuery();
        var empty = gl.createQuery();
        var skipped = gl.createQuery();
        var foreign = other.createQuery();
        check(old.createQuery === undefined && old.QUERY_RESULT === undefined, 'WebGL1 query surface');
        check(visible instanceof WebGLQuery && !gl.isQuery(visible), 'unbound query identity');
        gl.beginQuery(gl.ANY_SAMPLES_PASSED, foreign);
        error(gl.INVALID_OPERATION, 'foreign query');
        gl.beginQuery(gl.ANY_SAMPLES_PASSED, visible);
        check(gl.isQuery(visible) && gl.getQuery(gl.ANY_SAMPLES_PASSED, gl.CURRENT_QUERY) === visible,
          'active query identity');
        check(gl.getQuery(gl.ANY_SAMPLES_PASSED_CONSERVATIVE, gl.CURRENT_QUERY) === null,
          'exact active enum');
        gl.beginQuery(gl.ANY_SAMPLES_PASSED_CONSERVATIVE, empty);
        error(gl.INVALID_OPERATION, 'cannot overlap occlusion queries');
        check(gl.getQueryParameter(visible, gl.QUERY_RESULT) === null, 'active result not exposed');
        error(gl.INVALID_OPERATION, 'active result rejection');

        gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_SHORT, 0);
        // The second, real draw resolves zero, but must not overwrite the first
        // draw's nonzero result. Culling actually reaches the GPU rasterizer.
        gl.enable(gl.CULL_FACE);
        gl.cullFace(gl.FRONT);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.endQuery(gl.ANY_SAMPLES_PASSED);
        gl.beginQuery(gl.ANY_SAMPLES_PASSED_CONSERVATIVE, empty);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.endQuery(gl.ANY_SAMPLES_PASSED_CONSERVATIVE);
        gl.disable(gl.CULL_FACE);
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0, 0, 0, 0);
        gl.beginQuery(gl.ANY_SAMPLES_PASSED, skipped);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.endQuery(gl.ANY_SAMPLES_PASSED);
        error(gl.NO_ERROR, 'queries used valid draws');

        function available(query) { return gl.getQueryParameter(query, gl.QUERY_RESULT_AVAILABLE); }
        gl.finish();
        check(available(visible) === false && available(empty) === false, 'same-task completion leak');
        check(gl.getQueryParameter(visible, gl.QUERY_RESULT) === 0, 'same-task result leak');
        var progress = [];
        Promise.resolve().then(() => {
          check(available(visible) === false, 'same-task microtask completion leak');
          progress.push('microtask');
        });
        requestAnimationFrame(() => {
          check(available(visible) === true && available(empty) === true && available(skipped) === true,
            'query completion did not publish');
          check(gl.getQueryParameter(visible, gl.QUERY_RESULT) === 1, 'indexed samples lost during resolve');
          check(gl.getQueryParameter(empty, gl.QUERY_RESULT) === 0, 'culled draw produced fake samples');
          check(gl.getQueryParameter(skipped, gl.QUERY_RESULT) === 0, 'zero-scissor fake samples');
          progress.push('frame');
        });
        "#,
    );
    assert_eq!(rt.run_animation_frame_callbacks(16.0).unwrap(), 1);
    run_in_top(
        &mut rt,
        "check(progress.join(',') === 'microtask,frame', 'query checkpoint');",
    );
}
