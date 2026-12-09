// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Pixel access: `getImageData`, `putImageData`, `drawImage`, snapshots
//! and frames.

use super::Context2d;
use crate::lower::{Geometry, Paint, image_quality};
use kurbo::{Affine, Rect};
use netrender::vello_backends::surface::{
    SurfaceImage, SurfacePaint, SurfacePixmap, premultiplied_pixmap,
};
use peniko::Extend;
use std::sync::Arc;

/// The canvas's pixels at one generation, premultiplied RGBA8.
#[derive(Debug, Clone)]
pub struct CanvasFrame {
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub pixels: Arc<[u8]>,
    /// The committing context's origin-clean flag.
    pub origin_clean: bool,
}

pub fn premultiply(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        for c in &mut p[..3] {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
}

pub fn unpremultiply(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a == 0 {
            p[..3].fill(0);
        } else if a < 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// `[x, y, w, h]` with a negative extent flipped.
fn normalize([x, y, w, h]: [i64; 4]) -> [i64; 4] {
    let (x, w) = if w < 0 { (x + w, -w) } else { (x, w) };
    let (y, h) = if h < 0 { (y + h, -h) } else { (y, h) };
    [x, y, w, h]
}

/// The overlap of `[x, y, w, h]` with `0..width x 0..height`.
fn overlap([x, y, w, h]: [i64; 4], width: u32, height: u32) -> Option<[i64; 4]> {
    let (x0, y0) = (x.max(0), y.max(0));
    let (x1, y1) = (
        (x + w).min(i64::from(width)),
        (y + h).min(i64::from(height)),
    );
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

impl Context2d {
    /// `getImageData`: straight-alpha RGBA8 of `|sw| x |sh|` pixels, zero
    /// outside the canvas. The caller has rejected zero extents and sizes
    /// it cannot allocate.
    pub fn get_image_data(&mut self, region: [i64; 4]) -> Vec<u8> {
        self.demote();
        self.flush();
        let [x, y, w, h] = normalize(region);
        let mut out = vec![0u8; (w * h * 4) as usize];
        let (cw, ch) = self.size();
        let Some(surface) = &self.surface else {
            return out;
        };
        if let Some([ox, oy, ow, oh]) = overlap([x, y, w, h], cw, ch) {
            let mut rows = vec![0u8; (ow * oh * 4) as usize];
            if surface
                .read([ox as u32, oy as u32, ow as u32, oh as u32], &mut rows)
                .is_ok()
            {
                unpremultiply(&mut rows);
                let row = (ow * 4) as usize;
                for r in 0..oh {
                    let dst = (((oy - y + r) * w + (ox - x)) * 4) as usize;
                    out[dst..dst + row].copy_from_slice(&rows[(r as usize) * row..][..row]);
                }
            }
        }
        out
    }

    /// `putImageData` of straight RGBA8 `data` (`width x height`) at
    /// (dx, dy), limited to `dirty`; replaces pixels without compositing.
    pub fn put_image_data(
        &mut self,
        data: &[u8],
        (width, height): (u32, u32),
        (dx, dy): (i64, i64),
        dirty: Option<[i64; 4]>,
    ) {
        self.flush();
        let dirty = normalize(dirty.unwrap_or([0, 0, i64::from(width), i64::from(height)]));
        let Some([sx, sy, sw, sh]) = overlap(dirty, width, height) else {
            return;
        };
        let (cw, ch) = self.size();
        let Some([tx, ty, tw, th]) = overlap([dx + sx, dy + sy, sw, sh], cw, ch) else {
            return;
        };
        let (ox, oy) = (tx - dx, ty - dy);
        let mut rows = Vec::with_capacity((tw * th * 4) as usize);
        for r in 0..th {
            let start = (((oy + r) * i64::from(width) + ox) * 4) as usize;
            rows.extend_from_slice(&data[start..start + (tw * 4) as usize]);
        }
        premultiply(&mut rows);
        if let Some(surface) = &mut self.surface {
            // The region lies inside the surface and the pixels are premultiplied.
            let _ = surface.write([tx as u32, ty as u32, tw as u32, th as u32], &rows);
        }
    }

    /// The whole bitmap, premultiplied, after pending drawing.
    pub fn frame(&mut self) -> Option<CanvasFrame> {
        self.demote();
        self.flush();
        let surface = self.surface.as_ref()?;
        let (width, height) = surface.size();
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        surface.read([0, 0, width, height], &mut pixels).ok()?;
        Some(CanvasFrame {
            width,
            height,
            generation: surface.generation(),
            pixels: pixels.into(),
            origin_clean: self.origin_clean,
        })
    }

    /// A snapshot usable as an image source (`drawImage`, `createPattern`).
    pub fn snapshot(&mut self) -> Option<Arc<SurfacePixmap>> {
        let frame = self.frame()?;
        premultiplied_pixmap(
            frame.pixels.to_vec(),
            frame.width as u16,
            frame.height as u16,
        )
        .ok()
        .map(Arc::new)
    }

    /// `drawImage` with an optional source rectangle and a destination.
    pub fn draw_image(&mut self, image: &Arc<SurfacePixmap>, src: Option<[f64; 4]>, dst: [f64; 4]) {
        let (iw, ih) = (f64::from(image.width()), f64::from(image.height()));
        let [sx, sy, sw, sh] = src.unwrap_or([0.0, 0.0, iw, ih]);
        let [dx, dy, dw, dh] = dst;
        if ![sx, sy, sw, sh, dx, dy, dw, dh]
            .iter()
            .all(|v| v.is_finite())
        {
            return;
        }
        let source = Rect::new(sx, sy, sx + sw, sy + sh).abs();
        let target = Rect::new(dx, dy, dx + dw, dy + dh).abs();
        if source.area() == 0.0 || target.area() == 0.0 {
            return;
        }
        // Clip the source to the image, shrinking the destination with it.
        let clipped = source.intersect(Rect::new(0.0, 0.0, iw, ih));
        if clipped.width() <= 0.0 || clipped.height() <= 0.0 {
            return;
        }
        let (kx, ky) = (
            target.width() / source.width(),
            target.height() / source.height(),
        );
        let map = Affine::translate((target.x0, target.y0))
            * Affine::scale_non_uniform(kx, ky)
            * Affine::translate((-source.x0, -source.y0));
        let target = map.transform_rect_bbox(clipped);
        let paint = Paint {
            paint: SurfacePaint::Image(SurfaceImage {
                pixels: image.clone(),
                extend_x: Extend::Pad,
                extend_y: Extend::Pad,
                quality: image_quality(&self.states.current),
                alpha: 1.0,
            }),
            transform: map,
            bounds: None,
        };
        self.draw(Geometry::Rect(target), paint);
    }
}
