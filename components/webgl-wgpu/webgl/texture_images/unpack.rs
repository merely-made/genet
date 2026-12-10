// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::borrow::Cow;

use super::formats::UnpackLayout;
use super::*;
use webgl_api::PixelArrayKind;

impl WebGlContext {
    pub(super) fn unpack_texture<'a>(
        &self,
        row: FormatRow,
        size: [u32; 2],
        source: &'a PixelSource,
    ) -> Result<Cow<'a, [u8]>, WebGlError> {
        if source.kind == PixelArrayKind::UnavailableDom {
            return Err(WebGlError::InvalidValue);
        }
        if let PixelArrayKind::DomRgba8 {
            width,
            height,
            premultiplied,
            apply_unpack_transform,
        } = source.kind
        {
            if source.src_offset != 0 {
                return Err(WebGlError::InvalidValue);
            }
            let skip = [self.unpack_skip_pixels, self.unpack_skip_rows];
            let flip_y = apply_unpack_transform && self.unpack_flip_y;
            let premultiply_alpha = if apply_unpack_transform {
                self.unpack_premultiply_alpha
            } else {
                premultiplied
            };
            let bytes = unpack_dom(
                row,
                &source.bytes,
                [width, height],
                Region { offset: skip, size },
                flip_y,
                premultiplied,
                premultiply_alpha,
            )?;
            return Ok(Cow::Owned(bytes));
        }
        if source.kind != row.view_kind() {
            return Err(WebGlError::InvalidOperation);
        }
        let element_bytes = match source.kind {
            PixelArrayKind::Byte | PixelArrayKind::SignedByte => 1,
            PixelArrayKind::UnsignedShort | PixelArrayKind::SignedShort => 2,
            PixelArrayKind::UnsignedInt | PixelArrayKind::SignedInt | PixelArrayKind::Float32 => 4,
            _ => return Err(WebGlError::InvalidOperation),
        };
        let offset = source
            .src_offset
            .checked_mul(element_bytes)
            .and_then(|offset| usize::try_from(offset).ok())
            .ok_or(WebGlError::InvalidValue)?;
        let bytes = source.bytes.get(offset..).ok_or(WebGlError::InvalidValue)?;
        row.unpack_strided(
            bytes,
            size,
            UnpackLayout {
                alignment: self.unpack_alignment,
                row_length: self.unpack_row_length,
                skip: [self.unpack_skip_pixels, self.unpack_skip_rows],
                flip_y: self.unpack_flip_y,
                premultiply_alpha: self.unpack_premultiply_alpha,
            },
        )
    }
}

fn unpack_dom(
    row: FormatRow,
    bytes: &[u8],
    source_size: [u32; 2],
    region: Region,
    flip_y: bool,
    source_premultiplied: bool,
    dest_premultiplied: bool,
) -> Result<Vec<u8>, WebGlError> {
    let [width, height] = source_size.map(|value| value as usize);
    let [upload_width, upload_height] = region.size.map(|value| value as usize);
    let [skip_x, skip_y] = region.offset.map(|value| value as usize);
    let source_stride = width.checked_mul(4).ok_or(WebGlError::InvalidValue)?;
    let source_len = source_stride
        .checked_mul(height)
        .ok_or(WebGlError::InvalidValue)?;
    if bytes.len() != source_len || !region.fits(source_size) {
        return Err(WebGlError::InvalidOperation);
    }
    let pixel_bytes = row
        .storage
        .block_copy_size(None)
        .ok_or(WebGlError::InvalidOperation)? as usize;
    let capacity = upload_width
        .checked_mul(upload_height)
        .and_then(|pixels| pixels.checked_mul(pixel_bytes))
        .ok_or(WebGlError::OutOfMemory)?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(capacity)
        .map_err(|_| WebGlError::OutOfMemory)?;
    for row_index in skip_y..skip_y + upload_height {
        let input_y = if flip_y {
            height - row_index - 1
        } else {
            row_index
        };
        let start = input_y * source_stride + skip_x * 4;
        for source_pixel in bytes[start..start + upload_width * 4].chunks_exact(4) {
            let mut rgba: [u8; 4] = source_pixel
                .try_into()
                .expect("DOM pixel has four components");
            adjust_premultiplication(&mut rgba, source_premultiplied, dest_premultiplied);
            row.pack_dom_pixel(rgba, &mut output)?;
        }
    }
    Ok(output)
}

fn adjust_premultiplication(rgba: &mut [u8; 4], source: bool, destination: bool) {
    let alpha = u16::from(rgba[3]);
    match (source, destination) {
        (true, false) if alpha != 0 => {
            for value in &mut rgba[..3] {
                *value = ((u16::from(*value) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        },
        (false, true) => {
            for value in &mut rgba[..3] {
                *value = ((u16::from(*value) * alpha + 127) / 255) as u8;
            }
        },
        _ => {},
    }
}
