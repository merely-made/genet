use std::ptr::NonNull;

use nova_vm::ecmascript::{
    Agent, ArgumentsList, ArrayBuffer, DetachKey, JsResult, ResizeArrayBufferResult, Value,
};
use nova_vm::engine::{Bindable, GcScope, NoGcScope};

use super::bridge::{host, input, require_host, throw, type_error};
use genet_wasm::{Arg, Fault, PAGE};

pub(super) fn memory_buffer<'gc>(
    agent: &mut Agent,
    _this: Value,
    args: ArgumentsList,
    gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let gc = gc.into_nogc();
    let host = require_host(agent, gc)?;
    let Some(memory) = input(agent, args.get(0)).handle() else {
        return Err(type_error(agent, "not a memory handle", gc));
    };
    let max = if input(agent, args.get(1)) == Arg::Bool(true) {
        let bytes = host.memory_maximum(memory).and_then(|pages| {
            pages
                .checked_mul(PAGE)
                .and_then(|bytes| usize::try_from(bytes).ok())
        });
        let Some(bytes) = bytes else {
            return Err(type_error(
                agent,
                "a memory without a maximum cannot have a resizable buffer",
                gc,
            ));
        };
        Some(bytes)
    } else {
        None
    };
    let Some((ptr, len)) = host.memory_bytes(memory) else {
        return Err(type_error(agent, "not a memory handle", gc));
    };
    let at = NonNull::new(ptr).unwrap_or(NonNull::dangling());
    let buffer = unsafe {
        match max {
            Some(max) => {
                ArrayBuffer::new_over_foreign_resizable(agent, at, len, max, DetachKey {}, gc)
            },
            None => ArrayBuffer::new_over_foreign(agent, at, len, DetachKey {}, gc),
        }
    };
    let Some(buffer) = buffer else {
        return Err(type_error(
            agent,
            "memory is not aligned for typed arrays",
            gc,
        ));
    };
    host.set_record(memory, max.is_some(), max.unwrap_or(0));
    Ok(buffer.into())
}

pub(super) fn detach<'gc>(
    agent: &mut Agent,
    _this: Value,
    args: ArgumentsList,
    gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let gc = gc.into_nogc();
    if let Ok(buffer) = ArrayBuffer::try_from(args.get(0)) {
        let _ = buffer.detach(agent, Some(DetachKey {}), gc);
    }
    Ok(Value::Undefined)
}

pub(super) fn repoint<'gc>(
    agent: &mut Agent,
    _this: Value,
    args: ArgumentsList,
    gc: GcScope<'gc, '_>,
) -> JsResult<'gc, Value<'gc>> {
    let gc = gc.into_nogc();
    let host = require_host(agent, gc)?;
    let memory = input(agent, args.get(0)).handle();
    let bytes = memory.and_then(|memory| host.memory_bytes(memory));
    if let (Some((ptr, len)), Ok(buffer)) = (bytes, ArrayBuffer::try_from(args.get(1))) {
        let ptr = NonNull::new(ptr).unwrap_or(NonNull::dangling());
        let repointed = unsafe { buffer.repoint_foreign(agent, ptr, len) };
        debug_assert!(repointed, "a memory's resizable buffer is over its bytes");
    }
    Ok(Value::Undefined)
}

pub(crate) fn resize_hook<'gc>(
    agent: &mut Agent,
    buffer: ArrayBuffer,
    new_byte_length: usize,
    gc: NoGcScope<'gc, '_>,
) -> JsResult<'gc, ResizeArrayBufferResult> {
    let Some(host) = host(agent) else {
        return Ok(ResizeArrayBufferResult::Unhandled);
    };
    let buffer = buffer.bind(gc);
    let ptr = buffer.as_slice(agent).as_ptr();
    let (len, max) = (buffer.byte_length(agent), buffer.max_byte_length(agent));
    let found = host.resizable_memory(ptr, len, Some(max));
    let range =
        |agent: &mut Agent, message: &str| throw(agent, Fault::Range(message.to_string()), gc);
    let Some(memory) = found else {
        return Ok(ResizeArrayBufferResult::Unhandled);
    };
    let current = host.memory_bytes(memory).map_or(0, |(_, len)| len);
    if !new_byte_length.is_multiple_of(PAGE as usize) {
        return Err(range(agent, "a memory's buffer resizes by whole pages"));
    }
    if new_byte_length < current {
        return Err(range(agent, "a memory's buffer cannot shrink"));
    }
    let delta = ((new_byte_length - current) / PAGE as usize) as u64;
    if let Err(message) = host.memory_grow(memory, delta) {
        return Err(range(agent, &message));
    }
    let (ptr, len) = host.memory_bytes(memory).expect("the memory just grew");
    let ptr = NonNull::new(ptr).unwrap_or(NonNull::dangling());
    let repointed = unsafe { buffer.repoint_foreign(agent, ptr, len) };
    debug_assert!(repointed, "a memory's resizable buffer is over its bytes");
    host.sync_record(memory);
    Ok(ResizeArrayBufferResult::Handled)
}
