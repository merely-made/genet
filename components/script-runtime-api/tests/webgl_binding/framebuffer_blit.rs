// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn framebuffer_blit<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var canvas = document.createElement('canvas');
        canvas.width = canvas.height = 4;
        var gl = canvas.getContext('webgl2',{premultipliedAlpha:false,preserveDrawingBuffer:true});
        var old = __createWebGLContext(4,4,1);
        var a = gl.COLOR_ATTACHMENT0, c = gl.COLOR_BUFFER_BIT, n = gl.NEAREST;
        var f = gl.FRAMEBUFFER, r = gl.READ_FRAMEBUFFER, d = gl.DRAW_FRAMEBUFFER;
        function check(ok, label) { if (!ok) throw new Error(label); }
        function error(expected, label) {
          var got = gl.getError();
          check(got === expected, label + ': GL error ' + got + ', expected ' + expected);
        }
        function texture(slot, size, internal=gl.RGBA8, data=null) {
          var t = gl.createTexture();
          var type = internal === gl.RGBA32I ? gl.INT : internal === gl.RGBA32UI ? gl.UNSIGNED_INT : gl.UNSIGNED_BYTE;
          gl.bindTexture(gl.TEXTURE_2D,t);
          gl.texImage2D(gl.TEXTURE_2D,0,internal,size,size,0,
            type === gl.UNSIGNED_BYTE ? gl.RGBA : gl.RGBA_INTEGER,type,data);
          gl.framebufferTexture2D(f,a+slot,gl.TEXTURE_2D,t,0);
          return t;
        }
        function pixel(x,y,expected,label,type=gl.UNSIGNED_BYTE) {
          var got = type === gl.INT ? new Int32Array(4) :
            type === gl.UNSIGNED_INT ? new Uint32Array(4) : new Uint8Array(4);
          gl.readPixels(x,y,1,1,type === gl.UNSIGNED_BYTE ? gl.RGBA : gl.RGBA_INTEGER,type,got);
          error(0,label);
          check(String(got) === String(expected),label+': '+got+' != '+expected);
        }
        function blit(s,t,mask=c,filter=n) { gl.blitFramebuffer(...s,...t,mask,filter); }
        var red=[255,0,0,255], blue=[0,0,255,255], green=[0,255,0,255];
        var white=[255,255,255,255], zero=[0,0,0,0], full=[0,0,4,4], small=[0,0,2,2];
        check(old.blitFramebuffer === undefined,'WebGL1 blit must not appear');
        var input=gl.createFramebuffer();
        gl.bindFramebuffer(f,input);
        var image=texture(1,2,gl.RGBA8,new Uint8Array([...red,...blue,...green,255,255,0,255]));
        gl.readBuffer(a+1);
        gl.bindFramebuffer(d,null);
        gl.clearColor(1,1,1,1);
        gl.clear(c);
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0,0,4,3);
        gl.colorMask(false,false,false,false);
        gl.viewport(0,0,0,0);
        blit(small,[4,0,0,4]);
        error(0,'FBO to default, x reversed and scissored');
        gl.bindFramebuffer(r,null);
        pixel(0,0,blue,'reversed bottom left');
        pixel(3,0,red,'reversed bottom right');
        pixel(3,2,green,'display upper row came from FBO GL upper row');
        pixel(3,3,white,'outside scissor stayed white');
        var snapshot = document.createElement('canvas');
        snapshot.width = snapshot.height = 4;
        var painter = snapshot.getContext('2d');
        painter.drawImage(canvas,0,0);
        check(String(painter.getImageData(3,0,1,1).data) === String(white),'physical top stayed white');
        check(String(painter.getImageData(3,1,1,1).data) === String(green),'physical second row is green');
        check(String(painter.getImageData(3,3,1,1).data) === String(red),'physical bottom is red');
        gl.disable(gl.SCISSOR_TEST);
        gl.colorMask(true,true,true,true);

        var output=gl.createFramebuffer();
        gl.bindFramebuffer(f,output);
        texture(0,4); texture(2,4);
        gl.drawBuffers([a,gl.NONE,a+2]);
        gl.bindFramebuffer(r,null);
        blit(full,[0,4,4,0]);
        error(0,'default to sparse FBO, y reversed');
        gl.bindFramebuffer(r,output);
        for (var slot of [a,a+2]) {
          gl.readBuffer(slot);
          pixel(3,3,red,'both draw buffers received reflected red');
          pixel(3,0,white,'both draw buffers received reflected top');
        }
        gl.bindFramebuffer(r,input);
        gl.drawBuffers([a]);
        blit([-2,0,2,2],[0,0,4,2]);
        gl.bindFramebuffer(r,output);
        gl.readBuffer(a);
        pixel(0,0,white,'clipped source did not write destination left');
        pixel(2,0,red,'clipping retained original source mapping');
        pixel(3,0,blue,'clipping retained final source texel');
        gl.readBuffer(a+2);
        pixel(3,0,white,'disabled draw buffer retained content');

        gl.bindFramebuffer(f,input);
        gl.framebufferTexture2D(f,a,gl.TEXTURE_2D,image,0);
        gl.framebufferTexture2D(f,a+1,gl.TEXTURE_2D,null,0);
        gl.readBuffer(a);
        blit(small,[2,2,4,4]);
        error(gl.INVALID_OPERATION,'same physical image aliases even disjoint rectangles');
        gl.bindFramebuffer(r,null);
        blit(small,small,8);
        error(gl.INVALID_VALUE,'unknown mask');
        blit(small,small,c,0);
        error(gl.INVALID_ENUM,'unknown filter');
        gl.readBuffer(gl.NONE);
        blit(small,small);
        error(gl.INVALID_OPERATION,'no selected read color image');
        gl.bindFramebuffer(r,gl.createFramebuffer());
        blit(small,small);
        error(gl.INVALID_FRAMEBUFFER_OPERATION,'incomplete read framebuffer');

        gl.bindFramebuffer(f,input);
        var extremes=[-2147483648,2147483647,-1193022,977231];
        texture(0,2,gl.RGBA32I,new Int32Array([...extremes,...extremes,...extremes,...extremes]));
        gl.bindFramebuffer(f,output);
        texture(0,4,gl.RGBA32I);
        gl.drawBuffers([a,gl.NONE,a+2]);
        gl.bindFramebuffer(r,input);
        blit(small,full);
        error(gl.INVALID_OPERATION,'one incompatible color slot rejects entire blit');
        gl.bindFramebuffer(r,output);
        gl.readBuffer(a);
        pixel(1,1,zero,'invalid blit did not write earlier compatible slot',gl.INT);
        gl.drawBuffers([a,gl.NONE,gl.NONE]);
        gl.bindFramebuffer(r,input);
        blit(small,full,c,gl.LINEAR);
        error(gl.INVALID_OPERATION,'integer rejects linear');
        blit(small,full);
        error(0,'nearest signed transfer');
        gl.bindFramebuffer(r,output);
        pixel(3,3,extremes,'signed blit is bit exact',gl.INT);

        var unsigned=[4294967295,3999999827,2147483649,5];
        gl.bindFramebuffer(f,input);
        texture(0,2,gl.RGBA32UI,new Uint32Array([...unsigned,...unsigned,...unsigned,...unsigned]));
        gl.bindFramebuffer(r,input);
        gl.bindFramebuffer(d,output);
        blit(small,full);
        error(gl.INVALID_OPERATION,'unsigned source rejects signed target');
        gl.bindFramebuffer(f,output);
        pixel(1,1,extremes,'wrong signedness preserves target',gl.INT);
        texture(0,4,gl.RGBA32UI);
        gl.bindFramebuffer(r,input);
        blit(small,full);
        error(0,'nearest unsigned transfer');
        gl.bindFramebuffer(r,output);
        pixel(3,3,unsigned,'unsigned blit is bit exact',gl.UNSIGNED_INT);

        for (var target of [gl.TEXTURE_3D,gl.TEXTURE_2D_ARRAY]) {
          var volume = gl.createTexture();
          gl.bindTexture(target,volume);
          gl.texStorage3D(target,1,gl.RGBA8,2,2,2);
          gl.texSubImage3D(target,0,0,0,0,2,2,2,gl.RGBA,gl.UNSIGNED_BYTE,
            new Uint8Array([...red,...blue,...green,...white,...zero,...zero,...zero,...zero]));
          var first = gl.createFramebuffer(), second = gl.createFramebuffer();
          gl.bindFramebuffer(r,first);
          gl.framebufferTextureLayer(r,a,volume,0,0);
          gl.bindFramebuffer(d,second);
          gl.framebufferTextureLayer(d,a,volume,0,1);
          error(0,'attachment layers allocated');
          blit(small,[0,2,2,0]);
          error(0,'one immutable native layer blits to another');
          pixel(0,0,red,'source layer retained its original bottom');
          gl.bindFramebuffer(r,second);
          pixel(0,0,green,'target layer got reflected top');
          pixel(0,1,red,'target layer got reflected bottom');
          blit(small,small);
          error(gl.INVALID_OPERATION,'same exact layer rejected');
        }
        "#,
    );
}

