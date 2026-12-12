/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::test_support::make_context;
use super::*;
use crate::{CANONICAL_TRIANGLE_FRAGMENT_SHADER, CANONICAL_TRIANGLE_VERTEX_SHADER};
use webgl_api::ReadDestination;

#[test]
fn depth_range_state_and_facing_reach_both_raster_targets() {
    use webgl_api::Command;

    let mut context = make_context(8, 8);
    let program = context
        .create_program_from_essl(
            "attribute vec2 p;
             varying float n;
             void main() { gl_Position = vec4(p, -.5, 1.); n = gl_DepthRange.near; }",
            "precision highp float;
             varying float n;
             void main() {
                 float r = gl_FrontFacing ? 1. : 0.;
                 gl_FragColor = vec4(r, n, gl_FragCoord.z, 1.);
             }",
        )
        .unwrap();
    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-1., -1., 3., -1., -1., 3.],
        BufferUsage::StaticDraw,
    );
    context.use_program(Some(program));
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
    let texture = context.create_texture();
    let framebuffer = context.create_framebuffer();
    context.bind_texture_2d(Some(texture));
    context.tex_image_2d_rgba8(8, 8, &[0; 8 * 8 * 4]);
    context.bind_framebuffer(Some(framebuffer));
    context.framebuffer_texture_2d(Some(texture));
    assert!(
        context
            .get_uniform_location(program, "gl_DepthRange.near")
            .is_none()
    );

    for target in [None, Some(framebuffer)] {
        context.bind_framebuffer(target);
        for (range, facing, expected) in [
            ([0.125, 0.625], 0x0901, [255, 32, 64, 255]),
            ([0.375, 0.375], 0x0900, [0, 96, 96, 255]),
        ] {
            context.dispatch(Command::DepthRange(range));
            context.dispatch(Command::FrontFace(facing));
            context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
            let pixel = context.read_pixels(3, 4, 1, 1).unwrap();
            assert_eq!(&pixel[..4], &expected, "framebuffer={target:?}");
            assert!(
                context.programs[&program]
                    .pipelines
                    .keys()
                    .all(|key| key.depth_range == Some(range.map(f32::to_bits)))
            );
        }
    }
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn framebuffer_rows_follow_gl_without_reversing_the_screen() {
    use super::readback::read_texture_bytes;
    use webgl_api::{Command, Reply};

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    let mut context = make_context(4, 4);
    context.profile = Profile::WebGl2;
    let texture = context.create_texture();
    let framebuffer = context.create_framebuffer();
    context.bind_texture_2d(Some(texture));
    let uploaded = [RED.repeat(8), BLUE.repeat(8)].concat();
    context.tex_image_2d_rgba8(4, 4, &uploaded);
    context.bind_framebuffer(Some(framebuffer));
    context.framebuffer_texture_2d(Some(texture));
    let gl_rows = |context: &mut WebGlContext| {
        let Reply::PixelRows { bytes, .. } = context
            .read_pixels_command([0, 0], [4, 4], 0x1908, 0x1401, ReadDestination::Bytes(64))
            .unwrap()
        else {
            panic!("expected framebuffer pixel rows");
        };
        bytes
    };
    let physical_rows = |context: &WebGlContext, texture: WebGlTextureId| {
        read_texture_bytes(
            &context.canvas.device,
            &context.canvas.queue,
            &context.textures[&texture].gpu.as_ref().unwrap().texture,
            0,
            0,
            [0, 0],
            [4, 4],
        )
        .unwrap()
    };
    assert_eq!(gl_rows(&mut context), uploaded);
    assert_eq!(physical_rows(&context, texture), uploaded);

    let program = context
        .create_program_from_essl(
            CANONICAL_TRIANGLE_VERTEX_SHADER,
            CANONICAL_TRIANGLE_FRAGMENT_SHADER,
        )
        .unwrap();
    let buffer = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(buffer));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[
            -1.0, -1.0, 1.0, -1.0, 1.0, 0.0, -1.0, -1.0, 1.0, 0.0, -1.0, 0.0,
        ],
        BufferUsage::StaticDraw,
    );
    context.use_program(Some(program));
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
    context.dispatch(Command::Enable(0x0b44)); // CULL_FACE, GL CCW front
    context.viewport(0, 0, 4, 4);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 6);
    let rendered = [GREEN.repeat(8), BLUE.repeat(8)].concat();
    assert_eq!(gl_rows(&mut context), rendered);
    assert_eq!(physical_rows(&context, texture), rendered);

    // The read binding stays on the FBO while raster commands target the screen.
    context.dispatch(Command::BindFramebuffer {
        target: 0x8ca9,
        framebuffer: ObjectId::NULL,
    });
    let copy = context.create_texture();
    context.bind_texture_2d(Some(copy));
    context.dispatch(Command::CopyTexImage2D {
        target: 0x0de1,
        level: 0,
        internal_format: 0x8058,
        x: 0,
        y: 0,
        width: 4,
        height: 4,
        border: 0,
    });
    assert_eq!(physical_rows(&context, copy), rendered);
    context.clear(wgpu::Color::BLUE);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 6);
    assert_eq!(gl_rows(&mut context), rendered);
    let Reply::Bytes(snapshot) = context.snapshot_canvas() else {
        panic!("expected default canvas snapshot");
    };
    assert_eq!(snapshot, [BLUE.repeat(8), GREEN.repeat(8)].concat());
    context.dispatch(Command::BindFramebuffer {
        target: 0x8ca8,
        framebuffer: ObjectId::NULL,
    });
    assert_eq!(gl_rows(&mut context), rendered);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn framebuffer_renders_to_selected_mip_and_slice() {
    use webgl_api::{Command, Reply};

    let mut context = make_context(4, 4);
    context.profile = Profile::WebGl2;
    let target = 0x806f; // TEXTURE_3D
    let texture = context.create_texture();
    context.dispatch(Command::BindTexture {
        target,
        texture: ObjectId(texture.0),
    });
    context.dispatch(Command::TexStorage3D {
        target,
        levels: 2,
        internal_format: 0x8058,
        width: 4,
        height: 4,
        depth: 4,
    });
    let framebuffer = context.create_framebuffer();
    context.bind_framebuffer(Some(framebuffer));
    let attach = |level, layer| Command::FramebufferTextureLayer {
        target: 0x8d40,
        attachment: 0x8ce0,
        texture: ObjectId(texture.0),
        level,
        layer,
    };
    context.dispatch(attach(1, 1));
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Complete
    );
    context.clear(wgpu::Color::BLUE);
    context.scissor(0, 0, 2, 1);
    context.dispatch(Command::Enable(0x0c11)); // SCISSOR_TEST
    context.clear(wgpu::Color::RED);
    let pixels = |context: &mut WebGlContext| {
        let Reply::PixelRows { bytes, .. } = context
            .read_pixels_command([0, 0], [2, 2], 0x1908, 0x1401, ReadDestination::Bytes(16))
            .unwrap()
        else {
            panic!("expected slice pixel rows");
        };
        bytes
    };
    assert_eq!(
        pixels(&mut context),
        [
            255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255
        ]
    );
    context.dispatch(attach(1, 0));
    assert_eq!(pixels(&mut context), [0; 16]);
    assert_eq!(context.get_error(), WebGlError::NoError);
    context.dispatch(attach(1, i32::MAX));
    assert_eq!(context.get_error(), WebGlError::InvalidValue);
    assert_eq!(pixels(&mut context), [0; 16]);
}

