// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn rgb_unpack_reads_aligned_rows_and_expands_opaque_alpha() {
    let format = upload_format(Profile::WebGl1, RGB, RGB, UBYTE).unwrap();
    let bytes = [16, 32, 64, 91, 128, 250, 255];
    let image = format.unpack(&bytes, 1, 2, 4, true, false).unwrap();
    assert_eq!(&*image, &[128, 250, 255, 255, 16, 32, 64, 255]);
    assert_eq!(
        format.unpack(&bytes[..6], 1, 2, 4, false, false),
        Err(WebGlError::InvalidOperation)
    );
}

#[test]
fn packed_color_words_preserve_channels() {
    let format = upload_format(Profile::WebGl1, RGB, RGB, RGB_565).unwrap();
    let source = 0x07ffu16.to_ne_bytes();
    let image = format.unpack(&source, 1, 1, 1, false, false).unwrap();
    assert_eq!(&*image, &[0, 255, 255, 255]);
    assert_eq!(format.view_kind(), PixelArrayKind::UnsignedShort);
}

#[test]
fn rg8_attachment_reads_as_rgba() {
    use webgl_api::{Command, PixelSource, ReadDestination, Reply};

    let mut context = super::super::test_support::make_context(4, 4);
    context.profile = Profile::WebGl2;
    let texture = context.create_texture();
    context.bind_texture_2d(Some(texture));
    assert_eq!(
        context.dispatch(Command::TexImage2D {
            target: 0x0de1,
            level: 0,
            internal_format: 0x822b,
            width: 1,
            height: 1,
            border: 0,
            format: RG,
            ty: UBYTE,
            pixels: Some(PixelSource {
                src_offset: 0,
                kind: PixelArrayKind::Byte,
                bytes: vec![32, 191]
            }),
        }),
        Reply::None,
    );
    let framebuffer = context.create_framebuffer();
    context.bind_framebuffer(Some(framebuffer));
    context.framebuffer_texture_2d(Some(texture));
    assert_eq!(
        context.dispatch(Command::ReadPixels {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            format: RGBA,
            ty: UBYTE,
            destination: ReadDestination::Bytes(4),
        }),
        Reply::PixelRows {
            x: 0,
            y: 0,
            row_bytes: 4,
            destination_stride: 4,
            bytes: vec![32, 191, 0, 255]
        },
    );
}
