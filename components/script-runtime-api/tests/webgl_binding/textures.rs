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
        sample(0.25, '0,0,0,255'); // Default minification needs the missing 1x1 level.
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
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
        gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.NEAREST);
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

#[test]
fn webgl2_volume_and_array_samplers_read_the_uploaded_slices() {
    volume_texture_pixels::<BoaEngine>();
    volume_texture_pixels::<NovaEngine>();
}

fn volume_texture_pixels<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas'); canvas.width = canvas.height = 4;
        var gl = canvas.getContext('webgl2');
        var gl1 = document.createElement('canvas').getContext('webgl');
        if (gl1.texImage3D !== undefined || gl1.TEXTURE_2D_ARRAY !== undefined)
            throw new Error('volume behavior leaked into WebGL 1');
        function shader(stage, source) {
            var shader = gl.createShader(stage);
            gl.shaderSource(shader, '#version 300 es\n' + source);
            gl.compileShader(shader);
            if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
            return shader;
        }
        var vertex = shader(gl.VERTEX_SHADER,
            'in vec2 position; void main(){ gl_Position=vec4(position,0.0,1.0); }');
        var vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        function draw(sampler, layer, expected) {
            var program = gl.createProgram();
            gl.attachShader(program, vertex);
            gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
                'precision mediump float; uniform highp ' + sampler + ' tex; out vec4 color;' +
                'void main(){ color=texture(tex,vec3(0.5,0.5,' + layer + ')); }'));
            gl.linkProgram(program);
            if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
            gl.useProgram(program);
            var position = gl.getAttribLocation(program, 'position');
            gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
            gl.enableVertexAttribArray(position);
            gl.drawArrays(gl.TRIANGLES, 0, 3);
            var bytes = new Uint8Array(4);
            gl.readPixels(1,1,1,1,gl.RGBA,gl.UNSIGNED_BYTE,bytes);
            if (bytes.join(',') !== expected || gl.getError() !== gl.NO_ERROR)
                throw new Error(sampler + ' sampled ' + bytes.join(',') + ' instead of ' + expected);
        }
        var volume = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_3D,volume);
        if (gl.getParameter(gl.TEXTURE_BINDING_3D) !== volume) throw new Error('3D binding lost wrapper identity');
        var typed = new Uint8Array([42, 255,0,0,255, 0,255,0,255]);
        gl.texImage3D(gl.TEXTURE_3D,0,gl.RGBA8,1,1,2,0,gl.RGBA,gl.UNSIGNED_BYTE,typed,1);
        draw('sampler3D','0.75','0,0,0,255');
        gl.generateMipmap(gl.TEXTURE_3D);
        draw('sampler3D','0.75','0,255,0,255');
        var array = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D_ARRAY,array);
        if (gl.getParameter(gl.TEXTURE_BINDING_2D_ARRAY) !== array) throw new Error('array binding lost wrapper identity');
        gl.texStorage3D(gl.TEXTURE_2D_ARRAY,1,gl.RGBA8,1,1,2);
        var rows = new ImageData(new Uint8ClampedArray([255,255,0,255, 0,0,255,255]),1,2);
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,true);
        gl.texSubImage3D(gl.TEXTURE_2D_ARRAY,0,0,0,0,1,1,2,gl.RGBA,gl.UNSIGNED_BYTE,rows);
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,false);
        draw('sampler2DArray','0.0','0,0,255,255');
        draw('sampler2DArray','1.0','255,255,0,255');
        gl.copyTexSubImage3D(gl.TEXTURE_2D_ARRAY,0,0,0,0,0,0,1,1);
        draw('sampler2DArray','0.0','255,255,0,255');
    "#,
    );
}

#[test]
fn webgl2_vertical_texture_rasterizes_in_gl_order_bole() {
    vertical_texture::<BoaEngine>();
}

#[test]
fn webgl2_vertical_texture_rasterizes_in_gl_order_vano() {
    vertical_texture::<NovaEngine>();
}

fn vertical_texture<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas');
        canvas.width = canvas.height = 4;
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
            'in vec2 position; out float t;' +
            'void main(){ gl_Position=vec4(position,0.0,1.0); t=0.5*position.y+0.5; }'));
        gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
            'precision mediump float; in float t; uniform sampler2D tex; uniform float fixedT;' +
            'out vec4 color; void main(){ color=texture(tex,vec2(0.5,fixedT<0.0?t:fixedT)); }'));
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
        gl.useProgram(program);
        var vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        var position = gl.getAttribLocation(program, 'position');
        gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(position);

        var source = document.createElement('canvas');
        source.width = 1;
        source.height = 2;
        var painter = source.getContext('2d');
        painter.fillStyle = '#ff0000';
        painter.fillRect(0,0,1,1);
        painter.fillStyle = '#00ff00';
        painter.fillRect(0,1,1,1);
        gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        var fixedT = gl.getUniformLocation(program, 'fixedT');
        var red = '255,0,0,255', green = '0,255,0,255', blue = '0,0,255,255';
        function checkRows(label, sampleT, bottom, top) {
            gl.clearColor(0,0,1,1);
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.uniform1f(fixedT, sampleT);
            gl.drawArrays(gl.TRIANGLES, 0, 3);
            var pixels = new Uint8Array(16);
            gl.readPixels(1,0,1,4,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
            var first = pixels.slice(0,4).join(',');
            var last = pixels.slice(12,16).join(',');
            if (gl.getError() !== gl.NO_ERROR || first !== bottom || last !== top)
                throw new Error(label + ': bottom ' + first + ', top ' + last +
                    '; expected bottom ' + bottom + ', top ' + top);
        }
        for (var flip of [false, true]) {
            gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, flip);
            gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,source);
            var lowerColor = flip ? green : red;
            var upperColor = flip ? red : green;
            // Constant sampling isolates unpacking from clip-Y interpolation.
            checkRows('bottom texture row, flip=' + flip, 0.25, lowerColor, lowerColor);
            checkRows('top texture row, flip=' + flip, 0.75, upperColor, upperColor);
            checkRows('interpolated texture, flip=' + flip, -1, lowerColor, upperColor);
        }
        gl.enable(gl.CULL_FACE);
        gl.frontFace(gl.CCW);
        checkRows('GL CCW is front-facing', -1, green, red);
        gl.frontFace(gl.CW);
        checkRows('GL CCW is culled when frontFace is CW', -1, blue, blue);
        "#,
    );
}