#[test]
fn framebuffer_binding_reports_the_current_framebuffer() {
    use webgl_api::{Command, Reply};

    let mut context = make_context(4, 4);
    let binding = || Command::GetParameter(0x8ca6);
    assert_eq!(context.dispatch(binding()), Reply::Null);

    let framebuffer = context.create_framebuffer();
    context.bind_framebuffer(Some(framebuffer));
    assert_eq!(
        context.dispatch(binding()),
        Reply::Object(ObjectId(framebuffer.0))
    );
    context.bind_framebuffer(None);
    assert_eq!(context.dispatch(binding()), Reply::Null);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn webgl_context_draws_into_texture_framebuffer() {
    let mut context = make_context(8, 8);
    let texture = context.create_texture();
    context.bind_texture_2d(Some(texture));
    context.tex_image_2d_rgba8(8, 8, &vec![0; 8 * 8 * 4]);
    let framebuffer = context.create_framebuffer();
    context.bind_framebuffer(Some(framebuffer));
    context.framebuffer_texture_2d(Some(texture));
    context.viewport(0, 0, 8, 8);
    context.clear(wgpu::Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });

    let program = context
        .create_program_from_essl(
            CANONICAL_TRIANGLE_VERTEX_SHADER,
            CANONICAL_TRIANGLE_FRAGMENT_SHADER,
        )
        .expect("canonical program");
    context.use_program(Some(program));
    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, -0.8, 0.0, 0.8],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    assert_eq!(
        &context.read_pixels(4, 4, 1, 1).expect("fbo center")[0..4],
        &[0, 255, 0, 255]
    );
    assert_eq!(
        &context.read_pixels(0, 0, 1, 1).expect("fbo corner")[0..4],
        &[255, 0, 0, 255]
    );
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn webgl_context_clears_renderbuffer_framebuffer() {
    let mut context = make_context(8, 8);
    let renderbuffer = context.create_renderbuffer();
    context.bind_renderbuffer(Some(renderbuffer));
    context.renderbuffer_storage_rgba8(8, 8);
    let framebuffer = context.create_framebuffer();
    context.bind_framebuffer(Some(framebuffer));
    context.framebuffer_renderbuffer(Some(renderbuffer));
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    });

    assert_eq!(
        &context
            .read_pixels(4, 4, 1, 1)
            .expect("renderbuffer center")[0..4],
        &[0, 0, 255, 255]
    );
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn webgl_context_reports_framebuffer_completeness_status() {
    let mut context = make_context(8, 8);
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Complete
    );

    let framebuffer = context.create_framebuffer();
    context.bind_framebuffer(Some(framebuffer));
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::IncompleteMissingAttachment
    );

    let texture = context.create_texture();
    context.bind_texture_2d(Some(texture));
    context.tex_image_2d_rgba8(8, 8, &vec![0; 8 * 8 * 4]);
    context.framebuffer_texture_2d(Some(texture));
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Complete
    );

    context.framebuffer_texture_2d(None);
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::IncompleteMissingAttachment
    );

    let renderbuffer = context.create_renderbuffer();
    context.bind_renderbuffer(Some(renderbuffer));
    context.renderbuffer_storage_rgba8(8, 8);
    context.framebuffer_renderbuffer(Some(renderbuffer));
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Complete
    );

    context.framebuffer_renderbuffer(None);
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::IncompleteMissingAttachment
    );
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn webgl_context_rejects_incomplete_framebuffer_operations() {
    let mut context = make_context(8, 8);
    let framebuffer = context.create_framebuffer();
    context.bind_framebuffer(Some(framebuffer));
    context.clear(wgpu::Color::BLACK);
    assert_eq!(context.get_error(), WebGlError::InvalidFramebufferOperation);

    let readback = context.read_pixels(0, 0, 1, 1).expect("empty readback");
    assert!(readback.is_empty());
    assert_eq!(context.get_error(), WebGlError::InvalidFramebufferOperation);

    let program = context
        .create_program_from_essl(
            CANONICAL_TRIANGLE_VERTEX_SHADER,
            CANONICAL_TRIANGLE_FRAGMENT_SHADER,
        )
        .expect("canonical program");
    context.use_program(Some(program));
    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, -0.8, 0.0, 0.8],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
    assert_eq!(context.get_error(), WebGlError::InvalidFramebufferOperation);
}

