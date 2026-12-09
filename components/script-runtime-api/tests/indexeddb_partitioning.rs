// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! A framed global's databases are keyed by its origin and top-level site.

use script_engine_api::{RealmId, ScriptEngine};
use script_runtime_api::{NoScriptLoader, Runtime, ScriptResourceLoader, StoragePartitioning};

struct Documents;
impl ScriptResourceLoader for Documents {
    fn load(&self, _: &str) -> Option<String> {
        Some("<body></body>".into())
    }
}

fn runtime<E: ScriptEngine>(partitioning: StoragePartitioning) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/page").unwrap();
    rt.set_script_resource_loader(Box::new(Documents));
    rt.set_storage_partitioning(partitioning);
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    rt
}

fn child<E: ScriptEngine>(rt: &mut Runtime<E>, parent: RealmId, url: &str) -> RealmId {
    rt.eval_in_realm(
        parent,
        &format!("var f = document.createElement('iframe'); f.src = '{url}'; document.body.append(f);"),
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    rt.frame_realms(parent).last().unwrap().1
}

/// The names `indexedDB.databases()` lists in `realm`.
fn names<E: ScriptEngine>(rt: &mut Runtime<E>, realm: RealmId) -> String {
    rt.eval_in_realm(
        realm,
        "globalThis.seen = null; indexedDB.databases().then(function(l) { \
         seen = l.map(function(d) { return d.name; }).join(','); });",
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    let value = rt.eval_in_realm(realm, "String(seen)").unwrap();
    rt.value_to_string(&value).unwrap()
}

fn keyed<E: ScriptEngine>(partitioning: StoragePartitioning, nested_sees: &str) {
    let mut rt = runtime::<E>(partitioning);
    let top = rt.top_realm();
    rt.eval("indexedDB.open('first-party').onsuccess = function(e) { e.target.result.close(); };")
        .unwrap();
    rt.run_event_loop(100).unwrap();
    assert_eq!(names(&mut rt, top), "first-party");
    let same_site = child(&mut rt, top, "https://www.a.test/child");
    let cross = child(&mut rt, top, "https://b.test/child");
    let nested = child(&mut rt, cross, "https://a.test/leaf");
    assert_eq!(names(&mut rt, same_site), "");
    assert_eq!(names(&mut rt, cross), "");
    assert_eq!(names(&mut rt, nested), nested_sees);
    // Same origin and site as the top: the first party's databases.
    let same_origin = child(&mut rt, top, "https://a.test/other");
    assert_eq!(names(&mut rt, same_origin), "first-party");
}

#[test]
fn partitioned_on_boa() {
    keyed::<script_engine_boa::BoaEngine>(StoragePartitioning::ByTopLevelSite, "");
}

#[test]
fn by_origin_on_boa() {
    keyed::<script_engine_boa::BoaEngine>(StoragePartitioning::ByOrigin, "first-party");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn partitioned_on_nova() {
    keyed::<script_engine_nova::NovaEngine>(StoragePartitioning::ByTopLevelSite, "");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn by_origin_on_nova() {
    keyed::<script_engine_nova::NovaEngine>(StoragePartitioning::ByOrigin, "first-party");
}
