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
