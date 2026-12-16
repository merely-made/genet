// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The natives `canvas2d.js` captures. Each reads every argument before it
//! borrows the host, and never calls back into script while it holds it.

use super::admissible;
use crate::dom::XHTML_NS;
use crate::dom::adoption::{current_host, resolve_owner};
use crate::{HostState, SharedHost};
use genet_canvas2d::cmd::decode_path;
use genet_canvas2d::font::{CanvasFont, FontBase};
use genet_canvas2d::keywords::FillRule;
use genet_canvas2d::{CanvasPath, Rgba};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<Create>("__canvas2dCreate", 5)?;
    engine.set_function::<super::loss::Restore>("__canvas2dRestore", 1)?;
    engine.set_function::<super::image_load::DelayLoad>("__imgDelayLoad", 1)?;
    engine.set_function::<super::frames::MakePlaceholder>("__canvas2dPlaceholder", 1)?;
    engine.set_function::<Run>("__canvas2dRun", 12)?;
    engine.set_function::<ParseColor>("__canvas2dColor", 2)?;
    engine.set_function::<ParseFilter>("__canvas2dFilter", 6)?;
    engine.set_function::<ParseFont>("__canvas2dFont", 1)?;
    engine.set_function::<ReleaseImage>("__canvas2dReleaseImage", 1)?;
    engine.set_function::<super::images::ImageOp>("__canvas2dImage", 11)?;
    Ok(())
}

/// Query codes `__canvas2dRun` answers after applying the commands.
mod query {
    pub const NONE: u32 = 0;
    pub const GET_IMAGE_DATA: u32 = 1;
    pub const PUT_IMAGE_DATA: u32 = 2;
    pub const MEASURE: u32 = 3;
    pub const POINT_IN_PATH: u32 = 4;
    pub const POINT_IN_STROKE: u32 = 5;
    pub const RESIZE: u32 = 6;
    pub const SNAPSHOT: u32 = 7;
    pub const RELEASE: u32 = 8;
    pub const CLEAR: u32 = 9;
    pub const TAINT: u32 = 10;
}

/// The bitmap size a canvas element's attributes ask for.
pub(crate) fn dimensions(dom: &ScriptedDom, node: NodeId) -> (u32, u32) {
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

pub(super) fn is_canvas(dom: &ScriptedDom, node: NodeId) -> bool {
    dom.element_name(node)
        .is_some_and(|name| name.ns.as_str() == XHTML_NS && name.local.as_str() == "canvas")
}

/// A non-negative integer argument clamped to `u32`.
fn u32_arg<C: CallCx + ?Sized>(cx: &mut C, index: usize) -> Result<u32, C::Error> {
    let value = cx.arg(index);
    let number = cx.value_to_number(&value)?;
    Ok(if number.is_finite() { number.clamp(0.0, f64::from(u32::MAX)) as u32 } else { 0 })
}

fn number_arg<C: CallCx + ?Sized>(cx: &mut C, index: usize) -> Result<f64, C::Error> {
    let value = cx.arg(index);
    cx.value_to_number(&value)
}

/// The host holding the context: the canvas element's, or the caller's for
/// an `OffscreenCanvas` (a null first argument).
fn context_host<C: CallCx + ?Sized>(cx: &mut C) -> Result<(SharedHost, Option<NodeId>), C::Error> {
    let canvas = cx.arg(0);
    match cx.reflector_data(&canvas) {
        Some(raw) => {
            let owned = resolve_owner(cx, raw)?;
            Ok((owned.host().clone(), Some(owned.id())))
        }
        None => current_host(cx)
            .map(|host| (host, None))
            .ok_or_else(|| cx.error("Canvas host is unavailable")),
    }
}

pub(crate) struct Create;

impl<E: ScriptEngine> NativeFn<E> for Create {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (host, node) = context_host(cx)?;
        let size = (u32_arg(cx, 1)?, u32_arg(cx, 2)?);
        let flags = {
            let value = cx.arg(3);
            cx.value_to_number(&value)? as u32
        };
        let opaque = flags & 1 != 0;
        let read_often = flags & 2 != 0;
        let placeholder = {
            let value = cx.arg(4);
            let n = cx.value_to_number(&value)?;
            (n.is_finite() && n >= 1.0).then_some(n as u64)
        };
        let id = {
            let mut host = host.borrow_mut();
            match node {
                Some(node) => {
                    if !is_canvas(&host.dom, node) {
                        None
                    } else if let Some(id) = host.canvas.by_node(node) {
                        Some(id)
                    } else if host.canvas_contexts.contains(&node.raw()) {
                        // Another kind of context owns this canvas.
                        None
                    } else {
                        let size = dimensions(&host.dom, node);
                        host.canvas_contexts.insert(node.raw());
                        let id = host.canvas.create(Some(node), size, opaque, None);
                        if !read_often {
                            host.canvas.allow_gpu(id);
                        }
                        Some(id)
                    }
                }
                None => Some(host.canvas.create(None, size, opaque, placeholder)),
            }
        };
        match id {
            Some(id) => cx.make_string(&id.to_string()),
            None => Ok(cx.make_null()),
        }
    }
}

