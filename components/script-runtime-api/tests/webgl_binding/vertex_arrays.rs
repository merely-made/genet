// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn verify_vertex_arrays<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = __createWebGLContext(4, 4, 2);
        var old = __createWebGLContext(4, 4, 1);
        var foreign = __createWebGLContext(4, 4, 2);
        function check(condition, label) { if (!condition) throw new Error(label); }
        for (var ctx of [old, gl]) {
          check(ctx.getParameter(ctx.FRAMEBUFFER_BINDING) === null && ctx.getError() === ctx.NO_ERROR,
            'default framebuffer query left an error');
          check(ctx.getParameter(0) === null && ctx.getError() === ctx.INVALID_ENUM,
            'unknown binding query did not report INVALID_ENUM');
        }
        check(old.createVertexArray === undefined && old.VERTEX_ARRAY_BINDING === undefined,
          'vertex arrays are not core WebGL 1');
        var typeError = false;
        try { gl.createVertexArray.call(old); } catch (e) { typeError = e instanceof TypeError; }
        check(typeError, 'WebGL 1 failed to reject a borrowed WebGL 2 method');
        var a = gl.createVertexArray(), b = gl.createVertexArray();
        check(a instanceof WebGLVertexArrayObject && !gl.isVertexArray(a), 'new array must be branded but not bound');
        gl.bindVertexArray(foreign.createVertexArray());
        check(gl.getError() === gl.INVALID_OPERATION, 'foreign VAO accepted');
        typeError = false;
        try { gl.bindVertexArray(gl.createBuffer()); } catch (e) { typeError = e instanceof TypeError; }
        check(typeError && gl.getParameter(gl.VERTEX_ARRAY_BINDING) === null, 'buffer accepted as a VAO');

        function shader(type, source) {
          var shader = gl.createShader(type);
          gl.shaderSource(shader, source);
          gl.compileShader(shader);
          check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
          return shader;
        }
        var program = gl.createProgram();
        gl.attachShader(program, shader(gl.VERTEX_SHADER,
          'attribute vec2 position; attribute vec4 color; varying vec4 v; ' +
          'void main(){gl_Position=vec4(position,0.0,1.0);v=color;}'));
        gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
          'precision mediump float; varying vec4 v; void main(){gl_FragColor=v;}'));
        gl.bindAttribLocation(program, 3, 'position');
        gl.bindAttribLocation(program, 0, 'color');
        gl.linkProgram(program);
        check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
        check(gl.getAttribLocation(program, 'position') === 3 && gl.getAttribLocation(program, 'color') === 0,
          'linked attribute mapping ignored');
        gl.useProgram(program);

        var positions = gl.createBuffer(), colors = gl.createBuffer();
        var indicesA = gl.createBuffer(), indicesB = gl.createBuffer();
        function bindGeometry(vao, elements, indices) {
          gl.bindVertexArray(vao);
          gl.bindBuffer(gl.ARRAY_BUFFER, positions);
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
          gl.vertexAttribPointer(3, 2, gl.FLOAT, false, 0, 0);
          gl.enableVertexAttribArray(3);
          gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, elements);
          gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);
        }
        bindGeometry(a, indicesA, new Uint8Array([0, 1, 2]));
        gl.bindBuffer(gl.ARRAY_BUFFER, colors);
        gl.bufferData(gl.ARRAY_BUFFER, new Uint8Array([255,0,0,255, 255,0,0,255, 255,0,0,255]), gl.STATIC_DRAW);
        gl.vertexAttribPointer(0, 4, gl.UNSIGNED_BYTE, true, 0, 0);
        gl.enableVertexAttribArray(0);
        bindGeometry(b, indicesB, new Uint16Array([0, 1, 65535, 0, 1, 2]));
        gl.vertexAttrib4fv(0, new Float32Array([0, 1, 0, 1]));

        function pixel(count, type) {
          gl.clearColor(0, 0, 0, 1);
          gl.clear(gl.COLOR_BUFFER_BIT);
          gl.drawElements(gl.TRIANGLES, count, type, 0);
          check(gl.getError() === gl.NO_ERROR, 'indexed draw failed');
          var rgba = new Uint8Array(4);
          gl.readPixels(1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
          return rgba.join(',');
        }
        check(gl.getParameter(gl.VERTEX_ARRAY_BINDING) === b && gl.isVertexArray(b), 'query lost VAO identity');
        check(gl.getParameter(gl.ELEMENT_ARRAY_BUFFER_BINDING) === indicesB, 'VAO did not capture the element buffer');
        check(pixel(6, gl.UNSIGNED_SHORT) === '0,255,0,255', 'constant attribute or primitive restart did not draw green');

        gl.deleteBuffer(colors);
        gl.bindVertexArray(a);
        check(!gl.isBuffer(colors) && gl.getVertexAttrib(0, gl.VERTEX_ATTRIB_ARRAY_BUFFER_BINDING) === colors,
          'unbound VAO failed to hold a deleted buffer');
        check(gl.getParameter(gl.ARRAY_BUFFER_BINDING) === positions &&
          gl.getParameter(gl.ELEMENT_ARRAY_BUFFER_BINDING) === indicesA, 'array buffer binding escaped its scope');
        check(pixel(3, gl.UNSIGNED_BYTE) === '255,0,0,255', 'retired color buffer or widened index draw was wrong');
        var first = gl.getVertexAttrib(0, gl.CURRENT_VERTEX_ATTRIB);
        var second = gl.getVertexAttrib(0, gl.CURRENT_VERTEX_ATTRIB);
        check(first instanceof Float32Array && first !== second && first.join(',') === '0,1,0,1',
          'current attribute was captured by the VAO or query returned wrong shape');

        gl.deleteBuffer(positions);
        check(gl.getVertexAttrib(3, gl.VERTEX_ATTRIB_ARRAY_BUFFER_BINDING) === null,
          'deleted buffer stayed attached to the current VAO');
        gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_BYTE, 0);
        check(gl.getError() === gl.INVALID_OPERATION, 'enabled attribute without a buffer was used');
        gl.bindVertexArray(b);
        check(pixel(6, gl.UNSIGNED_SHORT) === '0,255,0,255', 'deletion released storage still used by another VAO');
        gl.deleteVertexArray(b);
        check(!gl.isVertexArray(b) && gl.getParameter(gl.VERTEX_ARRAY_BINDING) === null, 'deleting bound VAO did not restore default');
        gl.bindVertexArray(b);
        check(gl.getError() === gl.INVALID_OPERATION, 'deleted VAO was rebound');
        "#,
    );
}

#[test]
fn webgl_vertex_arrays_bole() {
    verify_vertex_arrays::<BoaEngine>();
}

#[test]
fn webgl_vertex_arrays_vano() {
    verify_vertex_arrays::<NovaEngine>();
}
