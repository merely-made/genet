// SPDX-License-Identifier: MPL-2.0
//! Geometry of the native window containing a document, shared by its realms.
use super::{CallCx, HostState, NativeFn, RefCell, ScriptEngine, Surface, SurfaceError};
use std::sync::{Arc, RwLock};

#[derive(Clone, Copy, Debug)]
pub struct WindowMetrics {
    pub outer_width: u32,
    pub outer_height: u32,
    pub device_pixel_ratio: f64,
}

pub type SharedWindowMetrics = Arc<RwLock<Option<WindowMetrics>>>;

pub(super) fn install<E: ScriptEngine>(
    engine: &mut Surface<'_, '_, E>,
) -> Result<(), SurfaceError<E::Error>> {
    engine.set_function::<OuterWidth>("__outerWidth", 0)?;
    engine.set_function::<OuterHeight>("__outerHeight", 0)?;
    engine.set_function::<DevicePixelRatio>("__devicePixelRatio", 0)
}

fn read<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> (f64, f64, f64) {
    let Some(data) = cx.host_data() else {
        return (0.0, 0.0, 1.0);
    };
    let Some(cell) = data.downcast_ref::<RefCell<HostState>>() else {
        return (0.0, 0.0, 1.0);
    };
    let host = cell.borrow();
    if let Some(metrics) = host
        .window_metrics
        .as_ref()
        .and_then(|slot| *slot.read().unwrap_or_else(|lock| lock.into_inner()))
    {
        (
            metrics.outer_width.into(),
            metrics.outer_height.into(),
            metrics.device_pixel_ratio,
        )
    } else {
        (
            host.viewport_size.0.into(),
            host.viewport_size.1.into(),
            1.0,
        )
    }
}

struct OuterWidth;
impl<E: ScriptEngine> NativeFn<E> for OuterWidth {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let width = read::<E>(cx).0;
        cx.make_string(&width.to_string())
    }
}
struct OuterHeight;
impl<E: ScriptEngine> NativeFn<E> for OuterHeight {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let height = read::<E>(cx).1;
        cx.make_string(&height.to_string())
    }
}
struct DevicePixelRatio;
impl<E: ScriptEngine> NativeFn<E> for DevicePixelRatio {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let ratio = read::<E>(cx).2;
        cx.make_string(&ratio.to_string())
    }
}
