// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::super::test_support::make_context;
use super::*;
use webgl_api::{Command, PixelArrayKind, PixelSource};

const TEXTURE_2D: u32 = 0x0de1;
const TEXTURE0: u32 = 0x84c0;

fn perform(context: &mut WebGlContext, command: Command) {
    assert_eq!(context.dispatch(command), Reply::None);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

fn parameter(context: &mut WebGlContext, pname: u32, value: u32) {
    perform(
        context,
        Command::SetTexParameter {
            target: TEXTURE_2D,
            pname,
            value: f64::from(value),
        },
    );
}

fn upload(context: &mut WebGlContext, unit: u32, ty: u32, pixels: PixelSource, filter: u32) {
    const RGBA: u32 = 0x1908;
    let id = context.create_texture();
    perform(context, Command::ActiveTexture(TEXTURE0 + unit));
    perform(
        context,
        Command::BindTexture {
            target: TEXTURE_2D,
            texture: ObjectId(id.0),
        },
    );
    perform(
        context,
        Command::TexImage2D {
            target: TEXTURE_2D,
            level: 0,
            internal_format: RGBA,
            width: 2,
            height: 1,
            border: 0,
            format: RGBA,
            ty,
            pixels: Some(pixels),
        },
    );
    parameter(context, 0x2800, filter);
    parameter(context, 0x2801, filter);
}

#[test]
fn half_linear_and_full_nearest_share_a_program_without_float32_filtering() {
    let mut context = make_context(4, 4);
    assert!(
        !context
            .canvas
            .device
            .features()
            .contains(wgpu::Features::FLOAT32_FILTERABLE)
    );
    for name in [
        "OES_texture_float",
        "OES_texture_half_float",
        "OES_texture_half_float_linear",
    ] {
        assert!(matches!(
            context.enable_extension(name),
            Reply::Extension { .. }
        ));
    }
    assert_eq!(
        context.enable_extension("OES_texture_float_linear"),
        Reply::Null
    );

    upload(
        &mut context,
        0,
        0x1406,
        PixelSource {
            kind: PixelArrayKind::Float32,
            bytes: [0.25f32, 0., 0., 1., 0.75, 0., 0., 1.]
                .into_iter()
                .flat_map(f32::to_ne_bytes)
                .collect(),
            src_offset: 0,
        },
        NEAREST,
    );
    upload(
        &mut context,
        1,
        crate::webgl::formats::HALF_FLOAT_OES,
        PixelSource {
            kind: PixelArrayKind::UnsignedShort,
            bytes: [0x3400u16, 0, 0, 0x3c00, 0x3a00, 0, 0, 0x3c00]
                .into_iter()
                .flat_map(u16::to_ne_bytes)
                .collect(),
            src_offset: 0,
        },
        LINEAR,
    );
    let program = context
        .create_program_from_essl(
            "attribute vec2 pos; void main() { gl_Position = vec4(pos, 0.0, 1.0); }",
            "precision highp float; uniform sampler2D wideTex; uniform sampler2D compactTex;
         void main() {
             gl_FragColor = vec4(texture2D(wideTex, vec2(0.25, 0.5)).r,
                                 texture2D(compactTex, vec2(0.5)).r, 0.0, 1.0);
         }",
        )
        .expect("mixed float sampling program");
    context.use_program(Some(program));
    let compact = context.get_uniform_location(program, "compactTex").unwrap();
    context.uniform1i(compact, 1);
    let positions = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(positions));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-1., -1., 3., -1., -1., 3.],
        BufferUsage::StaticDraw,
    );
    let attribute = context.get_attrib_location(program, "pos") as u32;
    context.enable_vertex_attrib_array(attribute);
    context.vertex_attrib_pointer_f32(attribute, 2, false, 0, 0);

    let draw = |context: &mut WebGlContext, expected: [u8; 4]| {
        context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
        assert_eq!(context.get_error(), WebGlError::NoError);
        let pixels = context.read_pixels(0, 0, 1, 1).unwrap();
        assert!(
            pixels.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
            "{pixels:?}"
        );
    };
    draw(&mut context, [64, 128, 0, 255]);
    perform(&mut context, Command::ActiveTexture(TEXTURE0));
    parameter(&mut context, 0x2800, LINEAR);
    draw(&mut context, [0, 128, 0, 255]);
}
