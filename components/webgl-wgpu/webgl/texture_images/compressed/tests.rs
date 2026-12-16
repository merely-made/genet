// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::super::super::test_support::{make_context, make_device_with_features};
use super::*;
use crate::extension_device_features;
use webgl_api::ClientBytes;

const BC_EXTENSIONS: [&str; 4] = [
    "WEBGL_compressed_texture_s3tc",
    "WEBGL_compressed_texture_s3tc_srgb",
    "EXT_texture_compression_rgtc",
    "EXT_texture_compression_bptc",
];
const RED_BLOCK: [u8; 8] = [0x00, 0xf8, 0, 0, 0, 0, 0, 0];
const GREEN_BLOCK: [u8; 8] = [0xe0, 0x07, 0, 0, 0, 0, 0, 0];
const MID_RED_BLOCK: [u8; 8] = [0x00, 0x80, 0, 0, 0, 0, 0, 0];
const VERTEX: &str = "#version 300 es
in vec2 pos; void main() { gl_Position = vec4(pos, 0.0, 1.0); }";

fn client(bytes: Vec<u8>) -> BlockSource {
    BlockSource::Client(ClientBytes {
        bytes,
        element_bytes: 1,
        element_offset: 0,
        element_length: 0,
    })
}

fn work(context: &mut WebGlContext, command: Command) {
    assert_eq!(context.dispatch(command), Reply::None);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

fn bind(context: &mut WebGlContext, target: u32) -> WebGlTextureId {
    let texture = context.create_texture();
    work(
        context,
        Command::BindTexture {
            target,
            texture: ObjectId(texture.0),
        },
    );
    texture
}

fn shader(context: &mut WebGlContext, sampler: &str, expression: &str) {
    let fragment = format!(
        "#version 300 es
precision mediump float; uniform highp {sampler} tex; out vec4 color;
void main() {{ color = {expression}; }}"
    );
    let program = context.create_program_from_essl(VERTEX, &fragment).unwrap();
    context.use_program(Some(program));
    let slot = context.get_uniform_location(program, "tex").unwrap();
    context.uniform1i(slot, 0);
    let positions = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(positions));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-1., -1., 3., -1., -1., 3.],
        BufferUsage::StaticDraw,
    );
    let attr = context.get_attrib_location(program, "pos") as u32;
    context.enable_vertex_attrib_array(attr);
    context.vertex_attrib_pointer_f32(attr, 2, false, 0, 0);
}

fn expect_pixel(context: &mut WebGlContext, pixel: [u8; 4]) {
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
    assert_eq!(context.get_error(), WebGlError::NoError);
    let observed = context.read_pixels(1, 1, 1, 1).unwrap();
    assert!(
        observed.iter().zip(pixel).all(|(a, b)| a.abs_diff(b) <= 2),
        "native pixel {observed:?}; expected about {pixel:?}"
    );
}

#[test]
fn unsupported_and_disabled_compression_and_renderer_identity_are_not_advertised() {
    let mut context = make_context(4, 4);
    context.profile = Profile::WebGl2;
    let Reply::Extensions(offered) = context.dispatch(Command::GetSupportedExtensions) else {
        panic!("missing list")
    };
    assert!(
        !offered
            .iter()
            .any(|name| BC_EXTENSIONS.contains(&name.as_str()))
    );
    assert_eq!(
        context.dispatch(Command::GetExtension(BC_EXTENSIONS[0].into())),
        Reply::Null
    );
    assert_eq!(
        context.dispatch(Command::GetExtension("WEBGL_debug_renderer_info".into())),
        Reply::Null
    );
    assert_eq!(context.dispatch(Command::GetParameter(0x9246)), Reply::Null);
    assert_eq!(context.get_error(), WebGlError::InvalidEnum);
    assert_eq!(
        context.dispatch(Command::GetParameter(0x86a3)),
        Reply::UIntList(vec![])
    );

    let mut context = context.with_unmasked_renderer("test vendor".into(), "test renderer".into());
    assert!(matches!(
        context.dispatch(Command::GetExtension("WEBGL_debug_renderer_info".into())),
        Reply::Extension { .. }
    ));
    assert_eq!(
        context.dispatch(Command::GetParameter(0x9246)),
        Reply::Text("test renderer".into())
    );
}

