// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::formats::{FloatPrecision, half_to_float};
use crate::webgl::framebuffers::ColorAttachment;
use wgpu::TextureFormat;

pub(in crate::webgl) fn is_float_color(format: TextureFormat) -> bool {
    FloatPrecision::for_storage(format).is_some() || format == TextureFormat::Rg11b10Ufloat
}

pub(super) fn read_rgba_float(
    canvas: &WebGlCanvas,
    color: &ColorAttachment<'_>,
    origin: [u32; 2],
    size: [u32; 2],
) -> Result<Vec<u8>, WebGlError> {
    let format = color.texture.format();
    let packed = read_texture_bytes(
        &canvas.device,
        &canvas.queue,
        color.texture,
        color.level,
        color.layer,
        origin,
        size,
    )?;
    if format == TextureFormat::Rgba32Float {
        return Ok(packed);
    }
    let stride = format
        .block_copy_size(None)
        .ok_or(WebGlError::InvalidOperation)? as usize;
    let mut bytes = Vec::new();
    let required = (packed.len() / stride)
        .checked_mul(16)
        .ok_or(WebGlError::OutOfMemory)?;
    bytes
        .try_reserve_exact(required)
        .map_err(|_| WebGlError::OutOfMemory)?;
    for pixel in packed.chunks_exact(stride) {
        let mut rgba = [0., 0., 0., 1.];
        if format == TextureFormat::Rg11b10Ufloat {
            // Same five exponent bits and bias as binary16, without sign.
            let word = u32::from_ne_bytes(pixel.try_into().unwrap());
            rgba[0] = half_to_float(((word & 0x7ff) << 4) as u16);
            rgba[1] = half_to_float((((word >> 11) & 0x7ff) << 4) as u16);
            rgba[2] = half_to_float(((word >> 22) << 5) as u16);
        } else {
            let width = stride / format.components() as usize;
            for (channel, raw) in rgba.iter_mut().zip(pixel.chunks_exact(width)) {
                *channel = if width == 2 {
                    half_to_float(u16::from_ne_bytes(raw.try_into().unwrap()))
                } else {
                    f32::from_ne_bytes(raw.try_into().unwrap())
                };
            }
        }
        bytes.extend(rgba.into_iter().flat_map(f32::to_ne_bytes));
    }
    Ok(bytes)
}
