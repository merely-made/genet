use std::ptr::NonNull;

use boa_engine::object::builtins::JsArrayBuffer;
use boa_engine::{Context, JsResult, JsValue};
use genet_wasm::{Arg, PAGE};

use super::bridge::{
    arg, array_buffer, detach_key, host, input, range_error, require_host, type_error,
};

pub(super) fn memory_buffer(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let host = require_host(ctx)?;
    let memory = input(&arg(args, 0), ctx)
        .handle()
        .ok_or_else(|| type_error("not a memory handle"))?;
    let max = if input(&arg(args, 1), ctx) == Arg::Bool(true) {
        let Some(max) = host.memory_maximum(memory) else {
            return Err(type_error(
                "a memory without a maximum cannot have a resizable buffer",
            ));
        };
        Some(
            max.checked_mul(PAGE)
                .ok_or_else(|| range_error("the maximum is too large for a buffer"))?,
        )
    } else {
        None
    };
    let (ptr, len) = host
        .memory_bytes(memory)
        .ok_or_else(|| type_error("not a memory handle"))?;
    let at = NonNull::new(ptr).unwrap_or(NonNull::dangling());
    let buffer = unsafe { JsArrayBuffer::from_foreign(at, len, max, detach_key(), ctx)? };
    let Some(buffer) = buffer else {
        return Err(type_error("memory is not aligned for typed arrays"));
    };
    host.set_record(memory, max.is_some(), max.map_or(0, |m| m as usize));
    Ok(buffer.into())
}

pub(super) fn detach(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    if let Some(buffer) = array_buffer(&arg(args, 0)) {
        let _ = buffer.detach_foreign(&detach_key());
    }
    Ok(JsValue::undefined())
}

pub(super) fn repoint(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let host = require_host(ctx)?;
    let memory = input(&arg(args, 0), ctx).handle();
    let bytes = memory.and_then(|memory| host.memory_bytes(memory));
    if let (Some((ptr, len)), Some(buffer)) = (bytes, array_buffer(&arg(args, 1))) {
        let ptr = NonNull::new(ptr).unwrap_or(NonNull::dangling());
        let repointed = unsafe { buffer.repoint_foreign(ptr, len) };
        debug_assert!(repointed, "a memory's resizable buffer is over its bytes");
    }
    Ok(JsValue::undefined())
}

pub(crate) fn resize_hook(
    buffer: &JsArrayBuffer,
    new_byte_length: u64,
    ctx: &mut Context,
) -> JsResult<bool> {
    let Some(host) = host(ctx) else {
        return Ok(false);
    };
    let Some((ptr, len)) = buffer.data().map(|d| (d.as_ptr(), d.len())) else {
        return Ok(false);
    };
    let Some(memory) = host.resizable_memory(ptr, len, None) else {
        return Ok(false);
    };
    let current = host.memory_bytes(memory).map_or(0, |(_, len)| len as u64);
    if !new_byte_length.is_multiple_of(PAGE) {
        return Err(range_error("a memory's buffer resizes by whole pages"));
    }
    if new_byte_length < current {
        return Err(range_error("a memory's buffer cannot shrink"));
    }
    let delta = (new_byte_length - current) / PAGE;
    host.memory_grow(memory, delta)
        .map_err(|m| range_error(&m))?;
    let (ptr, len) = host.memory_bytes(memory).expect("the memory just grew");
    let ptr = NonNull::new(ptr).unwrap_or(NonNull::dangling());
    let repointed = unsafe { buffer.repoint_foreign(ptr, len) };
    debug_assert!(repointed, "a memory's resizable buffer is over its bytes");
    host.sync_record(memory);
    Ok(true)
}
