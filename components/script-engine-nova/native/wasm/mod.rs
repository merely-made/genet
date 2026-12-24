mod bridge;
mod memory_natives;
mod natives;

use std::cell::RefCell;
use std::rc::Rc;

use nova_vm::ecmascript::{
    Agent, Behaviour, InternalMethods, PropertyDescriptor, PropertyKey, Realm, RegularFn, Value,
};
use nova_vm::engine::{Bindable, GcScope, Global};
use script_engine_api::{MAIN_REALM, RealmId};

pub(crate) use memory_natives::resize_hook;

use super::{NovaCallCx, NovaEngine, ScriptEngine, create_named_host_function};

pub(crate) type WasmHost = dyn genet_wasm::WasmHost;

#[derive(Default)]
pub(crate) struct WasmSlot {
    host: RefCell<Option<Rc<WasmHost>>>,
    shared: RefCell<Option<Global<Value<'static>>>>,
}

pub(crate) struct WasmSnapshot {
    host: Option<Rc<WasmHost>>,
    shared: Option<Value<'static>>,
}

impl WasmSlot {
    fn ensure_host(&self) {
        self.host
            .borrow_mut()
            .get_or_insert_with(genet_wasm::wasm_host);
    }

    pub(super) fn restore(&self, agent: &Agent, snapshot: WasmSnapshot) {
        self.host.replace(snapshot.host);
        self.shared
            .replace(snapshot.shared.map(|value| Global::new(agent, value)));
    }
}

const ENGINE_NATIVES: [RegularFn; genet_wasm::ENGINE.len()] = [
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

fn define_natives(
    agent: &mut Agent,
    target: Realm<'_>,
    mut gc: GcScope<'_, '_>,
) -> Result<(), String> {
    let target = target.unbind();
    let global = target.bind(gc.nogc()).global_object(agent).unbind();
    let mut out = Ok(());
    let plain = genet_wasm::PLAIN.iter().zip(natives::PLAIN_NATIVES);
    let engine = genet_wasm::ENGINE.iter().zip(ENGINE_NATIVES);
    for ((short, length), native) in plain.chain(engine) {
        let name = &format!("__genetWasm{short}");
        let func = create_named_host_function(
            agent,
            Behaviour::Regular(native),
            name,
            *length,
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
    slot.ensure_host();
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
        self.hook_owner.wasm.ensure_host();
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

    pub fn use_wasm_runtime(&mut self, kind: genet_wasm::RuntimeKind) -> Result<(), String> {
        let slot = &self.hook_owner.wasm;
        if slot.shared.borrow().is_some() {
            return Err("WebAssembly is already installed".to_string());
        }
        slot.host.replace(Some(genet_wasm::wasm_host_on(kind)?));
        Ok(())
    }

    pub fn set_wasm_fuel(&mut self, fuel: Option<u64>) -> Result<(), String> {
        match self.hook_owner.wasm.host.borrow().as_ref() {
            Some(host) => host.set_fuel(fuel),
            None => Err("WebAssembly is not installed".to_string()),
        }
    }

    pub fn wasm_stats(&self) -> Option<genet_wasm::Stats> {
        self.hook_owner
            .wasm
            .host
            .borrow()
            .as_ref()
            .map(|host| host.stats())
    }

    pub(super) fn wasm_snapshot(&mut self) -> Result<WasmSnapshot, String> {
        let slot = &self.hook_owner.wasm;
        let host = match slot.host.borrow().as_ref() {
            Some(host) if host.is_live() => {
                return Err(
                    "cannot snapshot clone NovaEngine with live WebAssembly objects".to_string(),
                );
            },
            host => host.map(|host| host.fresh()),
        };
        let mut shared = None;
        self.agent.run_in_realm(&self.realm, |agent, gc| {
            let kept = slot.shared.borrow();
            shared = kept
                .as_ref()
                .map(|value| value.get(agent, gc.nogc()).unbind());
        });
        Ok(WasmSnapshot { host, shared })
    }
}
