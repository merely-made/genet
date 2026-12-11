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
const BYTE: u32 = 0x1400;
const SHORT: u32 = 0x1402;
const USHORT: u32 = 0x1403;
const INT: u32 = 0x1404;
const UINT: u32 = 0x1405;
const FLOAT: u32 = 0x1406;
const HALF_FLOAT: u32 = 0x140b;
const UINT_2_10_10_10: u32 = 0x8368;
const UINT_10F_11F_11F: u32 = 0x8c3b;
const UINT_5_9_9_9: u32 = 0x8c3e;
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
    ExpandRgb { component_bytes: u8, one: u32 },
    FloatToHalf { channels: u8 },
    PackedFloat { shared_exponent: bool },
    Rgb5A1From1010102,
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
    pub(super) const fn compressed(internal: u32, storage: wgpu::TextureFormat) -> Self {
        Self::new(internal, internal, 0, 0, storage, Packing::Copy).sampled_only()
    }

    pub(super) fn view_kind(self) -> PixelArrayKind {
        match self.ty {
            BYTE => PixelArrayKind::SignedByte,
            UBYTE => PixelArrayKind::Byte,
            SHORT => PixelArrayKind::SignedShort,
            USHORT | HALF_FLOAT | RGB_565 | RGBA_4444 | RGBA_5551 => PixelArrayKind::UnsignedShort,
            INT => PixelArrayKind::SignedInt,
            UINT | UINT_2_10_10_10 | UINT_10F_11F_11F | UINT_5_9_9_9 => PixelArrayKind::UnsignedInt,
            FLOAT => PixelArrayKind::Float32,
            _ => PixelArrayKind::Other,
        }
    }

    pub(super) fn internal_format(self) -> u32 {
        self.internal
    }

    pub(super) fn external_format(self) -> u32 {
        self.external
    }

    pub(super) fn source_type(self) -> u32 {
        self.ty
    }

    pub(super) fn source_pixel_width(self) -> usize {
        self.source_bytes_per_pixel as usize
    }

    pub(super) fn same_cube_format(self, other: Self) -> bool {
        self.internal == other.internal
            && self.storage == other.storage
            && (self.webgl2_only || self.ty == other.ty)
    }

    pub(super) fn storage_usage(
        self,
        device: &wgpu::Device,
    ) -> Result<wgpu::TextureUsages, WebGlError> {
        use wgpu::TextureUsages as U;
        let allowed = self
            .storage
            .guaranteed_format_features(device.features())
            .allowed_usages;
        let required = U::TEXTURE_BINDING | U::COPY_SRC | U::COPY_DST;
        if !allowed.contains(required) {
            return Err(WebGlError::InvalidOperation);
        }
        Ok(required
            | if self.renderable {
                allowed & U::RENDER_ATTACHMENT
            } else {
                U::empty()
            })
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

mod float_formats;
mod integer_formats;
mod pack;
pub(super) use pack::half_to_float;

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
    FormatRow::new(
        0x8057,
        RGBA,
        UINT_2_10_10_10,
        4,
        Rgba8Unorm,
        Rgb5A1From1010102,
    )
    .sampled_only(),
    FormatRow::new(
        0x8059,
        RGBA,
        UINT_2_10_10_10,
        4,
        wgpu::TextureFormat::Rgb10a2Unorm,
        Copy,
    ),
    FormatRow::new(0x8f94, RED, BYTE, 1, wgpu::TextureFormat::R8Snorm, Copy).sampled_only(),
    FormatRow::new(0x8f95, RG, BYTE, 2, wgpu::TextureFormat::Rg8Snorm, Copy).sampled_only(),
    FormatRow::new(
        0x8f96,
        RGB,
        BYTE,
        3,
        wgpu::TextureFormat::Rgba8Snorm,
        ExpandRgb {
            component_bytes: 1,
            one: 127,
        },
    )
    .sampled_only(),
    FormatRow::new(0x8f97, RGBA, BYTE, 4, wgpu::TextureFormat::Rgba8Snorm, Copy).sampled_only(),
];

fn rows() -> impl Iterator<Item = FormatRow> {
    NORMALIZED_COLOR
        .iter()
        .chain(float_formats::ROWS)
        .chain(integer_formats::ROWS)
        .copied()
}

pub(super) fn upload_format(
    profile: Profile,
    internal: u32,
    external: u32,
    ty: u32,
) -> Option<FormatRow> {
    rows().find(|row| {
        (profile == Profile::WebGl2 || !row.webgl2_only)
            && row.internal == internal
            && row.external == external
            && row.ty == ty
    })
}

pub(super) fn sized_format(internal: u32) -> Option<FormatRow> {
    rows().find(|row| row.webgl2_only && row.internal == internal)
}

pub(super) fn upload_format_error(
    profile: Profile,
    internal: u32,
    external: u32,
    ty: u32,
) -> WebGlError {
    let exposed = |row: FormatRow| profile == Profile::WebGl2 || !row.webgl2_only;
    if !rows().any(|row| exposed(row) && row.internal == internal)
        || !rows().any(|row| exposed(row) && row.external == external)
        || !rows().any(|row| exposed(row) && row.ty == ty)
    {
        WebGlError::InvalidEnum
    } else {
        WebGlError::InvalidOperation
    }
}

pub(super) fn rgba8_format() -> FormatRow {
    upload_format(Profile::WebGl1, RGBA, RGBA, UBYTE).expect("RGBA8 exists in both profiles")
}

