#![cfg(target_pointer_width = "64")]

#[path = "../../script-engine-api/conformance/mod.rs"]
mod conformance;

use script_engine_api::ScriptEngine;
use script_engine_nova::NovaEngine;

conformance::module_tests!(NovaEngine);

#[test]
fn a_snapshot_clone_is_refused_while_the_host_holds_modules() {
    let mut host = conformance::Host::<NovaEngine>::new();
    assert!(host.engine.snapshot_clone().is_ok());
    let module = host.module("export const a = 1;");
    let refusal = host.engine.snapshot_clone().err().expect("a refusal");
    assert!(refusal.contains("modules"), "{refusal}");
    host.enter(move |cx| NovaEngine::release_module_from_call(cx, module));
    assert!(host.engine.snapshot_clone().is_ok());
}
