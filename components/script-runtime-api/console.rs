use std::cell::RefCell;

use script_engine_api::{CallCx as _, NativeFn, ScriptEngine};

use crate::HostState;

const KEPT_LINES: usize = 10_000;

impl HostState {
    pub(crate) fn log_line(&mut self, line: String) {
        if self.console.len() >= KEPT_LINES {
            self.console.drain(..KEPT_LINES / 10);
        }
        self.console.push(line);
    }
}

struct ConsoleLine;
impl<E: ScriptEngine> NativeFn<E> for ConsoleLine {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let line = cx.arg(0);
        let line = cx.value_to_string(&line)?;
        if let Some(data) = cx.host_data() {
            if let Some(host) = data.downcast_ref::<RefCell<HostState>>() {
                host.borrow_mut().log_line(line);
            }
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<ConsoleLine>("__consoleLine", 1)?;
    engine.eval(include_str!("console.js"))?;
    Ok(())
}
