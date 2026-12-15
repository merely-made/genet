// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn point_sprites<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function check(ok, why) { if (!ok) throw new Error(why); }
        function points(version) {
          const gl = __createWebGLContext(16, 8, version);
          const modern = version === 2;
          const range = gl.getParameter(gl.ALIASED_POINT_SIZE_RANGE);
          check(range instanceof Float32Array && range[0] === 1 && range[1] >= 4, 'size range');
          range[0] = 7;
          check(gl.getParameter(0x846D)[0] === 1, 'fresh range');
          const program = gl.createProgram();
          function add(type, text) {
            const s = gl.createShader(type);
            gl.shaderSource(s, (modern ? '#version 300 es\n' : '') + text);
            gl.compileShader(s);
            check(gl.getShaderParameter(s, gl.COMPILE_STATUS), gl.getShaderInfoLog(s));
            gl.attachShader(program, s);
          }
          add(gl.VERTEX_SHADER,
              (modern ? 'in vec2 p; out float code;' : 'attribute vec2 p; varying float code;') +
              'uniform float size; void main(){' +
              (modern ? 'code=float(gl_VertexID + gl_InstanceID*2)/4.0;' : 'code=0.25;') +
              'gl_Position=vec4(p*2.0,0.,2.); gl_PointSize=size; if(p.x<0.)return; }');
          add(gl.FRAGMENT_SHADER, 'precision mediump float;' +
              (modern ? 'in float code; out vec4 color;' : 'varying float code;') +
              'void main(){' + (modern ? 'color' : 'gl_FragColor') +
              '=vec4(gl_PointCoord, code, gl_FrontFacing ? 1.0 : 0.0);}');
          if (modern) gl.transformFeedbackVaryings(program, ['gl_PointSize'], gl.INTERLEAVED_ATTRIBS);
          gl.linkProgram(program);
          check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
          gl.useProgram(program);
          const size = gl.getUniformLocation(program, 'size');
          gl.uniform1f(size, 4);
          const pos = gl.getAttribLocation(program, 'p');
          gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0,0, -.5,0, .5,0]), gl.STATIC_DRAW);
          gl.vertexAttribPointer(pos, 2, gl.FLOAT, false, 0, 0);
          gl.enableVertexAttribArray(pos);
          gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
          gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array([0,2,65535,1]), gl.STATIC_DRAW);
          gl.clearColor(0,0,0,0);
          gl.enable(gl.CULL_FACE);
          gl.frontFace(gl.CW);
          gl.cullFace(gl.FRONT_AND_BACK);
          function pixel(x,y,r,g,b,a) {
            const v = new Uint8Array(4);
            gl.readPixels(x,y,1,1,gl.RGBA,gl.UNSIGNED_BYTE,v);
            const err = gl.getError();
            check(err === 0, 'GL error ' + err);
            check([r,g,b,a].every((c,i) => Math.abs(c-v[i]) <= 1),
                  version + ': pixel ' + x + ',' + y + ' was ' + v.join(','));
          }
          for (let target=0; target<2; ++target) {
            if (target) {
              gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());
              gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,16,8,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
              gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
              gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,
                                      gl.getParameter(gl.TEXTURE_BINDING_2D),0);
            }
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.drawArrays(gl.POINTS,1,2);
            pixel(2,5,32,32,64,255);
            pixel(5,2,223,223,64,255);
            pixel(1,4,0,0,0,0);
            pixel(12,4,159,96,modern ? 128 : 64,255);
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.drawElements(gl.POINTS,modern ? 3 : 1,gl.UNSIGNED_SHORT,2);
            pixel(2,5,modern ? 32 : 0,modern ? 32 : 0,modern ? 64 : 0,modern ? 255 : 0);
            pixel(10,5,32,32,modern ? 128 : 64,255);
            gl.viewport(2,0,8,8);
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.drawArrays(gl.POINTS,1,1);
            pixel(2,5,32,32,64,255);
            pixel(6,4,0,0,0,0);
            gl.viewport(0,0,16,8);
          }
          if (!modern) return;
          gl.clear(gl.COLOR_BUFFER_BIT);
          gl.drawArraysInstanced(gl.POINTS,1,1,2);
          pixel(2,5,32,32,191,255);
          gl.clear(gl.COLOR_BUFFER_BIT);
          gl.drawElementsInstanced(gl.POINTS,1,gl.UNSIGNED_SHORT,2,2);
          pixel(10,5,32,32,255,255);
          gl.clear(gl.COLOR_BUFFER_BIT);
          gl.vertexAttribDivisor(pos,1);
          gl.drawArraysInstanced(gl.POINTS,1,1,2);
          pixel(2,5,32,32,191,255);
          pixel(6,5,32,32,64,255);
          gl.vertexAttribDivisor(pos,0);
          const out = gl.createBuffer();
          gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER,out);
          gl.bufferData(gl.TRANSFORM_FEEDBACK_BUFFER,8,gl.STATIC_READ);
          gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER,0,out);
          gl.beginTransformFeedback(gl.POINTS);
          gl.drawArrays(gl.POINTS,1,2);
          gl.endTransformFeedback();
          gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER,0,null);
          gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER,out);
          const values = new Float32Array(2);
          gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER,0,values);
          check(values.join(',') === '4,4', 'capture sees two sizes: ' + values.join(','));
          gl.drawArrays(gl.POINTS,1,3);
          check(gl.getError() === gl.INVALID_OPERATION, 'original vertex bounds');
          check(gl.getError() === gl.NO_ERROR, 'no extra errors');
        }
        points(1);
        points(2);
        "#,
    );
}

#[test]
fn point_sprites_bole() {
    point_sprites::<BoaEngine>();
}

#[test]
fn point_sprites_vano() {
    point_sprites::<NovaEngine>();
}
