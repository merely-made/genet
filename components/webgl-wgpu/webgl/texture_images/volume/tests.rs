// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::super::super::readback::read_texture_bytes;
use super::super::super::test_support::make_context;
use super::*;
use webgl_api::PixelArrayKind;

const TEXTURE_3D: u32 = 0x806f;
const TEXTURE_2D_ARRAY: u32 = 0x8c1a;
const RGBA: u32 = 0x1908;
const RGBA8: u32 = 0x8058;
const UBYTE: u32 = 0x1401;

fn webgl2() -> WebGlContext {
    let mut context = make_context(4, 4);
    context.profile = Profile::WebGl2;
    context
}

fn good(context: &mut WebGlContext, command: Command) {
    assert_eq!(
        context.dispatch(command),
        Reply::None,
        "{:?}",
        context.pending_error
    );
    assert_eq!(context.get_error(), WebGlError::NoError);
}

fn bad(context: &mut WebGlContext, command: Command, error: WebGlError) {
    assert_eq!(context.dispatch(command), Reply::Null);
    assert_eq!(context.get_error(), error);
}

fn bind(context: &mut WebGlContext, target: u32) -> WebGlTextureId {
    let id = context.create_texture();
    good(
        context,
        Command::BindTexture {
            target,
            texture: ObjectId(id.0),
        },
    );
    id
}

fn image(
    target: u32,
    level: i32,
    [width, height, depth]: [i32; 3],
    pixels: Option<PixelSource>,
) -> Command {
    Command::TexImage3D {
        target,
        level,
        internal_format: RGBA8,
        width,
        height,
        depth,
        border: 0,
        format: RGBA,
        ty: UBYTE,
        pixels,
    }
}

fn storage(target: u32, levels: i32, [width, height, depth]: [i32; 3]) -> Command {
    Command::TexStorage3D {
        target,
        levels,
        internal_format: RGBA8,
        width,
        height,
        depth,
    }
}

fn read_layer(
    context: &WebGlContext,
    id: WebGlTextureId,
    kind: TextureKind,
    level: i32,
    layer: u32,
) -> Vec<u8> {
    let image = context
        .volume_at_level(id, kind, level)
        .expect("defined volume level");
    let gpu = image.object.gpu.as_ref().expect("native volume");
    read_texture_bytes(
        &context.canvas.device,
        &context.canvas.queue,
        &gpu.texture,
        image.gpu_level,
        layer,
        [0, 0],
        [image.size[0], image.size[1]],
    )
    .expect("GPU layer readback")
}

#[test]
fn typed_volume_uses_source_offset_row_alignment_and_image_stride_in_order() {
    let mut context = webgl2();
    let id = bind(&mut context, TEXTURE_3D);
    for (pname, value) in [
        (0x0cf5, 8),
        (0x0cf2, 3),
        (0x806e, 3),
        (0x806d, 1),
        (0x0cf3, 1),
        (0x0cf4, 1),
    ] {
        good(&mut context, Command::PixelStorei { pname, value });
        assert_eq!(
            context.dispatch(Command::GetParameter(pname)),
            Reply::Int(i64::from(value))
        );
    }
    let mut samples = vec![231; 3]; // Offset is in elements, not full pixels.
    for layer in 0..3 {
        for row in 0..3 {
            for column in 0..3 {
                samples.extend_from_slice(&[layer * 50 + row * 10 + column, 0, 0, 255]);
            }
            samples.extend_from_slice(&[235; 4]); // 12 data bytes aligned up to 16.
        }
    }
    let upload = |bytes| {
        image(
            TEXTURE_3D,
            0,
            [1, 2, 2],
            Some(PixelSource {
                kind: PixelArrayKind::Byte,
                bytes,
                src_offset: 3,
            }),
        )
    };
    bad(
        &mut context,
        upload(samples[..3 + 2 * 48 + 2 * 16 + 4 + 3].to_vec()),
        WebGlError::InvalidOperation,
    );
    assert!(!context.textures.contains_key(&id));
    good(&mut context, upload(samples.clone()));
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture3D, 0, 0),
        [61, 0, 0, 255, 71, 0, 0, 255]
    );
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture3D, 0, 1),
        [111, 0, 0, 255, 121, 0, 0, 255]
    );

    good(
        &mut context,
        Command::PixelStorei {
            pname: 0x9240,
            value: 1,
        },
    );
    bad(&mut context, upload(samples), WebGlError::InvalidOperation);
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture3D, 0, 1),
        [111, 0, 0, 255, 121, 0, 0, 255]
    );
}

#[test]
fn volume_source_offset_advances_float_elements_and_rejects_insufficient_data() {
    let mut context = webgl2();
    let id = bind(&mut context, TEXTURE_2D_ARRAY);
    let bytes = [99.0f32, 1.0, 0.25, 0.75, 1.0]
        .into_iter()
        .flat_map(f32::to_ne_bytes)
        .collect::<Vec<_>>();
    let upload = |src_offset| Command::TexImage3D {
        target: TEXTURE_2D_ARRAY,
        level: 0,
        internal_format: 0x8814,
        width: 1,
        height: 1,
        depth: 1,
        border: 0,
        format: RGBA,
        ty: 0x1406,
        pixels: Some(PixelSource {
            kind: PixelArrayKind::Float32,
            bytes: bytes.clone(),
            src_offset,
        }),
    };
    bad(&mut context, upload(u64::MAX), WebGlError::InvalidOperation);
    bad(&mut context, upload(2), WebGlError::InvalidOperation);
    good(&mut context, upload(1));
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture2DArray, 0, 0),
        &bytes[4..]
    );
}

