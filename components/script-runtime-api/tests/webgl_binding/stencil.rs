// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn webgl_stencil_writes_masks_and_tests_affect_pixels() {
    stencil_pixels::<BoaEngine>();
    stencil_pixels::<NovaEngine>();
}

fn stencil_pixels<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas'); canvas.width = canvas.height = 4;
        var gl = canvas.getContext('webgl', { stencil: true, depth: false });
        if (!gl.getContextAttributes().stencil || gl.getContextAttributes().depth ||
            gl.getParameter(gl.STENCIL_BITS) !== 8) throw new Error('stencil-only context attributes');
        function shader(stage, source) {
            var shader = gl.createShader(stage);
            gl.shaderSource(shader, source);
            gl.compileShader(shader);
            if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
            return shader;
        }
        var program = gl.createProgram();
        gl.attachShader(program, shader(gl.VERTEX_SHADER,
            'attribute vec2 pos; void main(){ gl_Position=vec4(pos,0.0,1.0); }'));
        gl.attachShader(program, shader(gl.FRAGMENT_SHADER, 'void main(){ gl_FragColor=vec4(0.0,1.0,0.0,1.0); }'));
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
        gl.useProgram(program);
        var vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        var pos = gl.getAttribLocation(program, 'pos');
        gl.enableVertexAttribArray(pos);
        gl.vertexAttribPointer(pos, 2, gl.FLOAT, false, 0, 0);
        gl.clearColor(0,0,0,1);
        gl.clearStencil(0);
        gl.clear(gl.COLOR_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
        gl.enable(gl.STENCIL_TEST);
        if (!gl.isEnabled(gl.STENCIL_TEST)) throw new Error('stencil test query');
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0,0,2,4);
        gl.colorMask(false,false,false,false);
        gl.stencilFunc(gl.ALWAYS, 3, 255);
        gl.stencilOp(gl.KEEP, gl.KEEP, gl.REPLACE);
        gl.drawArrays(gl.TRIANGLES,0,3);
        gl.stencilMask(1);
        gl.clearStencil(2);
        gl.clear(gl.STENCIL_BUFFER_BIT);
        gl.disable(gl.SCISSOR_TEST);
        gl.colorMask(true,true,true,true);
        gl.stencilMask(0);
        gl.stencilFunc(gl.EQUAL, 2, 255);
        gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
        gl.drawArrays(gl.TRIANGLES,0,3);
        function pixel(x) {
            var data = new Uint8Array(4);
            gl.readPixels(x,1,1,1,gl.RGBA,gl.UNSIGNED_BYTE,data);
            return data.join(',');
        }
        if (gl.getError() !== gl.NO_ERROR || pixel(0) !== '0,255,0,255' || pixel(3) !== '0,0,0,255')
            throw new Error('stencil test, write or masked clear did not reach the drawing buffer');
        gl.stencilMaskSeparate(gl.BACK, 256);
        gl.drawArrays(gl.TRIANGLES,0,0);
        if (gl.getError() !== gl.NO_ERROR) throw new Error('compared unused stencil mask bits');
        gl.stencilMaskSeparate(gl.BACK, 1);
        gl.drawArrays(gl.TRIANGLES,0,0);
        if (gl.getError() !== gl.INVALID_OPERATION || gl.getParameter(gl.STENCIL_BACK_WRITEMASK) !== 1)
            throw new Error('accepted mismatched effective front/back stencil masks');
        gl.disable(gl.STENCIL_TEST);
        gl.drawArrays(gl.TRIANGLES,0,3);
        if (gl.getError() !== gl.NO_ERROR || pixel(3) !== '0,255,0,255')
            throw new Error('disabling stencil did not release the pixel');
    "#,
    );
}
