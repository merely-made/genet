mod bridge;
mod memory_natives;
mod natives;

use std::cell::RefCell;
use std::rc::Rc;

use boa_engine::context::HostHooks;
use boa_engine::object::builtins::JsArrayBuffer;
use boa_engine::{Context, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source};
use script_engine_api::{MAIN_REALM, RealmId};

use crate::BoaEngine;

pub(crate) struct WasmSlot {
    host: Rc<dyn genet_wasm::WasmHost>,
    shared: RefCell<Option<JsValue>>,
}

impl WasmSlot {
    fn new(host: Rc<dyn genet_wasm::WasmHost>) -> Self {
        Self {
            host,
            shared: RefCell::default(),
        }
    }
}

type Native = fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>;

const ENGINE_NATIVES: [Native; genet_wasm::ENGINE.len()] = [
    natives::instantiate,
    natives::call,
    natives::start,
    natives::resume,
    memory_natives::memory_buffer,
    memory_natives::detach,
    memory_natives::repoint,
    natives::shared,
    natives::abstract_module_source,
];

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
    if !ctx.has_data::<WasmSlot>() {
        ctx.insert_data(WasmSlot::new(genet_wasm::wasm_host()));
    }
    (|| {
        for (at, (short, length)) in genet_wasm::PLAIN.iter().enumerate() {
            let plain = move |_: &JsValue, args: &[JsValue], ctx: &mut Context| {
                natives::plain(at, args, ctx)
            };
            ctx.register_global_builtin_callable(
                JsString::from(format!("__genetWasm{short}")),
                *length as usize,
                NativeFunction::from_copy_closure(plain),
            )?;
        }
        for ((short, length), native) in genet_wasm::ENGINE.iter().zip(ENGINE_NATIVES) {
            ctx.register_global_builtin_callable(
                JsString::from(format!("__genetWasm{short}")),
                *length as usize,
                NativeFunction::from_fn_ptr(native),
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

    pub fn use_wasm_runtime(&mut self, kind: genet_wasm::RuntimeKind) -> Result<(), String> {
        let slot = self.ctx.get_data::<WasmSlot>();
        if slot.is_some_and(|slot| slot.shared.borrow().is_some()) {
            return Err("WebAssembly is already installed".to_string());
        }
        let host = genet_wasm::wasm_host_on(kind)?;
        self.ctx.insert_data(WasmSlot::new(host));
        Ok(())
    }

    pub fn set_wasm_fuel(&mut self, fuel: Option<u64>) -> Result<(), String> {
        match bridge::host(&self.ctx) {
            Some(host) => host.set_fuel(fuel),
            None => Err("WebAssembly is not installed".to_string()),
        }
    }
}
