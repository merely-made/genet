// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Check the wire size as well as the GL result. Slicing in the backend alone
/// gives correct pixels but can duplicate an entire WebAssembly.Memory first.
struct WindowHandler(WgpuWebGl);

impl WebGlHandler for WindowHandler {
    fn dispatch(&mut self, command: Command) -> Reply {
        match &command {
            Command::BufferData {
                data: webgl_api::BufferData::Bytes(bytes),
                ..
            } => assert!(bytes.len() <= 4),
            Command::BufferSubData { source, .. } => assert!(source.bytes.len() <= 4),
            Command::TexImage2D {
                pixels: Some(p), ..
            }
            | Command::TexSubImage2D {
                pixels: Some(p), ..
            } => assert!(p.bytes.len() <= 4),
            _ => {},
        }
        self.0.dispatch(command)
    }
}

fn check_client_windows<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_webgl_factory(Box::new(|request| {
        Some(Box::new(WindowHandler(WgpuWebGl::new(request))))
    }));
    run_in_top(
        &mut rt,
        r#"
        function check(ok, label) { if (!ok) throw new Error(label); }
        const gl = __createWebGLContext(2, 2, 2), t = gl.ARRAY_BUFFER, usage = gl.STATIC_DRAW;
        gl.bindBuffer(t, gl.createBuffer());
        // The standalone runtime has no Wasm installer. Mirror the two-page
        // backing buffer here; the served Wasm cases use real linear memory.
        const heap = new ArrayBuffer(2 * 65536);
        const view = new Uint8Array(heap, 16, heap.byteLength - 32);
        const tail = view.length - 4;
        view.set([1, 2, 3, 4], tail);
        const words = new Uint16Array(heap, 16, view.length / 2);
        gl.bufferData(t, words, usage, tail / 2, 2);
        view[tail] = 9;
        function contents(expected) {
            const out = new Uint8Array(4);
            gl.getBufferSubData(t, 0, out);
            check(gl.getError() === gl.NO_ERROR && out.join() === expected, 'snapshot ' + out.join());
        }
        contents('1,2,3,4');
        gl.bufferSubData(t, 1, new DataView(heap, 16, view.length), tail, 2);
        contents('1,9,2,4');
        for (const offset of [-1, tail + 1, 2 ** 32, 2 ** 53]) {
            gl.bufferData(t, view, usage, offset, 4);
            check(gl.getError() === gl.INVALID_VALUE, 'invalid bufferData range ' + offset);
            gl.bufferSubData(t, 0, view, offset, 4);
            check(gl.getError() === gl.INVALID_VALUE, 'invalid subrange ' + offset);
            contents('1,9,2,4');
        }
        gl.bufferData(0, view, usage, tail, 5);
        check(gl.getError() === gl.INVALID_ENUM, 'target before range');
        let rejected = false;
        try { gl.bufferData(t, heap, usage, 0, 4); } catch (e) { rejected = e instanceof TypeError; }
        check(rejected, 'subrange overload needs a view');
        gl.bufferData(t, view, usage, view.length, 0);
        check(gl.getBufferParameter(t, gl.BUFFER_SIZE) === 0 && gl.getError() === 0, 'end of view');
        const tex = gl.TEXTURE_2D, image = gl.createTexture();
        gl.bindTexture(tex, image);
        gl.texImage2D(tex, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, view, tail);
        view[tail] = 8;
        gl.texSubImage2D(tex, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, view, tail);
        check(gl.getError() === 0, 'texture window');
        gl.texSubImage2D(tex, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, view, view.length + 1);
        check(gl.getError() === gl.INVALID_VALUE, 'past texture view');
        const out = new Uint8Array(4);
        gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, tex, image, 0);
        gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, out);
        check(gl.getError() === 0 && out.join() === '8,2,3,4', 'texture contents ' + out.join());
        if (typeof SharedArrayBuffer === 'function') {
            const shared = new SharedArrayBuffer(4);
            const sharedBytes = new Uint8Array(shared);
            sharedBytes.set([5,6,7,8]);
            gl.bufferData(t, shared, usage);
            contents('5,6,7,8');
            gl.bufferSubData(t, 0, new DataView(shared), 2, 2);
            contents('7,8,7,8');
            gl.bufferData(t, sharedBytes, usage, 0, 4);
            contents('5,6,7,8');
            gl.texSubImage2D(tex, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, sharedBytes);
            check(gl.getError() === 0, 'shared texture upload');
        }
        const old = __createWebGLContext(1, 1, 1);
        old.bindBuffer(t, old.createBuffer());
        old.bufferData(t, new Uint8Array(4), usage, 1, 1);
        check(old.getBufferParameter(t, old.BUFFER_SIZE) === 4, 'WebGL 1 ignores extra arguments');
    "#,
    );
}

#[test]
fn client_windows_on_boa() {
    check_client_windows::<BoaEngine>();
}

#[test]
fn client_windows_on_nova() {
    check_client_windows::<NovaEngine>();
}
