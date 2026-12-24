use std::ptr::NonNull;

use ::wasmtime::{self as vm, AsContext, AsContextMut, Func, ThrownException, Trap, Val};

use super::store::{Cx, Scope};
use super::values::{lift_all, lower_all};
use super::{FUEL_EXHAUSTED, Raw, Script, Stop, Wasmtime, message};

pub(super) fn stop(cx: &mut Scope<'_>, error: &vm::Error) -> Stop<Wasmtime> {
    let mut cx = cx.as_context_mut();
    if let Some(stop) = cx.data_mut().stop.take() {
        return stop;
    }
    if error.is::<ThrownException>() {
        let exn = cx.take_pending_exception();
        let owned = exn.and_then(|exn| exn.to_owned_rooted(&mut cx).ok());
        if let Some(exn) = owned {
            return Stop::Raised(exn);
        }
    }
    match error.downcast_ref::<Trap>() {
        Some(Trap::OutOfFuel) => Stop::Trap(FUEL_EXHAUSTED.to_string()),
        Some(Trap::StackOverflow) => Stop::Overflow(message(Trap::StackOverflow)),
        Some(trap) => Stop::Trap(message(trap)),
        None => Stop::Trap(message(error)),
    }
}

pub(super) fn script_func(mut cx: Cx<'_>, ty: vm::FuncType, slot: usize) -> Func {
    let results = cx.data_mut().defined.val_types(ty.results());
    Func::new(cx, ty.clone(), move |mut caller, params, out| {
        let params = lift_all(&mut caller, params)?;
        let data = caller.data();
        let lender = data.lender.clone();
        let mut script = data
            .script
            .expect("wasm only runs inside a call")
            .cast::<&mut dyn Script<Wasmtime>>();
        let answer = lender.lend(&mut caller, || {
            unsafe { script.as_mut() }.call(slot, params, &results)
        });
        match answer {
            Ok(values) => {
                let values = lower_all(&mut caller, values, ty.results())?;
                for (out, value) in out.iter_mut().zip(values) {
                    *out = value;
                }
                Ok(())
            },
            Err(Stop::Raised(exn)) => {
                let exn = exn.to_rooted(&mut caller);
                caller.as_context_mut().throw(exn)
            },
            Err(stop) => {
                caller.data_mut().stop = Some(stop);
                Err(vm::Error::msg("script stopped the call"))
            },
        }
    })
}

pub(super) fn canonical(cx: &mut Scope<'_>, func: &Func) -> usize {
    let raw = func.to_raw(&mut *cx) as usize;
    let aliases = &cx.as_context().data().aliases;
    aliases.get(&raw).copied().unwrap_or(raw)
}

pub(super) fn run(
    cx: &mut Scope<'_>,
    func: &Func,
    args: Vec<Raw<Wasmtime>>,
    mut script: &mut dyn Script<Wasmtime>,
) -> Result<Vec<Raw<Wasmtime>>, Stop<Wasmtime>> {
    let ty = func.ty(&*cx);
    let params = lower_all(cx, args, ty.params()).map_err(|error| Stop::Trap(message(error)))?;
    let mut results = vec![Val::I32(0); ty.results().len()];
    let lent = NonNull::from(&mut script).cast::<()>();
    let was = cx.as_context_mut().data_mut().script.replace(lent);
    let done = func.call(&mut *cx, &params, &mut results);
    cx.as_context_mut().data_mut().script = was;
    done.and_then(|()| lift_all(cx, &results))
        .map_err(|error| stop(cx, &error))
}
