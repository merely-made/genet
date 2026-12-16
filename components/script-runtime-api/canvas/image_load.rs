// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The load-event delay image requests hold (HTML "delay the load event").
//! The end of parsing and the frame load walk defer the document's load
//! while any request is in flight; the last one to settle completes it.

use script_engine_api::{CallCx, NativeFn, ScriptEngine};

#[derive(Default)]
pub(crate) struct LoadDelay {
    count: u32,
    deferred: bool,
}

impl super::CanvasRegistry {
    /// Whether image requests delay the load event. If they do, the last to
    /// settle completes the document.
    pub(crate) fn defer_load_for_images(&mut self) -> bool {
        self.load.deferred = self.load.count > 0;
        self.load.deferred
    }
}

impl<E: ScriptEngine> crate::Runtime<E> {
    /// Start image requests for `img` elements made natively (parser, clone,
    /// markup insertion) since the last pump, in each realm that made them.
    pub(crate) fn pump_image_births(&mut self) {
        crate::checkpoint::image_births(&mut crate::checkpoint::RuntimeSite(self));
    }
}

/// `__imgDelayLoad(delta)`: an image request starts (+1) or settles (-1).
pub(crate) struct DelayLoad;

impl<E: ScriptEngine> NativeFn<E> for DelayLoad {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let delta = cx.value_to_number(&value)?;
        let Some(host) = crate::dom::adoption::current_host(cx) else {
            return Ok(cx.undefined());
        };
        // Only the top document's load waits on its images here; a nested
        // document's load belongs to the frame load walk.
        let top = host
            .borrow()
            .agent
            .upgrade()
            .map(|agent| agent.borrow().frames.top_realm());
        if top != Some(cx.current_realm()) {
            return Ok(cx.undefined());
        }
        let finish = {
            let mut h = host.borrow_mut();
            let load = &mut h.canvas.load;
            if delta > 0.0 {
                load.count += 1;
            } else {
                load.count = load.count.saturating_sub(1);
            }
            load.count == 0 && std::mem::take(&mut load.deferred)
        };
        if finish {
            crate::frames::finish_document_load::<E>(cx, &host)?;
        }
        Ok(cx.undefined())
    }
}
