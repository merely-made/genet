use std::cell::RefCell;
use std::rc::{Rc, Weak};

use script_engine_api::{
    CallCx, ImportAnswer, ImportCall, ImportPhase, ModuleId, NativeErrorKind, NativeFn,
    ScriptEngine,
};

use super::fetch::Want;
use super::{Entry, Goal, Loader, ModuleType, Page, STEP, Step, Waiter};
use crate::checkpoint::EventTask;
use crate::{AgentState, Surface, SurfaceError};

pub(crate) fn set_import_handler<E: ScriptEngine>(engine: &mut E, agent: &Rc<RefCell<AgentState>>) {
    let page = Rc::downgrade(agent);
    let supported = engine.set_import_handler(Some(Rc::new(move |call| answer(&page, &call))));
    agent.borrow_mut().modules.supported = supported;
}

fn answer<V>(agent: &Weak<RefCell<AgentState>>, call: &ImportCall) -> ImportAnswer<V> {
    let answer = agent
        .upgrade()
        .ok_or_else(|| "its page is gone".to_owned())
        .and_then(|agent| begin(&agent, call));
    match answer {
        Ok(Some(module)) => ImportAnswer::Module(module),
        Ok(None) => ImportAnswer::Later,
        Err(message) => ImportAnswer::Fail(NativeErrorKind::TypeError, message),
    }
}

fn begin(agent: &Rc<RefCell<AgentState>>, call: &ImportCall) -> Result<Option<ModuleId>, String> {
    let request = &call.request;
    let origin = call
        .origin
        .and_then(|id| agent.borrow().modules.origins.get(id));
    let realm = origin.as_ref().map_or(call.realm, |origin| origin.realm);
    let page = Page::of(agent, realm)
        .filter(|_| !agent.borrow().frames.document_is_detached(realm))
        .ok_or_else(|| {
            format!(
                "Failed to load \"{}\": its document is gone",
                request.specifier
            )
        })?;
    if let Some((key, _)) = request.attributes.iter().find(|(key, _)| key != "type") {
        return Err(format!("\"{key}\" is not an import attribute"));
    }
    let base = match &origin {
        Some(origin) => origin.base_url.clone(),
        None => page.base_url(),
    };
    let url = page.modules().resolve(&request.specifier, &base)?;
    let key = (url, ModuleType::of(request)?);
    let (load, integrity) = {
        let mut modules = page.modules();
        if let Some(Entry::Ready(script)) = modules.map.get(&key) {
            let script = &modules.scripts[*script];
            let usable = script.loaded || request.phase == ImportPhase::Source;
            if let Some(module) = script.record.filter(|_| usable) {
                return Ok(Some(module));
            }
        }
        let integrity = modules.integrity(&key.0).to_owned();
        (
            modules.open(Goal::Import(call.token, request.phase)),
            integrity,
        )
    };
    let want = Want {
        key,
        options: origin
            .as_ref()
            .map(|origin| origin.options.clone())
            .unwrap_or_default(),
        integrity,
        referrer: origin.map(|origin| origin.base_url.clone()),
    };
    if let Some(script) = page.obtain(want, Waiter::Root(load)) {
        page.queue(Step::Root(load, script), STEP);
    }
    Ok(None)
}

struct ModuleStep;

impl<E: ScriptEngine> NativeFn<E> for ModuleStep {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = cx.arg(0);
        let id = cx.value_to_string(&id)?.parse().unwrap_or_default();
        if let Some(page) = Page::current(cx) {
            let _task = EventTask::enter(&page.agent);
            Loader::<E>::new(cx, page).step(id);
        }
        Ok(cx.undefined())
    }
}

struct ResolveModule;

impl<E: ScriptEngine> NativeFn<E> for ResolveModule {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (origin, specifier) = (cx.arg(0), cx.arg(1));
        let origin = cx.value_to_string(&origin)?.parse().unwrap_or_default();
        let specifier = cx.value_to_string(&specifier)?;
        let answer = Page::current(cx)
            .and_then(|page| {
                let origin = page.agent.borrow().modules.origins.get(origin)?;
                let url = page.modules().resolve(&specifier, &origin.base_url);
                Some(url.map(String::from))
            })
            .unwrap_or_else(|| Err("its document is gone".to_owned()));
        cx.make_string(&answer.unwrap_or_else(|message| format!("!{message}")))
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut Surface<'_, '_, E>,
) -> Result<(), SurfaceError<E::Error>> {
    engine.set_function::<ModuleStep>(STEP, 1)?;
    engine.set_function::<ResolveModule>("__moduleResolve", 2)?;
    super::content::install(engine)?;
    engine.eval(include_str!("modules.js")).map(drop)
}
