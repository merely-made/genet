use genet_wasm::PLAIN;
use nova_vm::ecmascript::{Agent, ArgumentsList, JsResult, RegularFn, Value};
use nova_vm::engine::GcScope;

use super::bridge::{inputs, output, require_host, run, throw};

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

pub(super) const PLAIN_NATIVES: [RegularFn; PLAIN.len()] =
    plain_natives!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25);

pub(super) fn call<'gc>(
    agent: &mut Agent,
    _this: Value,
    args: ArgumentsList,
    gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let input = inputs(agent, &args, 2);
    run(
        agent,
        &args,
        1,
        &input,
        |host, args, script| host.call(args, script),
        gc,
    )
}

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
