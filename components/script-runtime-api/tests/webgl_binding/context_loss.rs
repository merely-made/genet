// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn exercise_loss<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        function check(ok, label) { if (!ok) throw new Error(label); }
        var a = document.createElement('canvas'), b = document.createElement('canvas');
        a.width = b.width = a.height = b.height = 4;
        var gl = a.getContext('webgl2', {alpha:false}), peer = b.getContext('webgl');
        var name = 'WEBGL_lose_context', ext = gl.getExtension(name.toUpperCase());
        var other = peer.getExtension(name), events = [], early, late;
        check(gl.getSupportedExtensions().indexOf(name) >= 0 && ext === gl.getExtension(name), 'catalog');
        check(ext !== other && typeof globalThis.WEBGL_lose_context === 'undefined', 'separate objects');
        var rejected = false;
        try { ext.loseContext.call({}); } catch(e) { rejected = e instanceof TypeError; }
        check(rejected, 'loss receiver');
        ext.restoreContext();
        check(gl.getError() === gl.INVALID_OPERATION && !gl.isContextLost(), 'live restore');
        var debugShaders = gl.getExtension('WEBGL_debug_shaders');
        check(debugShaders === gl.getExtension('webgl_debug_shaders'), 'debug identity');
        var inspect = debugShaders.getTranslatedShaderSource;
        var wrongBrand = false;
        try { inspect.call(ext, gl.createShader(gl.VERTEX_SHADER)); }
        catch(e) { wrongBrand = e instanceof TypeError; }
        check(wrongBrand, 'extension receiver brand');
        var first = gl.createSampler();
        gl.bindSampler(0, first);
        gl.samplerParameterf(first, gl.TEXTURE_MIN_LOD, -1.25);
        check(gl.getSamplerParameter(first, gl.TEXTURE_MIN_LOD) === -1.25, 'fractional LOD');
        gl.bindSampler(gl.getParameter(gl.MAX_COMBINED_TEXTURE_IMAGE_UNITS), first);
        check(gl.getError() === gl.INVALID_VALUE && gl.getParameter(gl.SAMPLER_BINDING) === first, 'unit range');
        var prior = gl.createBuffer(), retained = peer.createBuffer();
        peer.bindBuffer(peer.ARRAY_BUFFER, retained);
        a.addEventListener('webglcontextlost', function(e) {
            events.push(e.type);
            e.preventDefault();
            ext.restoreContext();
            early = e.isTrusted && e.target === a && gl.getError() === gl.INVALID_OPERATION;
        });
        a.addEventListener('webglcontextrestored', function(e) {
            events.push(e.type);
            late = e.isTrusted && e.target === a && !gl.isContextLost();
        });
        b.addEventListener('webglcontextlost', function(e) { e.preventDefault(); });
        gl.enable(0);
        ext.loseContext();
        check(!events.length && gl.isContextLost() && !peer.isContextLost(), 'immediate and isolated');
        check(gl._externalTextureKey === '' && gl.drawingBufferWidth === 0, 'retired drawing buffer');
        ext.loseContext();
        check(gl.getError() === gl.CONTEXT_LOST_WEBGL && gl.getError() === gl.INVALID_OPERATION &&
              gl.getError() === gl.NO_ERROR, 'loss and duplicate loss');
        ext.restoreContext();
        check(gl.getError() === gl.INVALID_OPERATION, 'before dispatch');
        check(gl.getExtension(name) === null && gl.getSupportedExtensions() === null, 'lost extensions');
        var inert = gl.createSampler();
        check(inert instanceof WebGLSampler && !gl.isSampler(inert) && !gl.isSampler(first), 'inert sampler');
        gl.bindSampler(0, inert);
        check(gl.getError() === gl.NO_ERROR && gl.getParameter(gl.SAMPLER_BINDING) === null, 'lost binding');
        check(peer.getParameter(peer.ARRAY_BUFFER_BINDING) === retained, 'peer kept state');
        a.width = 7;
    "#,
    );
    assert_eq!(rt.host().borrow().webgl_texture_keys().count(), 1);
    assert_eq!(rt.run_timers(4, 0.0).unwrap(), 1);
    run_in_top(
        &mut rt,
        "check(early && events.length === 1, 'event eligibility');",
    );

    // Device recovery cannot restore an extension loss without the request.
    rt.webgl_device_lost().unwrap();
    assert!(!rt.host().borrow().has_live_webgl_contexts());
    run_in_top(
        &mut rt,
        r#"
        check(peer.getError() === peer.CONTEXT_LOST_WEBGL, 'device loss');
        other.restoreContext();
        check(peer.getError() === peer.INVALID_OPERATION, 'cannot simulate hardware restoration');
    "#,
    );
    rt.webgl_device_restored().unwrap();
    run_in_top(
        &mut rt,
        r#"
        check(other === peer.getExtension(name) && !peer.isContextLost(), 'device recovery');
        check(gl.isContextLost() && events.length === 1, 'still simulated');
        ext.restoreContext();
        ext.restoreContext();
        check(gl.isContextLost() && gl.getError() === gl.NO_ERROR, 'asynchronous and coalesced');
    "#,
    );
    assert_eq!(rt.run_timers(4, 0.0).unwrap(), 1);
    assert_eq!(rt.host().borrow().webgl_texture_keys().count(), 2);
    run_in_top(
        &mut rt,
        r#"
        check(late && events.join(',') === 'webglcontextlost,webglcontextrestored', 'restored once');
        check(a.getContext('webgl2') === gl && ext === gl.getExtension(name), 'stable identities');
        check(gl.drawingBufferWidth === 7 && !gl.getContextAttributes().alpha, 'restore settings');
        var newDebug = gl.getExtension('WEBGL_debug_shaders');
        var shader = gl.createShader(gl.VERTEX_SHADER);
        gl.shaderSource(shader, 'void main(){gl_Position=vec4(0.0);}');
        gl.compileShader(shader);
        check(newDebug !== debugShaders && debugShaders.getTranslatedShaderSource(shader) === '',
              'old debug extension is inert');
        var translation = inspect.call(newDebug, shader);
        check(translation.length > 0, 'fresh receiver sees the compiled shader');
        gl.shaderSource(shader, 'invalid!');
        check(inspect.call(newDebug, shader) === translation, 'last translation survives edits');
        gl.compileShader(shader);
        check(inspect.call(newDebug, shader) === '', 'failed compile retires translation');
        var fresh = gl.createSampler();
        gl.bindSampler(0, fresh);
        [first, inert].forEach(function(stale) {
          gl.bindSampler(0, stale);
          check(gl.getError() === gl.INVALID_OPERATION && !gl.isSampler(stale) &&
                gl.getParameter(gl.SAMPLER_BINDING) === fresh, 'invalid sampler generation');
        });
        gl.bindBuffer(gl.ARRAY_BUFFER, prior);
        check(gl.getError() === gl.INVALID_OPERATION, 'prior buffer');
        ext.loseContext();
    "#,
    );
    assert_eq!(rt.run_timers(4, 0.0).unwrap(), 1);
    run_in_top(&mut rt, "ext.restoreContext();");
    rt.webgl_device_lost().unwrap();
    assert_eq!(rt.run_timers(4, 0.0).unwrap(), 1);
    run_in_top(
        &mut rt,
        "check(gl.isContextLost() && events.length === 3, 'suspended factory');",
    );
    rt.webgl_device_restored().unwrap();
    run_in_top(
        &mut rt,
        "check(!gl.isContextLost() && events.length === 4, 'pending restoration');",
    );
}

