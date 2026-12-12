// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn multiple_color_targets<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = __createWebGLContext(2,2,2);
        var old = __createWebGLContext(2,2,1);
        var a = gl.COLOR_ATTACHMENT0, none = gl.NONE;
        function check(ok, label) { if (!ok) throw new Error(label); }
        function error(expected, label) {
          var got = gl.getError();
          check(got === expected, label + ': ' + got + ' != ' + expected);
        }
        function eq(got, expected, label) {
          check(got.join(',') === expected.join(','), label+' got '+got.join(',')+' expected '+expected);
        }
        function texture() {
          var texture = gl.createTexture();
          gl.bindTexture(gl.TEXTURE_2D, texture);
          gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,2,2,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
          gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.NEAREST);
          gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.NEAREST);
          return texture;
        }
        function attach(target, slot, texture) {
          gl.framebufferTexture2D(target,a+slot,gl.TEXTURE_2D,texture,0);
        }
        function rgba(y, expected, label) {
          var pixel = new Uint8Array(4);
          gl.readPixels(0,y,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
          error(gl.NO_ERROR,label);
          eq(pixel,expected,label);
        }
        function program(fragment) {
          var p = gl.createProgram();
          function shader(stage, code) {
            var shader = gl.createShader(stage);
            gl.shaderSource(shader,'#version 300 es\n'+code);
            gl.compileShader(shader);
            check(gl.getShaderParameter(shader,gl.COMPILE_STATUS),gl.getShaderInfoLog(shader));
            gl.attachShader(p,shader);
          }
          shader(gl.VERTEX_SHADER,'layout(location=0) in vec2 pos; void main(){gl_Position=vec4(pos,0.0,1.0);}');
          shader(gl.FRAGMENT_SHADER,'precision highp float; '+fragment);
          gl.linkProgram(p);
          check(gl.getProgramParameter(p,gl.LINK_STATUS),gl.getProgramInfoLog(p));
          return p;
        }

        check(old.drawBuffers === undefined && old.readBuffer === undefined, 'WebGL1 surface');
        check(old.getParameter(gl.MAX_DRAW_BUFFERS) === null && old.getError() === old.INVALID_ENUM,
              'draw-buffer queries disabled initially');
        var legacy = old.getExtension('WEBGL_draw_buffers');
        check(legacy && old.getExtension('webgl_DRAW_buffers') === legacy, 'legacy draw-buffer object');
        check(gl.getExtension('WEBGL_draw_buffers') === null, 'WebGL2 uses core draw buffers');
        check(old.getParameter(legacy.MAX_DRAW_BUFFERS_WEBGL) >= 4, 'legacy device limit');
        check(old.getParameter(gl.READ_BUFFER) === null && old.getError() === old.INVALID_ENUM,
              'draw buffers do not enable readBuffer');
        legacy.drawBuffersWEBGL([old.NONE]);
        check(old.getParameter(legacy.DRAW_BUFFER0_WEBGL) === old.NONE, 'legacy default selector');
        legacy.drawBuffersWEBGL([old.BACK]);
        legacy.drawBuffersWEBGL([legacy.COLOR_ATTACHMENT0_WEBGL]);
        check(old.getError() === old.INVALID_OPERATION &&
              old.getParameter(legacy.DRAW_BUFFER0_WEBGL) === old.BACK, 'invalid selector preserves state');
        var brand = false;
        try { legacy.drawBuffersWEBGL.call({}, [old.NONE]); } catch(e) { brand = e instanceof TypeError; }
        check(brand, 'legacy draw-buffer receiver');
        var count = gl.getParameter(gl.MAX_DRAW_BUFFERS);
        check(count >= 4 && count === gl.getParameter(gl.MAX_COLOR_ATTACHMENTS), 'native color limit');
        check(gl.getParameter(gl.DRAW_BUFFER0) === gl.BACK && gl.getParameter(gl.READ_BUFFER) === gl.BACK,
          'default selectors');
        gl.drawBuffers([]);
        error(gl.INVALID_OPERATION,'default selector has exactly one element');
        gl.readBuffer(a);
        error(gl.INVALID_OPERATION,'default read accepts BACK or NONE');
        gl.clearColor(1,1,1,1);
        gl.clear(gl.COLOR_BUFFER_BIT);

        var fb = gl.createFramebuffer();
        gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
        var tex0 = texture(), tex1 = texture(), tex3 = texture();
        attach(gl.FRAMEBUFFER,0,tex0);
        attach(gl.FRAMEBUFFER,1,tex1);
        attach(gl.FRAMEBUFFER,3,tex3);
        var integer = gl.createRenderbuffer();
        gl.bindRenderbuffer(gl.RENDERBUFFER,integer);
        gl.renderbufferStorage(gl.RENDERBUFFER,gl.RGBA32UI,2,2);
        gl.framebufferRenderbuffer(gl.FRAMEBUFFER,a+2,gl.RENDERBUFFER,integer);
        error(gl.NO_ERROR,'attach genuine integer renderbuffer');

        // The test device requests the downlevel 32-byte budget. Three RGBA8
        // targets and one RGBA32UI would need 40 bytes in one pass.
        gl.drawBuffers([a,a+1,a+2,a+3]);
        check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_UNSUPPORTED,
          'combined mixed pixel cost exceeds the native pass budget');
        gl.drawBuffers([none,a+1,a+2,a+3]);
        check(gl.getParameter(gl.DRAW_BUFFER0) === none && gl.getParameter(gl.DRAW_BUFFER3) === a+3,
          'sparse draw state stays in FBO');
        gl.drawBuffers([a+1,a,none,none]);
        error(gl.INVALID_OPERATION,'cannot reorder draw slots');
        check(gl.getParameter(gl.DRAW_BUFFER3) === a+3, 'rejected list leaves old selection');
        check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,'mixed FBO complete');
        gl.getParameter(gl.RED_BITS);
        error(gl.INVALID_OPERATION,'mixed active formats cannot report one RED_BITS');
        attach(gl.FRAMEBUFFER,0,tex1);
        check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_UNSUPPORTED,
          'duplicate underlying image even when unselected');
        attach(gl.FRAMEBUFFER,0,tex0);

        gl.clearBufferfv(gl.COLOR,1,[9,1,0,0,1],1);
        gl.clearBufferfv(gl.COLOR,3,new Float32Array([1,0,0,1]));
        gl.clearBufferuiv(gl.COLOR,2,new Uint32Array([99,4000000000,4,5,6]),1);
        gl.clearBufferiv(gl.COLOR,2,new Int32Array([7,7,7,7]));
        error(gl.INVALID_OPERATION,'signed clear on unsigned target');
        gl.clearColor(0,1,1,1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        error(gl.INVALID_OPERATION,'ordinary clear cannot partially write mixed active targets');
        gl.readBuffer(a+1);
        rgba(0,[255,0,0,255],'fixed-point attachment after rejected clear');
        gl.readBuffer(a+2);
        check(gl.getParameter(gl.IMPLEMENTATION_COLOR_READ_FORMAT) === gl.RGBA_INTEGER &&
          gl.getParameter(gl.IMPLEMENTATION_COLOR_READ_TYPE) === gl.UNSIGNED_INT, 'selected uint read format');
        var wrong = new Int32Array([11,12,13,14]);
        gl.readPixels(0,0,1,1,gl.RGBA_INTEGER,gl.UNSIGNED_INT,wrong);
        error(gl.INVALID_OPERATION,'typed destination must match');
        eq(wrong,[11,12,13,14],'rejected read left destination alone');
        var saved = new Uint32Array(6);
        saved.fill(77);
        gl.readPixels(0,0,1,1,gl.RGBA_INTEGER,gl.UNSIGNED_INT,saved,1);
        error(gl.NO_ERROR,'uint read with element offset');
        eq(saved,[77,4000000000,4,5,6,77],'uint clear exact bits');

        var p = program('layout(location=1) out vec4 s1; layout(location=2) out highp uvec4 s2; ' +
          'layout(location=3) out vec4 s3; void main(){s1=vec4(0,1,0,1);s2=uvec4(7,8,9,10);s3=vec4(0,0,1,1);}');
        gl.useProgram(p);
        var vertex = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER,vertex);
        gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
        gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
        gl.enableVertexAttribArray(0);
        gl.enable(gl.BLEND);
        gl.blendEquation(gl.MAX);
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0,0,2,1);
        gl.drawArrays(gl.TRIANGLES,0,3);
        error(gl.NO_ERROR,'one draw to three sparse locations');
        gl.disable(gl.SCISSOR_TEST);
        gl.readBuffer(a+1);
        rgba(0,[255,255,0,255],'float RGB blended on GL row zero');
        rgba(1,[255,0,0,255],'other texture row retained');
        gl.readBuffer(a+2);
        gl.readPixels(0,0,1,1,gl.RGBA_INTEGER,gl.UNSIGNED_INT,saved,1);
        error(gl.NO_ERROR,'integer render read');
        eq(saved,[77,7,8,9,10,77],'integer bypassed MAX blend');
        gl.readBuffer(a+3);
        rgba(0,[255,0,255,255],'distinct sparse color output');
        rgba(1,[255,0,0,255],'second target scissor retained row one');

        gl.bindTexture(gl.TEXTURE_2D,tex3);
        gl.copyTexSubImage2D(gl.TEXTURE_2D,0,0,0,0,0,2,2);
        error(gl.INVALID_OPERATION,'the selected nonzero read image cannot copy onto itself');
        var copy = texture();
        gl.copyTexSubImage2D(gl.TEXTURE_2D,0,0,0,0,0,2,2);
        error(gl.NO_ERROR,'copy from selected nonzero read slot');
        var copied = gl.createFramebuffer();
        gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER,copied);
        attach(gl.DRAW_FRAMEBUFFER,0,copy);
        check(gl.getParameter(gl.READ_BUFFER) === a+3 && gl.getParameter(gl.DRAW_BUFFER0) === a,
          'separate draw and read selectors');
        gl.bindFramebuffer(gl.READ_FRAMEBUFFER,copied);
        rgba(0,[255,0,255,255],'copy retained physical GL row zero');
        rgba(1,[255,0,0,255],'copy retained other row');
        gl.readBuffer(none);
        gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,new Uint8Array(4));
        error(gl.INVALID_OPERATION,'read from NONE');
        var sample = program('uniform sampler2D image; out vec4 result; ' +
          'void main(){result=texture(image,vec2(0.5));}');
        gl.useProgram(sample);
        gl.bindTexture(gl.TEXTURE_2D,copy);
        gl.drawArrays(gl.TRIANGLES,0,3);
        error(gl.INVALID_OPERATION,'texture read aliases the attached output image');
        gl.readBuffer(a);
        rgba(0,[255,0,255,255],'rejected draw left output alone');

        gl.bindFramebuffer(gl.FRAMEBUFFER,fb);
        gl.renderbufferStorage(gl.RENDERBUFFER,gl.RGBA32I,2,2);
        gl.clearBufferiv(gl.COLOR,2,[-2000000000,-4,5,6]);
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0,0,2,1);
        gl.clearBufferiv(gl.COLOR,2,[-2000000001,-40,50,60]);
        gl.disable(gl.SCISSOR_TEST);
        gl.readBuffer(a+2);
        var signed = new Int32Array(4);
        gl.readPixels(0,0,1,1,gl.RGBA_INTEGER,gl.INT,signed);
        error(gl.NO_ERROR,'scissored signed clear');
        eq(signed,[-2000000001,-40,50,60],'signed shader clear preserves 32 bits');
        gl.readPixels(0,1,1,1,gl.RGBA_INTEGER,gl.INT,signed);
        eq(signed,[-2000000000,-4,5,6],'other signed row was not changed');

        var pack = gl.createBuffer();
        gl.bindBuffer(gl.PIXEL_PACK_BUFFER,pack);
        var spans = new Int32Array(32);
        spans.fill(77);
        gl.bufferData(gl.PIXEL_PACK_BUFFER,spans,gl.STATIC_DRAW);
        gl.pixelStorei(gl.PACK_ROW_LENGTH,2);
        gl.pixelStorei(gl.PACK_SKIP_PIXELS,1);
        gl.pixelStorei(gl.PACK_SKIP_ROWS,1);
        gl.readPixels(0,0,1,2,gl.RGBA_INTEGER,gl.INT,8);
        error(gl.NO_ERROR,'pack selected integer rows');
        gl.getBufferSubData(gl.PIXEL_PACK_BUFFER,0,spans);
        error(gl.NO_ERROR,'integer pack buffer readback');
        eq(spans.slice(13,27),[77,-2000000001,-40,50,60,77,77,77,77,-2000000000,-4,5,6,77],
          '16 bytes per pixel with untouched pack skips and spacing');
        gl.bindBuffer(gl.PIXEL_PACK_BUFFER,null);
        gl.pixelStorei(gl.PACK_ROW_LENGTH,0);
        gl.pixelStorei(gl.PACK_SKIP_PIXELS,0);
        gl.pixelStorei(gl.PACK_SKIP_ROWS,0);

        gl.disable(gl.BLEND);
        gl.useProgram(program('layout(location=0) out vec4 first; layout(location=1) out vec4 second; ' +
          'void main(){first=vec4(1,0,0,1);second=vec4(0,1,0,1);}'));
        [gl.TEXTURE_2D_ARRAY,gl.TEXTURE_3D].forEach(function(target) {
          var volume = gl.createTexture();
          gl.bindTexture(target,volume);
          gl.texStorage3D(target,1,gl.RGBA8,2,2,2);
          var slices = gl.createFramebuffer();
          gl.bindFramebuffer(gl.FRAMEBUFFER,slices);
          gl.framebufferTextureLayer(gl.FRAMEBUFFER,a,volume,0,0);
          gl.framebufferTextureLayer(gl.FRAMEBUFFER,a+1,volume,0,1);
          gl.drawBuffers([a,a+1]);
          check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
            'separate slices in one texture are distinct images');
          gl.drawArrays(gl.TRIANGLES,0,3);
          gl.readBuffer(a);
          rgba(0,[255,0,0,255],'first layered color target');
          gl.readBuffer(a+1);
          rgba(0,[0,255,0,255],'second layered color target');
        });

        gl.bindFramebuffer(gl.FRAMEBUFFER,null);
        check(gl.getParameter(gl.READ_BUFFER) === gl.BACK && gl.getParameter(gl.DRAW_BUFFER0) === gl.BACK,
          'default selectors unchanged');
        rgba(0,[255,255,255,255],'FBO raster did not write the displayed buffer');
        "#,
    );
}

