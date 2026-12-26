use genet_host_api::USER_AGENT;

use super::{CallCx, GlobalScopeKind, NativeFn, Runtime, ScriptEngine, Surface, SurfaceError};

const NAVIGATOR: &str = include_str!("window/navigator.js");
const SERVICES: &str = include_str!("window/services.js");
const WINDOW: &str = concat!(
    include_str!("window/members.js"),
    include_str!("window/idle.js"),
    include_str!("window/resize_observer.js"),
    include_str!("window/close_watcher.js"),
);

fn threads_told() -> usize {
    match std::thread::available_parallelism().map_or(1, usize::from) {
        0..=1 => 1,
        2..=3 => 2,
        4..=7 => 4,
        _ => 8,
    }
}

pub(super) fn install_navigator<E: ScriptEngine>(
    engine: &mut Surface<'_, '_, E>,
    scope: GlobalScopeKind,
) -> Result<(), SurfaceError<E::Error>> {
    let window = scope == GlobalScopeKind::Window;
    let agent = crate::js_str(USER_AGENT);
    engine.eval(&format!("{NAVIGATOR}({window}, {agent}, {});", threads_told()))?;
    Ok(())
}

pub(super) fn install<E: ScriptEngine>(
    engine: &mut Surface<'_, '_, E>,
    scope: GlobalScopeKind,
) -> Result<(), SurfaceError<E::Error>> {
    engine.eval(SERVICES)?;
    if scope == GlobalScopeKind::Window {
        engine.set_function::<crate::dom::geometry::ResizeBoxOf>("__resizeBox", 1)?;
        engine.eval(WINDOW)?;
    }
    Ok(())
}

pub(crate) struct PageHidden;
impl<E: ScriptEngine> NativeFn<E> for PageHidden {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let hidden = crate::dom::adoption::host_for_call::<E>(cx)
            .and_then(|host| host.borrow().agent.upgrade())
            .is_some_and(|agent| agent.borrow().page_hidden);
        cx.make_string(if hidden { "1" } else { "" })
    }
}

impl<E: ScriptEngine> Runtime<E> {
    /// Tells every document of the page whether somebody can see it.
    ///
    /// # Errors
    ///
    /// Fails when the engine can't run the pages' event handlers.
    pub fn set_page_hidden(&mut self, hidden: bool) -> Result<(), E::Error> {
        if std::mem::replace(&mut self.agent.borrow_mut().page_hidden, hidden) == hidden {
            return Ok(());
        }
        for realm in self.document_realms() {
            self.call_task(realm, "__visibilityChanged", &[])
                .map_err(|error| self.engine_error(&error.to_string()))?;
        }
        Ok(())
    }

    /// Tells resize observers and then intersection observers what changed with the last layout.
    ///
    /// # Errors
    ///
    /// Fails when the engine can't run an observer.
    pub fn update_observations(&mut self) -> Result<usize, E::Error> {
        let mut work = 0;
        for realm in self.document_realms() {
            loop {
                let value = self
                    .call_task(realm, "__resizeStep", &[])
                    .map_err(|error| self.engine_error(&error.to_string()))?;
                let ran = self.task_count(&value)?;
                if ran == 0 {
                    break;
                }
                work += ran;
                self.perform_microtask_checkpoint();
            }
        }
        Ok(work + self.update_intersection_observations()?)
    }
}
