// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Image sources outside a context: ImageBitmap crops and resizes, ImageData
//! uploads, and the codecs behind `convertToBlob` and Blob decoding.

use super::{CanvasRegistry, admissible};
use genet_canvas2d::context::pixels::{premultiply, unpremultiply};
use genet_canvas2d::keywords::SmoothingQuality;
use genet_canvas2d::{CanvasBackendPolicy, Context2d, make_surface};
use netrender::vello_backends::surface::{SurfacePixmap, premultiplied_pixmap};
use std::sync::Arc;

/// Straight RGBA8 as a premultiplied image.
pub(crate) fn from_straight(mut data: Vec<u8>, (width, height): (u32, u32)) -> Option<Arc<SurfacePixmap>> {
    premultiply(&mut data);
    premultiplied_pixmap(data, u16::try_from(width).ok()?, u16::try_from(height).ok()?)
        .ok()
        .map(Arc::new)
}

/// An image's pixels as straight RGBA8.
pub(crate) fn to_straight(image: &SurfacePixmap) -> Vec<u8> {
    let mut data = image.data_as_u8_slice().to_vec();
    unpremultiply(&mut data);
    data
}

/// Canvas composites from premultiplied pixels. A straight-alpha bitmap
/// additionally owns its actual bytes, including RGB under zero alpha.
#[derive(Clone)]
pub(super) struct ImagePixels {
    pub(super) canvas: Arc<SurfacePixmap>,
    pub(super) straight: Option<Arc<[u8]>>,
}

impl ImagePixels {
    fn from_straight(bytes: Vec<u8>, size: (u32, u32), keep_straight: bool) -> Option<Self> {
        let straight = keep_straight.then(|| Arc::from(bytes.as_slice()));
        let canvas = from_straight(bytes, size)?;
        Some(Self { canvas, straight })
    }
}

#[derive(Clone, Copy)]
struct Crop {
    rect: [f64; 4],
    size: (u32, u32),
    quality: Option<SmoothingQuality>,
    flip_y: bool,
}

impl CanvasRegistry {
    pub(crate) fn image(&self, id: u32) -> Option<Arc<SurfacePixmap>> {
        self.images.0.get(&id).map(|image| Arc::clone(&image.canvas))
    }

    pub(crate) fn image_rgba8(&self, id: u32, straight: bool) -> Option<Vec<u8>> {
        if straight {
            self.straight_rgba8(id).map(|bytes| bytes.to_vec())
        } else {
            self.image(id).map(|image| image.data_as_u8_slice().to_vec())
        }
    }

    pub(super) fn straight_rgba8(&self, id: u32) -> Option<Arc<[u8]>> {
        let image = self.images.0.get(&id)?;
        Some(
            image.straight.clone()
                .unwrap_or_else(|| Arc::from(to_straight(&image.canvas))),
        )
    }

    fn crop(&mut self, id: u32, crop: Crop, keep_straight: bool) -> Option<u32> {
        let image = self.images.0.get(&id)?.clone();
        let (width, height) = crop.size;
        if width == 0 || height == 0 || !admissible(width, height) {
            return None;
        }
        let output = if let Some(straight) = &image.straight {
            let size = (u32::from(image.canvas.width()), u32::from(image.canvas.height()));
            let bytes = if crop.rect[2..] == [f64::from(width), f64::from(height)] {
                crop_straight_rows(straight, size, crop)
            } else {
                self.resize_straight(&image, straight, crop)?
            };
            ImagePixels::from_straight(bytes, crop.size, keep_straight)?
        } else {
            let canvas = self.crop_pixmap(&image.canvas, crop)?;
            let straight = keep_straight.then(|| Arc::from(to_straight(&canvas)));
            ImagePixels { canvas, straight }
        };
        Some(self.add_bitmap(output))
    }