/// Arguments a query reads before the host is borrowed.
enum Query {
    None,
    GetImageData([i64; 4]),
    PutImageData { data: Vec<u8>, size: (u32, u32), at: (i64, i64), dirty: Option<[i64; 4]> },
    Measure(String),
    PointInPath { point: (f64, f64), rule: FillRule, path: Option<CanvasPath> },
    PointInStroke { point: (f64, f64), path: Option<CanvasPath> },
    Resize((u32, u32)),
    Snapshot,
    Release,
    Clear,
    Taint,
}

fn int(value: f64) -> i64 {
    if value.is_finite() { value.trunc().clamp(i32::MIN.into(), i32::MAX.into()) as i64 } else { 0 }
}

fn path_arg<C: CallCx + ?Sized>(cx: &mut C, index: usize) -> Result<Option<CanvasPath>, C::Error> {
    let value = cx.arg(index);
    let Ok(values) = cx.copy_float64_array(&value) else {
        return Ok(None);
    };
    decode_path(&values).map(Some).ok_or_else(|| cx.error("malformed Path2D record"))
}

fn read_query<C: CallCx + ?Sized>(cx: &mut C, code: u32) -> Result<Query, C::Error> {
    let a = 6;
    Ok(match code {
        query::GET_IMAGE_DATA => {
            let mut rect = [0; 4];
            for (i, v) in rect.iter_mut().enumerate() {
                *v = int(number_arg(cx, a + i)?);
            }
            Query::GetImageData(rect)
        }
        query::PUT_IMAGE_DATA => {
            let data = {
                let value = cx.arg(a);
                cx.copy_byte_array(&value)?
            };
            let size = (u32_arg(cx, a + 1)?, u32_arg(cx, a + 2)?);
            let at = (int(number_arg(cx, a + 3)?), int(number_arg(cx, a + 4)?));
            let dirty = {
                let value = cx.arg(a + 5);
                cx.copy_float64_array(&value).ok()
            };
            let dirty = match dirty.as_deref() {
                Some([x, y, w, h]) => Some([int(*x), int(*y), int(*w), int(*h)]),
                _ => None,
            };
            if Some(data.len() as u64) != u64::from(size.0).checked_mul(u64::from(size.1) * 4) {
                return Err(cx.error("ImageData size does not match its data"));
            }
            Query::PutImageData { data, size, at, dirty }
        }
        query::MEASURE => {
            let value = cx.arg(a);
            Query::Measure(cx.value_to_string(&value)?)
        }
        query::POINT_IN_PATH => {
            let point = (number_arg(cx, a)?, number_arg(cx, a + 1)?);
            let rule = if number_arg(cx, a + 2)? != 0.0 { FillRule::EvenOdd } else { FillRule::NonZero };
            Query::PointInPath { point, rule, path: path_arg(cx, a + 3)? }
        }
        query::POINT_IN_STROKE => {
            let point = (number_arg(cx, a)?, number_arg(cx, a + 1)?);
            Query::PointInStroke { point, path: path_arg(cx, a + 2)? }
        }
        query::RESIZE => Query::Resize((u32_arg(cx, a)?, u32_arg(cx, a + 1)?)),
        query::SNAPSHOT => Query::Snapshot,
        query::RELEASE => Query::Release,
        query::CLEAR => Query::Clear,
        query::TAINT => Query::Taint,
        query::NONE => Query::None,
        _ => return Err(cx.error("unknown canvas query")),
    })
}

