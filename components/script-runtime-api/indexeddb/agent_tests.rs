/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Several agents on one service: two windows, a dedicated worker, and an
//! agent that goes away mid-upgrade.

use std::time::{Duration, Instant};

use genet_idb::IdbService;
use script_engine_api::ScriptEngine;

use super::eval_string;
use crate::{Runtime, ScriptResourceLoader, WorkerPolicy};

/// One event-loop turn for each runtime, until `done` in the first reads
/// `"true"` or the deadline passes.
fn drive<E: ScriptEngine>(rts: &mut [&mut Runtime<E>], done: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut now = 0.0;
    while Instant::now() < deadline {
        now += 1.0;
        for rt in rts.iter_mut() {
            rt.run_microtasks();
            rt.run_timers(64, now).expect("timers");
            rt.pump_workers();
        }
        if eval_string(rts[0], done) == "true" {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

/// A connection held open in one window hears versionchange when another
/// window asks for a newer version, without itself calling into IndexedDB.
fn versionchange_crosses_windows<E: ScriptEngine>() {
    let service = IdbService::default();
    let mut a = super::page::<E>();
    let mut b = super::page::<E>();
    a.set_indexeddb_service(service.clone());
    b.set_indexeddb_service(service);
    a.eval(
        r#"
        globalThis.log = [];
        var req = indexedDB.open('shared', 1);
        req.onupgradeneeded = function() { req.result.createObjectStore('s').put('a', 1); };
        req.onsuccess = function() {
          var db = req.result;
          db.onversionchange = function(e) { log.push('vc:' + e.oldVersion + '>' + e.newVersion); db.close(); };
          log.push('open');
        };
        "#,
    )
    .expect("a");
    assert!(drive(&mut [&mut a], "log.indexOf('open') >= 0"));
    b.eval(
        r#"
        globalThis.log = [];
        var req = indexedDB.open('shared', 2);
        req.onblocked = function() { log.push('blocked'); };
        req.onupgradeneeded = function(e) { log.push('upgrade:' + e.oldVersion); };
        req.onsuccess = function() {
          var get = req.result.transaction('s').objectStore('s').get(1);
          get.onsuccess = function() { log.push('got:' + get.result); };
        };
        "#,
    )
    .expect("b");
    assert!(drive(&mut [&mut b, &mut a], "log.join('|') === 'upgrade:1|got:a'"));
    assert_eq!(eval_string(&mut a, "log.join('|')"), "open|vc:1>2");
}

#[test]
fn versionchange_crosses_windows_on_boa() {
    versionchange_crosses_windows::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn versionchange_crosses_windows_on_nova() {
    versionchange_crosses_windows::<script_engine_nova::NovaEngine>();
}

struct Scripts(&'static str);

impl ScriptResourceLoader for Scripts {
    fn load(&self, _url: &str) -> Option<String> {
        Some(self.0.to_owned())
    }
}

/// A worker's database is its page's: the worker writes, the page reads, and a
/// worker terminated mid-upgrade leaves the old version in place.
fn worker_shares_the_page_database<E: ScriptEngine>() {
    let mut rt = super::page::<E>();
    rt.set_worker_policy(WorkerPolicy::TrustedCooperative {
        resource_timeout: Duration::from_secs(30),
        shutdown_grace: Duration::from_millis(500),
    });
    rt.set_script_resource_loader(Box::new(Scripts(
        r#"
        onmessage = function(e) {
          var req = indexedDB.open('w', e.data);
          req.onupgradeneeded = function() {
            if (e.data === 1) { req.result.createObjectStore('s').put('from worker', 1); return; }
            // Keep the upgrade running until the page terminates the worker.
            var store = req.transaction.objectStore('s');
            (function spin() { store.get(1).onsuccess = spin; })();
            postMessage('upgrading');
          };
          req.onsuccess = function() { req.result.close(); postMessage('done'); };
        };
        "#,
    )));
    rt.eval(
        r#"
        globalThis.log = [];
        var w = new Worker('w.js');
        w.onmessage = function(e) {
          if (e.data === 'done') {
            var req = indexedDB.open('w');
            req.onsuccess = function() {
              var get = req.result.transaction('s').objectStore('s').get(1);
              get.onsuccess = function() { log.push(get.result); req.result.close(); w.postMessage(2); };
            };
          } else {
            w.terminate();
            var again = indexedDB.open('w');
            again.onsuccess = function() { log.push('v' + again.result.version); };
          }
        };
        w.postMessage(1);
        "#,
    )
    .expect("page");
    assert!(drive(&mut [&mut rt], "log.length === 2"));
    assert_eq!(eval_string(&mut rt, "log.join('|')"), "from worker|v1");
}

#[test]
fn worker_shares_the_page_database_on_boa() {
    worker_shares_the_page_database::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn worker_shares_the_page_database_on_nova() {
    worker_shares_the_page_database::<script_engine_nova::NovaEngine>();
}

/// A `data:` worker's origin is opaque, so it has no databases.
fn data_url_worker_is_refused<E: ScriptEngine>() {
    let mut rt = super::page::<E>();
    rt.set_worker_policy(WorkerPolicy::TrustedCooperative {
        resource_timeout: Duration::from_secs(30),
        shutdown_grace: Duration::from_millis(500),
    });
    rt.eval(
        r#"
        globalThis.log = [];
        var src = 'var reply = self.postMessage;' +
                  'self.addEventListener("message", function() {' +
                  '  try { indexedDB.deleteDatabase("x"); } catch (e) {}' +
                  '  try { indexedDB.open("x"); reply("none"); } catch (e) { reply(e.name); }' +
                  '});';
        var w = new Worker('data:,' + encodeURIComponent(src));
        w.onmessage = function(e) { log.push(e.source === null ? e.data : 'source'); w.terminate(); };
        w.onerror = function(e) { log.push('error:' + e.message); };
        w.postMessage({});
        "#,
    )
    .expect("page");
    assert!(drive(&mut [&mut rt], "log.length === 1"));
    assert_eq!(eval_string(&mut rt, "log.join('|')"), "SecurityError");
}

#[test]
fn data_url_worker_is_refused_on_boa() {
    data_url_worker_is_refused::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn data_url_worker_is_refused_on_nova() {
    data_url_worker_is_refused::<script_engine_nova::NovaEngine>();
}
