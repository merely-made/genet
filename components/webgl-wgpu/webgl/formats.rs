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
pub(super) const HALF_FLOAT_OES: u32 = 0x8d61;
const UINT_2_10_10_10: u32 = 0x8368;
const UINT_10F_11F_11F: u32 = 0x8c3b;
const UINT_5_9_9_9: u32 = 0x8c3e;
const RGB_565: u32 = 0x8363;
const RGBA_4444: u32 = 0x8033;
const RGBA_5551: u32 = 0x8034;
const UINT_24_8: u32 = 0x84fa;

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
    LegacyFloat,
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
    pub(super) fn effective_color_format(self) -> u32 {
        match (self.internal_format(), self.source_type()) {
            (RGBA, UBYTE) => 0x8058,
            (RGBA, 0x8033) => 0x8056,
            (RGBA, 0x8034) => 0x8057,
            (RGB, UBYTE) => 0x8051,
            (RGB, 0x8363) => 0x8d62,
            (RED, UBYTE) => 0x8229,
            (RG, UBYTE) => 0x822b,
            (format, _) => format,
        }
    }
    pub(super) const fn compressed(internal: u32, storage: wgpu::TextureFormat) -> Self {
        Self::new(internal, internal, 0, 0, storage, Packing::Copy).sampled_only()
    }

    pub(super) fn view_kind(self) -> PixelArrayKind {
        match self.ty {
            BYTE => PixelArrayKind::SignedByte,
            UBYTE => PixelArrayKind::Byte,
            SHORT => PixelArrayKind::SignedShort,
            USHORT | HALF_FLOAT | HALF_FLOAT_OES | RGB_565 | RGBA_4444 | RGBA_5551 => {
                PixelArrayKind::UnsignedShort
            },
            INT => PixelArrayKind::SignedInt,
            UINT | UINT_2_10_10_10 | UINT_10F_11F_11F | UINT_5_9_9_9 | UINT_24_8 => {
                PixelArrayKind::UnsignedInt
            },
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

    pub(super) fn unpacked_pixel_width(self) -> Option<u32> {
        if self.is_depth() {
            Some(self.source_bytes_per_pixel)
        } else {
            self.storage.block_copy_size(None)
        }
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
        if self.storage == wgpu::TextureFormat::Depth32FloatStencil8
            && !device.features().contains(wgpu::Features::DEPTH32FLOAT_STENCIL8)
        {
            return Err(WebGlError::InvalidOperation);
        }
        let allowed = self
            .storage
            .guaranteed_format_features(device.features())
            .allowed_usages;
        let required = if self.is_depth() {
            U::TEXTURE_BINDING | U::RENDER_ATTACHMENT
        } else {
            U::TEXTURE_BINDING | U::COPY_SRC | U::COPY_DST
        };
        if !allowed.contains(required) {
            return Err(WebGlError::InvalidOperation);
        }
        Ok(required
            | (allowed & (U::COPY_SRC | U::COPY_DST))
            | if self.renderable || self.float_attachment_format().is_some() {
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

    pub(super) fn is_depth(self) -> bool {
        self.storage.has_depth_aspect()
    }

    pub(super) fn depth_stencil_bits(self) -> [u8; 2] {
        use wgpu::TextureFormat::*;
        match self.storage {
            Depth16Unorm => [16, 0],
            Depth24Plus => [24, 0],
            Depth32Float => [32, 0],
            Depth24PlusStencil8 => [24, 8],
            Depth32FloatStencil8 => [32, 8],
            _ => [0, 0],
        }
    }
}

use Packing::*;
use wgpu::TextureFormat::{R8Unorm, Rg8Unorm, Rgba8Unorm, Rgba8UnormSrgb};

mod depth_formats;
mod float_formats;
pub(super) use float_formats::FloatPrecision;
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
        .chain(depth_formats::SIZED)
        .chain(depth_formats::LEGACY)
        .copied()
}

pub(super) use depth_formats::{
    is_legacy_depth_format, legacy_depth_format, legacy_depth_supported,
};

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
    rows().find(|row| row.internal != row.external && row.internal == internal)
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
        let normalized_destination = unorm_byte(self.storage)
            || (profile == Profile::WebGl1 && self.is_legacy_float());
        if !unorm_byte(source.storage) || !normalized_destination {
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
            .unpacked_pixel_width()
            .ok_or(WebGlError::InvalidOperation)? as usize;
        let premultiply_rgba8 =
            layout.premultiply_alpha && matches!(self.storage, Rgba8Unorm | Rgba8UnormSrgb);
        let premultiply_float = layout.premultiply_alpha
            && self.is_legacy_float()
            && matches!(self.external, RGBA | LUMINANCE_ALPHA);
        if !layout.flip_y
            && !premultiply_rgba8
            && !premultiply_float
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
        if premultiply_rgba8 {
            for pixel in output.chunks_exact_mut(4) {
                let alpha = u16::from(pixel[3]);
                for channel in &mut pixel[..3] {
                    *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
                }
            }
        }
        if premultiply_float {
            self.premultiply_unpacked_float(&mut output);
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
            | LegacyFloat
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
mod tests;
