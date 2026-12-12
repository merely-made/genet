// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn float_color<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function check(value, label) { if (!value) throw new Error(label); }
        var gl = document.createElement('canvas').getContext('webgl2');
        var tex = gl.createTexture(), target = gl.TEXTURE_2D;
        gl.bindTexture(target, tex);
        gl.texImage2D(target, 0, gl.RGBA16F, 1, 1, 0, gl.RGBA, gl.FLOAT, null);
        gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
        function attach(texture, status) {
          gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, target, texture, 0);
          check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === status, 'attachment ' + status);
        }
        attach(tex, gl.FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
        check(gl.getParameter(gl.IMPLEMENTATION_COLOR_READ_TYPE) === null &&
              gl.getError() === gl.INVALID_OPERATION, 'incomplete read framebuffer');
        check(gl.getExtension('EXT_color_buffer_half_float'), 'half extension');
        check(gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE, 'late activation');
        check(gl.getParameter(gl.IMPLEMENTATION_COLOR_READ_TYPE) === gl.FLOAT &&
              gl.getParameter(gl.IMPLEMENTATION_COLOR_READ_FORMAT) === gl.RGBA, 'float read pair');
        gl.clearBufferfv(gl.COLOR, 0, new Float32Array([-2, 0.5, 1000, 0.25]));
        function expectPixel(expected) {
          var p = new Float32Array(6);
          p[0] = p[5] = 42;
          gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, p, 1);
          check(gl.getError() === gl.NO_ERROR, 'float read');
          check(p.join(',') === expected, 'float pixel: ' + p);
        }
        expectPixel('42,-2,0.5,1000,0.25,42');
        gl.clearColor(-2, 0.5, 1000, 0.25);
        gl.clear(gl.COLOR_BUFFER_BIT);
        expectPixel('42,-2,0.5,1000,0.25,42');
        gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, new Uint32Array(4));
        check(gl.getError() === gl.INVALID_OPERATION, 'array kind');
        var dst = gl.createTexture();
        gl.bindTexture(target, dst);
        gl.copyTexImage2D(target, 0, gl.RG16F, 0, 0, 1, 1, 0);
        attach(dst, gl.FRAMEBUFFER_COMPLETE);
        expectPixel('42,-2,0.5,0,1,42');
        gl.bindTexture(target, tex);
        gl.copyTexImage2D(target, 0, gl.RGBA16F, 0, 0, 1, 1, 0);
        check(gl.getError() === gl.INVALID_OPERATION, 'cannot introduce missing channels');

        var one = document.createElement('canvas').getContext('webgl');
        check(!one.getExtension('EXT_color_buffer_float'), 'profile gate');
        check(one.getExtension('OES_texture_float'), 'float texture');
        one.bindTexture(target, one.createTexture());
        one.texImage2D(target, 0, one.RGBA, 1, 1, 0, one.RGBA, one.FLOAT,
                       new Float32Array([4, -1, 0, 2]));
        one.bindFramebuffer(one.FRAMEBUFFER, one.createFramebuffer());
        one.framebufferTexture2D(one.FRAMEBUFFER, one.COLOR_ATTACHMENT0, target,
                                 one.getParameter(one.TEXTURE_BINDING_2D), 0);
        check(one.checkFramebufferStatus(one.FRAMEBUFFER) === one.FRAMEBUFFER_COMPLETE,
              'OES implicitly enables WEBGL_color_buffer_float');
        var actual = new Float32Array(4);
        one.readPixels(0, 0, 1, 1, one.RGBA, one.FLOAT, actual);
        check(actual.join(',') === '4,-1,0,2', 'legacy float read: ' + actual);
        "#,
    );
}

#[test]
fn float_color_bole() {
    float_color::<BoaEngine>();
}

#[test]
fn float_color_vano() {
    float_color::<NovaEngine>();
}
