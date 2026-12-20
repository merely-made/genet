use script_engine_api::{CallCx, NativeFn, ScriptEngine};

#[derive(Default)]
pub(crate) struct LoadDelay {
    count: u32,
    deferred: bool,
}

impl super::CanvasRegistry {
    pub(crate) fn defer_load_for_images(&mut self) -> bool {
        self.load.deferred = self.load.count > 0;
        self.load.deferred
    }
}

impl<E: ScriptEngine> crate::Runtime<E> {
    pub(crate) fn pump_image_births(&mut self) {
        crate::checkpoint::image_births(&mut crate::checkpoint::RuntimeSite(self));
    }
}

pub(crate) struct DelayLoad;

impl<E: ScriptEngine> NativeFn<E> for DelayLoad {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let delta = cx.value_to_number(&value)?;
        let Some(host) = crate::dom::adoption::current_host(cx) else {
            return Ok(cx.undefined());
        };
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