    fn resize_straight(
        &mut self,
        image: &ImagePixels,
        pixels: &[u8],
        crop: Crop,
    ) -> Option<Vec<u8>> {
        // Reuse the Canvas resampler with an opaque projection for RGB so
        // filtering cannot discard unassociated color; resample alpha from
        // the original image using precisely the same transform.
        let mut opaque = pixels.to_vec();
        for pixel in opaque.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        let opaque = Arc::new(
            premultiplied_pixmap(opaque, image.canvas.width(), image.canvas.height()).ok()?,
        );
        let color = self.crop_pixmap(&opaque, crop)?;
        let alpha = self.crop_pixmap(&image.canvas, crop)?;
        let mut pixels = color.data_as_u8_slice().to_vec();
        for (pixel, mask) in pixels
            .chunks_exact_mut(4)
            .zip(alpha.data_as_u8_slice().chunks_exact(4))
        {
            pixel[3] = mask[3];
        }
        Some(pixels)
    }

    fn crop_pixmap(&mut self, image: &Arc<SurfacePixmap>, crop: Crop) -> Option<Arc<SurfacePixmap>> {
        let (width, height) = crop.size;
        let surface = make_surface(CanvasBackendPolicy::ForceCpu, None, width, height)?;
        let fonts = self.fonts.get_or_insert_with(genet_fonts::FontSet::new).clone();
        let mut context = Context2d::new(Some(surface), fonts, false);
        let state = &mut context.states.current;
        state.image_smoothing = crop.quality.is_some();
        state.smoothing_quality = crop.quality.unwrap_or(SmoothingQuality::Low);
        if crop.flip_y {
            context.set_transform([1.0, 0.0, 0.0, -1.0, 0.0, f64::from(height)]);
        }
        context.draw_image(image, Some(crop.rect), [0.0, 0.0, f64::from(width), f64::from(height)]);
        context.snapshot()
    }

    /// Clear a context's bitmap, keeping its state (`transferToImageBitmap`).
    pub(crate) fn clear_bitmap(&mut self, id: u32) {
        if let Some(entry) = self.entry_mut(id) {
            entry.context.clear_bitmap();
        }
    }
}

fn crop_straight_rows(bytes: &[u8], size: (u32, u32), crop: Crop) -> Vec<u8> {
    let (width, height) = (i64::from(crop.size.0), i64::from(crop.size.1));
    let (source_width, source_height) = (i64::from(size.0), i64::from(size.1));
    let (x, y) = (crop.rect[0] as i64, crop.rect[1] as i64);
    let mut out = vec![0; (width * height * 4) as usize];
    let left = x.clamp(0, source_width);
    let right = x.saturating_add(width).clamp(0, source_width);
    if left == right {
        return out;
    }
    let row_bytes = ((right - left) * 4) as usize;
    for dest_row in 0..height {
        let row = if crop.flip_y { height - 1 - dest_row } else { dest_row };
        let source_row = y.saturating_add(row);
        if (0..source_height).contains(&source_row) {
            let source_start = ((source_row * source_width + left) * 4) as usize;
            let dest_start = ((dest_row * width + left - x) * 4) as usize;
            out[dest_start..dest_start + row_bytes]
                .copy_from_slice(&bytes[source_start..source_start + row_bytes]);
        }
    }
    out
}

/// Encode an image as `mime` (PNG unless JPEG or WebP is asked for and
/// available); the chosen type and the bytes.
#[cfg(feature = "canvas-codecs")]
pub(crate) fn encode(image: &SurfacePixmap, mime: &str, quality: Option<f64>) -> Option<(&'static str, Vec<u8>)> {
    use image::{ExtendedColorType, ImageEncoder};
    let (width, height) = (u32::from(image.width()), u32::from(image.height()));
    let straight = to_straight(image);
    let mut out = Vec::new();
    match mime.to_ascii_lowercase().as_str() {
        "image/jpeg" => {
            let rgb: Vec<u8> = straight
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|px| {
                    // JPEG has no alpha: composite onto opaque black.
                    let a = u16::from(px[3]);
                    [0, 1, 2].map(|i| ((u16::from(px[i]) * a + 127) / 255) as u8)
                })
                .collect();
            let q = quality.filter(|q| (0.0..=1.0).contains(q)).unwrap_or(0.92);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, (q * 100.0).round().max(1.0) as u8)
                .write_image(&rgb, width, height, ExtendedColorType::Rgb8)
                .ok()?;
            Some(("image/jpeg", out))
        },
        "image/webp" => {
            image::codecs::webp::WebPEncoder::new_lossless(&mut out)
                .write_image(&straight, width, height, ExtendedColorType::Rgba8)
                .ok()?;
            Some(("image/webp", out))
        },
        _ => {
            image::codecs::png::PngEncoder::new(&mut out)
                .write_image(&straight, width, height, ExtendedColorType::Rgba8)
                .ok()?;
            Some(("image/png", out))
        },
    }
}

