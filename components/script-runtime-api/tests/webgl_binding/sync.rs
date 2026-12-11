// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn verify_syncs<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_webgl_factory(Box::new(|request| Some(Box::new(WgpuWebGl::new(request)))));
    run_in_top(
        &mut rt,
        r#"
        var gl = __createWebGLContext(4, 4, 2);
        var old = __createWebGLContext(4, 4, 1);
        var foreign = __createWebGLContext(4, 4, 2);
        function check(condition, label) { if (!condition) throw new Error(label); }
        function throwsTypeError(fn) {
          try { fn(); } catch (e) { return e instanceof TypeError; }
          return false;
        }
        function assertUnsignaled(sync) {
          check(gl.getSyncParameter(sync, gl.SYNC_STATUS) === gl.UNSIGNALED, 'premature status');
          check(gl.clientWaitSync(sync, 0, 0) === gl.TIMEOUT_EXPIRED, 'premature client wait');
        }
        function assertSignaled(sync) {
          check(gl.getSyncParameter(sync, gl.SYNC_STATUS) === gl.SIGNALED, 'unpublished status');
          check(gl.clientWaitSync(sync, 0, 0) === gl.ALREADY_SIGNALED, 'unpublished client wait');
        }
        check(old.fenceSync === undefined && old.SYNC_STATUS === undefined, 'sync leaked into WebGL 1');
        check(throwsTypeError(() => gl.fenceSync.call(old, gl.SYNC_GPU_COMMANDS_COMPLETE, 0)), 'borrowed sync method');
        check(throwsTypeError(() => new WebGLSync()), 'constructible sync');
        check(throwsTypeError(() => gl.isSync()), 'missing sync argument');
        check(throwsTypeError(() => gl.clientWaitSync(null, 0, 0)), 'nullable client wait');
        check(gl.getParameter(gl.MAX_CLIENT_WAIT_TIMEOUT_WEBGL) === 0, 'client wait cap');
        check(gl.getParameter(gl.MAX_SERVER_WAIT_TIMEOUT) === 0, 'no asynchronous server wait required');
        check(gl.fenceSync(0, 0) === null && gl.getError() === gl.INVALID_ENUM, 'invalid condition');
        check(gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 1) === null &&
          gl.getError() === gl.INVALID_VALUE, 'invalid fence flags');
        check(!gl.isSync(null), 'null is not a sync');
        gl.deleteSync(null);
        gl.clearColor(0, 1, 0, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        var sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
        check(sync instanceof WebGLSync && gl.isSync(sync), 'sync branding');
        check(!foreign.isSync(sync) && foreign.getError() === foreign.NO_ERROR, 'foreign status check');
        check(foreign.clientWaitSync(sync, 0, 0) === foreign.WAIT_FAILED &&
          foreign.getError() === foreign.INVALID_OPERATION, 'foreign wait');
        check(foreign.getSyncParameter(sync, foreign.SYNC_FLAGS) === null &&
          foreign.getError() === foreign.INVALID_OPERATION, 'foreign query');
        foreign.waitSync(sync, 0, foreign.TIMEOUT_IGNORED);
        check(foreign.getError() === foreign.INVALID_OPERATION, 'foreign server wait');
        foreign.deleteSync(sync);
        check(foreign.getError() === foreign.INVALID_OPERATION && gl.isSync(sync), 'foreign delete');
        check(gl.getSyncParameter(sync, gl.SYNC_CONDITION) === gl.SYNC_GPU_COMMANDS_COMPLETE &&
          gl.getSyncParameter(sync, gl.OBJECT_TYPE) === gl.SYNC_FENCE &&
          gl.getSyncParameter(sync, gl.SYNC_FLAGS) === 0, 'immutable sync parameters');
        check(gl.getSyncParameter(sync, 0) === null && gl.getError() === gl.INVALID_ENUM, 'invalid query');
        check(gl.clientWaitSync(sync, 2, 0) === gl.WAIT_FAILED &&
          gl.getError() === gl.INVALID_OPERATION, 'invalid client flags');
        check(gl.clientWaitSync(sync, 0, 1) === gl.WAIT_FAILED &&
          gl.getError() === gl.INVALID_OPERATION, 'timeout above cap');
        check(gl.clientWaitSync(sync, 0, -1) === gl.WAIT_FAILED &&
          gl.getError() === gl.INVALID_OPERATION, 'unsigned timeout modulo');
        check(gl.clientWaitSync(sync, gl.SYNC_FLUSH_COMMANDS_BIT, 0) === gl.TIMEOUT_EXPIRED, 'client flush');
        gl.waitSync(sync, 0, -1);
        check(gl.getError() === gl.NO_ERROR, 'valid server wait');
        gl.waitSync(sync, 0, 0);
        check(gl.getError() === gl.INVALID_VALUE, 'invalid server timeout');
        gl.waitSync(sync, 1, gl.TIMEOUT_IGNORED);
        check(gl.getError() === gl.INVALID_VALUE, 'invalid server flags');
        gl.finish();
        assertUnsignaled(sync);
        var pixel = new Uint8Array(4);
        function readColor() {
          gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
          return pixel.join(',');
        }
        gl.clearColor(1, 0, 0, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        check(readColor() === '255,0,0,255' && readColor() === '255,0,0,255', 'repeat pixel read');
        gl.clearColor(0, 0, 1, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        gl.finish();
        gl.finish();
        check(readColor() === '0,0,255,255', 'cached pixel survived color writes');
        assertUnsignaled(sync);

        var progress = [];
        Promise.resolve().then(() => { assertUnsignaled(sync); progress.push('job'); });
        var frameSync;
        requestAnimationFrame(() => {
          assertSignaled(sync);
          frameSync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
          gl.finish();
          assertUnsignaled(frameSync);
          progress.push('frame');
          Promise.resolve().then(() => { assertUnsignaled(frameSync); progress.push('frame job'); });
          requestAnimationFrame(() => { assertSignaled(frameSync); progress.push('next frame'); });
        });
        requestAnimationFrame(() => { assertUnsignaled(frameSync); progress.push('same frame'); });
        "#,
    );
    assert_eq!(rt.run_animation_frame_callbacks(16.0).unwrap(), 2);
    assert_eq!(rt.run_animation_frame_callbacks(32.0).unwrap(), 1);
    run_in_top(
        &mut rt,
        r#"
        check(progress.join(',') === 'job,frame,frame job,same frame,next frame', 'rendering task boundaries');
        gl.deleteSync(frameSync);
        gl.deleteSync(frameSync);
        check(!gl.isSync(frameSync) && gl.getError() === gl.NO_ERROR, 'repeated deletion');
        check(gl.clientWaitSync(frameSync, 0, 0) === gl.WAIT_FAILED &&
          gl.getError() === gl.INVALID_OPERATION, 'deleted sync wait');
        check(gl.getSyncParameter(frameSync, gl.SYNC_STATUS) === null &&
          gl.getError() === gl.INVALID_OPERATION, 'deleted sync query');
        var timerSync;
        setTimeout(() => {
          timerSync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
          gl.finish();
          assertUnsignaled(timerSync);
          Promise.resolve().then(() => { assertUnsignaled(timerSync); progress.push('timer job'); });
        }, 0);
        setTimeout(() => { assertSignaled(timerSync); progress.push('next timer'); }, 0);
        "#,
    );
    assert_eq!(rt.run_timers(2, 100.0).unwrap(), 2);
    run_in_top(
        &mut rt,
        "check(progress.slice(-2).join(',') === 'timer job,next timer', 'timer task boundaries');",
    );

    rt.webgl_device_lost().unwrap();
    run_in_top(
        &mut rt,
        r#"
        check(gl.isContextLost() && !gl.isSync(sync), 'lost sync was still live');
        check(gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0) === null, 'fence during loss');
        check(gl.clientWaitSync(sync, 0, 0) === gl.WAIT_FAILED, 'client wait during loss');
        check(gl.getSyncParameter(sync, gl.SYNC_STATUS) === null, 'query during loss');
        "#,
    );
}

#[test]
fn webgl_syncs_bole() {
    verify_syncs::<BoaEngine>();
}

#[test]
fn webgl_syncs_vano() {
    verify_syncs::<NovaEngine>();
}
