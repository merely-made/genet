// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! A removed or navigated-away document keeps working while script reaches
//! it, and its store is freed once script lets go.
use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime, ScriptResourceLoader};

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, js: &str) {
    match rt.eval(js) {
        Ok(value) => assert_eq!(rt.value_to_string(&value).unwrap(), "true", "{js}"),
        Err(error) => panic!("{js}: {}", rt.describe_error(&error)),
    }
}

fn settle<E: ScriptEngine>(rt: &mut Runtime<E>) {
    rt.run_event_loop(100).unwrap();
    for _ in 0..3 {
        rt.collect_garbage();
    }
}

fn removed<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/parent/page").unwrap();
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    rt.eval("var f=document.createElement('iframe'); f.srcdoc='<p id=p>text</p><span>never reflected</span>'; document.body.append(f);").unwrap();
    rt.run_event_loop(100).unwrap();
    settle(&mut rt);
    let baseline = rt.rooted_reflector_count();
    rt.eval("var d=f.contentDocument; var n=d.getElementById('p'); f.remove(); f=null;").unwrap();
    settle(&mut rt);
    assert_eq!(rt.retained_document_count(), 1);
    check(
        &mut rt,
        "n.ownerDocument===d && d.getElementById('p')===n && n.parentNode===d.body && d.querySelector('span').textContent==='never reflected'",
    );
    check(
        &mut rt,
        "(()=>{var e=d.createElement('i'); d.body.appendChild(e); e.textContent='late'; return d.body.lastChild===e && e.ownerDocument===d && d.body.textContent.endsWith('late');})()",
    );
    // The retained document is a detached tree: its wrappers keep each other
    // alive, but none is host-rooted.
    settle(&mut rt);
    assert!(rt.rooted_reflector_count() <= baseline, "retained nodes stay unrooted");
    rt.eval("n=null;").unwrap();
    settle(&mut rt);
    assert_eq!(rt.retained_document_count(), 1, "d alone keeps the store");
    check(&mut rt, "d.getElementById('p').textContent==='text'");
}

struct Pages;
impl ScriptResourceLoader for Pages {
    fn load(&self, url: &str) -> Option<String> {
        match url {
            "https://a.test/one.html" => Some("<body><p id=p>old</p></body>".into()),
            "https://a.test/two.html" => Some("<body><p id=p>new</p></body>".into()),
            "https://b.test/a.html" => Some("<body><p id=p>a</p><span>later</span></body>".into()),
            "https://b.test/s.html" => Some("<body>s</body>".into()),
            _ => None,
        }
    }
}

fn navigated<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/parent/page").unwrap();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    rt.eval("var f=document.createElement('iframe'); f.src='https://a.test/one.html'; document.body.append(f);").unwrap();
    rt.run_event_loop(100).unwrap();
    rt.eval("var d=f.contentDocument; var n=d.getElementById('p'); f.src='https://a.test/two.html';").unwrap();
    settle(&mut rt);
    for part in [
        "f.contentDocument!==d",
        "f.contentDocument.getElementById('p').textContent==='new'",
        "n.textContent==='old'",
        "n.ownerDocument===d",
        "d.getElementById('p')===n",
    ] {
        check(&mut rt, part);
    }
    assert_eq!(rt.retained_document_count(), 1);
}

#[test]
fn removed_boa() {
    removed::<script_engine_boa::BoaEngine>();
}
#[cfg(target_pointer_width = "64")]
#[test]
fn removed_nova() {
    removed::<script_engine_nova::NovaEngine>();
}
#[test]
fn navigated_boa() {
    navigated::<script_engine_boa::BoaEngine>();
}
#[cfg(target_pointer_width = "64")]
#[test]
fn navigated_nova() {
    navigated::<script_engine_nova::NovaEngine>();
}

/// Custody goes to a surviving realm that is same-origin with the retired
/// document, never to the cross-origin realm that removed it: custody builds
/// wrappers for the document's nodes with its own intrinsics.
fn cross_origin_remover<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/parent/page").unwrap();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    rt.eval("var fa=document.createElement('iframe'); fa.src='https://b.test/a.html'; document.body.append(fa); var fs=document.createElement('iframe'); fs.src='https://b.test/s.html'; document.body.append(fs);").unwrap();
    rt.run_event_loop(100).unwrap();
    let frames = rt.frame_realms(rt.top_realm());
    let sibling = frames.iter().map(|(_, realm)| *realm).max().unwrap();
    let held = |rt: &mut Runtime<E>, js: &str| {
        let value = rt.eval_in_realm(sibling, js).unwrap();
        assert_eq!(rt.value_to_string(&value).unwrap(), "true", "{js}");
    };
    rt.eval_in_realm(sibling, "var d=parent.frames[0].document; 0").unwrap();
    rt.eval("fa.remove();").unwrap();
    settle(&mut rt);
    assert_eq!(rt.retained_document_count(), 1);
    held(&mut rt, "d.getElementById('p').textContent==='a'");
    // A node first reflected after retirement gets the custody realm's
    // intrinsics: the same-origin sibling's, never the remover's.
    held(&mut rt, "(()=>{var x=d.createElement('i'); return Object.getPrototypeOf(x)===HTMLElement.prototype && x.ownerDocument===d;})()");
}

