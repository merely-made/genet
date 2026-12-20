mod bridge;
mod entities_natives;
mod handle_natives;
mod memory_natives;
mod natives;

use std::cell::RefCell;
use std::rc::Rc;

use boa_engine::context::HostHooks;
use boa_engine::object::builtins::JsArrayBuffer;
use boa_engine::{Context, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source};
use script_engine_api::{MAIN_REALM, RealmId};

use crate::BoaEngine;

pub(crate) type WasmHost = genet_wasm::WasmHost<JsValue>;

pub(crate) type WasmSlot = RefCell<Option<Rc<WasmHost>>>;

type Native = fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>;

fn native(name: &str) -> Native {
    match name {
        "Compile" => natives::compile,
        "Describe" => natives::describe,
        "Instantiate" => natives::instantiate,
        "ExportOf" => natives::export_of,
        "Signature" => natives::signature,
        "Call" => natives::call,
        "TrapMessage" => natives::trap_message,
        "ResultAt" => natives::result_at,
        "Stage" => natives::stage,
        "FuncNew" => natives::func_new,
        "CustomSection" => natives::custom_section,
        "MemoryNew" => memory_natives::memory_new,
        "MemoryGrow" => memory_natives::memory_grow,
        "MemoryBuffer" => memory_natives::memory_buffer,
        "MemoryType" => memory_natives::memory_type,
        "Stale" => memory_natives::stale,
        "Detach" => memory_natives::detach,
        "Repoint" => memory_natives::repoint,
        "Retain" => handle_natives::retain,
        "Release" => handle_natives::release,
        "Extern" => handle_natives::extern_new,
        "GlobalNew" => entities_natives::global_new,
        "GlobalGet" => entities_natives::global_get,
        "GlobalSet" => entities_natives::global_set,
        "GlobalType" => entities_natives::global_type,
        "TableNew" => entities_natives::table_new,
        "TableGet" => entities_natives::table_get,
        "TableSet" => entities_natives::table_set,
        "TableGrow" => entities_natives::table_grow,
        "TableLength" => entities_natives::table_length,
        "TableType" => entities_natives::table_type,
        other => unreachable!("genet-wasm names a native genet-bole lacks: {other}"),
    }
}

#[derive(Debug, Default)]
pub(crate) struct WasmHooks;

impl HostHooks for WasmHooks {
    fn resize_array_buffer(
        &self,
        buffer: &JsArrayBuffer,
        new_byte_length: u64,
        context: &mut Context,
    ) -> JsResult<bool> {
        memory_natives::resize_hook(buffer, new_byte_length, context)
    }
}

pub(crate) fn install_in_context(ctx: &mut Context) -> Result<(), String> {
    if ctx.get_data::<WasmSlot>().is_none() {
        ctx.insert_data::<WasmSlot>(RefCell::new(Some(Rc::new(WasmHost::new()))));
    }
    (|| {
        for (short, length) in genet_wasm::NATIVES {
            ctx.register_global_builtin_callable(
                JsString::from(format!("__genetWasm{short}")),
                length as usize,
                NativeFunction::from_fn_ptr(native(short)),
            )?;
        }
        ctx.eval(Source::from_bytes(genet_wasm::BOOTSTRAP))
            .map(drop)
    })()
    .map_err(|e| format!("{e:?}"))
}

impl BoaEngine {
    pub fn install_webassembly(&mut self) -> JsResult<()> {
        self.install_webassembly_in_realm(MAIN_REALM)
            .map_err(|e| JsNativeError::error().with_message(e).into())
    }

    pub fn install_webassembly_in_realm(&mut self, realm: RealmId) -> Result<(), String> {
        self.with_realm(realm, install_in_context)
            .map_err(|e| format!("{e:?}"))?
    }

    pub fn wasm_stats(&self) -> Option<genet_wasm::Stats> {
        bridge::host(&self.ctx).map(|host| host.stats())
    }

    pub fn set_wasm_fuel(&mut self, fuel: Option<u64>) -> Result<(), String> {
        match bridge::host(&self.ctx) {
            Some(host) => {
                host.set_budget(fuel);
                Ok(())
            },
            None => Err("WebAssembly is not installed".to_string()),
        }
    }
}
