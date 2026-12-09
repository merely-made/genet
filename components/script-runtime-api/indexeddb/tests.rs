/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use genet_idb::Key;
use script_engine_api::ScriptEngine;

use crate::Runtime;

fn s(text: &str) -> Key {
    Key::String(text.encode_utf16().collect())
}

/// JS expressions and the keys they convert to.
fn corpus() -> Vec<(&'static str, Key)> {
    vec![
        ("0", Key::Number(0.0)),
        ("-0", Key::Number(0.0)),
        ("1.5", Key::Number(1.5)),
        ("-Infinity", Key::Number(f64::NEG_INFINITY)),
        ("Infinity", Key::Number(f64::INFINITY)),
        ("1e-300", Key::Number(1e-300)),
        ("new Date(0)", Key::Date(0.0)),
        ("new Date(-1)", Key::Date(-1.0)),
        ("''", s("")),
        ("'a'", s("a")),
        ("'a\\0'", s("a\0")),
        ("'\\uD800'", Key::String(vec![0xD800])),
        ("'\\uFFFF'", s("\u{FFFF}")),
        ("'\\u0001\\u0100'", s("\u{1}\u{100}")),
        (
            "new Uint8Array([0, 1, 2, 255]).buffer",
            Key::Binary(vec![0, 1, 2, 255]),
        ),
        ("new Uint8Array([0, 1, 255])", Key::Binary(vec![0, 1, 255])),
        (
            "new DataView(new Uint8Array([5, 6, 7]).buffer, 1, 1)",
            Key::Binary(vec![6]),
        ),
        ("[]", Key::Array(vec![])),
        ("[1, 'a']", Key::Array(vec![Key::Number(1.0), s("a")])),
        (
            "[[], [new Date(5)]]",
            Key::Array(vec![Key::Array(vec![]), Key::Array(vec![Key::Date(5.0)])]),
        ),
    ]
}

fn eval_string<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    let value = rt
        .eval(source)
        .unwrap_or_else(|_| panic!("eval failed: {source}"));
    rt.value_to_string(&value).expect("string")
}

/// The JS codec writes the same bytes as `genet-idb`.
fn codec_matches_rust<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    // The bootstrap's private namespace is deleted at install; evaluate the
    // keys file again to reach its codec.
    rt.eval(include_str!("keys.js")).expect("keys bootstrap");
    for (source, key) in corpus() {
        let js = eval_string(&mut rt, &format!("__idbPrivate.toKey({source}, null)"));
        assert_eq!(js, key.encode().to_latin1(), "encoding of {source}");
        let round = eval_string(
            &mut rt,
            &format!(
                "__idbPrivate.toKey(__idbPrivate.fromKey(__idbPrivate.toKey({source}, null)), null)"
            ),
        );
        assert_eq!(round, js, "round trip of {source}");
    }
}

/// `indexedDB.cmp` orders the corpus as `genet-idb` does.
fn cmp_matches_rust<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    let keys = corpus();
    for (a_src, a) in &keys {
        for (b_src, b) in &keys {
            let js = eval_string(&mut rt, &format!("String(indexedDB.cmp({a_src}, {b_src}))"));
            let expected = a.compare(b) as i8;
            assert_eq!(js, expected.to_string(), "cmp({a_src}, {b_src})");
        }
    }
}

/// Invalid keys throw DataError; author getters rethrow; ranges check bounds.
fn invalid_keys_and_ranges<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    let probe = r#"
      (function() {
        function name(f) { try { f(); return 'none'; } catch (e) { return e.name; } }
        var out = [];
        out.push(name(function() { indexedDB.cmp(NaN, 1); }));
        out.push(name(function() { indexedDB.cmp({}, 1); }));
        out.push(name(function() { indexedDB.cmp(new Date(NaN), 1); }));
        out.push(name(function() { var a = []; a.push(a); indexedDB.cmp(a, 1); }));
        out.push(name(function() { indexedDB.cmp([1, , 2], 1); }));
        out.push(name(function() { indexedDB.cmp(true, 1); }));
        out.push(name(function() { indexedDB.cmp(1); }));
        var thrower = [0];
        Object.defineProperty(thrower, '0', { get: function() { throw new SyntaxError('mine'); } });
        out.push(name(function() { indexedDB.cmp(thrower, 1); }));
        out.push(name(function() { IDBKeyRange.bound(2, 1); }));
        out.push(name(function() { IDBKeyRange.bound(1, 1, true); }));
        out.push(name(function() { new IDBKeyRange(); }));
        var r = IDBKeyRange.bound(1, 5, true, false);
        out.push([r.lower, r.upper, r.lowerOpen, r.upperOpen, r.includes(1), r.includes(5), r.includes(3)].join(','));
        var lb = IDBKeyRange.lowerBound('x');
        out.push([lb.upper === undefined, lb.upperOpen, lb.lowerOpen].join(','));
        out.push(String(indexedDB === indexedDB) + ',' + Object.prototype.toString.call(indexedDB));
        return out.join('|');
      })()
    "#;
    assert_eq!(
        eval_string(&mut rt, probe),
        "DataError|DataError|DataError|DataError|DataError|DataError|TypeError|SyntaxError|\
         DataError|DataError|TypeError|1,5,true,false,false,true,true|true,true,false|true,[object IDBFactory]"
    );
}

#[test]
fn codec_matches_rust_on_boa() {
    codec_matches_rust::<script_engine_boa::BoaEngine>();
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn codec_matches_rust_on_nova() {
    codec_matches_rust::<script_engine_nova::NovaEngine>();
}
#[test]
fn cmp_matches_rust_on_boa() {
    cmp_matches_rust::<script_engine_boa::BoaEngine>();
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn cmp_matches_rust_on_nova() {
    cmp_matches_rust::<script_engine_nova::NovaEngine>();
}
#[test]
fn invalid_keys_and_ranges_on_boa() {
    invalid_keys_and_ranges::<script_engine_boa::BoaEngine>();
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn invalid_keys_and_ranges_on_nova() {
    invalid_keys_and_ranges::<script_engine_nova::NovaEngine>();
}