#[test]
fn webgl_context_loss_and_restore_recreate_default_framebuffer() {
    let mut context = make_context(4, 4);
    let initial_generation = context.texture().generation;
    context.lose_context();
    context.clear(wgpu::Color::BLACK);
    assert_eq!(context.get_error(), WebGlError::ContextLostWebgl);

    context.restore_context().expect("restore");
    assert_eq!(context.texture().generation, initial_generation + 1);
    context.clear(wgpu::Color::BLACK);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn dispatched_loss_replaces_errors_and_resets_the_context() {
    use webgl_api::{Command, Reply, SamplerCommand};

    let mut context = make_context(4, 4);
    context.profile = Profile::WebGl1;
    assert_eq!(context.dispatch(Command::Sampler(SamplerCommand::Create)), Reply::Null);
    assert_eq!(context.get_error(), WebGlError::InvalidOperation);
    for profile in [Profile::WebGl1, Profile::WebGl2] {
        context.profile = profile;
        assert!(matches!(
            context.dispatch(Command::GetExtension("webgl_lose_context".into())),
            Reply::Extension { name, .. } if name == "WEBGL_lose_context"
        ));
        context.dispatch(Command::Enable(0));
        assert_eq!(context.dispatch(Command::LoseContext), Reply::None);
        assert_eq!(context.dispatch(Command::IsContextLost), Reply::Bool(true));
        assert_eq!(context.dispatch(Command::GetSupportedExtensions), Reply::Null);
        assert_eq!(context.dispatch(Command::CheckFramebufferStatus(0x8d40)), Reply::Int(0x8cdd));
        assert_eq!(context.get_error(), WebGlError::ContextLostWebgl);
        context.dispatch(Command::Clear(0));
        assert_eq!(context.get_error(), WebGlError::NoError);
        context.dispatch(Command::LoseContext);
        assert_eq!(context.get_error(), WebGlError::InvalidOperation);
        context.dispatch(Command::LoseContext);
        context.restore_context().unwrap();
        assert_eq!(context.get_error(), WebGlError::NoError);
        assert_eq!(context.dispatch(Command::IsContextLost), Reply::Bool(false));
    }
}