#[test]
fn bole_simulates_isolated_loss() {
    exercise_loss::<BoaEngine>();
}

#[test]
fn vano_simulates_isolated_loss() {
    exercise_loss::<NovaEngine>();
}

struct Evictable {
    live: WgpuWebGl,
    evicted: std::rc::Rc<std::cell::Cell<bool>>,
}

impl WebGlHandler for Evictable {
    fn dispatch(&mut self, command: Command) -> Reply {
        if self.evicted.replace(false) {
            self.live.dispatch(Command::LoseContext);
        }
        self.live.dispatch(command)
    }
}

fn host_eviction<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    let mut previous: Option<std::rc::Rc<std::cell::Cell<bool>>> = None;
    rt.set_webgl_factory(Box::new(move |request| {
        let evicted = std::rc::Rc::new(std::cell::Cell::new(false));
        if let Some(old) = previous.replace(evicted.clone()) {
            old.set(true);
        }
        Some(Box::new(Evictable { live: WgpuWebGl::new(request), evicted }))
    }));
    run_in_top(&mut rt, r#"
        var events = [];
        function check(ok, label) { if (!ok) throw new Error(label); }
        function create(n) {
            const canvas = document.createElement('canvas');
            canvas.addEventListener('webglcontextlost', e => {
                check(e.isTrusted && e.target === canvas, 'trusted eviction');
                events.push(n);
            });
            return canvas.getContext('webgl2');
        }
        var a = create(1), b = create(2), c = create(3), d = create(4);
        check(a.getError() === a.CONTEXT_LOST_WEBGL && a.isContextLost(), 'error before event');
        check(b.isContextLost() && b.drawingBufferWidth === 0, 'poll before event');
        check(!d.isContextLost() && !events.length, 'isolated and asynchronous');
    "#);
    assert_eq!(rt.pump_canvas_loss(), 3);
    assert_eq!(rt.pump_canvas_loss(), 0);
    assert_eq!(rt.host().borrow().webgl_texture_keys().count(), 1);
    run_in_top(&mut rt, r#"
        check(events.join() === '1,2,3', 'exactly one event per eviction');
        check(a.getError() === 0, 'early observation consumed the error');
        for (const gl of [b,c]) {
            check(gl.isContextLost() && !gl._externalTextureKey, 'retired');
            check(gl.getError() === gl.CONTEXT_LOST_WEBGL && gl.getError() === 0, 'one error');
        }
        check(!d.isContextLost() && d.getError() === 0, 'peer retained');
    "#);
}

#[test]
fn host_eviction_on_boa() {
    host_eviction::<BoaEngine>();
}

#[test]
fn host_eviction_on_nova() {
    host_eviction::<NovaEngine>();
}