#[test]
fn dom_volume_flip_changes_slice_order_and_image_bitmap_bypasses_transforms() {
    let mut context = webgl2();
    let id = bind(&mut context, TEXTURE_2D_ARRAY);
    good(&mut context, storage(TEXTURE_2D_ARRAY, 1, [1, 1, 2]));
    for (pname, value) in [
        (0x0cf4, 1),
        (0x806e, 2),
        (0x806d, 1),
        (0x9240, 1),
        (0x9241, 1),
    ] {
        good(&mut context, Command::PixelStorei { pname, value });
    }
    let mut canonical = Vec::new();
    for row in 0..7 {
        canonical.extend_from_slice(&[0, 0, 0, 255, row * 20, 0, 0, 128]);
    }
    let upload = |apply_unpack_transform| Command::TexSubImage3D {
        target: TEXTURE_2D_ARRAY,
        level: 0,
        x_offset: 0,
        y_offset: 0,
        z_offset: 0,
        width: 1,
        height: 1,
        depth: 2,
        format: RGBA,
        ty: UBYTE,
        pixels: Some(PixelSource {
            kind: PixelArrayKind::DomRgba8 {
                width: 2,
                height: 7,
                premultiplied: false,
                apply_unpack_transform,
            },
            bytes: canonical.clone(),
            src_offset: 0,
        }),
    };
    good(&mut context, upload(true));
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture2DArray, 0, 0),
        [40, 0, 0, 128]
    );
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture2DArray, 0, 1),
        [20, 0, 0, 128]
    );
    good(&mut context, upload(false));
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture2DArray, 0, 0),
        [40, 0, 0, 128]
    );
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture2DArray, 0, 1),
        [80, 0, 0, 128]
    );
    good(
        &mut context,
        Command::PixelStorei {
            pname: 0x806d,
            value: 3,
        },
    );
    bad(&mut context, upload(false), WebGlError::InvalidOperation);
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture2DArray, 0, 1),
        [80, 0, 0, 128]
    );
}

#[test]
fn volume_depth_shrinks_but_array_layers_do_not_and_mip_limits_are_independent() {
    let mut context = webgl2();
    let volume = bind(&mut context, TEXTURE_3D);
    good(&mut context, storage(TEXTURE_3D, 4, [4, 4, 8]));
    assert_eq!(
        context
            .volume_at_level(volume, TextureKind::Texture3D, 3)
            .unwrap()
            .size,
        [1; 3]
    );
    assert_eq!(
        read_layer(&context, volume, TextureKind::Texture3D, 3, 0),
        [0; 4]
    );
    let array = bind(&mut context, TEXTURE_2D_ARRAY);
    bad(
        &mut context,
        storage(TEXTURE_2D_ARRAY, 4, [4, 4, 8]),
        WebGlError::InvalidOperation,
    );
    good(&mut context, storage(TEXTURE_2D_ARRAY, 3, [4, 4, 8]));
    assert_eq!(
        context
            .volume_at_level(array, TextureKind::Texture2DArray, 2)
            .unwrap()
            .size,
        [1, 1, 8]
    );
    let patch = |z_offset| Command::TexSubImage3D {
        target: TEXTURE_2D_ARRAY,
        level: 2,
        x_offset: 0,
        y_offset: 0,
        z_offset,
        width: 1,
        height: 1,
        depth: 1,
        format: RGBA,
        ty: UBYTE,
        pixels: Some(PixelSource {
            kind: PixelArrayKind::Byte,
            bytes: vec![7, 13, 29, 255],
            src_offset: 0,
        }),
    };
    good(&mut context, patch(7));
    bad(&mut context, patch(8), WebGlError::InvalidValue);
    assert_eq!(
        read_layer(&context, array, TextureKind::Texture2DArray, 2, 7),
        [7, 13, 29, 255]
    );
    assert_eq!(
        read_layer(&context, array, TextureKind::Texture2DArray, 2, 6),
        [0; 4]
    );
    assert_eq!(
        context.dispatch(Command::GetTexParameter {
            target: TEXTURE_3D,
            pname: 0x82df
        }),
        Reply::Int(4)
    );
    assert_eq!(
        context.dispatch(Command::GetTexParameter {
            target: TEXTURE_2D_ARRAY,
            pname: 0x82df
        }),
        Reply::Int(3)
    );
    bad(
        &mut context,
        image(TEXTURE_2D_ARRAY, 2, [1, 1, 8], None),
        WebGlError::InvalidOperation,
    );
    bad(
        &mut context,
        Command::BindTexture {
            target: TEXTURE_3D,
            texture: ObjectId(array.0),
        },
        WebGlError::InvalidOperation,
    );
    assert_eq!(
        context.dispatch(Command::GetParameter(0x806a)),
        Reply::Object(ObjectId(volume.0))
    );
    assert_eq!(
        context.dispatch(Command::GetParameter(0x8c1d)),
        Reply::Object(ObjectId(array.0))
    );
}