#[test]
fn oes_uint_index_requires_enablement_and_reaches_vertices_above_u16_range() {
    let mut context = make_context(4, 4);
    let program = context
        .create_program_from_essl(
            crate::CANONICAL_TRIANGLE_VERTEX_SHADER,
            crate::CANONICAL_TRIANGLE_FRAGMENT_SHADER,
        )
        .unwrap();
    context.use_program(Some(program));
    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    let mut data = vec![0.0; 65536 * 2];
    data.extend([-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]);
    context.buffer_data_f32(BufferTarget::ArrayBuffer, &data, BufferUsage::StaticDraw);
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
    let index = context.create_buffer();
    work(
        &mut context,
        Command::BindBuffer {
            target: 0x8893,
            buffer: ObjectId(index.0),
        },
    );
    work(
        &mut context,
        Command::BufferData {
            target: 0x8893,
            data: webgl_api::BufferData::Bytes(
                [65536u32, 65537, 65538]
                    .into_iter()
                    .flat_map(u32::to_ne_bytes)
                    .collect(),
            ),
            usage: 0x88e4,
        },
    );
    context.clear(wgpu::Color::BLUE);
    let draw = || Command::DrawElements {
        mode: 4,
        count: 3,
        ty: 0x1405,
        offset: 0,
    };
    assert_eq!(context.dispatch(draw()), Reply::Null);
    assert_eq!(context.get_error(), WebGlError::InvalidEnum);
    assert_eq!(context.read_pixels(1, 1, 1, 1).unwrap(), [0, 0, 255, 255]);
    assert!(matches!(
        context.dispatch(Command::GetExtension("OES_element_index_uint".into())),
        Reply::Extension { .. }
    ));
    work(&mut context, draw());
    assert_eq!(context.read_pixels(1, 1, 1, 1).unwrap(), [0, 255, 0, 255]);
}

