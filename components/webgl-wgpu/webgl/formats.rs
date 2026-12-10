// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::PixelArrayKind;

const RGB: u32 = 0x1907;
const RGBA: u32 = 0x1908;
const RED: u32 = 0x1903;
const RG: u32 = 0x8227;
const ALPHA: u32 = 0x1906;
const LUMINANCE: u32 = 0x1909;
const LUMINANCE_ALPHA: u32 = 0x190a;
const UBYTE: u32 = 0x1401;
const RGB_565: u32 = 0x8363;
const RGBA_4444: u32 = 0x8033;
const RGBA_5551: u32 = 0x8034;

#[derive(Clone, Copy)]
enum Packing {
    Copy,
    Rgb,
    Alpha,
    Luminance,
    LuminanceAlpha,
    Channels([u8; 4]),
    PackedWord([u8; 4]),
}

#[derive(Clone, Copy)]
pub(super) struct FormatRow {
    internal: u32,
    external: u32,
    ty: u32,
    webgl2_only: bool,
    source_bytes_per_pixel: u32,
    pub(super) storage: wgpu::TextureFormat,
    pub(super) renderable: bool,
    packing: Packing,
}

impl FormatRow {
    pub(super) fn view_kind(self) -> PixelArrayKind {
        if self.ty == UBYTE {
            PixelArrayKind::Byte
        } else {
            PixelArrayKind::UnsignedShort
        }
    }

    const fn new(
        internal: u32,
        external: u32,
        ty: u32,
        source_bytes_per_pixel: u32,
        storage: wgpu::TextureFormat,
        packing: Packing,
    ) -> Self {
        Self {
            internal,
            external,
            ty,
            webgl2_only: internal != external,
            source_bytes_per_pixel,
            storage,
            renderable: true,
            packing,
        }
    }

    const fn sampled_only(mut self) -> Self {
        self.renderable = false;
        self
    }
}

use Packing::*;
use wgpu::TextureFormat::{R8Unorm, Rg8Unorm, Rgba8Unorm, Rgba8UnormSrgb};

const NORMALIZED_COLOR: &[FormatRow] = &[
    FormatRow::new(ALPHA, ALPHA, UBYTE, 1, Rgba8Unorm, Alpha).sampled_only(),
    FormatRow::new(LUMINANCE, LUMINANCE, UBYTE, 1, Rgba8Unorm, Luminance).sampled_only(),
    FormatRow::new(
        LUMINANCE_ALPHA,
        LUMINANCE_ALPHA,
        UBYTE,
        2,
        Rgba8Unorm,
        LuminanceAlpha,
    )
    .sampled_only(),
    FormatRow::new(RGB, RGB, UBYTE, 3, Rgba8Unorm, Rgb),
    FormatRow::new(RGB, RGB, RGB_565, 2, Rgba8Unorm, PackedWord([5, 6, 5, 0])).sampled_only(),
    FormatRow::new(RGBA, RGBA, UBYTE, 4, Rgba8Unorm, Copy),
    FormatRow::new(
        RGBA,
        RGBA,
        RGBA_4444,
        2,
        Rgba8Unorm,
        PackedWord([4, 4, 4, 4]),
    )
    .sampled_only(),
    FormatRow::new(
        RGBA,
        RGBA,
        RGBA_5551,
        2,
        Rgba8Unorm,
        PackedWord([5, 5, 5, 1]),
    )
    .sampled_only(),
    FormatRow::new(0x8229, RED, UBYTE, 1, R8Unorm, Copy),
    FormatRow::new(0x822b, RG, UBYTE, 2, Rg8Unorm, Copy),
    FormatRow::new(0x8051, RGB, UBYTE, 3, Rgba8Unorm, Rgb),
    FormatRow::new(0x8c41, RGB, UBYTE, 3, Rgba8UnormSrgb, Rgb).sampled_only(),
    FormatRow::new(0x8d62, RGB, UBYTE, 3, Rgba8Unorm, Channels([5, 6, 5, 0])).sampled_only(),
    FormatRow::new(
        0x8d62,
        RGB,
        RGB_565,
        2,
        Rgba8Unorm,
        PackedWord([5, 6, 5, 0]),
    )
    .sampled_only(),
    FormatRow::new(0x8056, RGBA, UBYTE, 4, Rgba8Unorm, Channels([4, 4, 4, 4])).sampled_only(),
    FormatRow::new(
        0x8056,
        RGBA,
        RGBA_4444,
        2,
        Rgba8Unorm,
        PackedWord([4, 4, 4, 4]),
    )
    .sampled_only(),
    FormatRow::new(0x8057, RGBA, UBYTE, 4, Rgba8Unorm, Channels([5, 5, 5, 1])).sampled_only(),
    FormatRow::new(
        0x8057,
        RGBA,
        RGBA_5551,
        2,
        Rgba8Unorm,
        PackedWord([5, 5, 5, 1]),
    )
    .sampled_only(),
    FormatRow::new(0x8058, RGBA, UBYTE, 4, Rgba8Unorm, Copy),
    FormatRow::new(0x8c43, RGBA, UBYTE, 4, Rgba8UnormSrgb, Copy),
];