fn framebuffer_aspect_blit<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = __createWebGLContext(4,2,2);
        function check(ok,label) { if (!ok) throw new Error(label); }
        function error(expected,label) {
          var got=gl.getError();
          check(got === expected,label+': '+got+' != '+expected);
        }
        var f=gl.FRAMEBUFFER, r=gl.READ_FRAMEBUFFER, d=gl.DRAW_FRAMEBUFFER;
        var ds=gl.DEPTH_STENCIL_ATTACHMENT, rb=gl.RENDERBUFFER;
        function image(depth,stencil,standalone=false) {
          var target=gl.createFramebuffer();
          gl.bindFramebuffer(f,target);
          gl.bindRenderbuffer(rb,gl.createRenderbuffer());
          gl.renderbufferStorage(rb,gl.RGBA8,4,2);
          gl.framebufferRenderbuffer(f,gl.COLOR_ATTACHMENT0,rb,gl.getParameter(gl.RENDERBUFFER_BINDING));
          gl.bindRenderbuffer(rb,gl.createRenderbuffer());
          gl.renderbufferStorage(rb,standalone ? gl.STENCIL_INDEX8 : gl.DEPTH24_STENCIL8,4,2);
          gl.framebufferRenderbuffer(f,standalone ? gl.STENCIL_ATTACHMENT : ds,rb,
            gl.getParameter(gl.RENDERBUFFER_BINDING));
          check(gl.checkFramebufferStatus(f) === gl.FRAMEBUFFER_COMPLETE,'aspect framebuffer complete');
          if (standalone) gl.clearBufferiv(gl.STENCIL,0,new Int32Array([stencil]));
          else gl.clearBufferfi(gl.DEPTH_STENCIL,0,depth,stencil);
          error(0,'initialize aspects');
          return target;
        }
        var input=image(0.75,21), output=image(0.25,6);
        var standaloneInput=image(0,161,true), standaloneOutput=image(0,3,true);
        gl.bindFramebuffer(r,input);
        gl.bindFramebuffer(d,output);
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0,0,2,2);
        gl.depthMask(false);
        gl.stencilMask(0);
        gl.blitFramebuffer(0,0,4,2,0,0,4,2,gl.DEPTH_BUFFER_BIT,gl.NEAREST);
        error(0,'depth-only upload crosses native read-only stencil');
        gl.scissor(2,0,2,2);
        gl.blitFramebuffer(0,0,4,2,0,0,4,2,gl.STENCIL_BUFFER_BIT,gl.NEAREST);
        error(0,'stencil-only upload crosses native read-only depth');
        gl.disable(gl.SCISSOR_TEST);
        gl.blitFramebuffer(0,0,4,2,0,0,4,2,gl.DEPTH_BUFFER_BIT,gl.LINEAR);
        error(gl.INVALID_OPERATION,'non-nearest aspect filter rejected');
        var incompatible = gl.createFramebuffer();
        gl.bindFramebuffer(d,incompatible);
        var depth16 = gl.createRenderbuffer();
        gl.bindRenderbuffer(rb,depth16);
        gl.renderbufferStorage(rb,gl.DEPTH_COMPONENT16,4,2);
        gl.framebufferRenderbuffer(d,gl.DEPTH_ATTACHMENT,rb,depth16);
        gl.blitFramebuffer(0,0,4,2,0,0,4,2,gl.DEPTH_BUFFER_BIT,gl.NEAREST);
        error(gl.INVALID_OPERATION,'different depth formats cannot blit');
        gl.bindFramebuffer(r,standaloneInput);
        gl.bindFramebuffer(d,standaloneOutput);
        gl.blitFramebuffer(0,0,4,2,0,0,4,2,gl.STENCIL_BUFFER_BIT,gl.NEAREST);
        error(0,'standalone stencil blit');

        var p=gl.createProgram();
        function stage(type,code) {
          var s=gl.createShader(type);
          gl.shaderSource(s,'#version 300 es\n'+code);
          gl.compileShader(s);
          check(gl.getShaderParameter(s,gl.COMPILE_STATUS),gl.getShaderInfoLog(s));
          gl.attachShader(p,s);
        }
        stage(gl.VERTEX_SHADER,'layout(location=0) in vec2 a; void main(){gl_Position=vec4(a,0.0,1.0);}');
        stage(gl.FRAGMENT_SHADER,'precision highp float; uniform vec4 color; out vec4 dst; void main(){dst=color;}');
        gl.linkProgram(p);
        check(gl.getProgramParameter(p,gl.LINK_STATUS),gl.getProgramInfoLog(p));
        gl.useProgram(p);
        gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);
        gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);
        gl.enableVertexAttribArray(0);
        gl.viewport(0,0,4,2);
        gl.enable(gl.STENCIL_TEST);
        var loc=gl.getUniformLocation(p,'color');
        function draw(compare,stencil,color) {
          gl.depthFunc(compare);
          gl.stencilFunc(gl.EQUAL,stencil,255);
          gl.uniform4f(loc,...color);
          gl.drawArrays(gl.TRIANGLES,0,3);
          error(0,'depth/stencil-controlled draw');
        }
        function pixel(x,expected,label) {
          var got=new Uint8Array(4);
          gl.readPixels(x,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,got);
          error(0,label);
          check(String(got) === String(expected),label+': '+got);
        }
        gl.bindFramebuffer(f,output);
        gl.enable(gl.DEPTH_TEST);
        draw(gl.LESS,6,[1,0,0,1]);
        draw(gl.GREATER,21,[0,1,0,1]);
        pixel(0,[255,0,0,255],'left transferred depth, original stencil');
        pixel(3,[0,255,0,255],'right transferred stencil, original depth');
        gl.bindFramebuffer(f,standaloneOutput);
        gl.disable(gl.DEPTH_TEST);
        draw(gl.ALWAYS,161,[0,0,1,1]);
        pixel(2,[0,0,255,255],'standalone native stencil bits');
        "#,
    );
}

#[test]
fn framebuffer_blit_routing_and_aspects_bole() {
    framebuffer_blit::<BoaEngine>();
    framebuffer_aspect_blit::<BoaEngine>();
}

#[test]
fn framebuffer_blit_routing_and_aspects_vano() {
    framebuffer_blit::<NovaEngine>();
    framebuffer_aspect_blit::<NovaEngine>();
}
