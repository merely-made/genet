use std::rc::Rc;

use boa_engine::object::builtins::{AlignedVec, JsArrayBuffer, JsUint8Array};
use boa_engine::{Context, JsBigInt, JsError, JsNativeError, JsResult, JsString, JsValue};
use genet_wasm::{Arg, Fault, Imports, Refusal, Ret, Thrown, Val, WasmHost};

use super::WasmSlot;

pub(super) fn host(ctx: &Context) -> Option<Rc<dyn WasmHost>> {
    ctx.get_data::<WasmSlot>().map(|slot| slot.host.clone())
}

pub(super) fn throw(fault: Fault) -> JsError {
    match fault {
        Fault::Type(message) => JsNativeError::typ().with_message(message),
        Fault::Range(message) => JsNativeError::range().with_message(message),
    }
    .into()
}

pub(super) fn type_error(message: &str) -> JsError {
    throw(Fault::Type(message.to_string()))
}

pub(super) fn range_error(message: &str) -> JsError {
    throw(Fault::Range(message.to_string()))
}

pub(super) fn require_host(ctx: &Context) -> JsResult<Rc<dyn WasmHost>> {
    host(ctx).ok_or_else(|| type_error("WebAssembly is not available"))
}

pub(super) fn arg(args: &[JsValue], i: usize) -> JsValue {
    args.get(i).cloned().unwrap_or_default()
}

pub(super) fn detach_key() -> JsValue {
    JsValue::from(JsString::from("WebAssembly.Memory"))
}

pub(super) fn array_buffer(value: &JsValue) -> Option<JsArrayBuffer> {
    JsArrayBuffer::from_object(value.as_object()?.clone()).ok()
}

pub(super) fn input(value: &JsValue, ctx: &mut Context) -> Arg {
    if value.is_undefined() {
        return Arg::Undefined;
    }
    if value.is_null() {
        return Arg::Null;
    }
    if let Some(value) = value.as_boolean() {
        return Arg::Bool(value);
    }
    if let Some(value) = value.as_number() {
        return Arg::Number(value);
    }
    if let Some(value) = value.as_bigint() {
        return i64::try_from(value.to_i128()).map_or(Arg::Other, Arg::BigInt);
    }
    if let Some(text) = value.as_string() {
        return text
            .to_std_string()
            .map_or_else(|_| Arg::Chars(text.to_vec()), Arg::Text);
    }
    value
        .as_object()
        .and_then(|object| JsUint8Array::from_object(object.clone()).ok())
        .and_then(|array| array.to_vec(ctx).ok())
        .map_or(Arg::Other, Arg::Bytes)
}

pub(super) fn inputs(args: &[JsValue], from: usize, ctx: &mut Context) -> Vec<Arg> {
    args.iter()
        .skip(from)
        .map(|value| input(value, ctx))
        .collect()
}

pub(super) fn output(ret: Ret, ctx: &mut Context) -> JsResult<JsValue> {
    Ok(match ret {
        Ret::Undefined => JsValue::undefined(),
        Ret::Null => JsValue::null(),
        Ret::Bool(value) => JsValue::new(value),
        Ret::Number(n) => JsValue::new(n),
        Ret::BigInt(n) => JsValue::from(JsBigInt::new(n)),
        Ret::Text(text) => JsValue::from(JsString::from(text)),
        Ret::Chars(chars) => JsValue::from(JsString::from(&chars[..])),
        Ret::Bytes(bytes) => {
            JsArrayBuffer::from_byte_block(AlignedVec::from_slice(64, &bytes), ctx)?.into()
        },
    })
}

struct Script<'a> {
    lookup: JsValue,
    ctx: &'a mut Context,
    error: Option<JsError>,
}

impl Script<'_> {
    fn ask(&mut self, slot: usize, params: &[Val]) -> JsResult<Arg> {
        let Some(function) = self.lookup.as_callable() else {
            return Err(type_error("import is not callable"));
        };
        let args = std::iter::once(Ret::handle(slot))
            .chain(params.iter().copied().map(Ret::from))
            .map(|ret| output(ret, self.ctx))
            .collect::<JsResult<Vec<_>>>()?;
        let value = function.call(&JsValue::undefined(), &args, self.ctx)?;
        Ok(input(&value, self.ctx))
    }
}

impl Imports for Script<'_> {
    fn call(&mut self, slot: usize, params: &[Val]) -> Result<Arg, Thrown> {
        self.ask(slot, params).map_err(|error| {
            self.error = Some(error);
            Thrown
        })
    }
}

type Work = fn(&dyn WasmHost, &[Arg], &mut dyn Imports) -> Result<Ret, Refusal>;

pub(super) fn run(
    args: &[JsValue],
    at: usize,
    from: usize,
    work: Work,
    ctx: &mut Context,
) -> JsResult<JsValue> {
    let host = require_host(ctx)?;
    let input = inputs(args, from, ctx);
    let mut script = Script {
        lookup: arg(args, at),
        ctx,
        error: None,
    };
    let done = work(&*host, &input, &mut script);
    let error = script.error.take();
    match done {
        Ok(ret) => output(ret, ctx),
        Err(Refusal::Stopped) => Ok(arg(args, 0)),
        Err(Refusal::Fault(fault)) => Err(throw(fault)),
        Err(Refusal::Thrown) => Err(error.unwrap_or_else(|| type_error("an import failed"))),
    }
}
