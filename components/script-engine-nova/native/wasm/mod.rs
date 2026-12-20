mod bridge;
mod entities_natives;
mod handle_natives;
mod memory_natives;
mod natives;

use std::cell::RefCell;
use std::rc::Rc;

use nova_vm::ecmascript::{
    Agent, Behaviour, InternalMethods, PropertyDescriptor, PropertyKey, Realm, RegularFn,
};
use nova_vm::engine::{Bindable, GcScope};
use script_engine_api::{MAIN_REALM, RealmId};

pub(crate) use memory_natives::resize_hook;

use super::{NovaCallCx, NovaEngine, NovaValue, ScriptEngine, create_named_host_function};

pub(crate) type WasmHost = genet_wasm::WasmHost<NovaValue>;

pub(crate) type WasmSlot = RefCell<Option<Rc<WasmHost>>>;

fn native(name: &str) -> RegularFn {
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
        other => unreachable!("genet-wasm names a native genet-vano lacks: {other}"),
    }
}

fn ensure_host(slot: &WasmSlot) {
    slot.borrow_mut()
        .get_or_insert_with(|| Rc::new(WasmHost::new()));
}

fn define_natives(
    agent: &mut Agent,
    target: Realm<'_>,
    mut gc: GcScope<'_, '_>,
) -> Result<(), String> {
    let target = target.unbind();
    let global = target.bind(gc.nogc()).global_object(agent).unbind();
    let mut out = Ok(());
    for (short, length) in genet_wasm::NATIVES {
        let name = &format!("__genetWasm{short}");
        let func = create_named_host_function(
            agent,
            Behaviour::Regular(native(short)),
            name,
            length,
            Some(target.bind(gc.nogc())),
            gc.nogc(),
        );
        let key = PropertyKey::from_str(agent, name, gc.nogc()).unbind();
        let desc = PropertyDescriptor {
            value: Some(func.unbind().into()),
            writable: Some(true),
            configurable: Some(true),
            ..Default::default()
        };
        if global
            .internal_define_own_property(agent, key, desc, gc.reborrow())
            .is_err()
        {
            out = Err(format!("could not install {name}"));
        }
    }
    out
}

pub(crate) fn install_from_call(cx: &mut NovaCallCx<'_>) -> Result<(), String> {
    let slot = cx
        .agent
        .get_host_data()
        .downcast_ref::<WasmSlot>()
        .ok_or("engine built without wasm state")?;
    ensure_host(slot);
    let realm = cx.agent.current_realm(cx.gc.nogc()).unbind();
    define_natives(cx.agent, realm, cx.gc.reborrow())?;
    <NovaEngine as ScriptEngine>::eval_from_call(cx, genet_wasm::BOOTSTRAP)
        .map(drop)
        .map_err(|e| format!("{e:?}"))
}

impl NovaEngine {
    pub fn install_webassembly(&mut self) -> Result<(), String> {
        self.install_webassembly_in_realm(MAIN_REALM)
    }

    pub fn install_webassembly_in_realm(&mut self, realm: RealmId) -> Result<(), String> {
        if !self.registry.realms.borrow().contains_key(&realm) {
            return Err(format!("no such realm: {realm}"));
        }
        let registry = self.registry.clone();
        ensure_host(&self.hook_owner.wasm);
        let mut out = Ok(());
        self.agent.run_in_realm(&self.realm, |agent, gc| {
            let target = registry
                .realms
                .borrow()
                .get(&realm)
                .expect("checked realm")
                .get(agent, gc.nogc())
                .unbind();
            out = define_natives(agent, target, gc);
        });
        out?;
        self.eval_in_realm(realm, genet_wasm::BOOTSTRAP)
            .map(drop)
            .map_err(|e| format!("{e:?}"))
    }

    pub fn set_wasm_fuel(&mut self, fuel: Option<u64>) -> Result<(), String> {
        match self.hook_owner.wasm.borrow().as_ref() {
            Some(host) => {
                host.set_budget(fuel);
                Ok(())
            },
            None => Err("WebAssembly is not installed".to_string()),
        }
    }

    pub fn wasm_stats(&self) -> Option<genet_wasm::Stats> {
        self.hook_owner
            .wasm
            .borrow()
            .as_ref()
            .map(|host| host.stats())
    }

    pub(super) fn wasm_clone_slot(&self) -> Result<Option<Rc<WasmHost>>, String> {
        match self.hook_owner.wasm.borrow().as_ref() {
            Some(host) if host.is_live() => {
                Err("cannot snapshot clone NovaEngine with live WebAssembly objects".to_string())
            },
            Some(_) => Ok(Some(Rc::new(WasmHost::new()))),
            None => Ok(None),
        }
    }
}
