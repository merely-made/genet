// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn bole_framebuffer_uploads_from_pixel_unpack_buffer() {
    unpack_buffer_pixels::<BoaEngine>();
}

#[test]
fn vano_framebuffer_uploads_from_pixel_unpack_buffer() {
    unpack_buffer_pixels::<NovaEngine>();
}

fn unpack_buffer_pixels<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = document.createElement('canvas').getContext('webgl2');
        var framebuffer = gl.createFramebuffer(), texture = gl.createTexture(), buffer = gl.createBuffer();
        function require(ok, note) { if (!ok) throw new Error(note); }
        function error(expected, note) {
          var actual = gl.getError();
          require(actual === expected, note + ': ' + actual + ' != ' + expected);
        }
        require(framebuffer instanceof WebGLFramebuffer && !gl.isFramebuffer(framebuffer), 'brand before bind');
        gl.bindFramebuffer(gl.READ_FRAMEBUFFER, framebuffer);
        require(gl.isFramebuffer(framebuffer), 'brand after bind');
        require(gl.getParameter(gl.FRAMEBUFFER_BINDING) === null, 'no draw binding');
        require(gl.getParameter(gl.READ_FRAMEBUFFER_BINDING) === framebuffer, 'read wrapper identity');
        require(gl.checkFramebufferStatus(gl.READ_FRAMEBUFFER) === gl.FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT,
          'empty framebuffer');
        gl.bindTexture(gl.TEXTURE_2D, texture);
        function upload(source) {
          gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 1, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);
        }
        upload(0);
        error(gl.INVALID_OPERATION, 'offset overload requires PBO');
        gl.bindBuffer(gl.PIXEL_UNPACK_BUFFER, buffer);
        require(gl.getParameter(gl.PIXEL_UNPACK_BUFFER_BINDING) === buffer, 'buffer wrapper identity');
        gl.bufferData(gl.PIXEL_UNPACK_BUFFER,
          new Uint8Array([0,0,0,0, 255,0,0,255, 0,255,0,255, 0,0,255,255]), gl.STATIC_DRAW);
        upload(4);
        gl.framebufferTexture2D(gl.READ_FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
        require(gl.checkFramebufferStatus(gl.READ_FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE, 'attached framebuffer');
        var pixels = new Uint8Array(8);
        function read(expected) {
          gl.readPixels(0, 0, 1, 2, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
          error(gl.NO_ERROR, 'read');
          require(String(pixels) === expected, 'read order: ' + pixels);
        }
        read('255,0,0,255,0,255,0,255');
        upload(12);
        error(gl.INVALID_OPERATION, 'not enough bytes after offset');
        upload(-1);
        error(gl.INVALID_VALUE, 'negative offset');
        upload(new Uint8Array(8));
        error(gl.INVALID_OPERATION, 'client array with PBO bound');
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
        upload(4);
        error(gl.INVALID_OPERATION, 'PBO disallows unpack flip');
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
        read('255,0,0,255,0,255,0,255');
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, 12);
        read('255,0,0,255,0,0,255,255');
        var foreign = document.createElement('canvas').getContext('webgl2').createFramebuffer();
        gl.bindFramebuffer(gl.READ_FRAMEBUFFER, foreign);
        error(gl.INVALID_OPERATION, 'foreign framebuffer');
        require(gl.getParameter(gl.READ_FRAMEBUFFER_BINDING) === framebuffer, 'failed bind preserves state');
        gl.deleteBuffer(buffer);
        require(gl.getParameter(gl.PIXEL_UNPACK_BUFFER_BINDING) === null, 'buffer deletion unbinds');
        gl.deleteFramebuffer(framebuffer);
        require(!gl.isFramebuffer(framebuffer), 'deleted framebuffer invalidated');
        require(gl.getParameter(gl.READ_FRAMEBUFFER_BINDING) === null, 'framebuffer deletion unbinds');
        error(gl.NO_ERROR, 'end of test');
        "#,
    );
}

#[test]
fn bole_framebuffer_invalidation_and_layer_identity() {
    invalidation_and_layers::<BoaEngine>();
}

#[test]
fn vano_framebuffer_invalidation_and_layer_identity() {
    invalidation_and_layers::<NovaEngine>();
}

