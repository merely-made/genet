// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::super::readback::read_texture_bytes;
use super::super::test_support::make_context;
use super::*;
use webgl_api::{PixelArrayKind, ReadDestination};

const RGBA: u32 = 0x1908;
const RGB: u32 = 0x1907;
const RGBA8: u32 = 0x8058;
const UBYTE: u32 = 0x1401;
const FLOAT: u32 = 0x1406;

fn webgl2() -> WebGlContext {
    let mut context = make_context(4, 4);
    context.profile = Profile::WebGl2;
    context
}

fn ok(context: &mut WebGlContext, command: Command) {
    assert_eq!(context.dispatch(command), Reply::None);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

fn rejects(context: &mut WebGlContext, command: Command, error: WebGlError) {
    assert_eq!(context.dispatch(command), Reply::Null);
    assert_eq!(context.get_error(), error);
}

fn allocate(context: &mut WebGlContext, target: u32) -> WebGlTextureId {
    let id = context.create_texture();
    ok(
        context,
        Command::BindTexture {
            target,
            texture: ObjectId(id.0),
        },
    );
    id
}

fn storage(target: u32, levels: i32, internal_format: u32) -> Command {
    Command::TexStorage2D {
        target,
        levels,
        internal_format,
        width: 4,
        height: 4,
    }
}

fn image(
    level: i32,
    internal_format: u32,
    [format, ty]: [u32; 2],
    size: i32,
    pixels: Option<PixelSource>,
) -> Command {
    Command::TexImage2D {
        target: TEXTURE_2D,
        level,
        internal_format,
        format,
        ty,
        width: size,
        height: size,
        border: 0,
        pixels,
    }
}

fn subimage(target: u32, level: i32, side: i32, pixels: Vec<u8>) -> Command {
    Command::TexSubImage2D {
        target,
        level,
        x_offset: 0,
        y_offset: 0,
        width: side,
        height: side,
        format: RGBA,
        ty: UBYTE,
        pixels: Some(PixelSource {
            src_offset: 0,
            kind: PixelArrayKind::Byte,
            bytes: pixels,
        }),
    }
}

fn native(
    context: &WebGlContext,
    id: WebGlTextureId,
    kind: TextureKind,
    level: i32,
    layer: u32,
) -> Vec<u8> {
    let image = context
        .image_at_level(id, kind, level, layer)
        .expect("texture level");
    read_texture_bytes(
        &context.canvas.device,
        &context.canvas.queue,
        &image
            .object
            .gpu
            .as_ref()
            .expect("allocated texture")
            .texture,
        image.gpu_level,
        image.gpu_layer,
        [0, 0],
        image.size,
    )
    .expect("physical pixels")
}

#[test]
fn immutable_2d_levels_are_zeroed_and_subimage_writes_only_one_level() {
    let mut old = make_context(4, 4);
    allocate(&mut old, TEXTURE_2D);
    rejects(
        &mut old,
        storage(TEXTURE_2D, 3, RGBA8),
        WebGlError::InvalidOperation,
    );
    rejects(
        &mut old,
        image(0, RGBA8, [RGBA, UBYTE], 2, None),
        WebGlError::InvalidEnum,
    );

    let mut context = webgl2();
    let id = allocate(&mut context, TEXTURE_2D);
    rejects(
        &mut context,
        storage(TEXTURE_2D, 4, RGBA8),
        WebGlError::InvalidOperation,
    );
    ok(&mut context, storage(TEXTURE_2D, 3, RGBA8));
    assert_eq!(native(&context, id, TextureKind::Texture2D, 2, 0), [0; 4]);
    ok(
        &mut context,
        subimage(TEXTURE_2D, 1, 2, [4, 8, 12, 128].repeat(4)),
    );
    assert_eq!(
        native(&context, id, TextureKind::Texture2D, 1, 0),
        [4, 8, 12, 128].repeat(4)
    );
    assert_eq!(native(&context, id, TextureKind::Texture2D, 0, 0), [0; 64]);
    rejects(
        &mut context,
        image(1, RGBA8, [RGBA, UBYTE], 2, None),
        WebGlError::InvalidOperation,
    );
    rejects(
        &mut context,
        subimage(TEXTURE_2D, 1, 3, vec![255; 36]),
        WebGlError::InvalidValue,
    );
    assert_eq!(
        native(&context, id, TextureKind::Texture2D, 1, 0),
        [4, 8, 12, 128].repeat(4)
    );
}

#[test]
fn immutable_texture_parameter_queries_report_bound_object_state() {
    let immutable = |target| Command::GetTexParameter {
        target,
        pname: 0x912f,
    };
    let levels = |target| Command::GetTexParameter {
        target,
        pname: 0x82df,
    };
    let mut old = make_context(4, 4);
    allocate(&mut old, TEXTURE_2D);
    rejects(&mut old, immutable(TEXTURE_2D), WebGlError::InvalidEnum);

    let mut context = webgl2();
    rejects(
        &mut context,
        levels(TEXTURE_2D),
        WebGlError::InvalidOperation,
    );
    let id = allocate(&mut context, TEXTURE_2D);
    assert_eq!(context.dispatch(immutable(TEXTURE_2D)), Reply::Bool(false));
    assert_eq!(context.dispatch(levels(TEXTURE_2D)), Reply::Int(0));
    ok(&mut context, storage(TEXTURE_2D, 3, RGBA8));
    assert_eq!(context.dispatch(immutable(TEXTURE_2D)), Reply::Bool(true));
    assert_eq!(context.dispatch(levels(TEXTURE_2D)), Reply::Int(3));
    allocate(&mut context, TEXTURE_2D);
    assert_eq!(context.dispatch(levels(TEXTURE_2D)), Reply::Int(0));
    ok(
        &mut context,
        Command::BindTexture {
            target: TEXTURE_2D,
            texture: ObjectId(id.0),
        },
    );
    assert_eq!(context.dispatch(levels(TEXTURE_2D)), Reply::Int(3));
    rejects(
        &mut context,
        levels(FIRST_CUBE_FACE),
        WebGlError::InvalidEnum,
    );
    rejects(
        &mut context,
        Command::GetTexParameter {
            target: TEXTURE_2D,
            pname: 0,
        },
        WebGlError::InvalidEnum,
    );
}

#[test]
fn cubemap_storage_and_subimage_resolve_the_requested_mip_and_face() {
    let mut context = webgl2();
    let id = allocate(&mut context, TEXTURE_CUBE_MAP);
    ok(&mut context, storage(TEXTURE_CUBE_MAP, 3, RGBA8));
    ok(
        &mut context,
        subimage(FIRST_CUBE_FACE + 5, 2, 1, vec![0, 32, 64, 255]),
    );
    assert_eq!(
        native(&context, id, TextureKind::TextureCube, 2, 5),
        [0, 32, 64, 255]
    );
    assert_eq!(native(&context, id, TextureKind::TextureCube, 2, 4), [0; 4]);
}

#[test]
fn mutable_cube_faces_join_only_when_complete_and_refresh_independently() {
    let mut context = webgl2();
    let id = allocate(&mut context, TEXTURE_CUBE_MAP);
    for face in 0..6 {
        let side = if face == 5 { 1 } else { 2 };
        let pixels = [16 + face as u8, 0, 0, 255].repeat((side * side) as usize);
        ok(
            &mut context,
            Command::TexImage2D {
                target: FIRST_CUBE_FACE + face,
                level: 0,
                internal_format: RGBA8,
                width: side,
                height: side,
                border: 0,
                format: RGBA,
                ty: UBYTE,
                pixels: Some(PixelSource {
                    src_offset: 0,
                    kind: PixelArrayKind::Byte,
                    bytes: pixels,
                }),
            },
        );
    }
    assert!(
        !context.textures.contains_key(&id),
        "unequal face dimensions cannot sample as a cube"
    );
    assert_eq!(
        native(&context, id, TextureKind::TextureCube, 0, 5),
        [21, 0, 0, 255]
    );
    ok(&mut context, Command::ClearColor([0.0, 1.0, 0.0, 1.0]));
    ok(&mut context, Command::Clear(0x4000));
    ok(
        &mut context,
        Command::CopyTexImage2D {
            target: FIRST_CUBE_FACE + 5,
            level: 0,
            internal_format: RGBA8,
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            border: 0,
        },
    );
    let sample_cube_face = |context: &WebGlContext, layer| {
        let cube = &context.textures[&id]
            .gpu
            .as_ref()
            .expect("six matching faces")
            .texture;
        read_texture_bytes(
            &context.canvas.device,
            &context.canvas.queue,
            cube,
            0,
            layer,
            [0, 0],
            [2, 2],
        )
        .unwrap()
    };
    assert_eq!(sample_cube_face(&context, 5), [0, 255, 0, 255].repeat(4));
    assert_eq!(sample_cube_face(&context, 1), [17, 0, 0, 255].repeat(4));
    ok(
        &mut context,
        subimage(FIRST_CUBE_FACE + 1, 0, 1, vec![0, 0, 255, 255]),
    );
    assert_eq!(sample_cube_face(&context, 1)[..4], [0, 0, 255, 255]);
    assert_eq!(sample_cube_face(&context, 5), [0, 255, 0, 255].repeat(4));

    ok(
        &mut context,
        Command::TexImage2D {
            target: FIRST_CUBE_FACE + 4,
            level: 0,
            internal_format: 0x8229,
            width: 2,
            height: 2,
            border: 0,
            format: 0x1903,
            ty: UBYTE,
            pixels: None,
        },
    );
    assert!(
        !context.textures.contains_key(&id),
        "changing a face format invalidates the sampleable cube"
    );
    assert_eq!(
        native(&context, id, TextureKind::TextureCube, 0, 1)[..4],
        [0, 0, 255, 255]
    );
}

#[test]
fn mutable_half_float_level_pads_rgb_alpha_and_preserves_another_image() {
    let mut context = webgl2();
    let id = allocate(&mut context, TEXTURE_2D);
    ok(
        &mut context,
        image(
            0,
            RGBA8,
            [RGBA, UBYTE],
            1,
            Some(PixelSource {
                src_offset: 0,
                kind: PixelArrayKind::Byte,
                bytes: vec![7, 11, 17, 31],
            }),
        ),
    );
    let upload = |kind| {
        image(
            1,
            0x881b,
            [RGB, FLOAT],
            1,
            Some(PixelSource {
                src_offset: 0,
                kind,
                bytes: [1.0f32, 0.5, -2.0]
                    .into_iter()
                    .flat_map(f32::to_ne_bytes)
                    .collect(),
            }),
        )
    };
    rejects(
        &mut context,
        upload(PixelArrayKind::UnsignedInt),
        WebGlError::InvalidOperation,
    );
    ok(&mut context, upload(PixelArrayKind::Float32));
    let expected: Vec<_> = [0x3c00u16, 0x3800, 0xc000, 0x3c00]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect();
    assert_eq!(native(&context, id, TextureKind::Texture2D, 1, 0), expected);
    assert_eq!(
        native(&context, id, TextureKind::Texture2D, 0, 0),
        [7, 11, 17, 31]
    );
}

#[test]
fn dom_crop_uses_full_source_dimensions_and_image_bitmap_skips_flip() {
    let mut context = webgl2();
    let id = allocate(&mut context, TEXTURE_2D);
    ok(
        &mut context,
        Command::PixelStorei {
            pname: 0x0cf4,
            value: 1,
        },
    );
    ok(
        &mut context,
        Command::PixelStorei {
            pname: 0x9240,
            value: 1,
        },
    );
    ok(
        &mut context,
        Command::PixelStorei {
            pname: 0x9241,
            value: 1,
        },
    );
    let upload = |apply_unpack_transform| {
        image(
            0,
            RGBA8,
            [RGBA, UBYTE],
            1,
            Some(PixelSource {
                src_offset: 0,
                kind: PixelArrayKind::DomRgba8 {
                    width: 2,
                    height: 2,
                    premultiplied: false,
                    apply_unpack_transform,
                },
                bytes: vec![10, 0, 0, 255, 20, 0, 0, 255, 30, 0, 0, 255, 60, 0, 0, 128],
            }),
        )
    };
    ok(&mut context, upload(true));
    assert_eq!(
        native(&context, id, TextureKind::Texture2D, 0, 0),
        [30, 0, 0, 128]
    );
    ok(&mut context, upload(false));
    assert_eq!(
        native(&context, id, TextureKind::Texture2D, 0, 0),
        [20, 0, 0, 255]
    );
}

#[test]
fn framebuffer_copy_clips_outside_pixels_and_preserves_gl_row_order() {
    let mut context = webgl2();
    ok(&mut context, Command::ClearColor([1.0, 0.0, 0.0, 1.0]));
    ok(&mut context, Command::Clear(0x4000));
    ok(&mut context, Command::Enable(0x0c11));
    ok(
        &mut context,
        Command::Scissor {
            x: 0,
            y: 0,
            width: 4,
            height: 1,
        },
    );
    ok(&mut context, Command::ClearColor([0.0, 1.0, 0.0, 1.0]));
    ok(&mut context, Command::Clear(0x4000));
    let id = allocate(&mut context, TEXTURE_2D);
    ok(
        &mut context,
        Command::CopyTexImage2D {
            target: TEXTURE_2D,
            level: 0,
            internal_format: RGBA8,
            x: -1,
            y: 0,
            width: 2,
            height: 2,
            border: 0,
        },
    );
    assert_eq!(
        native(&context, id, TextureKind::Texture2D, 0, 0),
        [0, 0, 0, 0, 0, 255, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255]
    );
    ok(
        &mut context,
        Command::CopyTexSubImage2D {
            target: TEXTURE_2D,
            level: 0,
            x_offset: 0,
            y_offset: 0,
            x: 0,
            y: -1,
            width: 1,
            height: 2,
        },
    );
    assert_eq!(
        native(&context, id, TextureKind::Texture2D, 0, 0),
        [0, 0, 0, 0, 0, 255, 0, 255, 0, 255, 0, 255, 255, 0, 0, 255]
    );

    let framebuffer = context.create_framebuffer();
    context.bind_framebuffer(Some(framebuffer));
    context.framebuffer_texture_2d(Some(id));
    rejects(
        &mut context,
        Command::CopyTexSubImage2D {
            target: TEXTURE_2D,
            level: 0,
            x_offset: 0,
            y_offset: 0,
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
        WebGlError::InvalidOperation,
    );
    assert!(matches!(
        context.dispatch(Command::ReadPixels {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            format: RGBA,
            ty: UBYTE,
            destination: ReadDestination::Bytes(16),
        }),
        Reply::PixelRows { row_bytes: 8, .. }
    ));
}

#[test]
fn nearest_sampling_can_draw_an_rgba32f_texture() {
    let mut context = webgl2();
    allocate(&mut context, TEXTURE_2D);
    // The default LINEAR magnifier is incomplete for a 32-bit texture
    // until OES_texture_float_linear is acquired.
    for pname in [0x2800, 0x2801] {
        ok(
            &mut context,
            Command::SetTexParameter {
                target: TEXTURE_2D,
                pname,
                value: f64::from(0x2600),
            },
        );
    }
    let bytes = [0.25f32, 0.5, 1.0, 1.0]
        .into_iter()
        .flat_map(f32::to_ne_bytes)
        .collect();
    ok(
        &mut context,
        image(
            0,
            0x8814,
            [RGBA, FLOAT],
            1,
            Some(PixelSource {
                src_offset: 0,
                kind: PixelArrayKind::Float32,
                bytes,
            }),
        ),
    );
    let source = [
        "attribute vec2 p; void main(){gl_Position=vec4(p,0.0,1.0);}",
        "precision highp float; uniform sampler2D t; void main(){gl_FragColor=texture2D(t,vec2(0.5));}",
    ];
    let program = context
        .create_program_from_essl(source[0], source[1])
        .expect("textured program");
    context.use_program(Some(program));
    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0],
        BufferUsage::StaticDraw,
    );
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
    context.enable_vertex_attrib_array(0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
    assert_eq!(context.get_error(), WebGlError::NoError);
    assert_eq!(
        context.read_pixels(1, 1, 1, 1).unwrap(),
        [64, 128, 255, 255]
    );
}
