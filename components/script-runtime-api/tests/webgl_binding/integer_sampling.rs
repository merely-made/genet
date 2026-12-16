// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn native_integer_sampling_bole() {
    verify_integer_sampling::<BoaEngine>();
}

#[test]
fn native_integer_sampling_vano() {
    verify_integer_sampling::<NovaEngine>();
}

fn verify_integer_sampling<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas');
        canvas.width = canvas.height = 4;
        var gl = canvas.getContext('webgl2');
        function check(condition, name) { if (!condition) throw new Error(name); }
        function shader(stage, source) {
            var shader = gl.createShader(stage);
            gl.shaderSource(shader, '#version 300 es\n' + source);
            gl.compileShader(shader);
            check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
            return shader;
        }
        var vertex = shader(gl.VERTEX_SHADER,
            'in vec2 position; out vec2 gradientPoint;' +
            'void main(){ gl_Position=vec4(position,0.0,1.0); gradientPoint=0.5*position+0.5; }');
        var vertices = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vertices);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        function program(signed, dimension, operation = 'texture') {
            var prog = gl.createProgram();
            var vector = signed ? 'ivec4' : 'uvec4';
            var prefix = signed ? 'i' : 'u';
            var coordinate = dimension === '2D' ? 'p.xy' : 'p';
            var lookup = operation === 'texelFetch' ? 'texelFetch(tex,ivec2(p.xy),int(level))' :
                operation + '(tex,' + coordinate + (operation === 'textureLod' ? ',level)' : ')');
            var fragment = 'precision highp float; precision highp int; in vec2 gradientPoint;' +
                'uniform highp ' + prefix + 'sampler' + dimension + ' tex;' +
                'uniform ' + vector + ' expected; uniform vec3 point;' +
                'uniform float gradient; uniform float level; out vec4 result;' +
                'void main(){ vec3 p=point+vec3(gradient*gradientPoint,0.0);' +
                vector + ' actual=' + lookup + ';' +
                'bool same=actual.x==expected.x && actual.y==expected.y &&' +
                'actual.z==expected.z && actual.w==expected.w;' +
                'result=same?vec4(0.0,1.0,0.0,1.0):vec4(1.0,0.0,0.0,1.0); }';
            gl.attachShader(prog, vertex);
            gl.attachShader(prog, shader(gl.FRAGMENT_SHADER, fragment));
            gl.linkProgram(prog);
            check(gl.getProgramParameter(prog, gl.LINK_STATUS), gl.getProgramInfoLog(prog));
            var attr = gl.getAttribLocation(prog, 'position');
            gl.vertexAttribPointer(attr,2,gl.FLOAT,false,0,0);
            gl.enableVertexAttribArray(attr);
            var expected = gl.getUniformLocation(prog, 'expected');
            var point = gl.getUniformLocation(prog, 'point');
            var gradient = gl.getUniformLocation(prog, 'gradient');
            var level = gl.getUniformLocation(prog, 'level');
            return function(label, location, value, scale, lod) {
                gl.useProgram(prog);
                if (signed) gl.uniform4iv(expected, new Int32Array(value));
                else gl.uniform4uiv(expected, new Uint32Array(value));
                gl.uniform3f(point, ...location);
                gl.uniform1f(gradient, scale || 0);
                if (level) gl.uniform1f(level, lod);
                gl.drawArrays(gl.TRIANGLES, 0, 3);
                var pixel = new Uint8Array(4);
                gl.readPixels(1,1,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
                var error = gl.getError();
                check(pixel.join(',') === '0,255,0,255' && error === gl.NO_ERROR,
                    label + ': ' + pixel.join(',') + ', GL error ' + error.toString(16));
            };
        }
        function bind(target, minFilter) {
            gl.bindTexture(target, gl.createTexture());
            gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, minFilter);
            gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        }
        function uint(seed) { return [16777217 + seed, 2147483649 + seed, 4294967293 - seed, 7]; }
        function sint(seed) { return [-16777219 - seed, -2147483647 + seed, 2147483647 - seed, 19]; }
        function tiled(value, count) { return new Uint32Array(Array(count).fill(value).flat()); }
        var sampler2d = program(false, '2D');
        var level2d = program(false, '2D', 'textureLod');
        var fetch2d = program(false, '2D', 'texelFetch');
        var target = gl.TEXTURE_2D;
        bind(target, gl.NEAREST);
        gl.texImage2D(target,0,gl.RGBA32UI,2,2,0,gl.RGBA_INTEGER,gl.UNSIGNED_INT,
            new Uint32Array([uint(0), uint(1), uint(2), uint(3)].flat()));
        sampler2d('native high words at texel center', [0.25,0.25,0], uint(0));
        sampler2d('default REPEAT with negative S', [-0.25,0.25,0], uint(1));
        sampler2d('default REPEAT on T', [0.25,1.25,0], uint(0));
        var override = gl.createSampler();
        gl.samplerParameteri(override, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.samplerParameteri(override, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        gl.samplerParameteri(override, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.bindSampler(0, override);
        sampler2d('sampler overrides integer addressing', [-0.25,0.25,0], uint(0));
        check(gl.getTexParameter(target, gl.TEXTURE_WRAP_S) === gl.REPEAT, 'texture state unchanged');
        gl.deleteSampler(override);
        sampler2d('deletion restores the texture wrap', [-0.25,0.25,0], uint(1));
        gl.texParameteri(target, gl.TEXTURE_WRAP_S, gl.MIRRORED_REPEAT);
        sampler2d('MIRRORED_REPEAT past upper S', [1.25,0.25,0], uint(1));
        sampler2d('MIRRORED_REPEAT at negative S', [-0.25,0.25,0], uint(0));
        sampler2d('MIRRORED_REPEAT at an exact reversed texel boundary', [1.5,0.25,0], uint(0));
        gl.texParameteri(target, gl.TEXTURE_WRAP_S, gl.LINEAR);
        check(gl.getError() === gl.INVALID_ENUM &&
            gl.getTexParameter(target, gl.TEXTURE_WRAP_S) === gl.MIRRORED_REPEAT,
            'invalid wrap leaves the old state');
        gl.texParameteri(target, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        sampler2d('CLAMP_TO_EDGE past upper T', [0.25,1.25,0], uint(2));
        gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
        sampler2d('unsupported integer filtering is incomplete', [0.25,0.25,0], [0,0,0,1]);

        bind(target, gl.NEAREST_MIPMAP_NEAREST);
        gl.texStorage2D(target,3,gl.RGBA32UI,4,4);
        for (var mip = 0; mip < 3; mip++) {
            var side = 4 >> mip;
            gl.texSubImage2D(target,mip,0,0,side,side,gl.RGBA_INTEGER,gl.UNSIGNED_INT,tiled(uint(10+mip),side*side));
        }
        sampler2d('implicit nearest mip from screen gradients', [0,0,0], uint(11), 2);
        level2d('explicit nearest mip', [0.25,0.25,0], uint(11), 0, 1.25);
        level2d('half between mips chooses the finer image', [0.25,0.25,0], uint(10), 0, 0.5);
        gl.texParameterf(target, gl.TEXTURE_MAX_LOD, 0.25);
        check(gl.getTexParameter(target, gl.TEXTURE_MAX_LOD) === 0.25, 'float LOD query');
        sampler2d('max LOD clamps gradient selection', [0,0,0], uint(10), 2);
        gl.texParameterf(target, gl.TEXTURE_MAX_LOD, 1000);
        gl.texParameteri(target, gl.TEXTURE_BASE_LEVEL, 1);
        gl.texParameteri(target, gl.TEXTURE_MAX_LEVEL, 1);
        level2d('base and max levels restrict the texture view', [0.25,0.25,0], uint(11), 0, 3);
        var levels = gl.createSampler();
        gl.samplerParameteri(levels, gl.TEXTURE_MIN_FILTER, gl.NEAREST_MIPMAP_NEAREST);
        gl.samplerParameteri(levels, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        gl.bindSampler(0, levels);
        level2d('sampler preserves texture base and max', [0.25,0.25,0], uint(11), 0, 3);
        gl.deleteSampler(levels);
        gl.texParameteri(target, gl.TEXTURE_MAX_LEVEL, 0);
        level2d('immutable max level is clamped up to base', [0.25,0.25,0], uint(11), 0, 3);

        bind(target, gl.NEAREST_MIPMAP_NEAREST);
        for (var mip = 0; mip < 3; mip++) {
            var side = 4 >> mip;
            gl.texImage2D(target,mip,gl.RGBA32UI,side,side,0,gl.RGBA_INTEGER,gl.UNSIGNED_INT,tiled(uint(20+mip),side*side));
        }
        level2d('independently defined mutable mip chain', [0.25,0.25,0], uint(21), 0, 1);
        gl.texSubImage2D(target,1,0,0,2,2,gl.RGBA_INTEGER,gl.UNSIGNED_INT,tiled(uint(33),4));
        level2d('mutable mip update reaches next draw', [0.25,0.25,0], uint(33), 0, 1);
        gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        level2d('NEAREST uses the base even with other mips present', [0.25,0.25,0], uint(20), 0, 1);
        fetch2d('texelFetch still reaches the defined mip with NEAREST', [0,0,0], uint(33), 0, 1);

        var cube = program(true, 'Cube');
        target = gl.TEXTURE_CUBE_MAP;
        bind(target, gl.NEAREST);
        var faceDirections = [[1,0.6,-0.6],[-1,0.6,0.6],[0.6,1,-0.6],[0.6,-1,0.6],[0.6,0.6,1],[-0.6,0.6,-1]];
        for (var face = 0; face < 6; face++) {
            var start = 4 * face;
            gl.texImage2D(gl.TEXTURE_CUBE_MAP_POSITIVE_X+face,0,gl.RGBA32I,2,2,0,gl.RGBA_INTEGER,gl.INT,
                new Int32Array([sint(start), sint(start+1), sint(start+2), sint(start+3)].flat()));
        }
        for (var face = 0; face < 6; face++) {
            cube('cube face and orientation ' + face, faceDirections[face], sint(4*face+1));
        }

        var volume = program(false, '3D');
        target = gl.TEXTURE_3D;
        bind(target, gl.NEAREST);
        gl.texImage3D(target,0,gl.RGBA32UI,1,1,2,0,gl.RGBA_INTEGER,gl.UNSIGNED_INT,new Uint32Array([uint(41),uint(42)].flat()));
        volume('volume R wrap', [0.5,0.5,-0.25], uint(42));
        gl.texParameteri(target, gl.TEXTURE_WRAP_R, gl.CLAMP_TO_EDGE);
        volume('volume R clamp', [0.5,0.5,-0.25], uint(41));
        var array = program(false, '2DArray');
        target = gl.TEXTURE_2D_ARRAY;
        bind(target, gl.NEAREST);
        gl.texImage3D(target,0,gl.RGBA32UI,1,1,2,0,gl.RGBA_INTEGER,gl.UNSIGNED_INT,new Uint32Array([uint(51),uint(52)].flat()));
        array('array layer is rounded', [0.5,0.5,0.6], uint(52));
        array('array layer clamps and does not repeat', [0.5,0.5,-2], uint(51));
        "#,
    );
}
