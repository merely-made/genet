// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::test_support::make_context;
use super::*;
use webgl_api::{Command, ReadDestination, RenderbufferCommand, Reply};

const FBO: u32 = 0x8d40;
const RBO: u32 = 0x8d41;
const COLOR: u32 = 0x8ce0;
const DEPTH: u32 = 0x8d00;
const STENCIL: u32 = 0x8d20;
const DEPTH_STENCIL: u32 = 0x821a;
const RGBA4: u32 = 0x8056;
const PACKED: u32 = 0x84f9;
const OBJECT_NAME: u32 = 0x8cd1;

fn issue(context: &mut WebGlContext, command: RenderbufferCommand) -> Reply {
    context.dispatch(Command::Renderbuffer(command))
}

fn storage(context: &mut WebGlContext, internal_format: u32, width: i32, height: i32) {
    assert_eq!(
        issue(
            context,
            RenderbufferCommand::Storage {
                target: RBO,
                internal_format,
                width,
                height,
            }
        ),
        Reply::None
    );
}

fn renderbuffer(context: &mut WebGlContext, format: u32) -> ObjectId {
    let Reply::Object(id) = issue(context, RenderbufferCommand::Create) else {
        panic!("create renderbuffer");
    };
    assert_eq!(
        context.dispatch(Command::IsObject {
            kind: ObjectKind::Renderbuffer,
            object: id,
        }),
        Reply::Bool(false)
    );
    assert_eq!(
        issue(
            context,
            RenderbufferCommand::Bind {
                target: RBO,
                renderbuffer: id
            }
        ),
        Reply::None
    );
    storage(context, format, 4, 4);
    id
}

fn attach(context: &mut WebGlContext, attachment: u32, renderbuffer: ObjectId) {
    assert_eq!(
        issue(
            context,
            RenderbufferCommand::Attach {
                target: FBO,
                attachment,
                renderbuffer_target: RBO,
                renderbuffer,
            }
        ),
        Reply::None
    );
}

fn attachment_name(context: &mut WebGlContext, attachment: u32) -> Reply {
    issue(
        context,
        RenderbufferCommand::AttachmentParameter {
            target: FBO,
            attachment,
            pname: OBJECT_NAME,
        },
    )
}

fn triangle(context: &mut WebGlContext) {
    let program = context
        .create_program_from_essl(
            "attribute vec2 position; void main() { gl_Position = vec4(position, 0.0, 1.0); }",
            "precision mediump float; void main() { gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }",
        )
        .unwrap();
    let buffer = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(buffer));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0],
        BufferUsage::StaticDraw,
    );
    context.use_program(Some(program));
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
}

#[test]
fn renderbuffer_depth_stencil_initialization_and_scissor_target_physical_rows() {
    let mut context = make_context(4, 4);
    context.clear(wgpu::Color::RED);
    let color = renderbuffer(&mut context, RGBA4);
    let packed = renderbuffer(&mut context, PACKED);
    let fbo = context.create_framebuffer();
    context.bind_framebuffer(Some(fbo));
    attach(&mut context, COLOR, color);
    attach(&mut context, DEPTH_STENCIL, packed);
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Complete
    );
    assert_eq!(context.read_pixels(0, 0, 4, 4).unwrap(), vec![0; 64]);

    triangle(&mut context);
    context.scissor(0, 0, 4, 2);
    context.dispatch(Command::Enable(0x0c11)); // SCISSOR_TEST
    context.dispatch(Command::ClearDepth(0.0));
    context.dispatch(Command::ClearStencil(1));
    context.dispatch(Command::StencilMask(1));
    context.dispatch(Command::Clear(0x0100 | 0x0400));
    context.dispatch(Command::Disable(0x0c11));
    context.dispatch(Command::Enable(0x0b71)); // DEPTH_TEST
    context.dispatch(Command::Enable(0x0b90)); // STENCIL_TEST
    context.dispatch(Command::StencilFunc {
        func: 0x0202,
        reference: 0,
        mask: 0xff,
    });
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
    assert_eq!(context.get_error(), WebGlError::NoError);
    let color = context.renderbuffers[&WebGlRenderbufferId(color.0)]
        .image
        .as_ref()
        .unwrap();
    let physical = readback::read_texture_bytes(
        &context.canvas.device,
        &context.canvas.queue,
        &color.backing.as_ref().unwrap().0,
        0,
        0,
        [0, 0],
        [4, 4],
    )
    .unwrap();
    let expected = [vec![0; 32], [0, 255, 0, 255].repeat(8)].concat();
    assert_eq!(physical, expected);
    assert_eq!(context.read_pixels(0, 0, 4, 4).unwrap(), expected);

    // Losing the only color attachment leaves a valid depth/stencil FBO.
    attach(&mut context, COLOR, ObjectId::NULL);
    assert_eq!(
        context.read_pixels_command([0, 0], [1, 1], 0x1908, 0x1401, ReadDestination::Bytes(4)),
        Err(WebGlError::InvalidOperation),
    );
    context.dispatch(Command::Clear(0x4000 | 0x0100));
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
    assert_eq!(context.get_error(), WebGlError::NoError);
    context.bind_framebuffer(None);
    assert_eq!(
        context.read_pixels(0, 0, 4, 4).unwrap(),
        [255, 0, 0, 255].repeat(16)
    );
}

