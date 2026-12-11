// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn verify_texture_mip_sizes<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        const canvas = document.createElement('canvas');
        canvas.width = canvas.height = 4;
        const gl = canvas.getContext('webgl2');
        function check(value, label) { if (!value) throw new Error(label); }
        function error(expected, label) {
          const actual = gl.getError();
          check(actual === expected, label + ': GL error ' + actual);
        }
        function makeProgram(sampler, coordType, coords, budgetVectors = 0) {
          const p = gl.createProgram();
          function stage(type, code) {
            const shader = gl.createShader(type);
            gl.shaderSource(shader, '#version 300 es\n' + code);
            gl.compileShader(shader);
            check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
            gl.attachShader(p, shader);
          }
          stage(gl.VERTEX_SHADER, 'layout(location=0) in vec2 pos; void main(){gl_Position=vec4(pos,0,1);}');
          stage(gl.FRAGMENT_SHADER, 'precision highp float; uniform highp ' + sampler +
            ' tex; uniform int lod; uniform ' + coordType + ' dims; uniform vec4 expected; out vec4 outColor;' +
            (budgetVectors ? 'uniform vec4 budget['+budgetVectors+'];' : '') +
            'void main(){bool sizeOk=all(equal(textureSize(tex,lod),dims));' +
            ' bool pixelOk=all(equal(texelFetch(tex,' + coords + ',lod),expected));' +
            ' outColor=sizeOk&&pixelOk ? vec4(0,1,0,1) : vec4(0,0,0,1);' +
            (budgetVectors ? 'outColor += budget['+(budgetVectors-1)+'-lod];' : '') + '}');
          gl.linkProgram(p);
          check(gl.getProgramParameter(p, gl.LINK_STATUS), gl.getProgramInfoLog(p));
          gl.useProgram(p);
          return p;
        }
        function pixel(expected, label) {
          const pixels = new Uint8Array(4);
          gl.readPixels(1,1,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
          error(gl.NO_ERROR, label);
          check(pixels.join(',') === expected, label + ': ' + pixels);
        }
        function draw(p, lod, dims, expected, label) {
          gl.uniform1i(gl.getUniformLocation(p,'lod'),lod);
          const size = gl.getUniformLocation(p,'dims');
          if (dims.length === 2) gl.uniform2iv(size,dims);
          else gl.uniform3iv(size,dims);
          gl.uniform4fv(gl.getUniformLocation(p,'expected'),expected);
          gl.clearColor(0,0,1,1);
          gl.clear(gl.COLOR_BUFFER_BIT);
          gl.drawArrays(gl.TRIANGLES,0,3);
          pixel('0,255,0,255', label);
        }
        function nearest(target) {
          gl.texParameteri(target,gl.TEXTURE_MIN_FILTER,gl.NEAREST);
          gl.texParameteri(target,gl.TEXTURE_MAG_FILTER,gl.NEAREST);
        }
        function redTexels(count) {
          const bytes = new Uint8Array(count*4);
          for (let i=0; i<bytes.length; i+=4) {
            bytes[i]=255;
            bytes[i+3]=255;
          }
          return bytes;
        }
        gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
        gl.enableVertexAttribArray(0);
        gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);

        const black = new Float32Array(4);
        const red = new Float32Array([1,0,0,1]);
        const volume = gl.TEXTURE_3D;
        gl.bindTexture(volume,gl.createTexture());
        nearest(volume);
        gl.texStorage3D(volume,4,gl.RGBA8,32,16,8);
        const upload = gl.createBuffer();
        gl.bindBuffer(gl.PIXEL_UNPACK_BUFFER,upload);
        gl.bufferData(gl.PIXEL_UNPACK_BUFFER,redTexels(8*4*2),gl.STATIC_DRAW);
        gl.texSubImage3D(volume,2,0,0,0,8,4,2,gl.RGBA,gl.UNSIGNED_BYTE,0);
        gl.bindBuffer(gl.PIXEL_UNPACK_BUFFER,null);
        error(gl.NO_ERROR,'allocate and really upload the immutable volume');

        const p3d=makeProgram('sampler3D','ivec3','ivec3(0)');
        draw(p3d,2,[8,4,2],black,'size with nearest and raw fetch restricted to base');
        gl.texParameteri(volume,gl.TEXTURE_MIN_FILTER,gl.NEAREST_MIPMAP_NEAREST);
        draw(p3d,2,[8,4,2],red,'fetched uploaded mip with a mipmap min filter');
        gl.texParameteri(volume,gl.TEXTURE_BASE_LEVEL,1);
        gl.texParameteri(volume,gl.TEXTURE_MAX_LEVEL,2);
        draw(p3d,1,[8,4,2],red,'lod is relative to the new base and honors the max');
        draw(p3d,2,[0,0,0],black,'dimensions and raw fetch outside the effective range');

        gl.bindTexture(volume,gl.createTexture());
        nearest(volume);
        gl.texImage3D(volume,0,gl.RGBA8,12,8,4,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
        gl.texImage3D(volume,1,gl.RGBA8,7,3,2,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
        draw(p3d,1,[7,3,2],black,'independently defined mutable extent');

        const array=gl.TEXTURE_2D_ARRAY;
        gl.bindTexture(array,gl.createTexture());
        nearest(array);
        gl.texStorage3D(array,4,gl.RGBA8,16,8,6);
        const layers=makeProgram('sampler2DArray','ivec3','ivec3(0)');
        draw(layers,2,[4,2,6],black,'array layer count does not shrink across mips');

        const tex=gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D,tex);
        nearest(gl.TEXTURE_2D);
        gl.texStorage2D(gl.TEXTURE_2D,4,gl.RGBA8,8,8);
        gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,8,8,gl.RGBA,gl.UNSIGNED_BYTE,redTexels(8*8));
        gl.bindFramebuffer(gl.FRAMEBUFFER,gl.createFramebuffer());
        gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,tex,1);
        check(gl.checkFramebufferStatus(gl.FRAMEBUFFER)===gl.FRAMEBUFFER_COMPLETE,'level 1 target is live');
        const vectors=gl.getParameter(gl.MAX_FRAGMENT_UNIFORM_VECTORS);
        const p2d=makeProgram('sampler2D','ivec2','ivec2(0)',vectors-3);
        draw(p2d,0,[8,8],red,'sampling base while rendering to another mip');
        draw(p2d,1,[4,4],black,'querying the attached mip does not read its texels');
        gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,tex,0);
        gl.drawArrays(gl.TRIANGLES,0,3);
        error(gl.INVALID_OPERATION,'real base-level feedback still rejected');
        pixel('255,0,0,255','rejected draw left the attached image unchanged');

        // A mutable attachment above the base needs a complete chain even
        // when the sampler itself uses only the base.
        const partial=gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D,partial);
        nearest(gl.TEXTURE_2D);
        gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_BASE_LEVEL,2);
        gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAX_LEVEL,4);
        function define(level, size) {
          gl.texImage2D(gl.TEXTURE_2D,level,gl.RGBA8,size,size,0,gl.RGBA,gl.UNSIGNED_BYTE,
                        level===2 ? redTexels(size*size) : null);
        }
        function status(level, expected, label) {
          gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,partial,level);
          check(gl.checkFramebufferStatus(gl.FRAMEBUFFER)===expected,label);
          error(gl.NO_ERROR,label);
        }
        define(2,4);
        define(3,2);
        status(3,gl.FRAMEBUFFER_INCOMPLETE_ATTACHMENT,'missing tail');
        gl.drawArrays(gl.TRIANGLES,0,3);
        error(gl.INVALID_FRAMEBUFFER_OPERATION,'incomplete attachment takes precedence');
        define(4,2);
        status(3,gl.FRAMEBUFFER_INCOMPLETE_ATTACHMENT,'wrong tail dimensions');
        define(4,1);
        status(3,gl.FRAMEBUFFER_COMPLETE,'complete nonzero-base chain');
        draw(p2d,0,[4,4],red,'nonzero base samples without level zero');
        gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.NEAREST_MIPMAP_NEAREST);
        gl.drawArrays(gl.TRIANGLES,0,3);
        error(gl.INVALID_OPERATION,'mip filter introduces real feedback');
        gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAX_LEVEL,2);
        status(3,gl.FRAMEBUFFER_INCOMPLETE_ATTACHMENT,'attached outside mutable range');
        status(2,gl.FRAMEBUFFER_COMPLETE,'base does not require other levels');
        "#,
    );
}

