use boa_engine::{Context, JsResult, JsValue};

use super::WasmSlot;
use super::bridge::{arg, inputs, output, require_host, run, throw, type_error};

pub(super) fn plain(native: usize, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let host = require_host(ctx)?;
    let input = inputs(args, 0, ctx);
    let ret = host.plain(native, &input).map_err(throw)?;
    output(ret, ctx)
}

pub(super) fn shared(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let Some(slot) = ctx.get_data::<WasmSlot>() else {
        return Err(type_error("WebAssembly is not available"));
    };
    let mut shared = slot.shared.borrow_mut();
    Ok(shared.get_or_insert_with(|| arg(args, 0)).clone())
}

macro_rules! calls {
    ($($name:ident)*) => {$(
        pub(super) fn $name(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
            run(args, 1, 2, |host, args, script| host.$name(args, script), ctx)
        }
    )*};
}

calls!(call start resume);

pub(super) fn instantiate(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    run(
        args,
        0,
        1,
        |host, args, script| host.instantiate(args, script),
        ctx,
    )
}
