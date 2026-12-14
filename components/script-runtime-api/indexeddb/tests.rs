/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use genet_idb::Key;
use script_engine_api::ScriptEngine;

use crate::Runtime;

/// A runtime showing a page of a tuple origin: an opaque one has no storage.
pub(super) fn page<E: ScriptEngine>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://idb.test/").expect("base URL");
    rt
}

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
    let mut rt = page::<E>();
    // The bootstrap's private namespace is deleted at install; evaluate the
    // keys file again to reach its codec.
    rt.eval(concat!(include_str!("keys.js"), "(new WeakMap());"))
        .expect("keys bootstrap");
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
    let mut rt = page::<E>();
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
    let mut rt = page::<E>();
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

/// Run tasks until `globalThis.log` is final or nothing is left to run.
fn settle<E: ScriptEngine>(rt: &mut Runtime<E>) -> String {
    rt.run_microtasks();
    let mut now = 0.0;
    for _ in 0..200 {
        now += 1.0;
        if rt.run_timers(64, now).expect("timers") == 0 {
            break;
        }
    }
    eval_string(rt, "globalThis.log.join('|')")
}

/// Open with an upgrade, write through a key path and an index, read back
/// through get, count and an index cursor, then autocommit.
fn open_write_read<E: ScriptEngine>() {
    let mut rt = page::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        var req = indexedDB.open('t', 1);
        req.onupgradeneeded = function(e) {
          log.push('upgrade:' + e.oldVersion + '>' + e.newVersion);
          var store = req.result.createObjectStore('s', { keyPath: 'id' });
          store.createIndex('by_tag', 'tag');
          store.put({ id: 1, tag: 'b' });
          store.put({ id: 2, tag: 'a' });
          store.add({ id: 1, tag: 'dup' }).onerror = function(ev) {
            log.push('dup:' + ev.target.error.name);
            ev.preventDefault();
          };
        };
        req.onsuccess = function() {
          var db = req.result;
          log.push('opened:' + db.version + ':' + db.objectStoreNames[0]);
          var tx = db.transaction('s');
          var keys = [];
          tx.objectStore('s').index('by_tag').openCursor().onsuccess = function(e) {
            var c = e.target.result;
            if (c) { keys.push(c.primaryKey + '=' + c.value.tag); c.continue(); }
            else log.push('cursor:' + keys.join());
          };
          tx.objectStore('s').get(2).onsuccess = function(e) { log.push('get:' + e.target.result.tag); };
          tx.objectStore('s').count().onsuccess = function(e) { log.push('count:' + e.target.result); };
          tx.oncomplete = function() { log.push('complete'); };
        };
        req.onerror = function() { log.push('error:' + req.error.name); };
        "#,
    )
    .expect("script");
    assert_eq!(
        settle(&mut rt),
        "upgrade:0>1|dup:ConstraintError|opened:1:s|get:a|count:2|cursor:2=a,1=b|complete"
    );
}

#[test]
fn open_write_read_on_boa() {
    open_write_read::<script_engine_boa::BoaEngine>();
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn open_write_read_on_nova() {
    open_write_read::<script_engine_nova::NovaEngine>();
}

/// Binary values cross the clone record without a per-byte script loop.
fn binary_round_trip<E: ScriptEngine>() {
    let mut rt = page::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        var size = 65537, buf = new Uint8Array(size);
        for (var i = 0; i < size; i++) buf[i] = (i * 7) & 255;
        var req = indexedDB.open('bytes', 1);
        req.onupgradeneeded = function() {
          var store = req.result.createObjectStore('s');
          store.put(buf, 1);
          store.put(buf.buffer.slice(1, 4), 2);
        };
        req.onsuccess = function() {
          var store = req.result.transaction('s').objectStore('s');
          var a = store.get(1), b = store.get(2);
          b.onsuccess = function() {
            var got = a.result, ok = got instanceof Uint8Array && got.length === size;
            for (var i = 0; ok && i < size; i++) ok = got[i] === ((i * 7) & 255);
            var small = new Uint8Array(b.result);
            log.push(ok + ':' + (b.result instanceof ArrayBuffer) + ':' + small.join(','));
          };
        };
        "#,
    )
    .expect("script");
    assert_eq!(settle(&mut rt), "true:true:7,14,21");
}

#[test]
fn binary_round_trip_on_boa() {
    binary_round_trip::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn binary_round_trip_on_nova() {
    binary_round_trip::<script_engine_nova::NovaEngine>();
}

/// A global whose origin is opaque has no storage key: `open` and
/// `deleteDatabase` throw SecurityError and `databases()` rejects with it.
fn opaque_origin_is_refused<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("data:text/html,x").expect("base URL");
    rt.eval(
        r#"
        globalThis.log = [];
        function name(f) { try { f(); return 'none'; } catch (e) { return e.name; } }
        log.push(name(function() { indexedDB.open('x'); }));
        log.push(name(function() { indexedDB.deleteDatabase('x'); }));
        log.push(String(indexedDB.cmp(1, 2)));
        indexedDB.databases().then(function() { log.push('resolved'); },
                                   function(e) { log.push(e.name); });
        "#,
    )
    .expect("script");
    assert_eq!(settle(&mut rt), "SecurityError|SecurityError|-1|SecurityError");
}

#[test]
fn opaque_origin_is_refused_on_boa() {
    opaque_origin_is_refused::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn opaque_origin_is_refused_on_nova() {
    opaque_origin_is_refused::<script_engine_nova::NovaEngine>();
}

/// Clearing every timer id a page can see leaves IndexedDB's tasks alone.
fn clearing_timers_keeps_deliveries<E: ScriptEngine>() {
    let mut rt = page::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        var req = indexedDB.open('t', 1);
        req.onupgradeneeded = function() { req.result.createObjectStore('s'); };
        req.onsuccess = function() { log.push('open'); };
        var id = setTimeout(function() {}, 0);
        while (id--) clearTimeout(id);
        "#,
    )
    .expect("script");
    assert_eq!(settle(&mut rt), "open");
}

#[test]
fn clearing_timers_keeps_deliveries_on_boa() {
    clearing_timers_keeps_deliveries::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn clearing_timers_keeps_deliveries_on_nova() {
    clearing_timers_keeps_deliveries::<script_engine_nova::NovaEngine>();
}

#[path = "agent_tests.rs"]
mod agents;