#[test]
fn multiple_color_attachments_bole() {
    multiple_color_targets::<BoaEngine>();
}

#[test]
fn multiple_color_attachments_vano() {
    multiple_color_targets::<NovaEngine>();
}

fn legacy_draw_buffers<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = __createWebGLContext(2,2,1);
        function check(value, why) { if (!value) throw new Error(why); }
        function program(prefix, body) {
            var p = gl.createProgram();
            function add(kind, source) {
                var sh = gl.createShader(kind);
                gl.shaderSource(sh,source);
                gl.compileShader(sh);
                check(gl.getShaderParameter(sh,gl.COMPILE_STATUS),gl.getShaderInfoLog(sh));
                gl.attachShader(p,sh);
            }
            add(gl.VERTEX_SHADER, 'attribute vec2 pos; void main(){gl_Position=vec4(pos,0.,1.);}');
            add(gl.FRAGMENT_SHADER, prefix+'precision mediump float; void main(){'+body+'}');
            gl.bindAttribLocation(p,0,'pos');
            gl.linkProgram(p);
            check(gl.getProgramParameter(p,gl.LINK_STATUS),gl.getProgramInfoLog(p));
            return p;
        }
        var red = 'gl_FragColor=vec4(1.,0.,0.,1.);';
        var prior = program('', red);
        var ext = gl.getExtension('WEBGL_draw_buffers');
        var header = '#extension GL_EXT_draw_buffers : require\n';
        var both = program(header,red+'if(gl_FragCoord.x>0.) return; gl_FragColor=vec4(0.);');
        var indexed = program(header,'for(int i=0;i<2;i++){gl_FragData[i]=vec4(0.,float(i),1.,1.);}');
        gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
        gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
        gl.enableVertexAttribArray(0);
        var out = gl.createFramebuffer(), reader = gl.createFramebuffer();
        gl.bindFramebuffer(gl.FRAMEBUFFER,out);
        var slots = [ext.COLOR_ATTACHMENT0_WEBGL, ext.COLOR_ATTACHMENT1_WEBGL];
        var images = slots.map(function(slot) {
            var tex=gl.createTexture();
            gl.bindTexture(gl.TEXTURE_2D,tex);
            gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,2,2,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
            gl.framebufferTexture2D(gl.FRAMEBUFFER,slot,gl.TEXTURE_2D,tex,0);
            return tex;
        });
        ext.drawBuffersWEBGL(slots);
        function draw(p,error) {
            gl.useProgram(p);
            gl.drawArrays(gl.TRIANGLES,0,3);
            var actual=gl.getError();
            check(actual===error,'draw error '+actual+' expected '+error);
        }
        function pixel(i,expected) {
            gl.bindFramebuffer(gl.FRAMEBUFFER,reader);
            gl.framebufferTexture2D(gl.FRAMEBUFFER,slots[0],gl.TEXTURE_2D,images[i],0);
            var rgba=new Uint8Array(4);
            gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,rgba);
            check(rgba.join(',')===expected,'slot '+i+' got '+rgba);
            gl.bindFramebuffer(gl.FRAMEBUFFER,out);
        }
        draw(prior,gl.INVALID_OPERATION);
        draw(both,gl.NO_ERROR);
        pixel(0,'255,0,0,255');
        pixel(1,'255,0,0,255');
        draw(indexed,gl.NO_ERROR);
        pixel(0,'0,0,255,255');
        pixel(1,'0,255,255,255');
        ext.drawBuffersWEBGL([gl.NONE,slots[1]]);
        draw(both,gl.NO_ERROR);
        pixel(0,'0,0,255,255');
        pixel(1,'255,0,0,255');
    "#,
    );
}

#[test]
fn legacy_outputs_bole() {
    legacy_draw_buffers::<BoaEngine>();
}

#[test]
fn legacy_outputs_vano() {
    legacy_draw_buffers::<NovaEngine>();
}
