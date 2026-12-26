use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::document_load;

pub(crate) struct DelayLoad;

impl<E: ScriptEngine> NativeFn<E> for DelayLoad {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let starts = cx.value_to_number(&value)? > 0.0;
        let Some(host) = crate::dom::adoption::current_host(cx) else {
            return Ok(cx.undefined());
        };
        if starts {
            host.borrow_mut().load.image_started();
            return Ok(cx.undefined());
        }
        host.borrow_mut().load.image_ended();
        let agent = host.borrow().agent.upgrade();
        if let Some(agent) = agent {
            document_load::reconsider(&agent, cx.current_realm());
        }
        Ok(cx.undefined())
    }
}
