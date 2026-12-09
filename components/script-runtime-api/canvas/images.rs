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

impl CanvasRegistry {
    pub(crate) fn image(&self, id: u32) -> Option<Arc<SurfacePixmap>> {
        self.images.0.get(&id).cloned()
    }

    /// `src` of image `id` drawn into a new `size` image, flipped vertically
    /// when asked; `None` quality turns smoothing off.
    pub(crate) fn crop(
        &mut self,
        id: u32,
        src: [f64; 4],
        (width, height): (u32, u32),
        quality: Option<SmoothingQuality>,
        flip_y: bool,
    ) -> Option<u32> {
        let image = self.image(id)?;
        if width == 0 || height == 0 || !admissible(width, height) {
            return None;
        }
        let surface = make_surface(CanvasBackendPolicy::ForceCpu, None, width, height)?;
        let fonts = self.fonts.get_or_insert_with(genet_fonts::FontSet::new).clone();
        let mut context = Context2d::new(Some(surface), fonts, false);
        let state = &mut context.states.current;
        state.image_smoothing = quality.is_some();
        state.smoothing_quality = quality.unwrap_or(SmoothingQuality::Low);
        if flip_y {
            context.set_transform([1.0, 0.0, 0.0, -1.0, 0.0, f64::from(height)]);
        }
        context.draw_image(&image, Some(src), [0.0, 0.0, f64::from(width), f64::from(height)]);
        let snapshot = context.snapshot()?;
        Some(self.add_image(snapshot))
    }

    /// Clear a context's bitmap, keeping its state (`transferToImageBitmap`).
    pub(crate) fn clear_bitmap(&mut self, id: u32) {
        if let Some(entry) = self.entry_mut(id) {
            entry.context.clear_bitmap();
        }
    }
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
pub(crate) fn decode(bytes: &[u8]) -> Option<Arc<SurfacePixmap>> {
    let decoded = image::load_from_memory(bytes).ok()?.into_rgba8();
    let size = decoded.dimensions();
    if !admissible(size.0, size.1) {
        return None;
    }
    from_straight(decoded.into_raw(), size)
}

#[cfg(not(feature = "canvas-codecs"))]
pub(crate) fn decode(_: &[u8]) -> Option<Arc<SurfacePixmap>> {
    None
}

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
                // A fifth argument of 1: the bytes are already premultiplied.
                let image = if number(cx, 4)? == 1.0 {
                    let (w, h) = (u16::try_from(size.0).ok(), u16::try_from(size.1).ok());
                    w.zip(h)
                        .and_then(|(w, h)| premultiplied_pixmap(bytes, w, h).ok())
                        .map(Arc::new)
                } else {
                    from_straight(bytes, size)
                };
                let id = image.map(|image| host.borrow_mut().canvas.add_image(image));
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
                let id = host.borrow_mut().canvas.crop(id, src, size, quality, flip_y);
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
                let Some(image) = decode(&bytes) else {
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
                // Premultiplied pixels, for moving an image to another realm.
                let id = dimension(number(cx, 1)?);
                let Some(image) = host.borrow().canvas.image(id) else {
                    return Ok(cx.make_null());
                };
                let target = cx.arg(2);
                cx.write_byte_array(&target, image.data_as_u8_slice())?;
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
