// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::super::readback::read_texture_bytes;
use super::super::test_support::make_context;
use super::*;
use webgl_api::PixelArrayKind;

#[test]
fn all_generated_webgl2_color_tuples_write_the_expected_native_texel() {
    const RED: u32 = 0x1903;
    const RG: u32 = 0x8227;
    const RGB: u32 = 0x1907;
    const RGBA: u32 = 0x1908;
    const RED_INT: u32 = 0x8d94;
    const RG_INT: u32 = 0x8228;
    const RGB_INT: u32 = 0x8d98;
    const RGBA_INT: u32 = 0x8d99;
    const BYTE: u32 = 0x1401;
    const HALF: u32 = 0x140b;
    const FLOAT: u32 = 0x1406;

    let one8 = [255u8];
    let two8 = [255u8, 0];
    let opaque8 = [255u8, 0, 0, 255];
    let opaque_integer_rgb = [255u8, 0, 0, 1];
    let one16 = 0x3c00u16.to_ne_bytes();
    let two16 = [0x3c00u16, 0]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect::<Vec<_>>();
    let opaque16 = [0x3c00u16, 0, 0, 0x3c00]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect::<Vec<_>>();
    let one32 = 1.0f32.to_ne_bytes();
    let two32 = [1.0f32, 0.0]
        .into_iter()
        .flat_map(f32::to_ne_bytes)
        .collect::<Vec<_>>();
    let opaque32 = [1.0f32, 0.0, 0.0, 1.0]
        .into_iter()
        .flat_map(f32::to_ne_bytes)
        .collect::<Vec<_>>();
    let small_float = (15u32 << 6).to_ne_bytes();
    let shared_exponent = ((16u32 << 27) | 256).to_ne_bytes();
    let unorm_210 = 0xc00003ffu32.to_ne_bytes();
    // The 34 triples in the pinned generator, with deliberately independent
    // expected native pixels. DOM origin supplies color before GL conversion.
    let cases: [(u32, u32, u32, &[u8]); 34] = [
        (0x8229, RED, BYTE, &one8),
        (0x822d, RED, HALF, &one16),
        (0x822d, RED, FLOAT, &one16),
        (0x822e, RED, FLOAT, &one32),
        (0x8232, RED_INT, BYTE, &one8),
        (0x822b, RG, BYTE, &two8),
        (0x822f, RG, HALF, &two16),
        (0x822f, RG, FLOAT, &two16),
        (0x8230, RG, FLOAT, &two32),
        (0x8238, RG_INT, BYTE, &two8),
        (0x8051, RGB, BYTE, &opaque8),
        (0x8c41, RGB, BYTE, &opaque8),
        (0x8d62, RGB, BYTE, &opaque8),
        (0x8d62, RGB, 0x8363, &opaque8),
        (0x8c3a, RGB, 0x8c3b, &small_float),
        (0x8c3a, RGB, HALF, &small_float),
        (0x8c3a, RGB, FLOAT, &small_float),
        (0x8c3d, RGB, HALF, &shared_exponent),
        (0x8c3d, RGB, FLOAT, &shared_exponent),
        (0x881b, RGB, HALF, &opaque16),
        (0x881b, RGB, FLOAT, &opaque16),
        (0x8815, RGB, FLOAT, &opaque32),
        (0x8d7d, RGB_INT, BYTE, &opaque_integer_rgb),
        (0x8058, RGBA, BYTE, &opaque8),
        (0x8c43, RGBA, BYTE, &opaque8),
        (0x8057, RGBA, BYTE, &opaque8),
        (0x8057, RGBA, 0x8034, &opaque8),
        (0x8059, RGBA, 0x8368, &unorm_210),
        (0x8056, RGBA, BYTE, &opaque8),
        (0x8056, RGBA, 0x8033, &opaque8),
        (0x881a, RGBA, HALF, &opaque16),
        (0x881a, RGBA, FLOAT, &opaque16),
        (0x8814, RGBA, FLOAT, &opaque32),
        (0x8d7c, RGBA_INT, BYTE, &opaque8),
    ];

    let mut context = make_context(4, 4);
    context.profile = Profile::WebGl2;
    for (internal_format, format, ty, expected) in cases {
        let tuple = (internal_format, format, ty);
        for target in [TEXTURE_2D, 0x806f, 0x8c1a] {
            let id = context.create_texture();
            assert_eq!(
                context.dispatch(Command::BindTexture {
                    target,
                    texture: ObjectId(id.0)
                }),
                Reply::None
            );
            let depth = if target == TEXTURE_2D { 1 } else { 2 };
            let pixels = Some(PixelSource {
                src_offset: 0,
                kind: PixelArrayKind::DomRgba8 {
                    width: 1,
                    height: depth,
                    premultiplied: false,
                    apply_unpack_transform: false,
                },
                bytes: opaque8.repeat(depth as usize),
            });
            let upload = if target == TEXTURE_2D {
                Command::TexImage2D {
                    target,
                    level: 0,
                    internal_format,
                    width: 1,
                    height: 1,
                    border: 0,
                    format,
                    ty,
                    pixels,
                }
            } else {
                Command::TexImage3D {
                    target,
                    level: 0,
                    internal_format,
                    width: 1,
                    height: 1,
                    depth: depth as i32,
                    border: 0,
                    format,
                    ty,
                    pixels,
                }
            };
            assert_eq!(
                context.dispatch(upload),
                Reply::None,
                "upload tuple {tuple:x?}, target {target:x?}: {:?}",
                context.get_error(),
            );
            let storage = &context.textures[&id]
                .gpu
                .as_ref()
                .expect("native texture allocated")
                .texture;
            for layer in 0..depth {
                let pixels = read_texture_bytes(
                    &context.canvas.device,
                    &context.canvas.queue,
                    storage,
                    0,
                    layer,
                    [0, 0],
                    [1, 1],
                )
                .expect("physical readback of native texel");
                assert_eq!(
                    pixels, expected,
                    "storage pixels for tuple {tuple:x?}, target {target:x?}, layer {layer}"
                );
            }
        }
    }
}
