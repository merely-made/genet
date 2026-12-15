// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn signed_normalized_sampling<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function check(ok, why) { if (!ok) throw new Error(why); }
        const first = __createWebGLContext(4, 4, 1);
        const gl = __createWebGLContext(4, 4, 2);
        function program(sampler) {
          const prog = gl.createProgram();
          function attach(type, text) {
            const s = gl.createShader(type);
            gl.shaderSource(s, '#version 300 es\n' + text);
            gl.compileShader(s);
            check(gl.getShaderParameter(s, gl.COMPILE_STATUS), gl.getShaderInfoLog(s));
            gl.attachShader(prog, s);
          }
          attach(gl.VERTEX_SHADER,
                 'layout(location=0) in vec2 p; void main(){gl_Position=vec4(p,0.,1.);}');
          attach(gl.FRAGMENT_SHADER, 'precision highp float; uniform highp ' + sampler +
                 ' tex; out vec4 color; void main(){' +
                 'color=vec4(texture(tex,vec2(0.5)))*0.5+0.5;}');
          gl.linkProgram(prog);
          check(gl.getProgramParameter(prog, gl.LINK_STATUS), gl.getProgramInfoLog(prog));
          return prog;
        }
        const normal = program('sampler2D'), integer = program('isampler2D');
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
        gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
        gl.enableVertexAttribArray(0);
        gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
        const t = gl.TEXTURE_2D;
        for (const [prefix, format, channels] of [
          ['R',gl.RED,1], ['RG',gl.RG,2], ['RGB',gl.RGB,3], ['RGBA',gl.RGBA,4]
        ]) {
          const key = prefix + '8_SNORM';
          check(gl[key] === 0x8F93 + channels && gl[key] === WebGL2RenderingContext[key], key);
          check(!(key in first) && !(key in WebGLRenderingContext), 'WebGL 1 leaked ' + key);
          gl.bindTexture(t, gl.createTexture());
          gl.texParameteri(t, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
          gl.texParameteri(t, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
          gl.texParameteri(t, gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE);
          gl.texImage2D(t,0,gl[key],1,1,0,format,gl.BYTE,
                        new Int8Array([-127,64,-64,0].slice(0, channels)));
          check(gl.getError() === gl.NO_ERROR, 'upload ' + key);
          gl.useProgram(integer);
          gl.drawArrays(gl.TRIANGLES,0,3);
          check(gl.getError() === gl.INVALID_OPERATION, 'integer sampler accepted ' + key);
          gl.useProgram(normal);
          gl.drawArrays(gl.TRIANGLES,0,3);
          const pixel = new Uint8Array(4);
          gl.readPixels(1,1,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
          check(gl.getError() === gl.NO_ERROR, 'sample ' + key);
          for (let i=0;i<4;i++) {
            const expected = i < channels ? [0,192,63,128][i] : i === 3 ? 255 : 128;
            check(Math.abs(pixel[i] - expected) <= 1, key + ' channel ' + i + ': ' + pixel[i]);
          }
        }

        // RGBA-backed RGB must retain one even in storage: blending
        // against DST_ALPHA and sampling bypass readPixels conversion.
        const src = gl.createTexture();
        gl.bindTexture(t, src);
        gl.texParameteri(t, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texImage2D(t,0,gl.RGBA,1,1,0,gl.RGBA,gl.UNSIGNED_BYTE,new Uint8Array([255,0,0,0]));
        const fbo = gl.createFramebuffer();
        for (const fmt of [gl.RGB,gl.RGB8,gl.RGBA8]) {
          const rgb = fmt !== gl.RGBA8;
          const dest = gl.createTexture();
          gl.bindTexture(t, dest);
          gl.texParameteri(t, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
          gl.texImage2D(t,0,fmt,1,1,0,rgb ? gl.RGB : gl.RGBA,gl.UNSIGNED_BYTE,null);
          gl.bindFramebuffer(gl.FRAMEBUFFER,fbo);
          gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,t,dest,0);
          check(gl.checkFramebufferStatus(gl.FRAMEBUFFER)===gl.FRAMEBUFFER_COMPLETE,'complete');
          check(gl.getParameter(gl.ALPHA_BITS)===(rgb ? 0 : 8),'alpha bits');
          gl.clearColor(0,0,0,0);
          gl.clear(gl.COLOR_BUFFER_BIT);
          const pixel = new Uint8Array(4);
          function read(label) {
            gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
            check(gl.getError()===gl.NO_ERROR,label);
          }
          read('clear');
          check(pixel[3]===(rgb ? 255 : 0),'clear alpha');
          gl.bindTexture(t,src);
          gl.enable(gl.BLEND);
          gl.blendFunc(gl.DST_ALPHA,gl.ZERO);
          gl.drawArrays(gl.TRIANGLES,0,3);
          gl.disable(gl.BLEND);
          read('blend');
          check(pixel[0]===(rgb ? 255 : 0) && pixel[3]===(rgb ? 255 : 0),'destination alpha');
          gl.invalidateFramebuffer(gl.FRAMEBUFFER,[gl.COLOR_ATTACHMENT0]);
          gl.drawArrays(gl.TRIANGLES,0,3);
          gl.bindFramebuffer(gl.FRAMEBUFFER,null);
          gl.bindTexture(t,dest);
          gl.drawArrays(gl.TRIANGLES,0,3);
          read('sample after draw');
          check(pixel[0]===255 && Math.abs(pixel[3]-(rgb ? 255 : 191))<=1,'sample alpha');
        }
        "#,
    );
}

#[test]
fn signed_normalized_sampling_bole() {
    signed_normalized_sampling::<BoaEngine>();
}

#[test]
fn signed_normalized_sampling_vano() {
    signed_normalized_sampling::<NovaEngine>();
}
