// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::borrow::Cow;

use super::formats::UnpackLayout;
use super::*;
use webgl_api::PixelArrayKind;

impl WebGlContext {
    pub(super) fn validate_unpacked_null(
        &self,
        source: Option<&PixelSource>,
    ) -> Result<(), WebGlError> {
        if source.is_none() && self.bound_pixel_unpack_buffer.is_some() {
            return Err(WebGlError::InvalidOperation);
        }
        Ok(())
    }

    pub(super) fn unpack_texture<'a>(
        &self,
        row: FormatRow,
        size: [u32; 2],
        source: &'a PixelSource,
    ) -> Result<Cow<'a, [u8]>, WebGlError> {
        self.unpack_texture_source(row, [size[0], size[1], 1], source, false)
    }

    pub(super) fn unpack_volume_texture<'a>(
        &self,
        row: FormatRow,
        size: [u32; 3],
        source: &'a PixelSource,
    ) -> Result<Cow<'a, [u8]>, WebGlError> {
        self.unpack_texture_source(row, size, source, true)
    }

    fn unpack_texture_source<'a>(
        &self,
        row: FormatRow,
        [upload_width, upload_height, depth]: [u32; 3],
        source: &'a PixelSource,
        is_volume: bool,
    ) -> Result<Cow<'a, [u8]>, WebGlError> {
        let image_height = if is_volume && self.unpack_image_height != 0 {
            self.unpack_image_height
        } else {
            upload_height
        };
        let skip_images = if is_volume {
            self.unpack_skip_images
        } else {
            0
        };
        let layout = UnpackLayout {
            alignment: self.unpack_alignment,
            row_length: self.unpack_row_length,
            skip: [self.unpack_skip_pixels, self.unpack_skip_rows],
            flip_y: self.unpack_flip_y,
            premultiply_alpha: self.unpack_premultiply_alpha,
        };
        if let PixelArrayKind::UnpackBuffer { offset } = source.kind {
            let id = self
                .bound_pixel_unpack_buffer
                .ok_or(WebGlError::InvalidOperation)?;
            if self.feedback.bound_output(id) {
                return Err(WebGlError::InvalidOperation);
            }
            let buffer = self.buffers.get(&id).ok_or(WebGlError::InvalidOperation)?;
            let bytes = unpack_buffer_texture(
                &self.canvas,
                buffer,
                row,
                [upload_width, upload_height, depth],
                offset,
                is_volume.then_some((image_height, skip_images)),
                layout,
            )?;
            return Ok(Cow::Owned(bytes));
        }
        if self.bound_pixel_unpack_buffer.is_some() {
            return Err(WebGlError::InvalidOperation);
        }
        if row.is_depth()
            && (row.source_type() == 0x8dad || matches!(source.kind, PixelArrayKind::DomRgba8 { .. }))
        {
            return Err(WebGlError::InvalidOperation);
        }
        if source.kind == PixelArrayKind::LostWebGlCanvas {
            return Err(WebGlError::InvalidOperation);
        }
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
                DomSlices {
                    region: Region {
                        offset: skip,
                        size: [upload_width, upload_height],
                    },
                    stride_rows: image_height,
                    skip_images,
                    depth,
                },
                flip_y,
                premultiplied,
                premultiply_alpha,
            )?;
            return Ok(Cow::Owned(bytes));
        }
        if is_volume && (self.unpack_flip_y || self.unpack_premultiply_alpha) {
            return Err(WebGlError::InvalidOperation);
        }
        if source.kind != row.view_kind() {
            return Err(WebGlError::InvalidOperation);
        }
        let element_bytes = unpack_element_width(source.kind)?;
        let offset_error = if is_volume {
            WebGlError::InvalidOperation
        } else {
            WebGlError::InvalidValue
        };
        let offset = source
            .src_offset
            .checked_mul(element_bytes)
            .and_then(|offset| usize::try_from(offset).ok())
            .ok_or(offset_error)?;
        let bytes = source.bytes.get(offset..).ok_or(offset_error)?;
        if is_volume {
            unpack_typed_volume(
                row,
                bytes,
                [upload_width, upload_height, depth],
                image_height,
                skip_images,
                layout,
            )
        } else {
            row.unpack_strided(bytes, [upload_width, upload_height], layout)
        }
    }
}

