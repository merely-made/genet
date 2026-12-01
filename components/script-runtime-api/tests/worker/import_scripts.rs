// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn classic_imports_share_global_lexicals_and_preserve_throws<E: ScriptEngine>() {
    let mut rt = trusted_runtime::<E>();
    rt.set_script_resource_loader(scripts(&[
        ("first.js", "const shared = { value: 41 }; let count = 1;"),
        ("second.js", "importScripts('nested.js'); shared.value++; count++;"),
        ("nested.js", "count += 10;"),
        ("duplicate.js", "let shared = 0;"),
        ("throw.js", "throw shared;"),
        ("never.js", "self.shouldNotRun = true;"),
        (
            "main.js",
            r#"
            let result = {};
            importScripts('first.js', 'second.js');
            result.value = shared.value;
            result.count = count;
            result.globalProperty = 'shared' in self;
            try { importScripts('duplicate.js'); } catch (e) { result.duplicate = e.name; }
            try { importScripts('throw.js', 'never.js'); } catch (e) { result.same = e === shared; }
            result.stopped = !self.shouldNotRun;
            postMessage(result);
        "#,
        ),
    ]));
    rt.eval("var got = null; var w = new Worker('main.js'); w.onmessage = e => got = e.data;")
        .expect("start");
    assert!(drive_until(&mut rt, "String(got !== null)"), "no reply");
    assert_eq!(
        read(&mut rt, "JSON.stringify(got)"),
        r#"{"value":42,"count":12,"globalProperty":false,"duplicate":"SyntaxError","same":true,"stopped":true}"#
    );
}

fn classic_imports_return_the_original_thrown_values<E: ScriptEngine>() {
    let mut rt = trusted_runtime::<E>();
    rt.set_script_resource_loader(scripts(&[
        ("object.js", "throw self.marker;"),
        ("primitive.js", "throw 73;"),
        ("never.js", "self.shouldNotRun = true;"),
        (
            "main.js",
            r#"
            self.marker = {};
            let same = false, primitive = false;
            try { importScripts('object.js', 'never.js'); } catch (e) { same = e === marker; }
            try { importScripts('primitive.js'); } catch (e) { primitive = e === 73; }
            postMessage([same, primitive, !self.shouldNotRun].join(','));
        "#,
        ),
    ]));
    rt.eval("var got = null; var w = new Worker('main.js'); w.onmessage = e => got = e.data;")
        .expect("start");
    assert!(drive_until(&mut rt, "String(got !== null)"), "no reply");
    assert_eq!(read(&mut rt, "got"), "true,true,true");
}

#[test]
fn classic_imports_on_bole() {
    classic_imports_share_global_lexicals_and_preserve_throws::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn classic_imports_on_vano() {
    classic_imports_share_global_lexicals_and_preserve_throws::<script_engine_nova::NovaEngine>();
}

#[test]
fn original_throw_on_bole() {
    classic_imports_return_the_original_thrown_values::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn original_throw_on_vano() {
    classic_imports_return_the_original_thrown_values::<script_engine_nova::NovaEngine>();
}
