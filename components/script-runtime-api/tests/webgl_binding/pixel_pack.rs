// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn check_packed_pixels<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut runtime,
        r#"
      var gl = __createWebGLContext(2, 2, 2), old = __createWebGLContext(2, 2, 1);
      function check(ok, label) { if (!ok) throw new Error(label); }
      function error(expected, operation) {
        operation();
        var actual = gl.getError();
        check(actual === expected, 'GL error ' + actual + ', expected ' + expected);
      }
      function equal(actual, expected, label) {
        check(actual.join(',') === expected.join(','), label + ': ' + actual.join(','));
      }
      function readBuffer(target, length) {
        var bytes = new Uint8Array(length);
        gl.getBufferSubData(target, 0, bytes);
        return bytes;
      }
      function read(x, y, width, height, destination) {
        gl.readPixels(x, y, width, height, gl.RGBA, gl.UNSIGNED_BYTE, destination);
      }
      function solid(r, g, b) {
        gl.clearColor(r, g, b, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
      }
      check(old.copyBufferSubData === undefined && old.PIXEL_PACK_BUFFER === undefined &&
        old.getParameter(gl.PIXEL_PACK_BUFFER_BINDING) === null && old.getError() === old.INVALID_ENUM,
        'PIXEL_PACK_BUFFER and copies must not leak onto WebGL 1');
      check(old.getBufferParameter(gl.PIXEL_PACK_BUFFER, old.BUFFER_SIZE) === null &&
        old.getError() === old.INVALID_ENUM, 'WebGL 1 rejects WebGL 2 buffer targets');
      error(gl.INVALID_OPERATION, () => {
        check(gl.getBufferParameter(gl.PIXEL_PACK_BUFFER, gl.BUFFER_SIZE) === null, 'unbound query');
      });
      solid(1, 0, 0);
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(0, 1, 2, 1);
      solid(0, 0, 1);
      gl.disable(gl.SCISSOR_TEST);

      var pack = gl.createBuffer(), copy = gl.createBuffer();
      var sentinel = new Uint8Array(52).fill(0xa5);
      var red = [255,0,0,255], blue = [0,0,255,255];
      gl.bindBuffer(gl.PIXEL_PACK_BUFFER, pack);
      check(gl.getBufferParameter(gl.PIXEL_PACK_BUFFER, gl.BUFFER_SIZE) === 0 &&
        gl.getBufferParameter(gl.PIXEL_PACK_BUFFER, gl.BUFFER_USAGE) === gl.STATIC_DRAW,
        'binding with no store exposes default size and usage');
      gl.bufferData(gl.PIXEL_PACK_BUFFER, 53, gl.STREAM_DRAW);
      check(gl.getBufferParameter(gl.PIXEL_PACK_BUFFER, gl.BUFFER_SIZE) === 53,
        'size excludes native buffer padding');
      gl.bufferData(gl.PIXEL_PACK_BUFFER, sentinel, gl.STATIC_READ);
      error(gl.INVALID_VALUE, () => gl.bufferData(gl.PIXEL_PACK_BUFFER, null, gl.DYNAMIC_COPY));
      check(gl.getBufferParameter(gl.PIXEL_PACK_BUFFER, gl.BUFFER_SIZE) === sentinel.length &&
        gl.getBufferParameter(gl.PIXEL_PACK_BUFFER, gl.BUFFER_USAGE) === gl.STATIC_READ,
        'failed reallocation leaves logical size and usage unchanged');
      check(gl.getParameter(gl.PIXEL_PACK_BUFFER_BINDING) === pack, 'buffer wrapper identity');
      gl.pixelStorei(gl.PACK_ALIGNMENT, 8);
      gl.pixelStorei(gl.PACK_ROW_LENGTH, 3);
      gl.pixelStorei(gl.PACK_SKIP_ROWS, 1);
      gl.pixelStorei(gl.PACK_SKIP_PIXELS, 1);
      check(gl.getParameter(gl.PACK_ROW_LENGTH) === 3 && gl.getParameter(gl.PACK_SKIP_ROWS) === 1 &&
        gl.getParameter(gl.PACK_SKIP_PIXELS) === 1, 'pack parameters');
      error(gl.NO_ERROR, () => read(0, 0, 1, 2, 4));
      var expected = sentinel.slice();
      expected.set(red, 24);
      expected.set(blue, 40);
      equal(readBuffer(gl.PIXEL_PACK_BUFFER, 52), expected, 'direct pack uses GL row order');
      error(gl.NO_ERROR, () => read(0, 0, 1, 2, 1));
      expected.set(red, 21);
      expected.set(blue, 37);
      equal(readBuffer(gl.PIXEL_PACK_BUFFER, 52), expected, 'unaligned pack preserves neighbor bytes');
      error(gl.INVALID_OPERATION, () => read(0, 0, 1, 2, new Uint8Array(52)));
      error(gl.INVALID_OPERATION, () => read(0, 0, 1, 2, 14));
      error(gl.INVALID_VALUE, () => read(0, 0, 1, 2, -1));
      error(gl.NO_ERROR, () => read(-2, 0, 1, 2, 4));
      equal(readBuffer(gl.PIXEL_PACK_BUFFER, 52), expected, 'invalid and clipped reads do not write');
      error(gl.NO_ERROR, () => read(-1, 0, 2, 2, 4));
      expected.set(red, 28);
      expected.set(blue, 44);
      equal(readBuffer(gl.PIXEL_PACK_BUFFER, 52), expected, 'horizontal clipping preserves out-of-bounds pixels');

      gl.bindBuffer(gl.COPY_WRITE_BUFFER, copy);
      gl.bufferData(gl.COPY_WRITE_BUFFER, sentinel, gl.STATIC_READ);
      var copyRange = (source, destination, start, end, size) =>
        gl.copyBufferSubData(source, destination, start, end, size);
      var packTarget = gl.PIXEL_PACK_BUFFER, copyTarget = gl.COPY_WRITE_BUFFER;
      error(gl.NO_ERROR, () => copyRange(packTarget, copyTarget, 24, 4, 8));
      var copied = sentinel.slice();
      copied.set(expected.subarray(24, 32), 4);
      error(gl.NO_ERROR, () => copyRange(packTarget, copyTarget, 21, 3, 4));
      copied.set(expected.subarray(21, 25), 3);
      error(gl.NO_ERROR, () => copyRange(copyTarget, copyTarget, 3, 17, 5));
      copied.set(copied.slice(3, 8), 17);
      error(gl.INVALID_VALUE, () => copyRange(copyTarget, copyTarget, 17, 19, 5));
      error(gl.INVALID_VALUE, () => copyRange(packTarget, copyTarget, 51, 0, 2));
      error(gl.INVALID_VALUE, () => copyRange(packTarget, copyTarget, 0, 51, 2));
      error(gl.INVALID_VALUE, () => copyRange(packTarget, copyTarget, -1, 0, 1));
      error(gl.NO_ERROR, () => copyRange(copyTarget, copyTarget, 52, 52, 0));
      var index = gl.createBuffer();
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, index);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, 8, gl.STATIC_DRAW);
      error(gl.INVALID_OPERATION, () => copyRange(gl.ELEMENT_ARRAY_BUFFER, copyTarget, 0, 0, 4));
      equal(readBuffer(copyTarget, 52), copied, 'only successful GPU and byte copies changed the destination');
      gl.bindBuffer(gl.COPY_READ_BUFFER, gl.createBuffer());
      error(gl.NO_ERROR, () => copyRange(gl.COPY_READ_BUFFER, copyTarget, 0, 52, 0));
      error(gl.INVALID_VALUE, () => copyRange(gl.COPY_READ_BUFFER, copyTarget, 0, 0, 1));

      gl.pixelStorei(gl.PACK_ROW_LENGTH, 0);
      gl.pixelStorei(gl.PACK_SKIP_ROWS, 0);
      gl.pixelStorei(gl.PACK_SKIP_PIXELS, 0);
      gl.pixelStorei(gl.PACK_ALIGNMENT, 4);
      var image = gl.createTexture(), fb = gl.createFramebuffer();
      gl.bindTexture(gl.TEXTURE_2D, image);
      var fboRows = new Uint8Array([0,255,0,255, 255,0,255,255]);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 1, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, fboRows);
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, fb);
      gl.framebufferTexture2D(gl.READ_FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, image, 0);
      error(gl.NO_ERROR, () => read(0, 0, 1, 2, 0));
      equal(readBuffer(packTarget, 52).slice(0, 8), fboRows, 'FBO GL row zero is physical row zero');
      gl.deleteBuffer(pack);
      check(gl.getParameter(gl.PIXEL_PACK_BUFFER_BINDING) === null, 'deleting pack binding detaches it');
      error(gl.INVALID_OPERATION, () => read(0, 0, 1, 2, 0));
      var backing = new Uint8Array(14).fill(0xa5);
      var view = new Uint8ClampedArray(backing.buffer, 2, 10);
      error(gl.NO_ERROR, () => read(0, 0, 1, 2, view));
      equal(backing, [165,165, ...fboRows, 165,165,165,165], 'dense read preserves bytes outside its view and rows');
      var client = new Uint8Array(12).fill(0xa5);
      error(gl.NO_ERROR, () => gl.readPixels(0, 0, 1, 2, gl.RGBA, gl.UNSIGNED_BYTE, client, 2));
      equal(client, [165,165, ...fboRows, 165,165], 'client destination element offset');
      error(gl.INVALID_OPERATION, () => gl.readPixels(0, 0, 1, 2, gl.RGBA, gl.UNSIGNED_BYTE, client, -1));
        "#,
    );
}

#[test]
fn packed_pixels_bole() {
    check_packed_pixels::<BoaEngine>();
}

#[test]
fn packed_pixels_vano() {
    check_packed_pixels::<NovaEngine>();
}
