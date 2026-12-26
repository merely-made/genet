use super::{CallCx, HostState, NativeFn, RefCell, ScriptEngine, Surface, SurfaceError};
use std::sync::{Arc, RwLock};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowMetrics {
    pub outer_width: u32,
    pub outer_height: u32,
    pub screen_width: u32,
    pub screen_height: u32,
    pub device_pixel_ratio: f64,
}

pub type SharedWindowMetrics = Arc<RwLock<Option<WindowMetrics>>>;

pub(super) fn install<E: ScriptEngine>(
    engine: &mut Surface<'_, '_, E>,
) -> Result<(), SurfaceError<E::Error>> {
    engine.set_function::<OuterWidth>("__outerWidth", 0)?;
    engine.set_function::<OuterHeight>("__outerHeight", 0)?;
    engine.set_function::<DevicePixelRatio>("__devicePixelRatio", 0)?;
    engine.set_function::<ScreenWidth>("__screenWidth", 0)?;
    engine.set_function::<ScreenHeight>("__screenHeight", 0)
}

impl HostState {
    pub fn window_metrics(&self) -> Option<WindowMetrics> {
        let slot = self.window_metrics.as_ref()?;
        *slot.read().unwrap_or_else(|lock| lock.into_inner())
    }
}

fn read<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> WindowMetrics {
    let data = cx.host_data();
    let host = data
        .as_ref()
        .and_then(|data| data.downcast_ref::<RefCell<HostState>>())
        .map(RefCell::borrow);
    let viewport = host.as_ref().map_or((0.0, 0.0), |host| host.viewport_size);
    let (width, height) = (viewport.0 as u32, viewport.1 as u32);
    host.as_ref()
        .and_then(|host| host.window_metrics())
        .unwrap_or(WindowMetrics {
            outer_width: width,
            outer_height: height,
            screen_width: width,
            screen_height: height,
            device_pixel_ratio: 1.0,
        })
}

struct OuterWidth;
impl<E: ScriptEngine> NativeFn<E> for OuterWidth {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let width = read::<E>(cx).outer_width;
        cx.make_string(&width.to_string())
    }
}
struct OuterHeight;
impl<E: ScriptEngine> NativeFn<E> for OuterHeight {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let height = read::<E>(cx).outer_height;
        cx.make_string(&height.to_string())
    }
}
struct DevicePixelRatio;
impl<E: ScriptEngine> NativeFn<E> for DevicePixelRatio {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let ratio = read::<E>(cx).device_pixel_ratio;
        cx.make_string(&ratio.to_string())
    }
}
struct ScreenWidth;
impl<E: ScriptEngine> NativeFn<E> for ScreenWidth {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let width = read::<E>(cx).screen_width;
        cx.make_string(&width.to_string())
    }
}
struct ScreenHeight;
impl<E: ScriptEngine> NativeFn<E> for ScreenHeight {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let height = read::<E>(cx).screen_height;
        cx.make_string(&height.to_string())
    }
}
