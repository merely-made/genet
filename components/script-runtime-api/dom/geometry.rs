use layout_dom_api::ScrollPlace;

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ElementMetrics {
    pub client_top: f32,
    pub client_left: f32,
    pub client_width: f32,
    pub client_height: f32,
    pub scroll_left: f32,
    pub scroll_top: f32,
    pub scroll_width: f32,
    pub scroll_height: f32,
    pub offset_top: f32,
    pub offset_left: f32,
    pub offset_width: f32,
    pub offset_height: f32,
    pub offset_parent: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntersectionRequest {
    pub target: u64,
    pub root: Option<u64>,
    pub root_margin: [(f32, bool); 4],
    pub scroll_margin: [(f32, bool); 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntersectionReport {
    pub target: [f32; 4],
    pub intersection: [f32; 4],
    pub root_bounds: Option<[f32; 4]>,
    pub is_intersecting: bool,
}

/// A point of the viewport seen from an element: `offsetX`, `offsetY`, `layerX` and `layerY` of a
/// mouse event, and its place in the document that a frame element shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointPlaces {
    pub in_padding_box: [f32; 2],
    pub in_content_box: [f32; 2],
    pub in_layer: [f32; 2],
}

/// The boxes of an element that a resize observer can watch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResizeBox {
    pub is_vertical: bool,
    pub padding_left: f32,
    pub padding_top: f32,
    pub content: (f32, f32),
    pub border: (f32, f32),
}

pub trait GeometryHandler {
    fn resize_box(&self, _node: u64) -> Option<ResizeBox> {
        None
    }

    /// Places a point of the viewport within the box of `node`, if it has one.
    fn point_places(&self, _node: u64, _x: f32, _y: f32) -> Option<PointPlaces> {
        None
    }

    fn elements_from_point(&self, _x: f32, _y: f32) -> Vec<u64> {
        Vec::new()
    }

    /// The innermost element at a point of the viewport, inside shadow trees too.
    fn element_at(&self, x: f32, y: f32) -> Option<u64> {
        self.elements_from_point(x, y).first().copied()
    }

    fn content_box_size(&self, _node: u64) -> Option<(f32, f32)> {
        None
    }
    fn intersection(&self, request: &IntersectionRequest) -> Option<IntersectionReport>;

    fn client_rects(&self, node: u64) -> Vec<[f32; 4]>;

    fn rendered_for_focus(&self, node: u64) -> bool {
        !self.client_rects(node).is_empty()
    }

    fn metrics(&self, node: u64) -> Option<ElementMetrics>;

    fn set_scroll(&self, node: u64, left: Option<f32>, top: Option<f32>);

    /// Scroll from the hit box outwards. Return the new viewport offset if any box moved.
    fn scroll_from(&self, _node: u64, _dx: f32, _dy: f32) -> Option<(f32, f32)> {
        None
    }

    fn has_scroll_targets(&self) -> bool {
        false
    }

    /// In order of first movement, with None standing for the document.
    fn take_scroll_targets(&self) -> Vec<Option<u64>> {
        Vec::new()
    }

    fn viewport_scroll(&self) -> (f32, f32);

    fn set_viewport_scroll(&self, x: f32, y: f32) -> (f32, f32);

    /// Scrolls `node` to its places on the block and the inline axis. Answers how far the page is
    /// scrolled then.
    fn bring_into_view(
        &self,
        _node: u64,
        _block: ScrollPlace,
        _inline: ScrollPlace,
    ) -> Option<(f32, f32)> {
        None
    }
}

pub(crate) struct ScrollIntoView;
impl<E: ScriptEngine> NativeFn<E> for ScrollIntoView {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (el, block, inline) = (cx.arg(0), cx.arg(1), cx.arg(2));
        let Some(node) = cx.owned_node(&el)? else {
            return Ok(cx.undefined());
        };
        let mut place = |value: &E::Value| -> Result<ScrollPlace, E::Error> {
            let name = cx.key_from_value(value)?;
            Ok(ScrollPlace::named(&name).unwrap_or_default())
        };
        let (block, inline) = (place(&block)?, place(&inline)?);
        let geometry = node.host().borrow().geometry.clone();
        let shown = geometry.and_then(|h| h.bring_into_view(node.raw(), block, inline));
        node.with_host(|host| match shown {
            Some(scroll) => host.viewport_scroll = scroll,
            None => host.scroll_into_view = Some(node.id()),
        });
        Ok(cx.undefined())
    }
}

