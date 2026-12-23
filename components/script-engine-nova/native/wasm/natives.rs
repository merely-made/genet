use genet_wasm::PLAIN;
use nova_vm::ecmascript::{Agent, ArgumentsList, JsResult, RegularFn, Value};
use nova_vm::engine::{Bindable, GcScope, Global};

use super::WasmSlot;
use super::bridge::{inputs, output, require_host, run, throw, type_error};

fn plain<'gc, const NATIVE: usize>(
    agent: &mut Agent,
    _this: Value,
    args: ArgumentsList,
    gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let gc = gc.into_nogc();
    let host = require_host(agent, gc)?;
    match host.plain(NATIVE, &inputs(agent, &args, 0)) {
        Ok(ret) => output(agent, ret, gc),
        Err(fault) => Err(throw(agent, fault, gc)),
    }
}

macro_rules! plain_natives {
    ($($native:literal)*) => { [$(plain::<$native>),*] };
}

pub(super) const PLAIN_NATIVES: [RegularFn; PLAIN.len()] = plain_natives!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39 40 41 42 43 44);

pub(super) fn shared<'gc>(
    agent: &mut Agent,
    _this: Value,
    args: ArgumentsList,
    gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let gc = gc.into_nogc();
    let given = args.get(0).unbind();
    let Some(slot) = agent.get_host_data().downcast_ref::<WasmSlot>() else {
        return Err(type_error(agent, "WebAssembly is not available", gc));
    };
    let mut shared = slot.shared.borrow_mut();
    let kept = shared.get_or_insert_with(|| Global::new(agent, given));
    Ok(kept.get(agent, gc).bind(gc))
}

pub(super) fn abstract_module_source<'gc>(
    agent: &mut Agent,
    _this: Value,
    _args: ArgumentsList,
    gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let gc = gc.into_nogc();
    let realm = agent.current_realm(gc);
    Ok(realm.abstract_module_source(agent).into())
}

macro_rules! calls {
    ($($name:ident)*) => {$(
        pub(super) fn $name<'gc>(
            agent: &mut Agent,
            _this: Value,
            args: ArgumentsList,
            gc: GcScope<'gc, '_>,
        ) -> JsResult<'gc, Value<'gc>> {
            let input = inputs(agent, &args, 2);
            run(agent, &args, 1, &input, |host, args, script| host.$name(args, script), gc)
        }
    )*};
}

calls!(call start resume);

pub(super) fn instantiate<'gc>(
    agent: &mut Agent,
    _this: Value,
    args: ArgumentsList,
    gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let input = inputs(agent, &args, 1);
    run(
        agent,
        &args,
        0,
        &input,
        |host, args, script| host.instantiate(args, script),
        gc,
    )
}
