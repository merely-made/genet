// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

mod lifetime;
use crate::RenderCore;
use netrender::NetrenderOptions;
use webgl_api::{
    BufferData, Command, ContextAttributes, ContextRequest, Profile, ReadDestination, Reply,
};

fn request(width: u32, height: u32) -> ContextRequest {
    ContextRequest {
        width,
        height,
        profile: Profile::WebGl1,
        attributes: ContextAttributes::default(),
    }
}

fn core_and_host() -> Option<(RenderCore, WebGlHost)> {
    let core = match RenderCore::boot(NetrenderOptions {
        tile_cache_size: Some(4),
        enable_vello: true,
        ..Default::default()
    }) {
        Ok(core) => core,
        Err(error) => {
            eprintln!("skipping native WebGL GPU test: {error}");
            return None;
        },
    };
    let host = WebGlHost::from_core(&core);
    Some((core, host))
}

fn host() -> Option<WebGlHost> {
    core_and_host().map(|(_, host)| host)
}

#[test]
fn cloned_hosts_share_live_store_limit_and_release_it_on_drop() {
    let Some(host) = host() else { return };
    let first = host.make_handler(request(4, 4)).expect("first context");
    let live = host.device.live_bytes();
    assert!(live >= 4 * 4 * 4);
    let cloned = host.clone();
    cloned.set_webgl_memory_limit(live);
    assert!(host.make_handler(request(4, 4)).is_none());
    assert_eq!(host.live_contexts(), 1);
    drop(first);
    assert_eq!(host.device.live_bytes(), 0);
    assert!(cloned.make_handler(request(4, 4)).is_some());
}

#[test]
fn registry_tracks_two_contexts_across_resize_and_drop() {
    let Some(host) = host() else { return };
    let mut first = host.make_handler(request(4, 4)).expect("first context");
    let second = host.make_handler(request(8, 8)).expect("second context");
    let first_key = first.external_key;
    let second_key = second.external_key;
    assert_ne!(first_key, second_key);
    assert_eq!(host.live_contexts(), 2);

    let before = {
        let context = first.context.lock().expect("WebGL context lock");
        (context.texture().size, context.texture().generation)
    };
    first.dispatch(Command::Resize {
        width: 6,
        height: 5,
    });
    let after = {
        let context = first.context.lock().expect("WebGL context lock");
        (context.texture().size, context.texture().generation)
    };
    assert_eq!(first.external_key, first_key);
    assert_eq!(before.0, (4, 4));
    assert_eq!(after.0, (6, 5));
    assert!(after.1 > before.1);
    drop(second);
    assert_eq!(host.live_contexts(), 1);
    drop(first);
    assert_eq!(host.live_contexts(), 0);
    let third = host.make_handler(request(2, 2)).expect("third context");
    assert_ne!(third.external_key, first_key);
    drop(third);
}

#[test]
fn document_factory_registers_and_drops_its_context() {
    let Some(host) = host() else { return };
    let handler = host
        .create_handler(request(3, 2))
        .expect("document WebGL context");
    assert_eq!(host.live_contexts(), 1);
    drop(handler);
    assert_eq!(host.live_contexts(), 0);
}

#[test]
fn document_factory_fits_oversized_context() {
    let Some(host) = host() else { return };
    let max = host.device.limits().max_texture_dimension_2d;
    let mut handler = host
        .create_handler(request(max + 1, 1))
        .expect("smaller drawing buffer");
    let Reply::DrawingBuffer {
        width,
        height,
        external_texture_key,
    } = handler.dispatch(Command::DrawingBufferInfo)
    else {
        panic!("drawing buffer");
    };
    assert_eq!((width, height), (max, 1));
    assert!(external_texture_key.is_some());
    drop(handler);
    assert_eq!(host.live_contexts(), 0);
}

#[test]
fn sync_stages_only_trusted_contexts_refreshes_and_retires() {
    let Some((core, host)) = core_and_host() else {
        return;
    };
    let mut context = host.make_handler(request(4, 3)).expect("staged context");
    let key = context.external_key;
    let image_key = netrender::external_image_key(key);
    let mut images = WebGlImages::default();
    let draws = [key, 999];
    images.sync(&host, core.renderer(), draws).unwrap();
    assert_eq!(images.staged_count(), 1);
    assert!(images.staged.contains_key(&image_key));

    context.dispatch(Command::ClearColor([0.0, 1.0, 0.0, 1.0]));
    context.dispatch(Command::Clear(0x4000));
    context.dispatch(Command::Resize {
        width: 6,
        height: 5,
    });
    images.sync(&host, core.renderer(), draws).unwrap();
    assert_eq!(images.staged_count(), 1);
    assert!(images.staged.contains_key(&image_key));

    images.sync(&host, core.renderer(), []).unwrap();
    assert!(images.staged.is_empty());
    assert!(
        !core.renderer().unregister_external_image(image_key),
        "the empty frame already retired the source"
    );
}