pub(crate) struct ContentBoxSize;
impl<E: ScriptEngine> NativeFn<E> for ContentBoxSize {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return cx.make_string("");
        };
        let geometry = node.host().borrow().geometry.clone();
        let Some((width, height)) = geometry.and_then(|h| h.content_box_size(node.raw())) else {
            return cx.make_string("");
        };
        cx.make_string(&format!("{width},{height}"))
    }
}

pub(crate) struct ResizeBoxOf;
impl<E: ScriptEngine> NativeFn<E> for ResizeBoxOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return cx.make_string("");
        };
        let depth = node.with_dom(|dom| {
            let above = |id| dom.parent(id).or_else(|| dom.shadow_host(id));
            std::iter::successors(above(node.id()), |&id| above(id)).count()
        });
        let (geometry, ratio) = {
            let host = node.host().borrow();
            let ratio = host.window_metrics().map_or(1.0, |metrics| metrics.device_pixel_ratio);
            (host.geometry.clone(), ratio)
        };
        let found = geometry
            .and_then(|handler| handler.resize_box(node.raw()))
            .unwrap_or_default();
        let device = |size: f32| (f64::from(size) * ratio).round();
        let (width, height) = found.content;
        cx.make_string(&format!(
            "{depth},{},{},{},{width},{height},{},{},{},{}",
            u8::from(found.is_vertical),
            found.padding_left,
            found.padding_top,
            found.border.0,
            found.border.1,
            device(width),
            device(height),
        ))
    }
}

fn handler<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<Rc<dyn GeometryHandler>> {
    let host = adoption::host_for_call::<E>(cx)?;
    let handler = host.borrow().geometry.clone();
    handler
}

fn number_arg<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    index: usize,
) -> Result<Option<f32>, E::Error> {
    let value = cx.arg(index);
    let text = cx.value_to_string(&value)?;
    Ok(text
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|number| number.is_finite()))
}

pub(crate) struct FromPoint<const ALL: bool>;
impl<E: ScriptEngine, const ALL: bool> NativeFn<E> for FromPoint<ALL> {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let receiver = cx.arg(0);
        let Some(doc) = cx.owned_node(&receiver)? else {
            return Ok(cx.undefined());
        };
        let x = cx.arg(1);
        let y = cx.arg(2);
        let x = cx.value_to_number(&x)? as f32;
        let y = cx.value_to_number(&y)? as f32;
        if !x.is_finite() || !y.is_finite() {
            return Ok(cx.undefined());
        }
        let geometry = {
            let host = doc.host().borrow();
            if doc.id() != host.dom.document() {
                return Ok(cx.undefined());
            }
            host.geometry.clone()
        };
        if let Some(geometry) = geometry {
            let hits = geometry.elements_from_point(x, y);
            if !ALL {
                return match hits.first() {
                    Some(raw) => reflect_pinned::<E>(cx, *raw),
                    None => Ok(cx.undefined()),
                };
            }
            let mut reflectors = Vec::with_capacity(hits.len());
            for raw in hits {
                reflectors.push(reflect_pinned::<E>(cx, raw)?);
            }
            let append = cx.arg(3);
            let this = cx.undefined();
            for reference in reflectors {
                E::call_from_call(cx, &append, &this, &[reference])?;
            }
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct PlacesOfPoint;
impl<E: ScriptEngine> NativeFn<E> for PlacesOfPoint {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return cx.make_string("");
        };
        let (Some(x), Some(y)) = (number_arg::<E>(cx, 1)?, number_arg::<E>(cx, 2)?) else {
            return cx.make_string("");
        };
        let geometry = node.host().borrow().geometry.clone();
        let Some(places) = geometry.and_then(|h| h.point_places(node.raw(), x, y)) else {
            return cx.make_string("");
        };
        let ([x, y], [layer_x, layer_y]) = (places.in_padding_box, places.in_layer);
        let [image_x, image_y] = places.in_content_box;
        cx.make_string(&format!("[{x},{y},{layer_x},{layer_y},{image_x},{image_y}]"))
    }
}