#[test]
fn bc1_through_bc7_sample_native_immutable_tail_mips_and_mutable_cube_array_layers() {
    let (device, queue) = make_device_with_features(extension_device_features());
    if !device
        .features()
        .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    {
        eprintln!("adapter does not provide native BC texture storage");
        return;
    }
    let mut context =
        WebGlContext::from_wgpu_handles(device, queue, WebGlCanvasDescriptor::new(4, 4)).unwrap();
    context.profile = Profile::WebGl2;
    let mut cases = Vec::new();
    for name in BC_EXTENSIONS {
        let Reply::Extension { constants, .. } =
            context.dispatch(Command::GetExtension(name.to_ascii_lowercase()))
        else {
            panic!("BC extension {name} missing")
        };
        cases.extend(constants.into_iter().map(|(_, format)| format));
    }
    assert_eq!(cases.len(), 16);
    let Reply::UIntList(mut offered) = context.dispatch(Command::GetParameter(0x86a3)) else {
        panic!("missing compressed format list");
    };
    offered.sort_unstable();
    cases.sort_unstable();
    assert_eq!(offered, cases);
    shader(
        &mut context,
        "sampler2D",
        "textureLod(tex, vec2(0.25), 3.0)",
    );
    for format in cases {
        let mut data = Vec::new();
        let pixel = match format {
            0x83f0 | 0x83f1 => {
                data.extend(RED_BLOCK);
                [255, 0, 0, 255]
            },
            0x83f2 => {
                data.extend([255; 8]);
                data.extend(RED_BLOCK);
                [255, 0, 0, 255]
            },
            0x83f3 => {
                data.extend([255, 0, 0, 0, 0, 0, 0, 0]);
                data.extend(RED_BLOCK);
                [255, 0, 0, 255]
            },
            0x8c4c | 0x8c4d => {
                data.extend(MID_RED_BLOCK);
                [59, 0, 0, 255]
            },
            0x8c4e => {
                data.extend([255; 8]);
                data.extend(MID_RED_BLOCK);
                [59, 0, 0, 255]
            },
            0x8c4f => {
                data.extend([255, 0, 0, 0, 0, 0, 0, 0]);
                data.extend(MID_RED_BLOCK);
                [59, 0, 0, 255]
            },
            0x8dbb => {
                data.extend([128, 0, 0, 0, 0, 0, 0, 0]);
                [128, 0, 0, 255]
            },
            0x8dbc => {
                data.extend([64, 0, 0, 0, 0, 0, 0, 0]);
                [129, 0, 0, 255]
            },
            0x8dbd => {
                data.extend([128, 0, 0, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 0]);
                [128, 192, 0, 255]
            },
            0x8dbe => {
                data.extend([64, 0, 0, 0, 0, 0, 0, 0, 96, 0, 0, 0, 0, 0, 0, 0]);
                [129, 193, 0, 255]
            },
            0x8e8c | 0x8e8d => {
                // BC7 mode 6: two zero RGBA endpoints and zero indices.
                data.extend([0x40]);
                data.extend([0; 15]);
                [0, 0, 0, 0]
            },
            0x8e8e | 0x8e8f => {
                data.extend([0; 16]);
                [0, 0, 0, 255]
            },
            _ => panic!("unknown admitted compressed format {format:#06x}"),
        };
        bind(&mut context, TEXTURE_2D);
        work(
            &mut context,
            Command::TexStorage2D {
                target: TEXTURE_2D,
                levels: 4,
                internal_format: format,
                width: 8,
                height: 8,
            },
        );
        work(
            &mut context,
            Command::CompressedTexture(CompressedTextureCommand::SubImage {
                target: TEXTURE_2D,
                level: 3,
                format,
                offset: [0; 3],
                size: [1, 1, 1],
                source: client(data),
                layered: false,
            }),
        );
        expect_pixel(&mut context, pixel);
    }

    let format = 0x83f0;
    shader(
        &mut context,
        "samplerCube",
        "textureLod(tex, vec3(1.0, 0.0, 0.0), 1.0)",
    );
    bind(&mut context, TEXTURE_CUBE_MAP);
    for level in 0..2 {
        for face in 0..6 {
            let side = 4 >> level;
            work(
                &mut context,
                Command::CompressedTexture(CompressedTextureCommand::Image {
                    target: FIRST_CUBE_FACE + face,
                    level,
                    format,
                    size: [side, side, 1],
                    border: 0,
                    source: client(if level == 1 && face == 0 {
                        GREEN_BLOCK.to_vec()
                    } else {
                        RED_BLOCK.to_vec()
                    }),
                    layered: false,
                }),
            );
        }
    }
    // Two levels of a 4x4 image are incomplete until MAX_LEVEL
    // explicitly excludes the missing 1x1 tail.
    expect_pixel(&mut context, [0, 0, 0, 255]);
    work(
        &mut context,
        Command::SetTexParameter {
            target: TEXTURE_CUBE_MAP,
            pname: 0x813d,
            value: 1.0,
        },
    );
    expect_pixel(&mut context, [0, 255, 0, 255]);

    let array_target = 0x8c1a;
    shader(
        &mut context,
        "sampler2DArray",
        "textureLod(tex, vec3(0.25, 0.25, 1.0), 1.0)",
    );
    bind(&mut context, array_target);
    for level in 0..2 {
        let side = 4 >> level;
        work(
            &mut context,
            Command::CompressedTexture(CompressedTextureCommand::Image {
                target: array_target,
                level,
                format,
                size: [side, side, 2],
                border: 0,
                source: client([RED_BLOCK, GREEN_BLOCK].concat()),
                layered: true,
            }),
        );
    }
    expect_pixel(&mut context, [0, 0, 0, 255]);
    work(
        &mut context,
        Command::SetTexParameter {
            target: array_target,
            pname: 0x813d,
            value: 1.0,
        },
    );
    expect_pixel(&mut context, [0, 255, 0, 255]);
}
