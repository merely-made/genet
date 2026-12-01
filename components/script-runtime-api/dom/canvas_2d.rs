// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The software bitmap for Canvas 2D's solid-rectangle and readback path.

use super::{XHTML_NS, adoption::resolve_owner};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use livery::values::Color;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};
use std::sync::Arc;

const MAX_PIXELS: usize = 16 * 1024 * 1024;

fn pixel_count(width: u32, height: u32) -> Option<usize> {
    let count = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    (count <= MAX_PIXELS).then_some(count)
}

fn dimensions(dom: &ScriptedDom, node: NodeId) -> (u32, u32) {
    let dimension = |name, default| {
        dom.attribute(node, &Namespace::default(), &LocalName::from(name))
            .and_then(|value| {
                let value = value.trim_start_matches([' ', '\t', '\n', '\r', '\u{c}']);
                let value = value.strip_prefix('+').unwrap_or(value);
                let digits = value.bytes().take_while(u8::is_ascii_digit).count();
                value[..digits].parse().ok()
            })
            .unwrap_or(default)
    };
    (dimension("width", 300), dimension("height", 150))
}

pub(crate) struct Canvas2d {
    width: u32,
    height: u32,
    opaque: bool,
    fill: [u8; 4],
    pixels: Arc<Vec<u8>>,
}

impl Canvas2d {
    fn new((width, height): (u32, u32), opaque: bool) -> Self {
        let mut pixels = Vec::new();
        if let Some(count) =
            pixel_count(width, height).filter(|count| pixels.try_reserve_exact(count * 4).is_ok())
        {
            pixels.resize(count * 4, 0);
            if opaque {
                for pixel in pixels.chunks_exact_mut(4) {
                    pixel[3] = 255;
                }
            }
        }
        Self {
            width,
            height,
            opaque,
            fill: [0, 0, 0, 255],
            pixels: Arc::new(pixels),
        }
    }

    fn fill_rect(&mut self, [x, y, width, height]: [f64; 4]) -> bool {
        if self.pixels.is_empty()
            || self.fill[3] == 0
            || width == 0.0
            || height == 0.0
            || ![x, y, width, height, x + width, y + height]
                .iter()
                .all(|n| n.is_finite())
        {
            return false;
        }
        let left = x.min(x + width).max(0.0);
        let right = x.max(x + width).min(f64::from(self.width));
        let top = y.min(y + height).max(0.0);
        let bottom = y.max(y + height).min(f64::from(self.height));
        if right <= left || bottom <= top {
            return false;
        }
        let stride = self.width as usize;
        let pixels = Arc::make_mut(&mut self.pixels);
        for row in top.floor() as usize..bottom.ceil() as usize {
            let v = bottom.min(row as f64 + 1.0) - top.max(row as f64);
            for col in left.floor() as usize..right.ceil() as usize {
                let h = right.min(col as f64 + 1.0) - left.max(col as f64);
                let offset = (row * stride + col) * 4;
                let pixel = &mut pixels[offset..offset + 4];
                let source = f64::from(self.fill[3]) * h * v / 255.0;
                if source == 1.0 {
                    pixel.copy_from_slice(&self.fill);
                    continue;
                }
                let destination = f64::from(pixel[3]) * (1.0 - source) / 255.0;
                let alpha = source + destination;
                if alpha == 0.0 {
                    continue;
                }
                for (channel, fill) in pixel[..3].iter_mut().zip(self.fill) {
                    *channel = ((f64::from(fill) * source + f64::from(*channel) * destination)
                        / alpha)
                        .round() as u8;
                }
                pixel[3] = (alpha * 255.0).round() as u8;
            }
        }
        true
    }

    fn read(&self, [x, y, width, height]: [f64; 4]) -> Option<String> {
        let (x, y, width, height) = (x as i64, y as i64, width as u32, height as u32);
        if width == 0 || height == 0 {
            return None;
        }
        let count = pixel_count(width, height)?;
        // Byte-valued code units keep the pixel copy lossless on both VMs.
        let mut result = String::new();
        result.try_reserve_exact(count * 8).ok()?;
        for row in y..y + i64::from(height) {
            for col in x..x + i64::from(width) {
                if !self.pixels.is_empty()
                    && (0..i64::from(self.height)).contains(&row)
                    && (0..i64::from(self.width)).contains(&col)
                {
                    let offset = (row as usize * self.width as usize + col as usize) * 4;
                    result.extend(
                        self.pixels[offset..offset + 4]
                            .iter()
                            .copied()
                            .map(char::from),
                    );
                } else {
                    result.push_str("\0\0\0\0");
                }
            }
        }
        Some(result)
    }
}