#[cfg(not(feature = "canvas-codecs"))]
pub(crate) fn encode(_: &SurfacePixmap, _: &str, _: Option<f64>) -> Option<(&'static str, Vec<u8>)> {
    None
}

/// Decode an encoded image to a premultiplied pixmap.
#[cfg(feature = "canvas-codecs")]
fn decode(bytes: &[u8], mime: &str) -> Option<Arc<SurfacePixmap>> {
    if mime
        .split(';')
        .next()?
        .trim()
        .eq_ignore_ascii_case("image/svg+xml")
    {
        return svg::decode(bytes);
    }
    let decoded = image::load_from_memory(bytes).ok()?.into_rgba8();
    let size = decoded.dimensions();
    if !admissible(size.0, size.1) {
        return None;
    }
    from_straight(decoded.into_raw(), size)
}

#[cfg(not(feature = "canvas-codecs"))]
fn decode(_: &[u8], _: &str) -> Option<Arc<SurfacePixmap>> {
    None
}

#[cfg(feature = "canvas-codecs")]
mod svg;

mod image_op {
    pub const FROM_DATA: u32 = 0;
    pub const CROP: u32 = 1;
    pub const ENCODE: u32 = 2;
    pub const DECODE: u32 = 3;
    pub const READ: u32 = 4;
    pub const PLACEHOLDER: u32 = 10;
}

use crate::dom::adoption::current_host;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

fn number<C: CallCx + ?Sized>(cx: &mut C, index: usize) -> Result<f64, C::Error> {
    let value = cx.arg(index);
    cx.value_to_number(&value)
}

fn dimension(value: f64) -> u32 {
    if value.is_finite() { value.clamp(0.0, f64::from(u32::MAX)) as u32 } else { 0 }
}

/// `__canvas2dImage(op, ...)`: image registry work outside a context.
pub(crate) struct ImageOp;

