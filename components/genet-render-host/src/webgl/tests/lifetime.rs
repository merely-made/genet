// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn lost(gl: &mut NativeWebGl) {
    assert_eq!(gl.dispatch(Command::IsContextLost), Reply::Bool(true));
    assert_eq!(gl.dispatch(Command::GetError), Reply::Int(0x9242));
    assert_eq!(gl.dispatch(Command::GetError), Reply::Int(0));
    assert_eq!(
        gl.dispatch(Command::DrawingBufferInfo),
        Reply::DrawingBuffer {
            width: 0,
            height: 0,
            external_texture_key: None,
        }
    );
}

#[test]
fn oldest_script_use_loses_before_an_active_canvas_across_profiles_and_clones() {
    let Some(host) = host() else { return };
    host.set_webgl_context_limit(2);
    let other = host.clone();
    let mut a = host.make_handler(request(4, 4)).unwrap();
    let mut b = other
        .make_handler(ContextRequest {
            profile: Profile::WebGl2,
            ..request(4, 4)
        })
        .unwrap();
    // Runtime loss and completion pumps poll B without using it.
    a.dispatch(Command::Clear(0x4000));
    b.dispatch(Command::PublishCompletions);
    assert_eq!(b.dispatch(Command::IsContextLost), Reply::Bool(false));
    let mut c = host.make_handler(request(4, 4)).unwrap();
    lost(&mut b);
    assert_eq!(a.dispatch(Command::IsContextLost), Reply::Bool(false));
    assert_eq!(host.live_contexts(), 2);
    assert_eq!(host.device.live_bytes(), 256);
    other.set_webgl_context_limit(1);
    lost(&mut a);
    assert_eq!(host.device.live_bytes(), 128);
    host.set_webgl_context_limit(0);
    lost(&mut c);
    assert!(host.make_handler(request(1, 1)).is_none());
    assert_eq!(other.live_contexts(), 0);
    assert_eq!(host.device.live_bytes(), 0);
    other.set_webgl_context_limit(1);
    let fresh = host.make_handler(request(4, 4)).unwrap();
    assert_ne!(fresh.external_key, c.external_key);
    drop((a, b, c));
    assert_eq!(other.live_contexts(), 1);
    drop(fresh);
    assert_eq!(host.device.live_bytes(), 0);
}

#[test]
fn exact_budget_replacement_reclaims_only_the_lru_and_never_on_impossible_requests() {
    let Some(host) = host() else { return };
    host.set_webgl_context_limit(2);
    host.set_webgl_memory_limit(256);
    let mut a = host.make_handler(request(4, 4)).unwrap();
    let mut b = host.make_handler(request(4, 4)).unwrap();
    assert!(host.make_handler(request(5, 4)).is_none());
    assert_eq!(a.dispatch(Command::IsContextLost), Reply::Bool(false));
    assert_eq!(b.dispatch(Command::IsContextLost), Reply::Bool(false));
    assert_eq!(host.live_contexts(), 2);
    let mut c = host.make_handler(request(4, 4)).unwrap();
    lost(&mut a);
    assert_eq!(host.device.live_bytes(), 256);
    b.dispatch(Command::LoseContext);
    lost(&mut b);
    assert_eq!(host.live_contexts(), 1);
    assert_eq!(host.device.live_bytes(), 128);
    c.dispatch(Command::Resize {
        width: 8,
        height: 8,
    });
    lost(&mut c);
    assert_eq!(host.live_contexts(), 0);
    assert_eq!(host.device.live_bytes(), 0);
}

#[test]
fn fifty_handlers_are_bounded_and_document_drop_removes_all_leases() {
    let Some(host) = host() else { return };
    for _ in 0..2 {
        let mut page = Vec::new();
        for n in 1..=50 {
            let mut gl = host.make_handler(request(4, 4)).unwrap();
            {
                let mut context = gl.context.lock().unwrap();
                let texture = context.create_texture();
                context.bind_texture_2d(Some(texture));
                context.tex_image_2d_rgba8(2, 2, &[0; 16]);
            }
            assert_eq!(gl.dispatch(Command::GetError), Reply::Int(0));
            page.push(gl);
            assert_eq!(host.live_contexts(), n.min(16));
            assert_eq!(host.device.live_bytes(), (n.min(16) * 144) as u64);
        }
        for gl in &mut page[..34] {
            lost(gl);
        }
        drop(page);
        assert_eq!(host.live_contexts(), 0);
        assert_eq!(host.device.live_bytes(), 0);
    }
}

#[test]
fn staged_view_survives_eviction_is_charged_once_and_cannot_be_reclaimed_early() {
    let Some((core, host)) = core_and_host() else {
        return;
    };
    host.set_webgl_context_limit(1);
    let mut gl = host.make_handler(request(4, 4)).unwrap();
    let mut images = WebGlImages::default();
    let key = gl.external_key;
    images.sync(&host, core.renderer(), [key]).unwrap();
    assert_eq!(host.device.live_bytes(), 192);
    host.set_webgl_memory_limit(128);
    // The visible copy is still staged, so losing this context cannot
    // reclaim all 192 bytes. The request must not evict it.
    assert!(host.make_handler(request(4, 4)).is_none());
    assert_eq!(gl.dispatch(Command::IsContextLost), Reply::Bool(false));
    host.set_webgl_memory_limit(192);
    let next = host.make_handler(request(4, 4)).unwrap();
    lost(&mut gl);
    assert_eq!(host.device.live_bytes(), 192);
    images.sync(&host, core.renderer(), [key]).unwrap();
    assert_eq!(images.staged_count(), 0);
    assert_eq!(host.device.live_bytes(), 128);
    drop(next);
    assert_eq!(host.device.live_bytes(), 0);
}
