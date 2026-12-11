// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn check<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().unwrap();
    if let Err(error) = runtime.eval(
        r#"
function check(ok, message) { if (!ok) throw new Error(message); }
const d = Object.getOwnPropertyDescriptor(Object.prototype, '__proto__');
check(d && !d.enumerable && d.configurable && typeof d.get === 'function' &&
      typeof d.set === 'function', 'Annex B descriptor absent or malformed');
const parent = Object.create(null), child = {};
d.set.call(child, parent);
check(d.get.call(child) === parent && Object.getPrototypeOf(child) === parent, 'real prototype');
d.set.call(child, 1);
check(Object.getPrototypeOf(child) === parent, 'primitive prototype ignored');
check(d.set.call(1, {}) === undefined && d.get.call(1) === Number.prototype, 'primitive receiver');
d.set.call(child, null);
check(d.get.call(child) === null, 'null prototype');
function rejects(callback, label) {
  try { callback(); } catch (e) { check(e instanceof TypeError, label); return; }
  throw Error('should reject: ' + label);
}
rejects(() => d.get.call(null), 'null read receiver');
rejects(() => d.set.call(undefined, {}), 'undefined write receiver');
rejects(() => d.set.call(child, child), 'cycle');
Object.preventExtensions(child);
rejects(() => d.set.call(child, parent), 'non-extensible receiver');
"#,
    ) {
        panic!("{}", runtime.describe_error(&error));
    }
}

#[test]
fn bole_annex_b_proto() {
    check::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn vano_annex_b_proto() {
    check::<script_engine_nova::NovaEngine>();
}
