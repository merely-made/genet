// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn depth_images_are_rendered_and_sampled<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut runtime,
        r#"
      var gl = __createWebGLContext(2, 2, 2), old = __createWebGLContext(2, 2, 1);
      function check(ok, label) { if (!ok) throw new Error(label); }
      function error(expected, label) {
        var actual = gl.getError();
        check(actual === expected, label + ': GL error ' + actual + ', expected ' + expected);
      }
      function shader(kind, source) {
        var shader = gl.createShader(kind);
        gl.shaderSource(shader, '#version 300 es\n' + source);
        gl.compileShader(shader);
        check(gl.getShaderParameter(shader, gl.COMPILE_STATUS), gl.getShaderInfoLog(shader));
        return shader;
      }
      function program(source) {
        var program = gl.createProgram();
        gl.attachShader(program, shader(gl.VERTEX_SHADER, 'layout(location=0) in vec2 p; out vec2 uv; ' +
          'void main(){ gl_Position=vec4(p,0.0,1.0); uv=p*0.5+0.5; }'));
        gl.attachShader(program, shader(gl.FRAGMENT_SHADER,
          'precision highp float; in vec2 uv; out vec4 color; ' + source));
        gl.linkProgram(program);
        check(gl.getProgramParameter(program, gl.LINK_STATUS), gl.getProgramInfoLog(program));
        return program;
      }
      function draw(p) { gl.useProgram(p); gl.drawArrays(gl.TRIANGLES, 0, 3); }
      function tex(target) {
        var texture = gl.createTexture();
        gl.bindTexture(target, texture);
        gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        gl.texParameteri(target, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(target, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        return texture;
      }
      function pixel(x, y, red, label) {
        var rgba = new Uint8Array(4);
        gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
        check(Math.abs(rgba[0] - red) <= 1 && rgba[3] === 255, label + ': ' + rgba.join(','));
      }
      function attach(slot, texture, level) {
        gl.framebufferTexture2D(gl.FRAMEBUFFER, slot, gl.TEXTURE_2D, texture, level);
      }
      function attached(slot, pname) {
        return gl.getFramebufferAttachmentParameter(gl.FRAMEBUFFER, slot, pname);
      }
      var VERTEX = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, VERTEX);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
      gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
      gl.enableVertexAttribArray(0);
      var white = program('void main(){ color=vec4(1.0); }');
      var raw = program('uniform highp sampler2D depthImage; void main(){ color=vec4(texture(depthImage,uv).rrr,1.0); }');
      var shadow = program('uniform highp sampler2DShadow depthImage; ' +
        'void main(){ float v=texture(depthImage,vec3(uv,0.5)); color=vec4(v,v,v,1.0); }');
      var arrayProgram = program('uniform highp sampler2DArray depthImage; uniform float layer; ' +
        'void main(){ color=vec4(texture(depthImage,vec3(uv,layer)).rrr,1.0); }');

      var color = tex(gl.TEXTURE_2D);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 2, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
      var packed = tex(gl.TEXTURE_2D);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.DEPTH24_STENCIL8, 2, 2, 0, gl.DEPTH_STENCIL, gl.UNSIGNED_INT_24_8,
        new Uint32Array([0x4000005a,0x40000000,0xc000005a,0xc0000000]));
      error(gl.NO_ERROR, 'packed upload');
      var unpack = gl.createBuffer();
      gl.bindBuffer(gl.PIXEL_UNPACK_BUFFER, unpack);
      gl.bufferData(gl.PIXEL_UNPACK_BUFFER, new Uint32Array([0xffffffff,0xc000005a]), gl.STATIC_DRAW);
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 1, 1, 1, 1, gl.DEPTH_STENCIL, gl.UNSIGNED_INT_24_8, 4);
      gl.bindBuffer(gl.PIXEL_UNPACK_BUFFER, null);
      error(gl.NO_ERROR, 'packed PBO subimage');
      gl.generateMipmap(gl.TEXTURE_2D);
      error(gl.INVALID_OPERATION, 'depth mipmaps must be provided, not generated');
      var framebuffer = gl.createFramebuffer();
      gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
      attach(gl.COLOR_ATTACHMENT0, color, 0);
      attach(gl.DEPTH_STENCIL_ATTACHMENT, packed, 0);
      check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE, 'depth/stencil texture completeness');
      check(attached(gl.DEPTH_ATTACHMENT, gl.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME) === packed &&
        attached(gl.STENCIL_ATTACHMENT, gl.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME) === packed &&
        attached(gl.DEPTH_ATTACHMENT, gl.FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE) === 24 &&
        attached(gl.STENCIL_ATTACHMENT, gl.FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE) === 8 &&
        attached(gl.STENCIL_ATTACHMENT, gl.FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE) === gl.UNSIGNED_INT, 'paired queries');
      gl.clearColor(0, 0, 0, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.enable(gl.STENCIL_TEST);
      gl.stencilFunc(gl.EQUAL, 0x5a, 255);
      draw(white);
      error(gl.NO_ERROR, 'testing uploaded stencil');
      pixel(0, 0, 255, 'stencil value from packed bytes');
      pixel(1, 0, 0, 'other packed stencil value rejected drawing');
      pixel(1, 1, 255, 'PBO subimage updated just the selected packed texel');

      gl.disable(gl.STENCIL_TEST);
      draw(raw);
      error(gl.INVALID_OPERATION, 'same attached depth image with depth test disabled');
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      draw(raw);
      error(gl.NO_ERROR, 'ordinary depth sampler');
      pixel(0, 0, 64, 'uploaded depth physical row zero');
      pixel(0, 1, 191, 'uploaded depth physical row one');

      gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(0, 0, 2, 1);
      gl.clearDepth(0.375);
      gl.clear(gl.DEPTH_BUFFER_BIT);
      gl.disable(gl.SCISSOR_TEST);
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      draw(raw);
      pixel(0, 0, 96, 'ordinary sampler sees new FBO depth');
      pixel(0, 1, 191, 'scissor did not change other GL row');
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_FUNC, gl.LESS);
      draw(shadow);
      error(gl.NO_ERROR, 'comparison sampler');
      pixel(0, 0, 0, 'LESS excludes shallower stored depth');
      pixel(0, 1, 255, 'LESS accepts deeper texel');
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_FUNC, gl.GREATER);
      draw(shadow);
      pixel(0, 1, 0, 'changed native comparison function');

      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_MODE, gl.NONE);
      gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
      attach(gl.COLOR_ATTACHMENT0, null, 0);
      gl.clearDepth(1);
      gl.clear(gl.DEPTH_BUFFER_BIT);
      gl.enable(gl.DEPTH_TEST);
      draw(white);
      error(gl.NO_ERROR, 'raster depth-only texture framebuffer');
      attach(gl.COLOR_ATTACHMENT0, color, 0);
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.disable(gl.DEPTH_TEST);
      draw(raw);
      pixel(0, 0, 128, 'sampler sees raster output from a depth-only framebuffer');

      var mip = tex(gl.TEXTURE_2D);
      gl.texStorage2D(gl.TEXTURE_2D, 2, gl.DEPTH_COMPONENT16, 4, 4);
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 4, 4, gl.DEPTH_COMPONENT, gl.UNSIGNED_SHORT, new Uint16Array(16).fill(0x8000));
      gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
      attach(gl.DEPTH_STENCIL_ATTACHMENT, null, 0);
      attach(gl.DEPTH_ATTACHMENT, mip, 1);
      draw(raw);
      error(gl.NO_ERROR, 'non-mip filter excludes attached mip 1');
      pixel(0, 0, 128, 'mip zero still sampled');
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST_MIPMAP_NEAREST);
      draw(raw);
      error(gl.INVALID_OPERATION, 'mip sampler includes attached mip 1');

      var layers = tex(gl.TEXTURE_2D_ARRAY);
      gl.texStorage3D(gl.TEXTURE_2D_ARRAY, 1, gl.DEPTH_COMPONENT32F, 2, 2, 2);
      gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, 0, 2, 2, 2, gl.DEPTH_COMPONENT, gl.FLOAT,
        new Float32Array([.125,.125,.125,.125,.5,.5,.5,.5]));
      gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, layers, 0, 1);
      check(attached(gl.DEPTH_ATTACHMENT, gl.FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER) === 1, 'array layer query');
      gl.clearDepth(0.625);
      gl.clear(gl.DEPTH_BUFFER_BIT);
      draw(arrayProgram);
      error(gl.INVALID_OPERATION, 'array sampler can access the attached layer');
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.useProgram(arrayProgram);
      var layer = gl.getUniformLocation(arrayProgram, 'layer');
      gl.uniform1f(layer, 0);
      draw(arrayProgram);
      pixel(0, 0, 32, 'other layer preserved');
      gl.uniform1f(layer, 1);
      draw(arrayProgram);
      pixel(0, 0, 159, 'layer sampled after FBO depth update');

      gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
      attach(gl.DEPTH_ATTACHMENT, old.createTexture(), 0);
      error(gl.INVALID_OPERATION, 'foreign depth texture');
      check(attached(gl.DEPTH_ATTACHMENT, gl.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME) === layers, 'foreign attachment unchanged');
      attach(gl.DEPTH_ATTACHMENT, color, 0);
      check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_INCOMPLETE_ATTACHMENT, 'color image cannot back depth');
      gl.clear(gl.DEPTH_BUFFER_BIT);
      error(gl.INVALID_FRAMEBUFFER_OPERATION, 'wrong aspect cannot reach native clear');
      tex(gl.TEXTURE_3D);
      gl.texStorage3D(gl.TEXTURE_3D, 1, gl.DEPTH_COMPONENT16, 2, 2, 2);
      error(gl.INVALID_OPERATION, 'depth storage is not supported for the 3D texture target');
      tex(gl.TEXTURE_2D);
      gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH32F_STENCIL8, 2, 2);
      error(gl.INVALID_OPERATION, '32-bit float with stencil needs the matching enabled device feature');
      check(old.getExtension('WEBGL_depth_texture') === null, 'WebGL 1 extension not advertised');
        "#,
    );
}

#[test]
fn depth_textures_bole() {
    depth_images_are_rendered_and_sampled::<BoaEngine>();
}

#[test]
fn depth_textures_vano() {
    depth_images_are_rendered_and_sampled::<NovaEngine>();
}