pub(crate) struct Rects;
impl<E: ScriptEngine> NativeFn<E> for Rects {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return cx.make_string("");
        };
        let rects = handler::<E>(cx)
            .map(|h| h.client_rects(node.raw()))
            .unwrap_or_default();
        let encoded = rects
            .iter()
            .map(|r| format!("{},{},{},{}", r[0], r[1], r[2], r[3]))
            .collect::<Vec<_>>()
            .join("\n");
        cx.make_string(&encoded)
    }
}

pub(crate) struct Metrics;
impl<E: ScriptEngine> NativeFn<E> for Metrics {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return cx.make_string("");
        };
        let geometry = node.host().borrow().geometry.clone();
        let Some(m) = geometry.and_then(|h| h.metrics(node.raw())) else {
            return cx.make_string("");
        };
        let parent = m.offset_parent.map_or(-1.0, |id| id as f64);
        let encoded = format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            m.client_top,
            m.client_left,
            m.client_width,
            m.client_height,
            m.scroll_left,
            m.scroll_top,
            m.scroll_width,
            m.scroll_height,
            m.offset_top,
            m.offset_left,
            m.offset_width,
            m.offset_height,
            parent
        );
        cx.make_string(&encoded)
    }
}

pub(crate) struct SetScroll;
impl<E: ScriptEngine> NativeFn<E> for SetScroll {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        if let Some(node) = cx.owned_node(&value)? {
            let left = number_arg::<E>(cx, 1)?;
            let top = number_arg::<E>(cx, 2)?;
            let geometry = node.host().borrow().geometry.clone();
            if let Some(handler) = geometry {
                handler.set_scroll(node.raw(), left, top);
                let scroll = handler.viewport_scroll();
                node.with_host(|host| host.viewport_scroll = scroll);
            }
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct OffsetParent;
impl<E: ScriptEngine> NativeFn<E> for OffsetParent {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return Ok(cx.undefined());
        };
        let parent = handler::<E>(cx)
            .and_then(|h| h.metrics(node.raw()))
            .and_then(|m| m.offset_parent);
        match parent {
            Some(raw) => reflect_pinned::<E>(cx, raw),
            None => Ok(cx.undefined()),
        }
    }
}

fn margin_arg<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    index: usize,
) -> Result<[(f32, bool); 4], E::Error> {
    let value = cx.arg(index);
    let text = cx.value_to_string(&value)?;
    let numbers: Vec<f32> = text
        .split(',')
        .map(|part| part.trim().parse::<f32>().unwrap_or(0.0))
        .collect();
    let mut sides = [(0.0, false); 4];
    for (side, pair) in sides.iter_mut().zip(numbers.chunks(2)) {
        *side = (pair[0], pair.get(1).is_some_and(|flag| *flag != 0.0));
    }
    Ok(sides)
}

fn root_value_owner<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    value: &E::Value,
) -> Result<Option<crate::SharedHost>, E::Error> {
    Ok(cx.owned_node(value)?.map(|node| node.host().clone()))
}

pub(crate) struct Intersection;
impl<E: ScriptEngine> NativeFn<E> for Intersection {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target_value = cx.arg(0);
        let root_value = cx.arg(1);
        let Some(target) = cx.owned_node(&target_value)? else {
            return cx.make_string("");
        };
        let root = cx.owned_node(&root_value)?.map(|root| root.raw());
        let request = IntersectionRequest {
            target: target.raw(),
            root,
            root_margin: margin_arg::<E>(cx, 2)?,
            scroll_margin: margin_arg::<E>(cx, 3)?,
        };
        if let Some(owner) = root_value_owner::<E>(cx, &root_value)? {
            if !Rc::ptr_eq(&owner, target.host()) {
                return cx.make_string("");
            }
        }
        let geometry = target.host().borrow().geometry.clone();
        let Some(report) = geometry.and_then(|h| h.intersection(&request)) else {
            return cx.make_string("");
        };
        let rect = |r: [f32; 4]| format!("{},{},{},{}", r[0], r[1], r[2], r[3]);
        let encoded = format!(
            "{};{};{};{}",
            rect(report.target),
            rect(report.intersection),
            report.root_bounds.map(rect).unwrap_or_default(),
            u8::from(report.is_intersecting)
        );
        cx.make_string(&encoded)
    }
}