fn invalidation_and_layers<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = document.createElement('canvas').getContext('webgl2');
        var old = document.createElement('canvas').getContext('webgl');
        var fb = gl.createFramebuffer(), limit = gl.COLOR_ATTACHMENT0 + gl.getParameter(gl.MAX_COLOR_ATTACHMENTS);
        function check(ok, note) { if (!ok) throw new Error(note); }
        function error(expected, note) {
          var actual = gl.getError();
          check(actual === expected, note + ': ' + actual + ' != ' + expected);
        }
        function typeError(call, note) {
          var rejected = false;
          try { call(); } catch(e) { rejected = e instanceof TypeError; }
          check(rejected, note);
        }
        check(!old.invalidateFramebuffer && !old.invalidateSubFramebuffer, 'WebGL 2 only');
        typeError(function() { gl.invalidateFramebuffer(gl.FRAMEBUFFER); }, 'missing attachments');
        typeError(function() { gl.invalidateFramebuffer(gl.FRAMEBUFFER, null); }, 'invalid sequence');
        typeError(function() { gl.invalidateSubFramebuffer(gl.FRAMEBUFFER, [], 0, 0, 1); }, 'missing height');
        typeError(function() { gl.invalidateFramebuffer.call(old, gl.FRAMEBUFFER, []); }, 'receiver');
        error(gl.NO_ERROR, 'binding errors stay outside GL');

        gl.bindFramebuffer(gl.READ_FRAMEBUFFER, fb);
        gl.invalidateFramebuffer(gl.FRAMEBUFFER, [gl.COLOR, gl.DEPTH, gl.STENCIL]);
        gl.invalidateSubFramebuffer(gl.DRAW_FRAMEBUFFER, [gl.COLOR], -2, -1, 0, 5);
        gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, new Uint32Array([gl.COLOR_ATTACHMENT0, limit - 1]));
        gl.invalidateSubFramebuffer(gl.READ_FRAMEBUFFER, [gl.DEPTH_ATTACHMENT, gl.STENCIL_ATTACHMENT], -1, -2, 5, 0);
        gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, [gl.DEPTH_STENCIL_ATTACHMENT]);
        error(gl.NO_ERROR, 'split bindings, absent images and zero-size rectangles');
        gl.invalidateFramebuffer(gl.RENDERBUFFER, []);
        error(gl.INVALID_ENUM, 'invalid target even with empty list');
        gl.invalidateFramebuffer(gl.FRAMEBUFFER, [gl.COLOR, gl.COLOR_ATTACHMENT0]);
        error(gl.INVALID_ENUM, 'user attachment on default draw');
        gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, [gl.COLOR]);
        error(gl.INVALID_ENUM, 'default attachment on user read');
        gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, [limit, gl.BACK]);
        error(gl.INVALID_OPERATION, 'slot outside limit first');
        gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, [gl.BACK, limit]);
        error(gl.INVALID_ENUM, 'unknown attachment first');
        gl.invalidateSubFramebuffer(gl.FRAMEBUFFER, [], 0, 0, -1, 1);
        error(gl.INVALID_VALUE, 'negative width with empty list');
        gl.invalidateSubFramebuffer(gl.READ_FRAMEBUFFER, [limit], 0, 0, 1, -1);
        error(gl.INVALID_VALUE, 'negative height before attachment validation');
        check(gl.getParameter(gl.READ_FRAMEBUFFER_BINDING) === fb &&
              gl.getParameter(gl.DRAW_FRAMEBUFFER_BINDING) === null, 'bindings preserved');

        gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
        function depthStencil() {
          var texture = gl.createTexture();
          gl.bindTexture(gl.TEXTURE_2D_ARRAY, texture);
          gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.DEPTH24_STENCIL8, 1, 1, 2, 0,
                        gl.DEPTH_STENCIL, gl.UNSIGNED_INT_24_8, new Uint32Array([0, 1]));
          return texture;
        }
        function combined(pname) {
          return gl.getFramebufferAttachmentParameter(gl.FRAMEBUFFER, gl.DEPTH_STENCIL_ATTACHMENT, pname);
        }
        var texture = depthStencil();
        gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, texture, 0, 0);
        gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.STENCIL_ATTACHMENT, texture, 0, 0);
        check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE, 'same image');
        gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.STENCIL_ATTACHMENT, texture, 0, 1);
        gl.invalidateFramebuffer(gl.FRAMEBUFFER, [gl.DEPTH_ATTACHMENT]);
        check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_UNSUPPORTED, 'different images');
        check(combined(gl.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME) === texture &&
              combined(gl.FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE) === gl.TEXTURE, 'same object');
        error(gl.NO_ERROR, 'incomplete framebuffer hint and queries');
        gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.STENCIL_ATTACHMENT, depthStencil(), 0, 0);
        error(gl.NO_ERROR, 'replace stencil');
        check(combined(gl.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME) === null, 'different objects');
        error(gl.INVALID_OPERATION, 'ambiguous name');

        gl.getExtension('WEBGL_lose_context').loseContext();
        gl.invalidateFramebuffer(gl.RENDERBUFFER, [gl.BACK]);
        gl.invalidateSubFramebuffer(gl.FRAMEBUFFER, [], 0, 0, -1, 1);
        error(gl.CONTEXT_LOST_WEBGL, 'loss');
        error(gl.NO_ERROR, 'lost invalidation is inert');
        "#,
    );
}
