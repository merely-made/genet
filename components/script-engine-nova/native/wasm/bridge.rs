use std::rc::Rc;

use genet_wasm::{Arg, Fault, Imports, Refusal, Ret, Thrown, Val, WasmHost};
use nova_vm::ecmascript::{
    Agent, ArgumentsList, ArrayBuffer, BigInt, ExceptionType, Function, JsError, JsResult, Number,
    String as JsString, TypedArray, Value,
};
use nova_vm::engine::{Bindable, GcScope, NoGcScope, Scopable, Scoped};

use super::WasmSlot;

pub(super) fn host(agent: &Agent) -> Option<Rc<dyn WasmHost>> {
    agent
        .get_host_data()
        .downcast_ref::<WasmSlot>()?
        .host
        .borrow()
        .clone()
}

pub(super) fn throw<'gc>(agent: &mut Agent, fault: Fault, gc: NoGcScope<'gc, '_>) -> JsError<'gc> {
    let (kind, message) = match fault {
        Fault::Type(message) => (ExceptionType::TypeError, message),
        Fault::Range(message) => (ExceptionType::RangeError, message),
    };
    agent.throw_exception(kind, message, gc)
}

pub(super) fn type_error<'gc>(
    agent: &mut Agent,
    message: &str,
    gc: NoGcScope<'gc, '_>,
) -> JsError<'gc> {
    throw(agent, Fault::Type(message.to_string()), gc)
}

pub(super) fn require_host<'gc>(
    agent: &mut Agent,
    gc: NoGcScope<'gc, '_>,
) -> JsResult<'gc, Rc<dyn WasmHost>> {
    host(agent).ok_or_else(|| type_error(agent, "WebAssembly is not available", gc))
}

fn bytes(agent: &Agent, array: TypedArray) -> Option<Vec<u8>> {
    let buffer = array.get_viewed_array_buffer(agent);
    if buffer.is_detached(agent) {
        return None;
    }
    let offset = array.byte_offset(agent);
    let bytes = buffer.as_slice(agent);
    let length = array
        .array_length(agent)
        .unwrap_or_else(|| bytes.len().saturating_sub(offset));
    bytes
        .get(offset..offset.checked_add(length)?)
        .map(<[u8]>::to_vec)
}

pub(super) fn input(agent: &Agent, value: Value) -> Arg {
    match value {
        Value::Undefined => return Arg::Undefined,
        Value::Null => return Arg::Null,
        Value::Boolean(value) => return Arg::Bool(value),
        Value::Uint8Array(array) => {
            return bytes(agent, array.into()).map_or(Arg::Other, Arg::Bytes);
        },
        _ => {},
    }
    if let Ok(number) = Number::try_from(value) {
        return Arg::Number(number.into_f64(agent));
    }
    if let Ok(text) = JsString::try_from(value) {
        return match text.as_str(agent) {
            Some(text) => Arg::Text(text.to_string()),
            None => Arg::Chars(text.as_wtf8(agent).to_ill_formed_utf16().collect()),
        };
    }
    match BigInt::try_from(value).map(|value| value.try_into_i64(agent)) {
        Ok(Ok(value)) => Arg::BigInt(value),
        _ => Arg::Other,
    }
}

pub(super) fn inputs(agent: &Agent, args: &ArgumentsList, from: usize) -> Vec<Arg> {
    (from..args.len())
        .map(|i| input(agent, args.get(i)))
        .collect()
}

pub(super) fn output<'gc>(
    agent: &mut Agent,
    ret: Ret,
    gc: NoGcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    Ok(match ret {
        Ret::Undefined => Value::Undefined,
        Ret::Null => Value::Null,
        Ret::Bool(value) => value.into(),
        Ret::Number(n) => Value::from_f64(agent, n, gc),
        Ret::BigInt(n) => BigInt::from_i64(agent, n).into(),
        Ret::Text(text) => JsString::from_string(agent, text, gc).into(),
        Ret::Chars(chars) => {
            let text = wtf8::Wtf8Buf::from_ill_formed_utf16(&chars);
            JsString::from_wtf8_buf(agent, text, gc).into()
        },
        Ret::Bytes(bytes) => {
            let buffer = ArrayBuffer::new(agent, bytes.len(), gc)?;
            buffer.as_mut_slice(agent).copy_from_slice(&bytes);
            buffer.into()
        },
    })
}

struct Script<'a, 'gc, 'scope> {
    agent: &'a mut Agent,
    function: Scoped<'scope, Value<'static>>,
    gc: GcScope<'gc, 'scope>,
    error: Option<JsError<'static>>,
}

impl Script<'_, '_, '_> {
    fn ask(&mut self, slot: usize, params: &[Val]) -> Result<Arg, JsError<'static>> {
        let Ok(function) = Function::try_from(self.function.get(self.agent)) else {
            let gc = self.gc.nogc();
            return Err(type_error(self.agent, "import is not callable", gc).unbind());
        };
        let mut args = Vec::with_capacity(params.len() + 1);
        for ret in std::iter::once(Ret::handle(slot)).chain(params.iter().copied().map(Ret::from)) {
            let value = output(self.agent, ret, self.gc.nogc()).map_err(|error| error.unbind())?;
            args.push(value.unbind());
        }
        let value = function
            .call(self.agent, Value::Undefined, &mut args, self.gc.reborrow())
            .map_err(|error| error.unbind())?
            .unbind();
        Ok(input(self.agent, value))
    }
}

impl Imports for Script<'_, '_, '_> {
    fn call(&mut self, slot: usize, params: &[Val]) -> Result<Arg, Thrown> {
        self.ask(slot, params).map_err(|error| {
            self.error = Some(error);
            Thrown
        })
    }
}

type Work = fn(&dyn WasmHost, &[Arg], &mut dyn Imports) -> Result<Ret, Refusal>;

pub(super) fn run<'gc>(
    agent: &mut Agent,
    args: &ArgumentsList,
    at: usize,
    work_args: &[Arg],
    work: Work,
    mut gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let Some(host) = host(agent) else {
        let gc = gc.into_nogc();
        return Err(type_error(agent, "WebAssembly is not available", gc));
    };
    let trapped = args.get(0).scope(agent, gc.nogc());
    let function = args.get(at).scope(agent, gc.nogc());
    let mut script = Script {
        agent,
        function,
        gc: gc.reborrow(),
        error: None,
    };
    let done = work(&*host, work_args, &mut script);
    let error = script.error.take();
    let gc = gc.into_nogc();
    match done {
        Ok(ret) => output(agent, ret, gc),
        Err(Refusal::Stopped) => Ok(trapped.get(agent).bind(gc)),
        Err(Refusal::Fault(fault)) => Err(throw(agent, fault, gc)),
        Err(Refusal::Thrown) => Err(match error {
            Some(error) => error.bind(gc),
            None => type_error(agent, "an import failed", gc),
        }),
    }
}
