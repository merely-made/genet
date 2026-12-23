use boa_engine::{Context, JsResult, JsValue};

use super::bridge::{inputs, output, require_host, run, throw};

pub(super) fn plain(native: usize, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let host = require_host(ctx)?;
    let input = inputs(args, 0, ctx);
    let ret = host.plain(native, &input).map_err(throw)?;
    output(ret, ctx)
}

pub(super) fn call(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    run(
        args,
        1,
        2,
        |host, args, script| host.call(args, script),
        ctx,
    )
}

pub(super) fn instantiate(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    run(
        args,
        0,
        1,
        |host, args, script| host.instantiate(args, script),
        ctx,
    )
}
