// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::framebuffers::ColorAttachment;
use wgpu::TextureFormat;

pub(super) fn read_rgba_integer(
    canvas: &WebGlCanvas,
    color: &ColorAttachment<'_>,
    origin: [u32; 2],
    size: [u32; 2],
    signed: bool,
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
    )
    .ok_or(WebGlError::InvalidOperation)?;
    if matches!(
        format,
        TextureFormat::Rgba32Uint | TextureFormat::Rgba32Sint
    ) {
        if color.implicit_alpha {
            let mut rgba = packed;
            for pixel in rgba.chunks_exact_mut(16) {
                pixel[12..].copy_from_slice(&1_u32.to_ne_bytes());
            }
            return Ok(rgba);
        }
        return Ok(packed);
    }
    let mut rgba = Vec::new();
    let output_len = u64::from(size[0])
        .checked_mul(u64::from(size[1]))
        .and_then(|pixels| pixels.checked_mul(16))
        .and_then(|bytes| usize::try_from(bytes).ok())
        .ok_or(WebGlError::OutOfMemory)?;
    rgba.try_reserve_exact(output_len)
        .map_err(|_| WebGlError::OutOfMemory)?;
    if format == TextureFormat::Rgb10a2Uint {
        for pixel in packed.chunks_exact(4) {
            let word = u32::from_ne_bytes(pixel.try_into().unwrap());
            for channel in [
                word & 1023,
                (word >> 10) & 1023,
                (word >> 20) & 1023,
                word >> 30,
            ] {
                rgba.extend_from_slice(&channel.to_ne_bytes());
            }
        }
    } else {
        let native_channels = format.components() as usize;
        let bytes_per_pixel = format
            .block_copy_size(None)
            .ok_or(WebGlError::InvalidOperation)? as usize;
        let storage_channels = if color.implicit_alpha {
            native_channels.min(3)
        } else {
            native_channels
        };
        let width = bytes_per_pixel / native_channels;
        for pixel in packed.chunks_exact(bytes_per_pixel) {
            let mut words = [0, 0, 0, 1];
            for (channel, raw) in words
                .iter_mut()
                .zip(pixel.chunks_exact(width))
                .take(storage_channels)
            {
                *channel = match (raw, signed) {
                    ([value], false) => u32::from(*value),
                    ([value], true) => i32::from(*value as i8) as u32,
                    ([lo, hi], false) => u32::from(u16::from_ne_bytes([*lo, *hi])),
                    ([lo, hi], true) => i32::from(i16::from_ne_bytes([*lo, *hi])) as u32,
                    ([a, b, c, d], _) => u32::from_ne_bytes([*a, *b, *c, *d]),
                    _ => return Err(WebGlError::InvalidOperation),
                };
            }
            for word in words {
                rgba.extend_from_slice(&word.to_ne_bytes());
            }
        }
    }
    Ok(rgba)
}
