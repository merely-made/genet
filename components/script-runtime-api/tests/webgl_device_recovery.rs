// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

#[path = "support/inert_webgl.rs"]
mod inert_webgl;

fn recover<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_webgl_factory(inert_webgl::factory());
    rt.parse_document_interleaved(
        "<canvas id='a'></canvas><canvas id='b'></canvas>",
        &NoScriptLoader,
    );
    rt.eval(r#"
        var a = document.getElementById('a'), b = document.getElementById('b');
        var gl = a.getContext('webgl'), refuse = b.getContext('webgl');
        var buffer = gl.createBuffer(), duringLoss, events = [], seen = [];
        function check(ok, message) { if (!ok) throw new Error(message); }
        a.addEventListener('webglcontextlost', function(e) {
            events.push(e.type);
            seen.push(e instanceof WebGLContextEvent && e.target === a && e.isTrusted &&
                      e.cancelable && !e.bubbles && !e.composed && e.statusMessage === '');
            seen.push(gl.isContextLost() && refuse.isContextLost());
            seen.push(gl.getError() === gl.CONTEXT_LOST_WEBGL && gl.getError() === gl.NO_ERROR);
            duringLoss = gl.createBuffer();
            var framebuffer = gl.createFramebuffer(), renderbuffer = gl.createRenderbuffer();
            seen.push(duringLoss instanceof WebGLBuffer && !gl.isBuffer(duringLoss) && !gl.isBuffer(buffer) &&
                      gl.createProgram() instanceof WebGLProgram && gl.createTexture() instanceof WebGLTexture &&
                      gl.createShader(gl.VERTEX_SHADER) instanceof WebGLShader && gl.drawingBufferWidth === 0 &&
                      framebuffer instanceof WebGLFramebuffer && !gl.isFramebuffer(framebuffer) &&
                      renderbuffer instanceof WebGLRenderbuffer && !gl.isRenderbuffer(renderbuffer) &&
                      gl.getRenderbufferParameter(gl.RENDERBUFFER, gl.RENDERBUFFER_WIDTH) === null);
            e.preventDefault();
        });
        b.addEventListener('webglcontextlost', function() { events.push('declined'); });
        b.addEventListener('webglcontextrestored', function() { events.push('unexpected'); });
        a.addEventListener('webglcontextrestored', function(e) {
            events.push(e.type);
            seen.push(e instanceof WebGLContextEvent && e.target === a && e.isTrusted);
            seen.push(a.getContext('webgl') === gl && gl.canvas === a && !gl.isContextLost());
            var fresh = gl.createBuffer();
            seen.push(gl.isBuffer(fresh) && !gl.isBuffer(buffer));
            gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
            seen.push(gl.getError() === gl.INVALID_OPERATION);
            gl.bindBuffer(gl.ARRAY_BUFFER, duringLoss);
            seen.push(!gl.isBuffer(duringLoss) && gl.getError() === gl.INVALID_OPERATION);
            gl.bindBuffer(gl.ARRAY_BUFFER, fresh);
            seen.push(gl.getError() === gl.NO_ERROR && gl.drawingBufferWidth === 37);
        });
    "#).unwrap();
    rt.webgl_device_lost().unwrap();
    assert!(!rt.host().borrow().has_live_webgl_contexts());
    // Repeated host observations of the same loss must not redispatch it.
    rt.webgl_device_lost().unwrap();
    rt.eval(r#"
        a.width = 37;
        var future = document.createElement('canvas');
        check(future.getContext('webgl') === null, 'factory suspended');
        check(events.length === 2 && seen.every(Boolean), 'loss events and API: '+events+' '+seen);
    "#).unwrap();
    rt.webgl_device_restored().unwrap();
    rt.webgl_device_restored().unwrap();
    rt.eval(r#"
        check(events.join(',') === 'webglcontextlost,declined,webglcontextrestored', 'event order: '+events);
        check(seen.length === 10 && seen.every(Boolean), 'restored state: '+seen);
        check(refuse.isContextLost() && b.getContext('webgl') === refuse, 'uncanceled loss');
        check(future.getContext('webgl') !== null, 'factory reopened on the same canvas');
    "#).unwrap();
}

#[test]
fn boa_restores_only_canceled_canvas_losses() {
    recover::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn nova_restores_only_canceled_canvas_losses() {
    recover::<script_engine_nova::NovaEngine>();
}
