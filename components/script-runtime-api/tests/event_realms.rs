// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Listener globals are independent of both target creation and DOM ownership.
use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

fn setup<E: ScriptEngine>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://parent.test/index.html").unwrap();
    rt.parse_document_interleaved(
        "<body><input id=c><iframe id=frame></iframe></body>",
        &NoScriptLoader,
    );
    rt.run_event_loop(20).unwrap();
    read(
        &mut rt,
        "var frame=document.getElementById('frame'), child=frame.contentWindow, log=[];",
    );
    rt
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    let result = rt
        .eval(source)
        .unwrap_or_else(|e| panic!("{}: {source}", rt.describe_error(&e)));
    rt.value_to_string(&result).unwrap()
}

fn foreign_targets<E: ScriptEngine>() {
    let mut rt = setup::<E>();
    assert_eq!(
        read(
            &mut rt,
            r#"
        for (const target of [new child.EventTarget(),new child.XMLHttpRequest(),
              document.body.appendChild(child.document.createElement('button'))]) {
          const dispatched = new Event('x');
          function callback(e) { log.push(window.event===dispatched && child.event===undefined && e===dispatched); }
          Object.setPrototypeOf(callback,child.Function.prototype);
          target.addEventListener('x',callback);
          target.dispatchEvent(dispatched);
          log.push(window.event===undefined && child.event===undefined);
        }
        log.join(',')"#
        ),
        "true,true,true,true,true,true"
    );
}

fn during_adoption<E: ScriptEngine>() {
    let mut rt = setup::<E>();
    assert_eq!(
        read(
            &mut rt,
            r#"
        var root=child.document.body.appendChild(child.document.createElement("div"));
        var leaf=root.appendChild(child.document.createElement("i"));
        var dispatched=new Event("x");
        function check(e) {
          log.push(window.event===e && (!frame.isConnected || child.event===undefined) && e===dispatched &&
                   leaf.ownerDocument===document && e.target===leaf);
        }
        root.addEventListener("x",function(e){document.body.appendChild(root);check(e)},true);
        root.addEventListener("x",check,true);
        leaf.addEventListener("x",check);
        leaf.dispatchEvent(dispatched);
        frame.remove();
        log.join(",")"#
        ),
        "true,true,true"
    );
    rt.run_event_loop(20).unwrap();
    assert_eq!(
        read(
            &mut rt,
            r#"
        log=[];
        leaf.dispatchEvent(dispatched);
        log.join(",")"#
        ),
        "true,true,true"
    );
}

fn foreign_listener<E: ScriptEngine>() {
    let mut rt = setup::<E>();
    let realm = rt.frame_realms(rt.top_realm())[0].1;
    rt.eval_in_realm(
        realm,
        r#"
        window.fromChild=function(e) {
          e.sawSelf=window.event===e;
          e.sawOuter=parent.event;
        };"#,
    )
    .unwrap();
    assert_eq!(
        read(
            &mut rt,
            r#"
        var inner=new Event("nested"), outer=new Event("outer");
        document.addEventListener("nested",child.fromChild);
        document.addEventListener("outer",function(e) {
          document.dispatchEvent(inner);
          log.push(window.event===outer && child.event===undefined);
        });
        document.dispatchEvent(outer);
        log.push(inner.sawSelf,inner.sawOuter===outer,window.event===undefined);
        log.join(",")"#
        ),
        "true,true,true,true"
    );
}

fn focus_chain<E: ScriptEngine>() {
    let mut rt = setup::<E>();
    assert_eq!(
        read(
            &mut rt,
            r#"
        var c=document.getElementById("c");
        var d=child.document.body.appendChild(document.createElement("input"));
        d.id="d";
        for (const node of [c,d]) for (const type of ["focus","focusin","blur","focusout"]) {
          node.addEventListener(type,e=>{
            const active=document.activeElement;
            const shown=active===frame ? child.document.activeElement : active;
            log.push(e.type+":"+e.target.id+":"+(shown.id||"body")+":"+(e.relatedTarget===null));
          });
        }
        c.addEventListener("focusin",()=>d.focus(),{once:true});
        c.focus();
        log.join(",")"#
        ),
        "focus:c:c:true,focusin:c:c:true,blur:c:body:true,focusout:c:body:true,focus:d:d:true,focusin:d:d:true"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"
        log=[]; c.focus();
        document.activeElement===c && child.document.activeElement===child.document.body &&
        log.length===4 && log[0].startsWith("blur:d:") && log[3]==="focusin:c:c:true""#
        ),
        "true"
    );
}

macro_rules! cases {
    ($name:ident, $engine:ty) => {
        mod $name {
            #[test]
            fn function_realm_ignores_target_and_prototype() {
                super::foreign_targets::<$engine>();
            }
            #[test]
            fn moving_subtree_keeps_listener_slot() {
                super::during_adoption::<$engine>();
            }
            #[test]
            fn frame_callback_restores_nested_window_event() {
                super::foreign_listener::<$engine>();
            }
            #[test]
            fn adopted_input_updates_both_focus_chains() {
                super::focus_chain::<$engine>();
            }
        }
    };
}
cases!(bole, script_engine_boa::BoaEngine);
#[cfg(not(target_arch = "wasm32"))]
cases!(vano, script_engine_nova::NovaEngine);
