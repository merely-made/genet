// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn webgl2_texture_images_and_copies_use_drawable_storage() {
    texture_pixels::<BoaEngine>();
    texture_pixels::<NovaEngine>();
}

fn texture_pixels<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas'); canvas.width = canvas.height = 4;
        var gl = canvas.getContext('webgl2');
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
            'precision mediump float; uniform sampler2D tex; uniform float sampleX;' +
            'void main(){ gl_FragColor=texture2D(tex,vec2(sampleX,0.5)); }'));
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
        gl.useProgram(program);
        var position = gl.getAttribLocation(program, 'position');
        var sampleX = gl.getUniformLocation(program, 'sampleX');
        var vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(position);
        function sample(x, expected) {
            gl.uniform1f(sampleX, x);
            gl.drawArrays(gl.TRIANGLES, 0, 3);
            var pixel = new Uint8Array(4);
            gl.readPixels(1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
            if (pixel.join(',') !== expected || gl.getError() !== gl.NO_ERROR)
                throw new Error('texture sample ' + x + ': ' + pixel.join(',') + ' expected ' + expected);
        }
        gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
        var bytes = new Uint8Array([42, 255,0,0,255, 0,255,0,255]);
        gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,2,1,0,gl.RGBA,gl.UNSIGNED_BYTE,bytes,1);
        sample(0.25, '255,0,0,255');
        sample(0.75, '0,255,0,255');
        gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,2,1,0,gl.RGBA,gl.UNSIGNED_BYTE,bytes,42);
        if (gl.getError() === gl.NO_ERROR) throw new Error('out-of-range source offset accepted');
        sample(0.25, '255,0,0,255');
        var data = new ImageData(new Uint8ClampedArray([0,0,255,255]), 1, 1);
        gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,gl.RGBA,gl.UNSIGNED_BYTE,data);
        sample(0.25, '0,0,255,255');
        sample(0.75, '0,255,0,255');
        gl.copyTexSubImage2D(gl.TEXTURE_2D,0,0,0,0,0,1,1);
        sample(0.25, '0,255,0,255');
        gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
        gl.texStorage2D(gl.TEXTURE_2D,1,gl.RGBA8,1,1);
        if (gl.getTexParameter(gl.TEXTURE_2D,gl.TEXTURE_IMMUTABLE_FORMAT) !== true ||
            gl.getTexParameter(gl.TEXTURE_2D,gl.TEXTURE_IMMUTABLE_LEVELS) !== 1)
            throw new Error('immutable texture queries do not expose storage state');
        var source = document.createElement('canvas'); source.width = 2; source.height = 1;
        var painter = source.getContext('2d');
        painter.fillStyle = '#0000ff'; painter.fillRect(0,0,1,1);
        painter.fillStyle = '#ffff00'; painter.fillRect(1,0,1,1);
        gl.pixelStorei(gl.UNPACK_SKIP_PIXELS,1);
        gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,source);
        gl.pixelStorei(gl.UNPACK_SKIP_PIXELS,0);
        sample(0.5, '255,255,0,255');
        var webglCanvas = document.createElement('canvas');
        webglCanvas.width = webglCanvas.height = 1;
        var sourceGl = webglCanvas.getContext('webgl', { alpha: false });
        sourceGl.clearColor(1,0,1,0);
        sourceGl.clear(sourceGl.COLOR_BUFFER_BIT);
        gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,gl.RGBA,gl.UNSIGNED_BYTE,webglCanvas);
        sample(0.5, '255,0,255,255');
        var threw = false;
        try { gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,gl.RGBA,gl.UNSIGNED_BYTE,{}); }
        catch (error) { threw = error instanceof TypeError; }
        if (!threw) throw new Error('unbranded texture source accepted');
        sample(0.5, '255,0,255,255');
    "#,
    );
}

#[test]
fn webgl2_integer_texel_fetch_binds_the_reflected_component_type() {
    integer_texel_fetch::<BoaEngine>();
    integer_texel_fetch::<NovaEngine>();
}

fn integer_texel_fetch<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas'); canvas.width = canvas.height = 4;
        var gl = canvas.getContext('webgl2');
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
            'precision mediump float; uniform highp usampler2D tex; out vec4 color;' +
            'void main(){ color=vec4(vec3(texelFetch(tex,ivec2(0),0).rgb)/255.0,1.0); }'));
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
        var uniform = gl.getActiveUniform(program, 0);
        if (uniform === null || uniform.type !== gl.UNSIGNED_INT_SAMPLER_2D)
            throw new Error('unsigned sampler reflection');
        gl.useProgram(program);
        var vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        var position = gl.getAttribLocation(program, 'position');
        gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(position);
        gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());
        gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8UI,1,1,0,gl.RGBA_INTEGER,gl.UNSIGNED_BYTE,
            new Uint8Array([17,91,231,7]));
        gl.drawArrays(gl.TRIANGLES,0,3);
        var result = new Uint8Array(4);
        gl.readPixels(1,1,1,1,gl.RGBA,gl.UNSIGNED_BYTE,result);
        if (result.join(',') !== '17,91,231,255' || gl.getError() !== gl.NO_ERROR)
            throw new Error('integer texture was not read through the linked sampler');
        gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());
        gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,1,1,0,gl.RGBA,gl.UNSIGNED_BYTE,
            new Uint8Array([255,0,0,255]));
        gl.drawArrays(gl.TRIANGLES,0,3);
        if (gl.getError() !== gl.INVALID_OPERATION) throw new Error('mismatched sampler and texture accepted');
        gl.readPixels(1,1,1,1,gl.RGBA,gl.UNSIGNED_BYTE,result);
        if (result.join(',') !== '17,91,231,255') throw new Error('rejected draw changed the framebuffer');
    "#,
    );
}