#[test]
fn renderbuffer_aliases_dimensions_and_lifetime_are_profile_correct() {
    let mut context = make_context(4, 4);
    let first = context.create_framebuffer();
    let second = context.create_framebuffer();
    let color = renderbuffer(&mut context, RGBA4);
    let separate_depth = renderbuffer(&mut context, 0x81a5);
    let packed = renderbuffer(&mut context, PACKED);
    context.bind_framebuffer(Some(first));
    attach(&mut context, COLOR, color);
    attach(&mut context, DEPTH, separate_depth);
    attach(&mut context, DEPTH_STENCIL, packed);
    assert_eq!(
        attachment_name(&mut context, DEPTH),
        Reply::Object(separate_depth)
    );
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Unsupported
    );
    attach(&mut context, DEPTH_STENCIL, ObjectId::NULL);
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Complete
    );

    context.profile = Profile::WebGl2;
    attach(&mut context, DEPTH_STENCIL, packed);
    assert_eq!(attachment_name(&mut context, DEPTH), Reply::Object(packed));
    assert_eq!(
        attachment_name(&mut context, STENCIL),
        Reply::Object(packed)
    );
    attach(&mut context, DEPTH, separate_depth);
    assert_eq!(attachment_name(&mut context, DEPTH_STENCIL), Reply::Null);
    assert_eq!(context.get_error(), WebGlError::InvalidOperation);
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Unsupported
    );
    attach(&mut context, DEPTH_STENCIL, packed);
    storage(&mut context, PACKED, 2, 4);
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::IncompleteDimensions
    );
    context.dispatch(Command::Clear(0x0100 | 0x4000));
    assert_eq!(context.get_error(), WebGlError::InvalidFramebufferOperation);
    storage(&mut context, PACKED, 0, 4);
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::IncompleteAttachment
    );
    assert_eq!(
        issue(
            &mut context,
            RenderbufferCommand::Parameter {
                target: RBO,
                pname: 0x8d43
            }
        ),
        Reply::Int(4)
    );
    assert_eq!(
        issue(
            &mut context,
            RenderbufferCommand::Storage {
                target: RBO,
                internal_format: PACKED,
                width: -1,
                height: 4,
            }
        ),
        Reply::Null
    );
    assert_eq!(context.get_error(), WebGlError::InvalidValue);
    storage(&mut context, PACKED, 4, 4);

    // Deletion detaches draw/read bindings, not a different FBO which still
    // retains the backing image. It also clears the renderbuffer binding.
    context.bind_framebuffer(Some(second));
    attach(&mut context, DEPTH_STENCIL, packed);
    context.dispatch(Command::Delete {
        kind: ObjectKind::Renderbuffer,
        object: packed,
    });
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::IncompleteMissingAttachment
    );
    assert_eq!(context.dispatch(Command::GetParameter(0x8ca7)), Reply::Null);
    context.bind_framebuffer(Some(first));
    assert_eq!(
        attachment_name(&mut context, DEPTH_STENCIL),
        Reply::Object(packed)
    );
    assert_eq!(
        context.check_framebuffer_status(),
        WebGlFramebufferStatus::Complete
    );
}

#[test]
fn webgl2_texture_detachment_does_not_select_a_mip() {
    let mut context = make_context(4, 4);
    context.profile = Profile::WebGl2;
    let texture = context.create_texture();
    context.bind_texture_2d(Some(texture));
    let fbo = context.create_framebuffer();
    context.bind_framebuffer(Some(fbo));
    let command = |texture, level| Command::FramebufferTexture2D {
        target: FBO,
        attachment: COLOR,
        texture_target: 0x0de1,
        texture,
        level,
    };
    let texture = ObjectId(texture.0);
    assert_eq!(context.dispatch(command(texture, 0)), Reply::None);
    assert_eq!(attachment_name(&mut context, COLOR), Reply::Object(texture));
    assert_eq!(context.dispatch(command(texture, 1000)), Reply::Null);
    assert_eq!(context.get_error(), WebGlError::InvalidValue);
    assert_eq!(attachment_name(&mut context, COLOR), Reply::Object(texture));
    assert_eq!(context.dispatch(command(ObjectId::NULL, 1000)), Reply::None);
    assert_eq!(attachment_name(&mut context, COLOR), Reply::Null);
    assert_eq!(context.get_error(), WebGlError::NoError);
}