impl<E: ScriptEngine> NativeFn<E> for ImageOp {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let host = current_host(cx).ok_or_else(|| cx.error("Canvas host is unavailable"))?;
        let op = dimension(number(cx, 0)?);
        match op {
            image_op::FROM_DATA => {
                let bytes = {
                    let value = cx.arg(1);
                    cx.copy_byte_array(&value)?
                };
                let size = (dimension(number(cx, 2)?), dimension(number(cx, 3)?));
                if Some(bytes.len() as u64) != u64::from(size.0).checked_mul(u64::from(size.1) * 4) {
                    return Ok(cx.make_null());
                }
                // Mode 1 imports premultiplied bytes, mode 2 also retains the
                // exact straight pixels needed by ImageBitmap.
                let mode = number(cx, 4)?;
                let image = if mode == 1.0 {
                    let (w, h) = (u16::try_from(size.0).ok(), u16::try_from(size.1).ok());
                    w.zip(h)
                        .and_then(|(w, h)| premultiplied_pixmap(bytes, w, h).ok())
                        .map(|canvas| ImagePixels { canvas: Arc::new(canvas), straight: None })
                } else {
                    ImagePixels::from_straight(bytes, size, mode == 2.0)
                };
                let id = image.map(|image| host.borrow_mut().canvas.add_bitmap(image));
                id_value(cx, id)
            },
            image_op::CROP => {
                let id = dimension(number(cx, 1)?);
                let mut src = [0.0; 4];
                for (i, v) in src.iter_mut().enumerate() {
                    *v = number(cx, 2 + i)?;
                }
                let size = (dimension(number(cx, 6)?), dimension(number(cx, 7)?));
                let quality = match number(cx, 8)? as i32 {
                    0 => Some(SmoothingQuality::Low),
                    1 => Some(SmoothingQuality::Medium),
                    2 => Some(SmoothingQuality::High),
                    _ => None,
                };
                let flip_y = number(cx, 9)? != 0.0;
                let keep_straight = number(cx, 10)? == 1.0;
                let crop = Crop {
                    rect: src,
                    size,
                    quality,
                    flip_y,
                };
                let id = host.borrow_mut().canvas.crop(id, crop, keep_straight);
                id_value(cx, id)
            },
            image_op::ENCODE => {
                let id = dimension(number(cx, 1)?);
                let mime = {
                    let value = cx.arg(2);
                    cx.value_to_string(&value)?
                };
                let quality = number(cx, 3)?;
                let quality = quality.is_finite().then_some(quality);
                let image = host.borrow().canvas.image(id);
                match image.and_then(|image| encode(&image, &mime, quality)) {
                    Some((mime, bytes)) => {
                        let units: Vec<u16> = mime
                            .bytes()
                            .chain(std::iter::once(0))
                            .chain(bytes)
                            .map(u16::from)
                            .collect();
                        cx.make_dom_string(&units)
                    },
                    None => Ok(cx.make_null()),
                }
            },
            image_op::DECODE => {
                let bytes = {
                    let value = cx.arg(1);
                    cx.copy_byte_array(&value)?
                };
                let mime = cx.arg(3);
                let mime = cx.value_to_string(&mime)?;
                let Some(image) = decode(&bytes, &mime) else {
                    return Ok(cx.make_null());
                };
                let size: Vec<u8> = [image.width(), image.height()]
                    .iter()
                    .flat_map(|v| f64::from(*v).to_ne_bytes())
                    .collect();
                let scratch = cx.arg(2);
                cx.write_byte_array(&scratch, &size)?;
                let id = host.borrow_mut().canvas.add_image(image);
                id_value(cx, Some(id))
            },
            image_op::READ => {
                // Pixel data for moving an image to another realm.
                let id = dimension(number(cx, 1)?);
                let straight = number(cx, 3)? == 2.0;
                let target = cx.arg(2);
                if straight {
                    let Some(bytes) = host.borrow().canvas.straight_rgba8(id) else {
                        return Ok(cx.make_null());
                    };
                    cx.write_byte_array(&target, &bytes)?;
                } else {
                    let Some(image) = host.borrow().canvas.image(id) else {
                        return Ok(cx.make_null());
                    };
                    cx.write_byte_array(&target, image.data_as_u8_slice())?;
                }
                Ok(cx.undefined())
            },
            image_op::PLACEHOLDER => {
                // A placeholder canvas's latest committed frame, as an image;
                // its size and origin-clean flag are written to the scratch
                // as three f64.
                let placeholder = number(cx, 1)?;
                let image = (placeholder.is_finite() && placeholder >= 1.0)
                    .then(|| host.borrow().canvas.placeholder_image(placeholder as u64))
                    .flatten();
                let Some((image, clean)) = image else {
                    return Ok(cx.make_null());
                };
                let size: Vec<u8> = [image.width(), image.height(), u16::from(clean)]
                    .iter()
                    .flat_map(|v| f64::from(*v).to_ne_bytes())
                    .collect();
                let scratch = cx.arg(2);
                cx.write_byte_array(&scratch, &size)?;
                let id = host.borrow_mut().canvas.add_image(image);
                id_value(cx, Some(id))
            },
            op => super::wire::call(cx, &host, op),
        }
    }
}

fn id_value<C: CallCx + ?Sized>(cx: &mut C, id: Option<u32>) -> Result<C::Value, C::Error> {
    match id {
        Some(id) => cx.make_string(&id.to_string()),
        None => Ok(cx.make_null()),
    }
}