fn unpack_element_width(kind: PixelArrayKind) -> Result<u64, WebGlError> {
    match kind {
        PixelArrayKind::Byte | PixelArrayKind::SignedByte => Ok(1),
        PixelArrayKind::UnsignedShort | PixelArrayKind::SignedShort => Ok(2),
        PixelArrayKind::UnsignedInt | PixelArrayKind::SignedInt | PixelArrayKind::Float32 => Ok(4),
        _ => Err(WebGlError::InvalidOperation),
    }
}

fn unpack_buffer_texture(
    canvas: &WebGlCanvas,
    buffer: &BufferObject,
    row: FormatRow,
    [width, height, depth]: [u32; 3],
    offset: i64,
    volume_rows: Option<(u32, u32)>,
    mut layout: UnpackLayout,
) -> Result<Vec<u8>, WebGlError> {
    let invalid = WebGlError::InvalidOperation;
    let offset = u64::try_from(offset).map_err(|_| WebGlError::InvalidValue)?;
    let element_width = if row.source_type() == 0x8dad { 8 } else { unpack_element_width(row.view_kind())? };
    if layout.flip_y
        || layout.premultiply_alpha
        || offset % element_width != 0
    {
        return Err(invalid);
    }
    let [skip_x, skip_y] = layout.skip.map(u64::from);
    let (width64, height64) = (u64::from(width), u64::from(height));
    let row_length = u64::from(if layout.row_length == 0 {
        width
    } else {
        layout.row_length
    });
    let (image_height, skip_images) = volume_rows.unwrap_or((height, 0));
    if skip_x + width64 > row_length
        || (volume_rows.is_some() && skip_y + height64 > u64::from(image_height))
    {
        return Err(invalid);
    }
    if [width, height, depth].contains(&0) {
        return if offset <= buffer.byte_len {
            Ok(Vec::new())
        } else {
            Err(invalid)
        };
    }
    let pixel = row.source_pixel_width() as u64;
    let stride = (pixel * row_length)
        .checked_next_multiple_of(u64::from(layout.alignment))
        .ok_or(invalid)?;
    let first_row = u64::from(skip_images) * u64::from(image_height) + skip_y;
    let source_rows = u64::from(depth - 1) * u64::from(image_height) + height64;
    let row_bytes = width64 * pixel;
    let start = first_row
        .checked_mul(stride)
        .and_then(|first| first.checked_add(offset))
        .and_then(|first| first.checked_add(skip_x * pixel))
        .ok_or(invalid)?;
    let end = (source_rows - 1)
        .checked_mul(stride)
        .and_then(|extent| extent.checked_add(row_bytes))
        .and_then(|extent| extent.checked_add(start))
        .filter(|end| *end <= buffer.byte_len)
        .ok_or(invalid)?;
    if let Some(bytes) = buffer.cpu_bytes(canvas, start..end)? {
        layout.skip = [0, 0];
        if volume_rows.is_some() {
            return unpack_typed_volume(
                row,
                &bytes,
                [width, height, depth],
                image_height,
                0,
                layout,
            )
            .map(Cow::into_owned);
        }
        return row
            .unpack_strided(&bytes, [width, height], layout)
            .map(Cow::into_owned);
    }
    // A size-only allocation's contents are zero, even when unpack strides
    // span a large buffer. Materialize only the texels being written.
    let rows = height.checked_mul(depth).ok_or(WebGlError::OutOfMemory)?;
    if let Some(bytes) = row.zero_pixels(width, rows)? {
        return Ok(bytes);
    }
    let pixel_bytes = row.unpacked_pixel_width().ok_or(invalid)?;
    let mut bytes = reserve_volume_bytes([width, height, depth], pixel_bytes)?;
    bytes.resize(width as usize * rows as usize * pixel_bytes as usize, 0);
    Ok(bytes)
}