/// What a query answers, produced under the host borrow.
enum Answer {
    Nothing,
    Bool(bool),
    Number(f64),
    Bytes(Vec<u8>),
    Null,
}

pub(crate) struct Run;

impl<E: ScriptEngine> NativeFn<E> for Run {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (host, node) = context_host(cx)?;
        let id = u32_arg(cx, 1)?;
        let values = {
            let value = cx.arg(2);
            cx.copy_float64_array(&value).unwrap_or_default()
        };
        let count = (u32_arg(cx, 3)? as usize).min(values.len());
        let strings = {
            let value = cx.arg(4);
            cx.value_to_dom_string(&value)?
        };
        let code = u32_arg(cx, 5)?;
        let query = read_query(cx, code)?;
        let answer = {
            let mut host = host.borrow_mut();
            answer(&mut host, node, id, (&values[..count], &strings), query)
        };
        match answer {
            Answer::Nothing => Ok(cx.undefined()),
            Answer::Null => Ok(cx.make_null()),
            Answer::Bool(value) => cx.make_string(if value { "1" } else { "" }),
            Answer::Number(value) => cx.make_string(&value.to_string()),
            Answer::Bytes(bytes) => {
                let target = cx.arg(6 + if code == query::GET_IMAGE_DATA { 4 } else { 1 });
                cx.write_byte_array(&target, &bytes)?;
                Ok(cx.undefined())
            }
        }
    }
}

fn answer(
    host: &mut HostState,
    node: Option<NodeId>,
    id: u32,
    (values, strings): (&[f64], &[u16]),
    query: Query,
) -> Answer {
    let resize_to = match (&query, node) {
        (Query::Resize(_), Some(node)) => Some(dimensions(&host.dom, node)),
        (Query::Resize(size), None) => Some(*size),
        _ => None,
    };
    let registry = &mut host.canvas;
    if matches!(query, Query::Release) {
        registry.release(id);
        return Answer::Nothing;
    }
    registry.run(id, values, strings);
    if let Some(size) = resize_to {
        registry.resize(id, size);
        return Answer::Nothing;
    }
    if matches!(query, Query::Clear) {
        registry.clear_bitmap(id);
        return Answer::Nothing;
    }
    if matches!(query, Query::Taint) {
        if let Some(entry) = registry.entry_mut(id) {
            entry.context.origin_clean = false;
        }
        return Answer::Nothing;
    }
    if matches!(query, Query::Snapshot) {
        let image = registry.entry_mut(id).and_then(|entry| entry.context.snapshot());
        return match image {
            Some(image) => Answer::Number(f64::from(registry.add_image(image))),
            None => Answer::Null,
        };
    }
    let Some(entry) = registry.entry_mut(id) else {
        return Answer::Null;
    };
    let ctx = &mut entry.context;
    match query {
        Query::GetImageData(rect) => {
            let [_, _, w, h] = rect;
            if !admissible(w.unsigned_abs() as u32, h.unsigned_abs() as u32) {
                return Answer::Null;
            }
            Answer::Bytes(ctx.get_image_data(rect))
        }
        Query::PutImageData { data, size, at, dirty } => {
            ctx.put_image_data(&data, size, at, dirty);
            Answer::Nothing
        }
        Query::Measure(text) => {
            let m = ctx.measure_text(&text);
            let values = [
                m.width, m.actual_left, m.actual_right, m.font_ascent, m.font_descent,
                m.actual_ascent, m.actual_descent, m.em_ascent, m.em_descent, m.hanging_baseline,
                m.alphabetic_baseline, m.ideographic_baseline,
            ];
            Answer::Bytes(values.iter().flat_map(|v| v.to_ne_bytes()).collect())
        }
        Query::PointInPath { point, rule, path } => {
            Answer::Bool(ctx.is_point_in_path(path.as_ref(), point.0, point.1, rule))
        }
        Query::PointInStroke { point, path } => {
            Answer::Bool(ctx.is_point_in_stroke(path.as_ref(), point.0, point.1))
        }
        Query::None
        | Query::Resize(_)
        | Query::Snapshot
        | Query::Release
        | Query::Clear
        | Query::Taint => {
            Answer::Nothing
        },
    }
}