pub(super) fn upload_format(
    profile: Profile,
    internal: u32,
    external: u32,
    ty: u32,
) -> Option<FormatRow> {
    NORMALIZED_COLOR.iter().copied().find(|row| {
        (profile == Profile::WebGl2 || !row.webgl2_only)
            && row.internal == internal
            && row.external == external
            && row.ty == ty
    })
}

impl FormatRow {
    pub(super) fn unpack<'a>(
        self,
        pixels: &'a [u8],
        width: u32,
        height: u32,
        alignment: u32,
        flip_y: bool,
        premultiply_alpha: bool,
    ) -> Result<std::borrow::Cow<'a, [u8]>, WebGlError> {
        use std::borrow::Cow;
        let row_bytes = (width * self.source_bytes_per_pixel) as usize;
        let height = height as usize;
        let row_stride = row_bytes.next_multiple_of(alignment as usize);
        let required = match height {
            0 => 0,
            _ => row_stride
                .checked_mul(height - 1)
                .and_then(|offset| offset.checked_add(row_bytes))
                .ok_or(WebGlError::InvalidOperation)?,
        };
        let source = pixels.get(..required).ok_or(WebGlError::InvalidOperation)?;
        let channels = self
            .storage
            .block_copy_size(None)
            .expect("known color format") as usize;
        let premultiply_alpha = premultiply_alpha && channels == 4;
        if !flip_y && !premultiply_alpha && row_bytes == row_stride && matches!(self.packing, Copy)
        {
            return Ok(Cow::Borrowed(source));
        }
        let capacity = (width as usize)
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(channels))
            .ok_or(WebGlError::InvalidOperation)?;
        let mut output = Vec::with_capacity(capacity);
        for output_row in 0..height {
            let row = if flip_y {
                height - output_row - 1
            } else {
                output_row
            };
            let start = row * row_stride;
            let row = &source[start..start + row_bytes];
            if matches!(self.packing, Copy) {
                output.extend_from_slice(row);
            } else {
                for pixel in row.chunks_exact(self.source_bytes_per_pixel as usize) {
                    output.extend_from_slice(&self.rgba8(pixel));
                }
            }
        }
        if premultiply_alpha {
            for pixel in output.chunks_exact_mut(4) {
                let alpha = u16::from(pixel[3]);
                for channel in &mut pixel[..3] {
                    *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
                }
            }
        }
        Ok(Cow::Owned(output))
    }

    pub(super) fn zero_pixels(
        self,
        width: u32,
        height: u32,
    ) -> Option<std::borrow::Cow<'static, [u8]>> {
        match self.packing {
            Rgb | Luminance | Channels([_, _, _, 0]) | PackedWord([_, _, _, 0]) => Some(
                std::borrow::Cow::Owned([0, 0, 0, 255].repeat((width * height) as usize)),
            ),
            _ => None,
        }
    }

    fn rgba8(self, pixel: &[u8]) -> [u8; 4] {
        match self.packing {
            Copy => unreachable!("copy formats do not expand"),
            Rgb => [pixel[0], pixel[1], pixel[2], 255],
            Alpha => [0, 0, 0, pixel[0]],
            Luminance => [pixel[0], pixel[0], pixel[0], 255],
            LuminanceAlpha => [pixel[0], pixel[0], pixel[0], pixel[1]],
            Channels(bits) => {
                let mut out = [0, 0, 0, 255];
                for ((value, bits), out) in pixel.iter().zip(bits).zip(&mut out) {
                    let max = (1u16 << bits) - 1;
                    let quantized = (u16::from(*value) * max + 127) / 255;
                    *out = to_byte(quantized, max);
                }
                out
            },
            PackedWord(bits) => {
                let mut out = [0, 0, 0, 255];
                let source = u16::from_ne_bytes([pixel[0], pixel[1]]);
                let mut shift = 16;
                for (bits, out) in bits.into_iter().zip(&mut out) {
                    if bits != 0 {
                        shift -= bits;
                        let max = (1u16 << bits) - 1;
                        *out = to_byte((source >> shift) & max, max);
                    }
                }
                out
            },
        }
    }
}

fn to_byte(value: u16, max: u16) -> u8 {
    ((value * 255 + max / 2) / max) as u8
}

#[cfg(test)]
mod tests {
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
}