impl crate::HostState {
    /// Straight-alpha RGBA pixels in the element's own bitmap coordinates.
    pub fn canvas_2d_bitmap(&self, node: NodeId) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        let canvas = self.canvas_2d.get(&node)?;
        (!canvas.pixels.is_empty())
            .then(|| (canvas.width, canvas.height, Arc::clone(&canvas.pixels)))
    }

    pub fn canvas_2d_generation(&self) -> u64 {
        self.canvas_2d_generation
    }
}

pub(super) struct Canvas2dOperation;

impl<E: ScriptEngine> NativeFn<E> for Canvas2dOperation {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let reflector = cx.arg(0);
        let Some(raw) = cx.reflector_data(&reflector) else {
            return Err(cx.error("Canvas element required"));
        };
        let owned = resolve_owner(cx, raw)?;
        let operation_value = cx.arg(1);
        let operation = cx.value_to_string(&operation_value)?;
        let mut rect = [0.0; 4];
        let mut argument = String::new();
        match operation.as_str() {
            "fill" | "read" => {
                for (index, coordinate) in rect.iter_mut().enumerate() {
                    let value = cx.arg(index + 2);
                    *coordinate = cx.value_to_number(&value)?;
                }
            },
            "create" | "style" => {
                let value = cx.arg(2);
                argument = cx.value_to_string(&value)?;
            },
            _ => {},
        }
        let result = owned.with_host(|host| {
            let node = owned.id();
            if !host
                .dom
                .element_name(node)
                .is_some_and(|name| name.ns.as_str() == XHTML_NS && name.local.as_str() == "canvas")
            {
                return None;
            }
            if operation == "create" {
                if !host.canvas_2d.contains_key(&node) && host.canvas_contexts.contains(&raw) {
                    return None;
                }
                let size = dimensions(&host.dom, node);
                pixel_count(size.0, size.1)?;
                if let std::collections::hash_map::Entry::Vacant(entry) = host.canvas_2d.entry(node)
                {
                    let canvas = Canvas2d::new(size, argument == "opaque");
                    if size.0 > 0 && size.1 > 0 && canvas.pixels.is_empty() {
                        return None;
                    }
                    entry.insert(canvas);
                    host.canvas_2d_generation = host.canvas_2d_generation.wrapping_add(1);
                }
                host.canvas_contexts.insert(raw);
                return Some(String::new());
            }
            let canvas = host.canvas_2d.get_mut(&node)?;
            let size = dimensions(&host.dom, node);
            if operation == "reset" || size != (canvas.width, canvas.height) {
                *canvas = Canvas2d::new(size, canvas.opaque);
                host.canvas_2d_generation = host.canvas_2d_generation.wrapping_add(1);
            }
            match operation.as_str() {
                "reset" => Some(String::new()),
                "style" => {
                    if let Some((r, g, b, a)) =
                        argument.parse::<Color>().ok().and_then(Color::to_srgb8)
                    {
                        canvas.fill = [r, g, b, a];
                    }
                    let [r, g, b, a] = canvas.fill;
                    Some(if a == 255 {
                        format!("#{r:02x}{g:02x}{b:02x}")
                    } else {
                        format!("rgba({r}, {g}, {b}, {})", f64::from(a) / 255.0)
                    })
                },
                "fill" => {
                    if canvas.fill_rect(rect) {
                        host.canvas_2d_generation = host.canvas_2d_generation.wrapping_add(1);
                    }
                    Some(String::new())
                },
                "read"
                    if rect
                        .iter()
                        .all(|n| n.is_finite() && n.abs() <= f64::from(u32::MAX)) =>
                {
                    canvas.read(rect)
                },
                _ => None,
            }
        });
        match result {
            Some(text) => cx.make_string(&text),
            None => Ok(cx.make_null()),
        }
    }
}