/// `__canvas2dColor(text, scratch)`: the serialized colour, with straight
/// RGBA written as four f64 into `scratch`, or null.
pub(crate) struct ParseColor;

impl<E: ScriptEngine> NativeFn<E> for ParseColor {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let text = cx.value_to_string(&value)?;
        let Some(color) = Rgba::parse(&text, Rgba::BLACK) else {
            return Ok(cx.make_null());
        };
        let bytes: Vec<u8> = [color.r, color.g, color.b, color.a]
            .iter()
            .flat_map(|v| f64::from(*v).to_ne_bytes())
            .collect();
        let scratch = cx.arg(1);
        cx.write_byte_array(&scratch, &bytes)?;
        cx.make_string(&color.serialize())
    }
}

/// `__canvas2dFilter(text, scratch, fontPx, capacity, width, height)`: validate immediately, writing
/// the command payload to scratch and returning its length, or null.
struct ParseFilter;

impl<E: ScriptEngine> NativeFn<E> for ParseFilter {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let text = cx.value_to_string(&value)?;
        let font = FontBase {
            size: number_arg(cx, 2)?,
            ..FontBase::default()
        };
        use genet_canvas2d::filter::{CssStep, Filter};
        let viewport = [number_arg(cx, 4)? as f32, number_arg(cx, 5)? as f32];
        let viewport = viewport.iter().all(|n| n.is_finite() && *n > 0.).then_some(viewport);
        let Some(steps) = Filter::css_steps(&text, font, viewport) else {
            return Ok(cx.make_null());
        };
        // Each step is length-delimited. A negative length tags a UTF-16
        // fragment reference for resolution in the calling document.
        let mut payload = Vec::new();
        for step in steps {
            match step {
                CssStep::Effect(filter) => {
                    let values = genet_canvas2d::cmd::encode_filter(filter);
                    payload.push(values.len() as f64);
                    payload.extend(values);
                }
                CssStep::Reference(url) => {
                    payload.push(-(url.encode_utf16().count() as f64) - 1.);
                    payload.extend(url.encode_utf16().map(f64::from));
                }
            }
        }
        if payload.is_empty() || payload.len() > u32_arg(cx, 3)? as usize {
            return cx.make_string(&payload.len().to_string());
        }
        let bytes: Vec<u8> = payload.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let scratch = cx.arg(1);
        cx.write_byte_array(&scratch, &bytes)?;
        cx.make_string(&payload.len().to_string())
    }
}

/// `__canvas2dFont(text)`: the serialized font, or null when it does not parse.
pub(crate) struct ParseFont;

impl<E: ScriptEngine> NativeFn<E> for ParseFont {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let text = cx.value_to_string(&value)?;
        match CanvasFont::parse(&text, FontBase::default()) {
            Some(font) => cx.make_string(&font.serialize()),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct ReleaseImage;

impl<E: ScriptEngine> NativeFn<E> for ReleaseImage {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = u32_arg(cx, 0)?;
        if let Some(host) = current_host(cx) {
            host.borrow_mut().canvas.release_image(id);
        }
        Ok(cx.undefined())
    }
}