/// A node first reflected after retirement keeps one identity when it is
/// adopted into a live document, and observers on retained nodes still fire.
fn after_retirement<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/parent/page").unwrap();
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    rt.eval("var f=document.createElement('iframe'); f.srcdoc='<p id=p>text</p><span>s</span>'; document.body.append(f);").unwrap();
    rt.run_event_loop(100).unwrap();
    rt.eval("var d=f.contentDocument; var n=d.getElementById('p'); var hits=0; new MutationObserver(function(r){hits+=r.length;}).observe(n,{attributes:true}); f.remove();").unwrap();
    settle(&mut rt);
    rt.eval("n.setAttribute('data-x','1');").unwrap();
    rt.run_microtasks();
    check(&mut rt, "hits===1");
    rt.eval("var x=d.createElement('i'); var s=d.querySelector('span');").unwrap();
    settle(&mut rt);
    check(&mut rt, "(()=>{document.body.appendChild(x); document.body.appendChild(s); return document.body.lastChild===s && s.previousSibling===x && x.ownerDocument===document;})()");
    settle(&mut rt);
    check(&mut rt, "document.body.lastChild===s && document.querySelector('i')===x");
}

#[test]
fn cross_origin_remover_boa() {
    cross_origin_remover::<script_engine_boa::BoaEngine>();
}
#[cfg(target_pointer_width = "64")]
#[test]
fn cross_origin_remover_nova() {
    cross_origin_remover::<script_engine_nova::NovaEngine>();
}
#[test]
fn after_retirement_boa() {
    after_retirement::<script_engine_boa::BoaEngine>();
}
#[cfg(target_pointer_width = "64")]
#[test]
fn after_retirement_nova() {
    after_retirement::<script_engine_nova::NovaEngine>();
}

const REALM_LEAK: &str = "neither engine collects a discarded realm yet, so its document's reflectors never die";

/// Freeing: once nothing reaches a removed document, the GC tick drops its
/// store. Blocked on engine realm collection (see `discarded_realm_collectable`).
fn freed<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://a.test/parent/page").unwrap();
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    rt.eval("var f=document.createElement('iframe'); f.srcdoc='<p id=p>text</p>'; document.body.append(f);").unwrap();
    rt.run_event_loop(100).unwrap();
    rt.eval("var d=f.contentDocument; f.remove(); f=null;").unwrap();
    settle(&mut rt);
    assert_eq!(rt.retained_document_count(), 1);
    rt.eval("d=null;").unwrap();
    settle(&mut rt);
    assert_eq!(rt.retained_document_count(), 0, "the store goes with its last reflector");
}
#[test]
#[ignore = "neither engine collects a discarded realm yet"]
fn freed_boa() {
    freed::<script_engine_boa::BoaEngine>();
}
#[cfg(target_pointer_width = "64")]
#[test]
#[ignore = "neither engine collects a discarded realm yet"]
fn freed_nova() {
    freed::<script_engine_nova::NovaEngine>();
}

/// The engine-level precondition for freeing: a discarded realm's intrinsics
/// become collectable. A plain object is the positive control.
fn discarded_realm_collectable<E: ScriptEngine>() {
    let mut e = E::new().unwrap();
    let realm = e.create_realm().unwrap();
    let object = e.eval_in_realm(realm, "Object").unwrap();
    e.set_global("probe", &object).unwrap();
    e.eval("var intrinsic=new WeakRef(probe); var control=new WeakRef({}); delete globalThis.probe; 0").unwrap();
    drop(object);
    e.discard_realm(realm).unwrap();
    for _ in 0..4 {
        e.eval("Promise.resolve().then(function(){})").unwrap();
        e.pump_microtasks();
        e.force_gc();
    }
    let seen = e.eval("[!!control.deref(), !!intrinsic.deref()].join()").unwrap();
    assert_eq!(e.value_to_string(&seen).unwrap(), "false,false", "{REALM_LEAK}");
}
#[test]
#[ignore = "neither engine collects a discarded realm yet"]
fn discarded_realm_collectable_boa() {
    discarded_realm_collectable::<script_engine_boa::BoaEngine>();
}
#[cfg(target_pointer_width = "64")]
#[test]
#[ignore = "neither engine collects a discarded realm yet"]
fn discarded_realm_collectable_nova() {
    discarded_realm_collectable::<script_engine_nova::NovaEngine>();
}