#[test]
fn placements_retire_their_own_staged_images() {
    let Some((core, host)) = core_and_host() else {
        return;
    };
    let second = netrender::create_netrender_instance(
        core.renderer().wgpu_device.core.clone(),
        netrender::NetrenderOptions {
            tile_cache_size: Some(4),
            enable_vello: true,
            ..Default::default()
        },
    )
    .expect("renderer on the same device");
    let canvas = host.make_handler(request(4, 3)).unwrap();
    let key = canvas.external_key;
    let image = netrender::external_image_key(key);
    let mut first_images = WebGlImages::default();
    let mut second_images = WebGlImages::default();
    first_images.sync(&host, core.renderer(), [key]).unwrap();
    second_images.sync(&host, &second, [key]).unwrap();

    first_images.sync(&host, core.renderer(), []).unwrap();
    assert!(!core.renderer().unregister_external_image(image));
    assert!(second.unregister_external_image(image));
}

#[test]
fn staged_canvas_retains_top_first_color_and_discards_only_visible_drawing_buffer() {
    use netrender::{NO_CLIP, Scene, SceneImage, SceneOp};

    let Some((core, host)) = core_and_host() else {
        return;
    };
    let mut transient = host.make_handler(request(4, 4)).unwrap();
    let mut preserved = host
        .make_handler(ContextRequest {
            attributes: ContextAttributes {
                preserve_drawing_buffer: true,
                ..ContextAttributes::default()
            },
            ..request(4, 4)
        })
        .unwrap();
    let key = transient.external_key;
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let blank = [0, 0, 0, 0];
    let mut images = WebGlImages::default();
    let mut scene = Scene::new(4, 4);
    scene.ops.push(SceneOp::Image(SceneImage {
        x0: 0.0,
        y0: 0.0,
        x1: 4.0,
        y1: 4.0,
        uv: [0.0, 0.0, 1.0, 1.0],
        color: [1.0; 4],
        key: netrender::external_image_key(key),
        transform_id: 0,
        clip_rect: NO_CLIP,
        clip_corner_radii: [0.0; 4],
        clamp_to_uv: false,
        nearest: false,
    }));
    let snapshot = |handler: &mut NativeWebGl| {
        let Reply::Bytes(pixels) = handler.dispatch(Command::SnapshotCanvas) else {
            panic!("canvas snapshot");
        };
        pixels
    };
    for handler in [&mut transient, &mut preserved] {
        handler.dispatch(Command::ClearColor([1.0, 0.0, 0.0, 1.0]));
        handler.dispatch(Command::Clear(0x4000));
        handler.dispatch(Command::Enable(0x0c11));
        handler.dispatch(Command::Scissor {
            x: 0,
            y: 2,
            width: 4,
            height: 2,
        });
        handler.dispatch(Command::ClearColor([0.0, 0.0, 1.0, 1.0]));
        handler.dispatch(Command::Clear(0x4000));
    }

    images.sync(&host, core.renderer(), []).unwrap();
    assert_eq!(&snapshot(&mut transient)[..4], &blue);
    images
        .sync(&host, core.renderer(), [key, preserved.external_key])
        .unwrap();
    assert_eq!(snapshot(&mut transient), blank.repeat(16));
    assert_eq!(&snapshot(&mut preserved)[..4], &blue);
    assert_eq!(&snapshot(&mut preserved)[48..52], &red);

    // Rasterize the real staged scene image, after GL already read it as blank.
    let (texture, _) = core.rasterize(
        &scene,
        4,
        4,
        netrender::ColorLoad::Clear(wgpu::Color::TRANSPARENT),
    );
    let frame = core.read_rgba8_texture(&texture, 4, 4).unwrap();
    assert_eq!(&frame.rgba[..4], &blue);
    assert_eq!(&frame.rgba[48..52], &red);

    // Initialization did not consult or mutate scissor state for the next clear.
    transient.dispatch(Command::ClearColor([1.0, 0.0, 0.0, 1.0]));
    transient.dispatch(Command::Clear(0x4000));
    assert_eq!(&snapshot(&mut transient)[..4], &red);
    assert_eq!(&snapshot(&mut transient)[48..52], &blank);
}