#[test]
fn mutable_volume_levels_are_independent_and_copy_touches_one_clipped_slice() {
    let mut context = webgl2();
    let id = bind(&mut context, TEXTURE_3D);
    good(&mut context, image(TEXTURE_3D, 2, [2, 2, 3], None));
    good(&mut context, image(TEXTURE_3D, 0, [1, 1, 2], None));
    good(&mut context, Command::ClearColor([0.0, 1.0, 0.0, 1.0]));
    good(&mut context, Command::Clear(0x4000));
    good(
        &mut context,
        Command::CopyTexSubImage3D {
            target: TEXTURE_3D,
            level: 2,
            x_offset: 0,
            y_offset: 0,
            z_offset: 1,
            x: -1,
            y: 0,
            width: 2,
            height: 1,
        },
    );
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture3D, 2, 1),
        [0, 0, 0, 0, 0, 255, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture3D, 2, 2),
        [0; 16]
    );
    assert_eq!(
        read_layer(&context, id, TextureKind::Texture3D, 0, 1),
        [0; 4]
    );
}

#[test]
fn volume_commands_and_unpack_state_are_webgl2_only() {
    let mut context = make_context(4, 4);
    bad(
        &mut context,
        storage(TEXTURE_3D, 1, [2; 3]),
        WebGlError::InvalidOperation,
    );
    bad(
        &mut context,
        Command::PixelStorei {
            pname: 0x806e,
            value: 2,
        },
        WebGlError::InvalidEnum,
    );
    bad(
        &mut context,
        Command::GetParameter(0x8073),
        WebGlError::InvalidEnum,
    );
    context.profile = Profile::WebGl2;
    assert_eq!(
        context.dispatch(Command::GetParameter(0x8073)),
        Reply::Int(i64::from(
            context.canvas.device.limits().max_texture_dimension_3d
        ))
    );
    assert_eq!(
        context.dispatch(Command::GetParameter(0x88ff)),
        Reply::Int(i64::from(
            context.canvas.device.limits().max_texture_array_layers
        ))
    );
    bad(
        &mut context,
        storage(TEXTURE_3D, 1, [2; 3]),
        WebGlError::InvalidOperation,
    );
    bad(
        &mut context,
        storage(TEXTURE_2D, 1, [2; 3]),
        WebGlError::InvalidEnum,
    );
    bad(
        &mut context,
        Command::PixelStorei {
            pname: 0x806d,
            value: -1,
        },
        WebGlError::InvalidValue,
    );
}

#[test]
fn generated_mips_reduce_depth_but_keep_array_layers_independent() {
    let mut context = webgl2();
    for (target, kind) in [
        (TEXTURE_3D, TextureKind::Texture3D),
        (TEXTURE_2D_ARRAY, TextureKind::Texture2DArray),
    ] {
        for immutable in [false, true] {
            let id = bind(&mut context, target);
            // Only depth can extend the 3D chain beyond level one. An array
            // with the same shape must not gain a third level.
            let volume = kind == TextureKind::Texture3D;
            let pixels = PixelSource {
                kind: PixelArrayKind::Byte,
                bytes: [0, 64, 128, 192]
                    .into_iter()
                    .flat_map(|r| [r, 0, 0, 255].repeat(2))
                    .collect(),
                src_offset: 0,
            };
            if immutable {
                good(
                    &mut context,
                    storage(target, if volume { 3 } else { 2 }, [2, 1, 4]),
                );
                good(
                    &mut context,
                    Command::TexSubImage3D {
                        target,
                        level: 0,
                        x_offset: 0,
                        y_offset: 0,
                        z_offset: 0,
                        width: 2,
                        height: 1,
                        depth: 4,
                        format: RGBA,
                        ty: UBYTE,
                        pixels: Some(pixels),
                    },
                );
            } else {
                good(&mut context, image(target, 0, [2, 1, 4], Some(pixels)));
            }
            good(&mut context, Command::GenerateMipmap(target));
            assert_eq!(
                read_layer(&context, id, kind, 0, 2),
                [128, 0, 0, 255].repeat(2)
            );
            if volume {
                assert_eq!(read_layer(&context, id, kind, 1, 0), [32, 0, 0, 255]);
                assert_eq!(read_layer(&context, id, kind, 1, 1), [160, 0, 0, 255]);
                assert_eq!(read_layer(&context, id, kind, 2, 0), [96, 0, 0, 255]);
            } else {
                for layer in 0..4 {
                    assert_eq!(
                        read_layer(&context, id, kind, 1, layer),
                        [layer as u8 * 64, 0, 0, 255]
                    );
                }
                assert!(context.volume_at_level(id, kind, 2).is_err());
            }
        }
    }
}