pub(super) fn copy_format(profile: Profile, internal_format: u32) -> Option<FormatRow> {
    rows().find(|row| {
        row.internal == internal_format && (profile == Profile::WebGl2 || !row.webgl2_only)
    })
}

impl FormatRow {
    pub(super) fn native_copy(self, source: Self) -> bool {
        self.storage == source.storage
            && self.external == source.external
            && (self.internal == source.internal
                || (!self.is_expanded_packed() && !source.is_expanded_packed()))
    }

    pub(super) fn accepts_normalized_copy(self, source: Self, profile: Profile) -> bool {
        let unorm_byte =
            |format| matches!(format, R8Unorm | Rg8Unorm | Rgba8Unorm | Rgba8UnormSrgb);
        if !unorm_byte(source.storage) || !unorm_byte(self.storage) {
            return false;
        }
        if profile == Profile::WebGl2 && self.webgl2_only && self.is_expanded_packed() {
            // Sized WebGL 2 copies require equal component precision.
            return false;
        }
        let present = |external| match external {
            ALPHA => 0b1000,
            RED | LUMINANCE => 0b0001,
            RG => 0b0011,
            LUMINANCE_ALPHA => 0b1001,
            RGB => 0b0111,
            RGBA => 0b1111,
            _ => 0,
        };
        present(source.external) & present(self.external) == present(self.external)
    }

    fn is_expanded_packed(self) -> bool {
        matches!(
            self.packing,
            Channels(_) | PackedWord(_) | Rgb5A1From1010102
        )
    }
}

impl FormatRow {
    #[cfg(test)]
    pub(super) fn unpack<'a>(
        self,
        pixels: &'a [u8],
        width: u32,
        height: u32,
        alignment: u32,
        flip_y: bool,
        premultiply_alpha: bool,
    ) -> Result<std::borrow::Cow<'a, [u8]>, WebGlError> {
        self.unpack_strided(
            pixels,
            [width, height],
            UnpackLayout {
                alignment,
                row_length: 0,
                skip: [0, 0],
                flip_y,
                premultiply_alpha,
            },
        )
    }

    pub(super) fn unpack_strided<'a>(
        self,
        pixels: &'a [u8],
        [width, height]: [u32; 2],
        layout: UnpackLayout,
    ) -> Result<std::borrow::Cow<'a, [u8]>, WebGlError> {
        use std::borrow::Cow;
        let pixel_bytes = self.source_bytes_per_pixel as usize;
        let row_bytes = width as usize * pixel_bytes;
        let height = height as usize;
        let row_length = if layout.row_length == 0 {
            width
        } else {
            layout.row_length
        };
        if u64::from(layout.skip[0]) + u64::from(width) > u64::from(row_length) {
            return Err(WebGlError::InvalidOperation);
        }
        if width == 0 || height == 0 {
            return Ok(Cow::Borrowed(&pixels[..0]));
        }
        let row_stride = (row_length as usize)
            .checked_mul(pixel_bytes)
            .and_then(|row| row.checked_next_multiple_of(layout.alignment as usize))
            .ok_or(WebGlError::InvalidOperation)?;
        let starting_byte = row_stride
            .checked_mul(layout.skip[1] as usize)
            .and_then(|row| row.checked_add(layout.skip[0] as usize * pixel_bytes))
            .ok_or(WebGlError::InvalidOperation)?;
        let required = row_stride
            .checked_mul(height - 1)
            .and_then(|offset| offset.checked_add(row_bytes))
            .and_then(|bytes| bytes.checked_add(starting_byte))
            .ok_or(WebGlError::InvalidOperation)?;
        let source = pixels
            .get(starting_byte..required)
            .ok_or(WebGlError::InvalidOperation)?;
        let channels = self
            .storage
            .block_copy_size(None)
            .expect("known color format") as usize;
        let premultiply_alpha =
            layout.premultiply_alpha && matches!(self.storage, Rgba8Unorm | Rgba8UnormSrgb);
        if !layout.flip_y
            && !premultiply_alpha
            && row_bytes == row_stride
            && matches!(self.packing, Copy)
        {
            return Ok(Cow::Borrowed(source));
        }
        let capacity = (width as usize)
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(channels))
            .ok_or(WebGlError::InvalidOperation)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(capacity)
            .map_err(|_| WebGlError::OutOfMemory)?;
        for output_row in 0..height {
            let row = if layout.flip_y {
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
                    self.pack_pixel(pixel, &mut output);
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
    ) -> Result<Option<Vec<u8>>, WebGlError> {
        let mut pixel = Vec::new();
        self.pack_pixel(&[0; 16][..self.source_bytes_per_pixel as usize], &mut pixel);
        if pixel.iter().all(|byte| *byte == 0) {
            return Ok(None);
        }
        let size = width as usize * height as usize * pixel.len();
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(size)
            .map_err(|_| WebGlError::OutOfMemory)?;
        for _ in 0..width as usize * height as usize {
            pixels.extend_from_slice(&pixel);
        }
        Ok(Some(pixels))
    }

    fn rgba8(self, pixel: &[u8]) -> [u8; 4] {
        match self.packing {
            Copy
            | ExpandRgb { .. }
            | FloatToHalf { .. }
            | PackedFloat { .. }
            | Rgb5A1From1010102 => {
                unreachable!("encodings which do not use RGBA8 have their own packer")
            },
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

#[derive(Clone, Copy)]
pub(super) struct UnpackLayout {
    pub(super) alignment: u32,
    pub(super) row_length: u32,
    pub(super) skip: [u32; 2],
    pub(super) flip_y: bool,
    pub(super) premultiply_alpha: bool,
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
}
