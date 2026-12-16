// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn multisample_draw_and_resolve<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        const canvas = document.createElement('canvas');
        canvas.width = canvas.height = 4;
        const gl = canvas.getContext('webgl2', {preserveDrawingBuffer:true});
        const old = document.createElement('canvas').getContext('webgl');
        const f = gl.FRAMEBUFFER, r = gl.READ_FRAMEBUFFER, d = gl.DRAW_FRAMEBUFFER;
        const rb = gl.RENDERBUFFER, a = gl.COLOR_ATTACHMENT0, c = gl.COLOR_BUFFER_BIT;
        function check(ok, label) { if (!ok) throw new Error(label); }
        function error(expected, label) {
          const got = gl.getError();
          check(got === expected, label + ': ' + got + ' != ' + expected);
        }
        function attach(format, samples, slot=a) {
          const image = gl.createRenderbuffer();
          gl.bindRenderbuffer(rb,image);
          gl.renderbufferStorageMultisample(rb,samples,format,4,4);
          error(0,'allocate renderbuffer '+format);
          gl.framebufferRenderbuffer(f,slot,rb,image);
          return image;
        }
        function pixel(x,y,expected,label,tolerance=0) {
          const got = new Uint8Array(4);
          gl.readPixels(x,y,1,1,gl.RGBA,gl.UNSIGNED_BYTE,got);
          error(0,label);
          check(expected.every((v,i) => Math.abs(v-got[i]) <= tolerance),label+' got '+got);
        }
        function resolve(mask=c,filter=gl.NEAREST) { gl.blitFramebuffer(0,0,4,4,0,0,4,4,mask,filter); }
        function route(input,output) {
          gl.bindFramebuffer(r,input);
          gl.bindFramebuffer(d,output);
        }
        check(old.renderbufferStorageMultisample === undefined && old.getInternalformatParameter === undefined,
          'WebGL2-only allocation and format query');
        let counts = gl.getInternalformatParameter(rb,gl.RGBA8,gl.SAMPLES);
        const samples = counts[0];
        const lowestSampleCount = counts[counts.length-1];
        check(counts instanceof Int32Array && samples >= 2 && counts.every((n,i) => i===0 || counts[i-1]>n),
          'descending real sample counts');
        check(samples === gl.getParameter(gl.MAX_SAMPLES),'maximum reflects RGBA8');
        counts[0] = 0;
        check(samples === gl.getInternalformatParameter(rb,gl.RGBA8,gl.SAMPLES)[0],'isolated query arrays');
        check(gl.getInternalformatParameter(rb,gl.RGBA8UI,gl.SAMPLES).length === 0,'integer no MS counts');
        check(gl.getInternalformatParameter(rb,gl.RGBA8,gl.DEPTH_BITS) === null,'wrong pname returns null');
        error(gl.INVALID_ENUM,'wrong sample query pname');
        check(gl.getParameter(gl.SAMPLES) === 0 && gl.getParameter(gl.SAMPLE_BUFFERS) === 0,
          'default drawing buffer remains single-sample');

        const source = gl.createFramebuffer();
        gl.bindFramebuffer(f,source);
        const image = attach(gl.RGBA8,1);
        const selected = gl.getRenderbufferParameter(rb,gl.RENDERBUFFER_SAMPLES);
        check(selected === lowestSampleCount,'minimum rounds to the next admitted count');
        check(selected === gl.getParameter(gl.SAMPLES) && gl.getParameter(gl.SAMPLE_BUFFERS) === 1,'live sample count');
        gl.renderbufferStorageMultisample(rb,-1,gl.RGBA8,4,4);
        error(gl.INVALID_VALUE,'negative sample request');
        gl.renderbufferStorageMultisample(rb,samples+1,gl.RGBA8,4,4);
        error(gl.INVALID_OPERATION,'count above format support');
        gl.renderbufferStorageMultisample(rb,1,gl.RGBA8I,4,4);
        error(gl.INVALID_OPERATION,'integer multisample rejected');
        gl.renderbufferStorageMultisample(rb,1,gl.DEPTH_STENCIL,4,4);
        error(gl.INVALID_OPERATION,'positive unsized packed depth/stencil rejected');
        check(gl.getRenderbufferParameter(rb,gl.RENDERBUFFER_SAMPLES) === selected,'failed replacement retained old image');

        attach(gl.DEPTH_COMPONENT16,0,gl.DEPTH_ATTACHMENT);
        check(gl.checkFramebufferStatus(f) === gl.FRAMEBUFFER_INCOMPLETE_MULTISAMPLE,'mixed counts incomplete');
        gl.clear(c);
        error(gl.INVALID_FRAMEBUFFER_OPERATION,'mixed counts cannot clear');
        gl.framebufferRenderbuffer(f,gl.DEPTH_ATTACHMENT,rb,null);
        check(gl.checkFramebufferStatus(f) === gl.FRAMEBUFFER_COMPLETE,'valid multisample framebuffer');
        let direct = new Uint8Array([99,99,99,99]);
        gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,direct);
        error(gl.INVALID_OPERATION,'cannot read an unresolved framebuffer');
        check(direct[0]===99,'failed read preserved destination');
        gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());
        gl.copyTexImage2D(gl.TEXTURE_2D,0,gl.RGBA8,0,0,4,4,0);
        error(gl.INVALID_OPERATION,'copyTexImage cannot read unresolved samples');

        const target = gl.createFramebuffer();
        gl.bindFramebuffer(f,target);
        attach(gl.RGBA8,0);
        route(source,target);
        resolve();
        gl.bindFramebuffer(r,target);
        pixel(1,1,[0,0,0,0],'initialized color samples all zero');

        const p = gl.createProgram();
        function stage(kind,text) {
          const sh = gl.createShader(kind);
          gl.shaderSource(sh,'#version 300 es\n'+text);
          gl.compileShader(sh);
          check(gl.getShaderParameter(sh,gl.COMPILE_STATUS),gl.getShaderInfoLog(sh));
          gl.attachShader(p,sh);
        }
        stage(gl.VERTEX_SHADER,'layout(location=0) in vec2 xy; void main(){gl_Position=vec4(xy,0,1);}');
        stage(gl.FRAGMENT_SHADER,'precision highp float; uniform vec4 color; out vec4 pixel; void main(){pixel=color;}');
        gl.linkProgram(p);
        check(gl.getProgramParameter(p,gl.LINK_STATUS), gl.getProgramInfoLog(p));
        gl.useProgram(p);
        gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
        gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
        gl.enableVertexAttribArray(0);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,gl.createBuffer());
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,new Uint16Array([0,1,2]),gl.STATIC_DRAW);
        gl.viewport(0,0,4,4);
        const loc=gl.getUniformLocation(p,'color');
        function draw(color,indexed=false) {
          gl.uniform4fv(loc,color);
          if (indexed) gl.drawElements(gl.TRIANGLES,3,gl.UNSIGNED_SHORT,0);
          else gl.drawArrays(gl.TRIANGLES,0,3);
          error(0,'draw against native sample count');
        }
        function checkResolved(expected,label,tolerance=0) {
          route(source,target);
          resolve();
          gl.bindFramebuffer(r,target);
          pixel(1,1,expected,label,tolerance);
        }
        gl.bindFramebuffer(d,source);
        gl.clearColor(0,0,1,1);
        gl.clear(c);
        gl.enable(gl.SAMPLE_COVERAGE);
        gl.sampleCoverage(0.5,false);
        check(gl.isEnabled(gl.SAMPLE_COVERAGE) && gl.getParameter(gl.SAMPLE_COVERAGE_VALUE)===0.5,
          'coverage enabled and query reflects selected mask');
        gl.colorMask(true,false,false,false);
        draw([1,1,0,0]);
        checkResolved([128,0,255,255],'half the samples changed red and masked channels retained',1);
        gl.bindFramebuffer(d,source);
        gl.sampleCoverage(0.5,true);
        check(gl.getParameter(gl.SAMPLE_COVERAGE_INVERT),'inverted mask query');
        draw([1,0,0,0]);
        checkResolved([255,0,255,255],'inversion covers the still unmodified samples');
        gl.colorMask(true,true,true,true);
        gl.disable(gl.SAMPLE_COVERAGE);
        gl.bindFramebuffer(d,source);
        gl.clearColor(0,0,0,1);
        gl.clear(c);
        gl.enable(gl.SAMPLE_ALPHA_TO_COVERAGE);
        draw([1,0,0,0]);
        checkResolved([0,0,0,255],'zero alpha generated zero coverage');
        gl.bindFramebuffer(d,source);
        draw([0,1,0,1],true);
        checkResolved([0,255,0,255],'one alpha covered all samples');
        gl.disable(gl.SAMPLE_ALPHA_TO_COVERAGE);

        gl.bindFramebuffer(f,source);
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0,0,4,2);
        gl.colorMask(true,true,false,false);
        gl.clearColor(1,0,1,0);
        gl.clear(c);
        gl.colorMask(true,true,true,true);
        gl.disable(gl.SCISSOR_TEST);
        gl.bindFramebuffer(f,null);
        gl.clearColor(1,1,1,1);
        gl.clear(c);
        route(source,null);
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0,0,4,3);
        resolve(c,gl.LINEAR);
        error(0,'linear token accepted but resolve retains native sample averaging');
        gl.disable(gl.SCISSOR_TEST);
        const output = document.createElement('canvas');
        output.width = output.height = 4;
        const painter = output.getContext('2d');
        painter.drawImage(canvas,0,0);
        check(String(painter.getImageData(0,0,1,1).data)==='255,255,255,255','scissor excluded physical top');
        check(String(painter.getImageData(0,1,1,1).data)==='0,255,0,255','resolved second physical row');
        check(String(painter.getImageData(0,3,1,1).data)==='255,0,0,255','masked clear resolved physical bottom');

        route(target,source);
        resolve();
        error(gl.INVALID_OPERATION,'destination must not be multisampled');
        route(source,target);
        gl.blitFramebuffer(0,0,2,2,2,2,4,4,c,gl.NEAREST);
        error(gl.INVALID_OPERATION,'multisample source/destination coordinates differ');
        gl.blitFramebuffer(0,0,2,2,0,0,4,4,c,gl.NEAREST);
        error(gl.INVALID_OPERATION,'multisample resolve cannot scale');
        gl.bindFramebuffer(f,target);
        attach(gl.SRGB8_ALPHA8,0,a+1);
        gl.drawBuffers([a,a+1]);
        route(source,target);
        resolve();
        error(gl.INVALID_OPERATION,'one incompatible live target rejects all writes');
        gl.bindFramebuffer(r,target);
        pixel(0,0,[0,255,0,255],'failed mixed resolve did not alter earlier slot');
        gl.bindRenderbuffer(rb,image);
        check(gl.getRenderbufferParameter(rb,gl.RENDERBUFFER_SAMPLES)===selected,'resolve never consumed samples');

        const srgbSource=gl.createFramebuffer(), srgbTarget=gl.createFramebuffer();
        const srgbSamples=gl.getInternalformatParameter(rb,gl.SRGB8_ALPHA8,gl.SAMPLES)[0];
        check(srgbSamples>1,'sRGB native count');
        gl.bindFramebuffer(f,srgbSource);
        attach(gl.SRGB8_ALPHA8,srgbSamples);
        gl.clearColor(0,0,0,1);
        gl.clear(c);
        gl.enable(gl.SAMPLE_COVERAGE);
        gl.sampleCoverage(0.5,false);
        draw([1,0,0,1]);
        gl.disable(gl.SAMPLE_COVERAGE);
        gl.bindFramebuffer(f,srgbTarget);
        attach(gl.SRGB8_ALPHA8,0);
        route(srgbSource,srgbTarget);
        resolve(c,gl.LINEAR);
        gl.bindFramebuffer(r,srgbTarget);
        pixel(0,0,[188,0,0,255],'sRGB resolve averages in linear light before re-encoding',1);

        const redSource=gl.createFramebuffer(), redTarget=gl.createFramebuffer();
        gl.bindFramebuffer(f,redSource);
        attach(gl.R8,gl.getInternalformatParameter(rb,gl.R8,gl.SAMPLES)[0]);
        gl.enable(gl.SAMPLE_ALPHA_TO_COVERAGE);
        draw([1,0,0,1]);
        gl.disable(gl.SAMPLE_ALPHA_TO_COVERAGE);
        gl.bindFramebuffer(f,redTarget);
        attach(gl.R8,0);
        route(redSource,redTarget);
        resolve();
        gl.bindFramebuffer(r,redTarget);
        pixel(1,1,[255,0,0,255],'an alpha-less target still draws and resolves safely');
        "#,
    );
}

