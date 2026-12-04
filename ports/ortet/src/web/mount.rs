// SPDX-License-Identifier: MPL-2.0

use super::*;

#[wasm_bindgen(module = "/src/web/mount.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = observeCanvas)]
    fn observe_canvas(
        canvas: &HtmlCanvasElement,
        removed: &js_sys::Function,
    ) -> Result<web_sys::MutationObserver, JsValue>;
}

struct Listener {
    target: EventTarget,
    name: &'static str,
    handler: Closure<dyn FnMut(Event)>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self
            .target
            .remove_event_listener_with_callback(self.name, self.handler.as_ref().unchecked_ref());
    }
}

#[derive(Default)]
pub(super) struct Listeners(Vec<Listener>);

impl Listeners {
    pub(super) fn listen(
        &mut self,
        target: &EventTarget,
        name: &'static str,
        handler: impl FnMut(Event) + 'static,
    ) -> Result<(), JsValue> {
        let handler = Closure::wrap(Box::new(handler) as Box<dyn FnMut(Event)>);
        target.add_event_listener_with_callback(name, handler.as_ref().unchecked_ref())?;
        self.0.push(Listener {
            target: target.clone(),
            name,
            handler,
        });
        Ok(())
    }
}

struct Bindings {
    observer: web_sys::MutationObserver,
    _callback: Closure<dyn FnMut()>,
    _listeners: Listeners,
}

/// Handle for a mounted canvas. Disposing it more than once is harmless.
#[wasm_bindgen]
pub struct OrtetMount {
    bindings: Rc<RefCell<Option<Bindings>>>,
    host: Weak<RefCell<WebOrtet>>,
}

impl OrtetMount {
    pub(super) fn new(host: &Rc<RefCell<WebOrtet>>, listeners: Listeners) -> Result<Self, JsValue> {
        let bindings = Rc::new(RefCell::new(None));
        let life = bindings.clone();
        let weak = Rc::downgrade(host);
        let callback = Closure::wrap(Box::new(move || dispose(&life, &weak)) as Box<dyn FnMut()>);
        let observer = observe_canvas(&host.borrow().canvas, callback.as_ref().unchecked_ref())?;
        *bindings.borrow_mut() = Some(Bindings {
            observer,
            _callback: callback,
            _listeners: listeners,
        });
        Ok(Self {
            bindings,
            host: Rc::downgrade(host),
        })
    }
}

fn dispose(life: &RefCell<Option<Bindings>>, host: &Weak<RefCell<WebOrtet>>) {
    let Some(bindings) = life.borrow_mut().take() else {
        return;
    };
    bindings.observer.disconnect();
    if let Some(host) = host.upgrade() {
        let mut state = host.borrow_mut();
        state.disposed = true;
        state.release_captured_pointer();
    }
    drop(bindings);
}

#[wasm_bindgen]
impl OrtetMount {
    pub fn dispose(&self) {
        dispose(&self.bindings, &self.host);
    }

    /// CSS pixels per DOM_DELTA_LINE unit. Applies to both scroll axes.
    pub fn set_wheel_line_pixels(&self, pixels: f32) -> Result<(), JsValue> {
        if !pixels.is_finite() || pixels <= 0.0 {
            return Err(JsValue::from_str(
                "wheel line distance must be finite and positive",
            ));
        }
        let host = self
            .host
            .upgrade()
            .ok_or_else(|| JsValue::from_str("mount disposed"))?;
        host.borrow_mut().wheel_line_pixels = pixels;
        Ok(())
    }
}

#[cfg(feature = "browser-frame-fixture")]
#[wasm_bindgen]
impl OrtetMount {
    pub fn device_generation_for_test(&self) -> Result<u64, JsValue> {
        let host = self
            .host
            .upgrade()
            .ok_or_else(|| JsValue::from_str("mount disposed"))?;
        host.borrow().recovery.generation()
    }

    /// Route the next acquisition through the ordinary surface-loss branch.
    pub fn inject_surface_loss_for_test(&self) -> Result<(), JsValue> {
        let host = self
            .host
            .upgrade()
            .ok_or_else(|| JsValue::from_str("mount disposed"))?;
        let mut state = host.borrow_mut();
        state.inject_surface_loss = true;
        state.render();
        Ok(())
    }

    /// Destroy the current GPU device to exercise the actual browser loss callback.
    pub fn destroy_device_for_test(&self) -> Result<(), JsValue> {
        let host = self
            .host
            .upgrade()
            .ok_or_else(|| JsValue::from_str("mount disposed"))?;
        host.borrow().recovery.destroy_device()
    }
}