#[test]
fn texture_mip_sizes_bole() {
    verify_texture_mip_sizes::<BoaEngine>();
}

#[test]
fn texture_mip_sizes_vano() {
    verify_texture_mip_sizes::<NovaEngine>();
}

fn mip_attachments<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        const ext = 'OES_fbo_render_mipmap';
        for (const profile of ['webgl','webgl2']) {
            const gl = document.createElement('canvas').getContext(profile);
            const one = profile === 'webgl';
            const cube = gl.TEXTURE_CUBE_MAP;
            const first = gl.TEXTURE_CUBE_MAP_POSITIVE_X;
            const fb = gl.FRAMEBUFFER;
            const tex = gl.createTexture();
            function check(ok, label) {
                if (!ok) throw new Error(profile+': '+label);
            }
            function attach(level, expected) {
                gl.framebufferTexture2D(fb, gl.COLOR_ATTACHMENT0, first, tex, level);
                check(gl.getError() === expected, 'attach level '+level);
            }
            gl.bindTexture(cube,tex);
            const fbo = gl.createFramebuffer();
            gl.bindFramebuffer(fb,fbo);
            check(gl.getSupportedExtensions().includes(ext) === one, 'profile gate');
            if (one) {
                attach(1, gl.INVALID_VALUE);
                const handle = gl.getExtension(ext);
                check(handle && gl.getExtension(ext.toLowerCase()) === handle, 'enable and reuse');
                for (let face=0; face<6; face++) {
                    gl.texImage2D(first+face,0,gl.RGBA,2,2,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
                }
                gl.generateMipmap(cube);
            } else {
                check(gl.getExtension(ext) === null, 'promoted extension');
                gl.texStorage2D(cube,2,gl.RGBA8,2,2);
            }
            attach(-1,gl.INVALID_VALUE);
            for (const level of [0,1]) {
                attach(level,gl.NO_ERROR);
                check(gl.checkFramebufferStatus(fb) === gl.FRAMEBUFFER_COMPLETE, 'complete cube');
                gl.clearColor(1-level,level,0,1);
                gl.clear(gl.COLOR_BUFFER_BIT);
            }
            gl.bindFramebuffer(fb,null);
            gl.texParameteri(cube, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
            const p=gl.createProgram();
            function stage(type, source) {
                const shader = gl.createShader(type);
                gl.shaderSource(shader,source);
                gl.compileShader(shader);
                check(gl.getShaderParameter(shader,gl.COMPILE_STATUS),gl.getShaderInfoLog(shader));
                gl.attachShader(p,shader);
            }
            stage(gl.VERTEX_SHADER,'attribute vec2 pos; void main(){gl_Position=vec4(pos,0.,1.);}');
            stage(gl.FRAGMENT_SHADER,'precision mediump float; uniform samplerCube t;'+
                  'void main(){gl_FragColor=textureCube(t,vec3(1.,0.,0.));}');
            gl.bindAttribLocation(p,0,'pos');
            gl.linkProgram(p);
            check(gl.getProgramParameter(p,gl.LINK_STATUS),gl.getProgramInfoLog(p));
            gl.useProgram(p);
            gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
            gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
            gl.enableVertexAttribArray(0);
            gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
            gl.drawArrays(gl.TRIANGLES,0,3);
            const pixel = new Uint8Array(4);
            gl.readPixels(1,1,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
            check(String(pixel)==='255,0,0,255','sample rendered base: '+pixel);
            gl.bindFramebuffer(fb,fbo);
            attach(1,gl.NO_ERROR);
            gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
            check(String(pixel)==='0,255,0,255' && !gl.getError(),'independent level one: '+pixel);
        }
    "#,
    );
}

#[test]
fn mip_attachments_bole() {
    mip_attachments::<BoaEngine>();
}

#[test]
fn mip_attachments_vano() {
    mip_attachments::<NovaEngine>();
}