#[test]
fn webgl_canvas_supplies_current_pixels_to_canvas_2d_bole() {
    canvas_source::<BoaEngine>();
}

#[test]
fn webgl_canvas_supplies_current_pixels_to_canvas_2d_vano() {
    canvas_source::<NovaEngine>();
}

fn canvas_source<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        for (var profile of ['webgl', 'webgl2']) {
            var source = document.createElement('canvas');
            source.width = source.height = 2;
            var gl = source.getContext(profile, {premultipliedAlpha:false});
            gl.clearColor(0,0,1,1);
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.enable(gl.SCISSOR_TEST);
            gl.scissor(0,0,2,1);
            gl.clearColor(0,1,0,1);
            gl.clear(gl.COLOR_BUFFER_BIT);

            var output = document.createElement('canvas');
            output.width = output.height = 2;
            var painter = output.getContext('2d');
            painter.drawImage(source,0,0);
            function check(y, expected) {
                var actual = Array.from(painter.getImageData(0,y,1,1).data).join(',');
                if (expected !== actual) throw new Error(profile + ' row ' + y + ': ' + actual);
            }
            check(0, '0,0,255,255');
            check(1, '0,255,0,255');

            gl.clearColor(1,0,0,0.5);
            gl.clear(gl.COLOR_BUFFER_BIT);
            painter.clearRect(0,0,2,2);
            painter.drawImage(source,0,0);
            check(0, '0,0,255,255');
            check(1, '255,0,0,128');
        }
        "#,
    );
}

#[test]
fn generated_mipmaps_have_actual_pixels_bole() {
    generated_mips::<BoaEngine>();
}

#[test]
fn generated_mipmaps_have_actual_pixels_vano() {
    generated_mips::<NovaEngine>();
}

fn generated_mips<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = document.createElement('canvas').getContext('webgl2');
        var fb = gl.createFramebuffer();
        gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
        function check(texture, target, level, x, expected) {
            gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, target, texture, level);
            if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
                throw new Error('missing mip ' + target + ' at ' + level);
            }
            var value = new Uint8Array(4);
            gl.readPixels(x,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,value);
            var error = gl.getError();
            if (error !== gl.NO_ERROR || value.join(',') !== expected) {
                throw new Error('mip ' + level + ' x=' + x + ': ' + value + ', GL error ' + error);
            }
        }
        var red = [255,0,0,255], green = [0,255,0,255];
        var row = red.concat(red,green,green);
        var pixels = new Uint8Array(row.concat(row));
        for (var immutable of [false,true]) {
            var texture = gl.createTexture();
            gl.bindTexture(gl.TEXTURE_2D, texture);
            if (immutable) {
                gl.texStorage2D(gl.TEXTURE_2D,3,gl.RGBA8,4,2);
                gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,4,2,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
            } else {
                gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,4,2,0,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
            }
            gl.generateMipmap(gl.TEXTURE_2D);
            check(texture,gl.TEXTURE_2D,1,0,'255,0,0,255');
            check(texture,gl.TEXTURE_2D,1,1,'0,255,0,255');
            check(texture,gl.TEXTURE_2D,2,0,'128,128,0,255');
        }
        var cube = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_CUBE_MAP, cube);
        var face = gl.TEXTURE_CUBE_MAP_POSITIVE_X;
        var redPixels = new Uint8Array(red.concat(red,red,red));
        var greenPixels = new Uint8Array(green.concat(green,green,green));
        for (var i = 0; i < 5; i++) {
            gl.texImage2D(face+i,0,gl.RGBA,2,2,0,gl.RGBA,gl.UNSIGNED_BYTE,redPixels);
        }
        gl.generateMipmap(gl.TEXTURE_CUBE_MAP);
        if (gl.getError() !== gl.INVALID_OPERATION) throw new Error('incomplete cube accepted');
        gl.texImage2D(face+5,0,gl.RGBA,2,2,0,gl.RGBA,gl.UNSIGNED_BYTE,greenPixels);
        gl.generateMipmap(gl.TEXTURE_CUBE_MAP);
        check(cube,face,1,0,'255,0,0,255');
        check(cube,face+5,1,0,'0,255,0,255');
        "#,
    );
}