fn unpack_typed_volume(
    row: FormatRow,
    bytes: &[u8],
    [width, height, depth]: [u32; 3],
    image_height: u32,
    skip_images: u32,
    mut layout: UnpackLayout,
) -> Result<Cow<'_, [u8]>, WebGlError> {
    let invalid = WebGlError::InvalidOperation;
    let row_length = if layout.row_length == 0 {
        width
    } else {
        layout.row_length
    };
    if u64::from(layout.skip[0]) + u64::from(width) > u64::from(row_length)
        || u64::from(layout.skip[1]) + u64::from(height) > u64::from(image_height)
    {
        return Err(invalid);
    }
    if width == 0 || height == 0 || depth == 0 {
        return Ok(Cow::Borrowed(&bytes[..0]));
    }
    let first_row = skip_images
        .checked_mul(image_height)
        .and_then(|rows| rows.checked_add(layout.skip[1]))
        .ok_or(invalid)?;
    let last_row = (depth - 1)
        .checked_mul(image_height)
        .and_then(|rows| rows.checked_add(height - 1))
        .and_then(|rows| rows.checked_add(first_row))
        .ok_or(invalid)?;
    let source_pixel = row.source_pixel_width();
    let row_stride = (row_length as usize)
        .checked_mul(source_pixel)
        .and_then(|bytes| bytes.checked_next_multiple_of(layout.alignment as usize))
        .ok_or(invalid)?;
    let required = (last_row as usize)
        .checked_mul(row_stride)
        .and_then(|bytes| {
            bytes.checked_add((layout.skip[0] as usize + width as usize) * source_pixel)
        })
        .ok_or(invalid)?;
    if bytes.len() < required {
        return Err(invalid);
    }
    if height == image_height || depth == 1 {
        layout.skip[1] = first_row;
        let rows = height.checked_mul(depth).ok_or(invalid)?;
        return row.unpack_strided(bytes, [width, rows], layout);
    }
    let pixel_bytes = row.unpacked_pixel_width().ok_or(invalid)?;
    let mut output = reserve_volume_bytes([width, height, depth], pixel_bytes)?;
    for slice in 0..depth {
        layout.skip[1] = first_row + slice * image_height;
        let pixels = row.unpack_strided(bytes, [width, height], layout)?;
        output.extend_from_slice(&pixels);
    }
    Ok(Cow::Owned(output))
}

struct DomSlices {
    region: Region,
    stride_rows: u32,
    skip_images: u32,
    depth: u32,
}

fn unpack_dom(
    row: FormatRow,
    bytes: &[u8],
    source_size: [u32; 2],
    slices: DomSlices,
    flip_y: bool,
    source_premultiplied: bool,
    dest_premultiplied: bool,
) -> Result<Vec<u8>, WebGlError> {
    let DomSlices {
        region,
        stride_rows,
        skip_images,
        depth,
    } = slices;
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
    if depth == 0 || region.size.contains(&0) {
        return Ok(Vec::new());
    }
    let invalid = WebGlError::InvalidOperation;
    let first_row = (skip_images as usize)
        .checked_mul(stride_rows as usize)
        .and_then(|rows| rows.checked_add(skip_y))
        .ok_or(invalid)?;
    let end_row = (depth as usize - 1)
        .checked_mul(stride_rows as usize)
        .and_then(|rows| rows.checked_add(first_row))
        .and_then(|rows| rows.checked_add(upload_height))
        .ok_or(invalid)?;
    if end_row > height {
        return Err(invalid);
    }
    let pixel_bytes = row.storage.block_copy_size(None).ok_or(invalid)?;
    let mut output = reserve_volume_bytes([region.size[0], region.size[1], depth], pixel_bytes)?;
    for slice in 0..depth as usize {
        let first = first_row + slice * stride_rows as usize;
        for row_index in first..first + upload_height {
            // A DOM flip applies to the full source before choosing slices.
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
    }
    Ok(output)
}

fn reserve_volume_bytes(size: [u32; 3], pixel_bytes: u32) -> Result<Vec<u8>, WebGlError> {
    let capacity = size
        .into_iter()
        .try_fold(pixel_bytes as usize, |total, side| {
            total.checked_mul(side as usize)
        })
        .ok_or(WebGlError::OutOfMemory)?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(capacity)
        .map_err(|_| WebGlError::OutOfMemory)?;
    Ok(pixels)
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