#[test]
fn presenting_the_default_framebuffer_does_not_clear_the_bound_texture() {
    let Some((core, host)) = core_and_host() else {
        return;
    };
    let mut handler = host.make_handler(request(2, 2)).unwrap();
    handler.dispatch(Command::ClearColor([1.0, 0.0, 0.0, 1.0]));
    handler.dispatch(Command::Clear(0x4000));
    let Reply::Object(texture) = handler.dispatch(Command::CreateTexture) else {
        panic!("texture");
    };
    let Reply::Object(framebuffer) = handler.dispatch(Command::CreateFramebuffer) else {
        panic!("framebuffer");
    };
    handler.dispatch(Command::BindTexture {
        target: 0x0de1,
        texture,
    });
    handler.dispatch(Command::TexImage2D {
        target: 0x0de1,
        level: 0,
        internal_format: 0x1908,
        width: 2,
        height: 2,
        border: 0,
        format: 0x1908,
        ty: 0x1401,
        pixels: None,
    });
    handler.dispatch(Command::BindFramebuffer {
        target: 0x8d40,
        framebuffer,
    });
    handler.dispatch(Command::FramebufferTexture2D {
        target: 0x8d40,
        attachment: 0x8ce0,
        texture_target: 0x0de1,
        texture,
        level: 0,
    });
    handler.dispatch(Command::ClearColor([0.0, 1.0, 0.0, 1.0]));
    handler.dispatch(Command::Clear(0x4000));
    WebGlImages::default()
        .sync(&host, core.renderer(), [handler.external_key])
        .unwrap();
    assert_eq!(
        handler.dispatch(Command::SnapshotCanvas),
        Reply::Bytes(vec![0; 16])
    );
    assert_eq!(
        handler.dispatch(Command::ReadPixels {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            format: 0x1908,
            ty: 0x1401,
            destination: ReadDestination::Bytes(16),
        }),
        Reply::PixelRows {
            x: 0,
            y: 0,
            row_bytes: 8,
            destination_stride: 8,
            bytes: [0, 255, 0, 255].repeat(4),
        }
    );
    assert_eq!(handler.dispatch(Command::GetError), Reply::Int(0));
}

#[test]
fn placeholder_presentation_snapshots_before_discarding() {
    let Some(host) = host() else { return };
    let mut handler = host.make_handler(request(2, 2)).unwrap();
    handler.dispatch(Command::ClearColor([0.0, 1.0, 0.0, 1.0]));
    handler.dispatch(Command::Clear(0x4000));
    assert_eq!(
        handler.dispatch(Command::PresentCanvas),
        Reply::Bytes([0, 255, 0, 255].repeat(4))
    );
    assert_eq!(
        handler.dispatch(Command::SnapshotCanvas),
        Reply::Bytes(vec![0; 16])
    );
}