fn multisample_aspect_resolve<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        const canvas = document.createElement('canvas');
        canvas.width = canvas.height = 4;
        const gl = canvas.getContext('webgl2');
        const f=gl.FRAMEBUFFER, r=gl.READ_FRAMEBUFFER, d=gl.DRAW_FRAMEBUFFER, rb=gl.RENDERBUFFER;
        const depth=gl.DEPTH_BUFFER_BIT, stencil=gl.STENCIL_BUFFER_BIT, color=gl.COLOR_BUFFER_BIT;
        function check(ok, label) { if (!ok) throw new Error(label); }
        function error(expected,label) { const got=gl.getError(); check(got===expected,label+': '+got); }
        function attach(format,samples,slot) {
          const image=gl.createRenderbuffer();
          gl.bindRenderbuffer(rb,image);
          gl.renderbufferStorageMultisample(rb,samples,format,4,4);
          error(0,'allocate aspect storage '+format);
          gl.framebufferRenderbuffer(f,slot,rb,image);
        }
        const p=gl.createProgram();
        function stage(type,code) {
          const shader=gl.createShader(type);
          gl.shaderSource(shader,'#version 300 es\n'+code);
          gl.compileShader(shader);
          check(gl.getShaderParameter(shader,gl.COMPILE_STATUS),gl.getShaderInfoLog(shader));
          gl.attachShader(p,shader);
        }
        stage(gl.VERTEX_SHADER,'layout(location=0) in vec2 xy; void main(){gl_Position=vec4(xy,0,1);}');
        stage(gl.FRAGMENT_SHADER,'precision highp float; out vec4 pixel; void main(){pixel=vec4(0,0,1,1);}');
        gl.linkProgram(p);
        check(gl.getProgramParameter(p,gl.LINK_STATUS),gl.getProgramInfoLog(p));
        gl.useProgram(p);
        gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
        gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
        gl.enableVertexAttribArray(0);
        gl.viewport(0,0,4,4);
        const formats = [
          [gl.DEPTH_COMPONENT16,gl.DEPTH_ATTACHMENT,depth],
          [gl.STENCIL_INDEX8,gl.STENCIL_ATTACHMENT,stencil],
          [gl.DEPTH24_STENCIL8,gl.DEPTH_STENCIL_ATTACHMENT,depth|stencil]
        ];
        const optional = gl.getInternalformatParameter(rb,gl.DEPTH32F_STENCIL8,gl.SAMPLES);
        if (optional) {
          check(optional[0]>1,'enabled DEPTH32F_STENCIL8 sample count');
          formats.push([gl.DEPTH32F_STENCIL8,gl.DEPTH_STENCIL_ATTACHMENT,depth|stencil]);
        } else error(gl.INVALID_OPERATION,'device did not enable DEPTH32F_STENCIL8');
        for (const [format,attachment,mask] of formats) {
          const count=gl.getInternalformatParameter(rb,format,gl.SAMPLES)[0];
          check(count>1,'actual aspect sample count');
          const source=gl.createFramebuffer(), target=gl.createFramebuffer();
          gl.bindFramebuffer(f,source);
          attach(format,count,attachment);
          gl.drawBuffers([gl.NONE]);
          gl.readBuffer(gl.NONE);
          check(gl.checkFramebufferStatus(f)===gl.FRAMEBUFFER_COMPLETE,'multisample aspect framebuffer complete');
          gl.enable(gl.SCISSOR_TEST);
          gl.scissor(0,0,2,4);
          gl.clearDepth(0.25);
          gl.clearStencil(5);
          gl.stencilMask(0x0f);
          gl.clear(mask);
          error(0,'scissored depth or masked stencil clear covers native samples');
          gl.disable(gl.SCISSOR_TEST);
          gl.stencilMask(0xff);
          gl.bindFramebuffer(f,target);
          attach(gl.RGBA8,0,gl.COLOR_ATTACHMENT0);
          attach(format,0,attachment);
          gl.clearDepth(0);
          gl.clearStencil(2);
          gl.clearColor(0,1,0,1);
          gl.clear(color|mask);
          gl.bindFramebuffer(r,source);
          gl.blitFramebuffer(0,0,4,4,0,0,4,4,mask,gl.NEAREST);
          error(0,'resolve actual multisample depth/stencil');
          gl.bindFramebuffer(r,target);
          if (mask&depth) gl.enable(gl.DEPTH_TEST);
          if (mask&stencil) gl.enable(gl.STENCIL_TEST);
          gl.depthFunc(gl.LESS);
          gl.stencilFunc(gl.EQUAL,0,0xff);
          gl.drawArrays(gl.TRIANGLES,0,3);
          error(0,'depth/stencil tests see real resolved data');
          for (const [x,expected] of [[1,'0,255,0,255'],[3,'0,0,255,255']]) {
            const got=new Uint8Array(4);
            gl.readPixels(x,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,got);
            error(0,'read after aspect resolve');
            check(String(got)===expected,'initial and overwritten samples resolve at x='+x+': '+got);
          }
          gl.disable(gl.DEPTH_TEST);
          gl.disable(gl.STENCIL_TEST);
        }
        "#,
    );
}

#[test]
fn multisample_draw_and_resolve_bole() {
    multisample_draw_and_resolve::<BoaEngine>();
    multisample_aspect_resolve::<BoaEngine>();
}

#[test]
fn multisample_draw_and_resolve_vano() {
    multisample_draw_and_resolve::<NovaEngine>();
    multisample_aspect_resolve::<NovaEngine>();
}