#[test]
fn production_handler_draws_a_triangle() {
    let Some((core, host)) = core_and_host() else {
        return;
    };
    let mut gl = host
        .make_handler(ContextRequest {
            attributes: ContextAttributes {
                stencil: true,
                ..ContextAttributes::default()
            },
            ..request(32, 32)
        })
        .expect("draw context");
    gl.dispatch(Command::ClearColor([0.0, 0.0, 0.0, 1.0]));
    gl.dispatch(Command::Clear(0x4000));

    let mut shader = |stage, source: &str| {
        let Reply::Object(id) = gl.dispatch(Command::CreateShader(stage)) else {
            panic!("shader handle")
        };
        gl.dispatch(Command::ShaderSource {
            shader: id,
            source: source.to_owned(),
        });
        gl.dispatch(Command::CompileShader(id));
        assert_eq!(
            gl.dispatch(Command::GetShaderParameter {
                shader: id,
                pname: 0x8b81
            }),
            Reply::Bool(true)
        );
        id
    };
    let vertex = shader(
        0x8b31,
        "attribute vec2 p; void main() { gl_Position = vec4(p, 0.0, 1.0); }",
    );
    let fragment = shader(
        0x8b30,
        "precision mediump float; void main() { gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }",
    );
    let Reply::Object(program) = gl.dispatch(Command::CreateProgram) else {
        panic!("program handle")
    };
    for shader in [vertex, fragment] {
        gl.dispatch(Command::AttachShader { program, shader });
    }
    gl.dispatch(Command::LinkProgram(program));
    assert_eq!(
        gl.dispatch(Command::GetProgramParameter {
            program,
            pname: 0x8b82
        }),
        Reply::Bool(true)
    );
    gl.dispatch(Command::UseProgram(program));

    let Reply::Object(buffer) = gl.dispatch(Command::CreateBuffer) else {
        panic!("buffer handle")
    };
    gl.dispatch(Command::BindBuffer {
        target: 0x8892,
        buffer,
    });
    let vertices = [-0.8f32, -0.8, 0.8, -0.8, 0.0, 0.8];
    let bytes = vertices.into_iter().flat_map(f32::to_ne_bytes).collect();
    gl.dispatch(Command::BufferData {
        target: 0x8892,
        data: BufferData::Bytes(bytes),
        usage: 0x88e4,
    });
    gl.dispatch(Command::EnableVertexAttribArray(0));
    gl.dispatch(Command::VertexAttribPointer {
        index: 0,
        size: 2,
        ty: 0x1406,
        normalized: false,
        stride: 0,
        offset: 0,
    });
    let draw = || Command::DrawArrays {
        mode: 4,
        first: 0,
        count: 3,
    };
    let read = || Command::ReadPixels {
        x: 16,
        y: 16,
        width: 1,
        height: 1,
        format: 0x1908,
        ty: 0x1401,
        destination: ReadDestination::Bytes(4),
    };
    let black = Reply::PixelRows {
        x: 0,
        y: 0,
        row_bytes: 4,
        destination_stride: 4,
        bytes: vec![0, 0, 0, 255],
    };
    gl.dispatch(Command::Enable(0x0b44));
    assert_eq!(gl.dispatch(Command::IsEnabled(0x0b44)), Reply::Bool(true));
    gl.dispatch(Command::CullFace(0x0408));
    gl.dispatch(draw());
    assert_eq!(gl.dispatch(read()), black);
    gl.dispatch(Command::Disable(0x0b44));
    gl.dispatch(Command::BlendFunc { src: 0, dst: 1 });
    gl.dispatch(Command::Enable(0x0be2));
    assert_eq!(gl.dispatch(Command::IsEnabled(0x0be2)), Reply::Bool(true));
    gl.dispatch(draw());
    assert_eq!(gl.dispatch(read()), black);
    gl.dispatch(Command::Disable(0x0be2));
    gl.dispatch(Command::Enable(0x0b71));
    assert_eq!(gl.dispatch(Command::IsEnabled(0x0b71)), Reply::Bool(true));
    gl.dispatch(Command::Clear(0x0100));
    gl.dispatch(draw());
    gl.dispatch(Command::Clear(0x4000));
    gl.dispatch(draw());
    assert_eq!(gl.dispatch(read()), black);
    gl.dispatch(Command::Disable(0x0b71));
    gl.dispatch(draw());
    assert_eq!(gl.dispatch(Command::GetError), Reply::Int(0));
    let green = Reply::PixelRows {
        x: 0,
        y: 0,
        row_bytes: 4,
        destination_stride: 4,
        bytes: vec![0, 255, 0, 255],
    };
    assert_eq!(gl.dispatch(read()), green);

    // Neither test can pass against the explicitly poisoned attachments.
    gl.dispatch(Command::Enable(0x0b71));
    gl.dispatch(Command::Enable(0x0b90));
    gl.dispatch(Command::StencilFunc {
        func: 0x0202,
        reference: 0,
        mask: 255,
    });
    gl.dispatch(Command::ClearDepth(0.0));
    gl.dispatch(Command::ClearStencil(1));
    gl.dispatch(Command::Clear(0x4000 | 0x0100 | 0x0400));
    gl.dispatch(draw());
    assert_eq!(gl.dispatch(read()), black);
    WebGlImages::default()
        .sync(&host, core.renderer(), [gl.external_key])
        .unwrap();
    gl.dispatch(draw());
    assert_eq!(gl.dispatch(read()), green);
    assert_eq!(gl.dispatch(Command::GetError), Reply::Int(0));
}

#[test]
fn production_scissor_and_readback_intersect_the_buffer() {
    let Some(host) = host() else { return };
    let mut gl = host.make_handler(request(4, 4)).expect("scissor context");
    gl.dispatch(Command::Scissor {
        x: -1,
        y: -1,
        width: 2,
        height: 2,
    });
    gl.dispatch(Command::Enable(0x0c11));
    assert_eq!(gl.dispatch(Command::IsEnabled(0x0c11)), Reply::Bool(true));
    gl.dispatch(Command::ClearColor([1.0, 0.0, 0.0, 1.0]));
    gl.dispatch(Command::Clear(0x4000));
    assert_eq!(
        gl.dispatch(Command::ReadPixels {
            x: -1,
            y: -1,
            width: 3,
            height: 3,
            format: 0x1908,
            ty: 0x1401,
            destination: ReadDestination::Bytes(36)
        }),
        Reply::PixelRows {
            x: 1,
            y: 1,
            row_bytes: 8,
            destination_stride: 12,
            bytes: vec![255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        }
    );
    assert_eq!(gl.dispatch(Command::GetError), Reply::Int(0));
}
